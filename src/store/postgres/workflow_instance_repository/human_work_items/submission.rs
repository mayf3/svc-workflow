use super::super::{command_receipt, owner_obligation, transition_transaction};
use super::{
    authorize, conflict, digest, missing, projection, read_tx, sha, storage, unavailable, Actor,
    MaterialAuthority, Tx,
};
use crate::auth::work_item::Confirmation;
use crate::domain::ids::{PrincipalId, TransitionId, WorkflowInstanceId};
use crate::domain::workflow_instance::commands::ExecuteWorkflowTransitionCommand;
use crate::domain::workflow_instance::errors::ExecuteWorkflowTransitionError as Error;
use crate::http::error::ApiError;
use crate::store::postgres::{admission_gate::AdmissionGate, publication};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

const COMMAND: &str = "SUBMIT_HUMAN_WORK_ITEM";
type Reply = (StatusCode, Value);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Choice {
    #[serde(rename = "transitionId")]
    transition: Uuid,
    #[serde(rename = "expectedStateVersion")]
    version: i32,
    action_digest: String,
}

impl Choice {
    pub fn matches(&self, id: Uuid, key: &str, proof: &Confirmation) -> Result<(), ApiError> {
        if !sha(&self.action_digest) || self.version < 1 {
            return Err(ApiError::bad_request(
                "invalid_choice",
                "invalid version or digest",
            ));
        }
        if id != proof.activation_id
            || key != proof.idempotency_key
            || self.transition != proof.transition_id
            || self.version != proof.expected_state_version
            || self.action_digest != proof.action_digest
        {
            return Err(conflict());
        }
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct Recorded {
    command_id: Uuid,
    request_hash: String,
    status: String,
    response_status: Option<i32>,
    response_body: Option<Value>,
    response_digest: Option<String>,
    action_digest: String,
    successful_activation_id: Option<Uuid>,
    event_id: Option<Uuid>,
    next_visit: Option<Uuid>,
}

// Never project the native payload, raw diagnostics, tokens or material here.
async fn lookup(
    tx: &mut Tx<'_>,
    actor: &Actor,
    activation: Uuid,
    key: &str,
    expected: Option<&str>,
) -> Result<Reply, ApiError> {
    let recorded: Option<Recorded>=sqlx::query_as(
        "SELECT r.command_id,r.request_hash,r.receipt_status::text AS status,r.response_status,
                r.response_body,r.response_digest,h.action_digest,h.successful_activation_id,
                CASE WHEN r.response_body->>'returnPolicyEscalation' IS NULL
                          AND r.response_body->>'eventSequence'=e.event_sequence::text THEN e.event_id
                     WHEN r.response_body->>'eventSequence'=ce.event_sequence::text THEN ce.event_id
                END AS event_id,
                CASE WHEN n.node_type='TASK' THEN e.target_node_visit_id END AS next_visit
           FROM workflow_command_receipts r
           JOIN workflow_human_work_item_commands h USING(command_id)
           JOIN workflow_activations a ON a.activation_id=h.activation_id AND a.owner_principal_id=r.principal_id
           JOIN workflow_instances w ON w.workflow_instance_id=a.workflow_instance_id AND w.domain_id=h.domain_id
           LEFT JOIN workflow_events e ON e.command_id=r.command_id AND e.workflow_instance_id=w.workflow_instance_id
             AND e.source_node_visit_id=a.node_visit_id AND e.actor_principal_id=r.principal_id
             AND e.event_type='WORKFLOW_TRANSITION_COMMITTED'
             AND e.event_data->>'transition_definition_id'=h.transition_id::text
             AND e.event_sequence=e.new_workflow_state_version
             AND e.target_node_visit_id::text=r.response_body->>'currentNodeVisitId'
             AND (e.submission_id::text IS NOT DISTINCT FROM r.response_body->>'submissionId')
           LEFT JOIN workflow_node_definitions n ON n.node_id=e.to_node_id
           LEFT JOIN workflow_assistance_cases c ON e.transition_effect='RETURN'
             AND c.assistance_case_id::text=r.response_body#>>'{returnPolicyEscalation,assistanceCaseId}'
             AND c.workflow_instance_id=w.workflow_instance_id AND c.node_visit_id=e.target_node_visit_id
             AND c.requested_by_principal_id=r.principal_id
             AND c.request_payload#>>'{supportingPayload,source}'='return_policy'
             AND c.request_payload#>>'{supportingPayload,transitionDefinitionId}'=h.transition_id::text
           LEFT JOIN workflow_command_receipts req ON req.command_id=c.request_command_id
             AND req.command_type='REQUEST_WORKFLOW_ASSISTANCE' AND req.receipt_status='COMPLETED'
             AND req.response_status=200 AND req.idempotency_key='policy-req:'||r.command_id::text
             AND req.principal_id=r.principal_id
           LEFT JOIN workflow_events ce ON ce.command_id=req.command_id
             AND ce.event_type='ASSISTANCE_REQUESTED' AND ce.workflow_instance_id=w.workflow_instance_id
             AND ce.actor_principal_id=r.principal_id AND ce.event_data->>'assistanceCaseId'=c.assistance_case_id::text
             AND ce.source_node_visit_id=c.node_visit_id AND ce.target_node_visit_id=c.node_visit_id
             AND ce.event_sequence=e.event_sequence+1 AND ce.event_sequence=ce.new_workflow_state_version
          WHERE r.principal_id=$1 AND r.idempotency_key=$2 AND r.command_type=$3
            AND h.domain_id=$4 AND h.activation_id=$5"
    ).bind(actor.principal).bind(key).bind(COMMAND).bind(actor.domain)
      .bind(activation).fetch_optional(&mut **tx).await.map_err(storage)?;
    let Some(r) = recorded else {
        // A different command might own this principal/key. A miss is not evidence of non-execution.
        return Err(if expected.is_some() {
            conflict()
        } else {
            missing()
        });
    };
    if expected.is_some_and(|v| r.request_hash != v) {
        return Err(conflict());
    }
    if r.status != "COMPLETED" {
        return Err(unavailable());
    }
    let status = r
        .response_status
        .and_then(|v| u16::try_from(v).ok())
        .and_then(|v| StatusCode::from_u16(v).ok())
        .ok_or_else(unavailable)?;
    let body = r.response_body.ok_or_else(unavailable)?;
    if r.response_digest.as_ref() != Some(&digest(&body)?)
        || (status.is_success()
            && (r.event_id.is_none()
                || r.successful_activation_id != Some(activation)
                || body["eventSequence"] != body["workflowStateVersion"]))
    {
        return Err(unavailable());
    }
    let result = if status.is_success() {
        json!({"commandId":r.command_id,"eventId":r.event_id,"eventSequence":body["eventSequence"],
            "workflowStateVersion":body["workflowStateVersion"],"nextNodeVisitId":r.next_visit,
            "submissionId":body["submissionId"],"assistanceCaseId":body["returnPolicyEscalation"]["assistanceCaseId"]})
    } else {
        json!({"commandId":r.command_id,"error":body.get("error").and_then(Value::as_str).unwrap_or("rejected")})
    };
    let mut envelope = json!({"idempotencyKey":key,"activationId":activation,"action_digest":r.action_digest,
        "status":status.as_u16(),"result":result});
    if !status.is_success() {
        envelope["error"] =
            json!({"code":result["error"],"message":"work item submission rejected"});
    }
    Ok((status, envelope))
}

pub(crate) async fn receipt(
    pool: &PgPool,
    actor: &Actor,
    id: Uuid,
    key: &str,
) -> Result<Reply, ApiError> {
    let mut tx = read_tx(pool, actor).await?;
    let out = lookup(&mut tx, actor, id, key, None).await?;
    authorize(&mut tx, actor, false).await?;
    tx.commit().await.map_err(storage)?;
    Ok(out)
}

pub(crate) async fn submit(
    pool: &PgPool,
    admission: AdmissionGate<'_>,
    actor: &Actor,
    c: Confirmation,
    body: Choice,
    max: u32,
    authority: &MaterialAuthority,
) -> Result<Reply, ApiError> {
    let id = c.activation_id;
    let key = &c.idempotency_key;
    let hash = digest(&json!([
        COMMAND,
        "v1",
        actor.domain,
        id,
        key,
        body,
        actor.principal,
        actor.epoch.to_string(),
        actor.client,
        c
    ]))?;
    let mut tx = pool.begin().await.map_err(storage)?;
    admission
        .bind_statement_deadline(&mut tx)
        .await
        .map_err(storage)?;
    // CTR-ARCH-020: before reservation only check the authenticated subject
    // of the receipt FK. Read domain, grant generation and instance afterwards.
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM principals WHERE principal_id=$1 AND enabled AND principal_type='HUMAN')"
    ).bind(actor.principal).fetch_one(&mut *tx).await.map_err(storage)?;
    if !exists {
        return Err(ApiError::forbidden());
    }
    let cmd = Uuid::new_v4();
    let own =
        command_receipt::try_insert_receipt(&mut tx, cmd, actor.principal, key, COMMAND, &hash)
            .await
            .map_err(|_| unavailable())?;
    publication::domain(&mut tx, actor.domain)
        .await
        .map_err(storage)?;
    authorize(&mut tx, actor, own.is_some()).await?;
    if own.is_none() {
        let out = lookup(&mut tx, actor, id, key, Some(&hash)).await?;
        tx.commit().await.map_err(storage)?;
        return Ok(out);
    }
    if !authority.permits_new(&actor.client) {
        return Err(ApiError::forbidden());
    }
    let wf = c.workflow_instance_id;
    // Scope before locking. A guessed foreign id cannot select another domain for the write.
    let owner: Option<Uuid> = sqlx::query_scalar(
        "SELECT w.workflow_instance_id FROM workflow_instances w JOIN workflow_activations a
         USING(workflow_instance_id)
         JOIN workflow_transition_definitions t ON t.definition_version_id=w.definition_version_id
         WHERE w.domain_id=$1 AND w.workflow_instance_id=$2
         AND a.activation_id=$3 AND a.activation_kind='HUMAN_WORK_ITEM' AND a.owner_principal_id=$4
         AND t.transition_id=$5",
    )
    .bind(actor.domain)
    .bind(wf)
    .bind(id)
    .bind(actor.principal)
    .bind(c.transition_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage)?;
    if owner != Some(wf) {
        return Err(missing());
    }
    owner_obligation::intents::fence(&mut tx, wf)
        .await
        .map_err(storage)?;
    sqlx::query("SELECT workflow_instance_id FROM workflow_instances WHERE workflow_instance_id=$1 FOR UPDATE")
        .bind(wf).fetch_one(&mut *tx).await.map_err(storage)?;
    // Bind the authorized command *before* checking mutable state. A
    // deterministic refusal consumes this confirmation, never the activation.
    let claimed=sqlx::query(
        "INSERT INTO workflow_human_work_item_commands
          (command_id,activation_id,transition_id,domain_id,grant_epoch,confirmation_issuer,confirmation_id,action_digest)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING"
    ).bind(cmd).bind(id).bind(c.transition_id).bind(actor.domain).bind(actor.epoch)
        .bind(&c.iss).bind(&c.jti).bind(&c.action_digest).execute(&mut *tx).await.map_err(storage)?;
    if claimed.rows_affected() != 1 {
        return Err(conflict());
    }
    let expires = actor.expires.min(c.exp);
    let selected = async {
        let task = projection::tasks(&mut tx, &actor.into(), Some(id))
            .await?
            .pop()
            .ok_or_else(conflict)?;
        let payload = task.confirmed(&mut tx, actor, &c, max, authority).await?;
        if expires <= chrono::Utc::now().timestamp() {
            return Err(conflict());
        }
        Ok(payload)
    }
    .await;
    let payload = match selected {
        Ok(value) => value,
        Err(error) => {
            // Persist only a definitive refusal. Infrastructure uncertainty
            // and inability to verify a hold must roll back the entire attempt.
            let status = match error.code() {
                "work_item_conflict" | "return_policy_exhausted" => 409,
                "work_item_pending" => 422,
                _ => return Err(error),
            };
            let failure = json!({"error": error.code()});
            super::super::transition_receipt::complete_transition_receipt(
                &mut tx,
                cmd,
                status,
                &failure,
                &digest(&failure)?,
            )
            .await
            .map_err(|_| unavailable())?;
            let out = lookup(&mut tx, actor, id, key, Some(&hash)).await?;
            tx.commit().await.map_err(storage)?;
            return Ok(out);
        }
    };
    let command = ExecuteWorkflowTransitionCommand {
        principal_id: PrincipalId::from_uuid(actor.principal),
        idempotency_key: key.clone(),
        command_schema_version: "v1".into(),
        workflow_instance_id: WorkflowInstanceId::from_uuid(wf),
        expected_workflow_state_version: body.version,
        transition_definition_id: TransitionId::from_uuid(body.transition),
        submission_payload: payload,
    };
    match transition_transaction::finish_reserved_transition(
        tx,
        admission,
        command,
        max,
        None,
        cmd,
        Some(expires),
    )
    .await
    {
        Ok(_) => {}
        Err(Error::StorageError(_) | Error::InternalConsistency(_)) => return Err(unavailable()),
        Err(e) if super::super::transition_validation::is_deterministic_error(&e) => {}
        Err(e) => return Err(ApiError::from_transition(e)),
    }
    // Lost or unverified response: only this key may be queried. Never rerun the transition.
    receipt(pool, actor, id, key).await.map_err(|e| {
        if e.code() == "work_item_not_found" {
            unavailable()
        } else {
            e
        }
    })
}
