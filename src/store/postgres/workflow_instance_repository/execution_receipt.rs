//! CTR-SWER-002/003. A case alone proves nothing about issuance. Join on
//! the machine command and its internally minted assistance request.
use super::{
    execution_escalation::{SystemEscalationOutcome, COMMAND_TYPE_SYSTEM_EXECUTION_ESCALATION},
    query_visibility,
};
use crate::application::workflow_instance::execution_receipt::{
    Decision, Evidence, Lookup, Unavailable, REASON,
};
use crate::domain::{
    definition::digest::compute_json_digest, workflow_instance::events::EVENT_SCHEMA_VERSION,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;

pub(crate) async fn enabled_agent(tx: &mut Tx<'_>, actor: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM principals WHERE principal_id=$1
            AND principal_type='AGENT' AND enabled)",
    )
    .bind(actor)
    .fetch_one(&mut **tx)
    .await
}

pub(crate) async fn scheduler(tx: &mut Tx<'_>, actor: Uuid) -> Result<bool, Unavailable> {
    query_visibility::check_global_scheduler_read(tx, actor)
        .await
        .map_err(|_| Unavailable)
}

#[derive(sqlx::FromRow)]
struct Chain {
    response_body: Value,
    response_digest: Option<String>,
    inner_key: String,
    inner_hash: String,
    inner_body: Value,
    inner_digest: Option<String>,
    request_payload: Value,
    request_payload_digest: String,
    event_data: Value,
    event_data_digest: String,
    assistance_case_id: Uuid,
    owner: Uuid,
    workflow_state_version: i32,
}

fn intact(body: &Value, digest: Option<&str>) -> Result<(), Unavailable> {
    let actual = compute_json_digest(body).map_err(|_| Unavailable)?;
    (Some(actual.as_str()) == digest)
        .then_some(())
        .ok_or(Unavailable)
}

impl Chain {
    fn checked(self, actor: Uuid, q: &Lookup) -> Result<Option<Evidence>, Unavailable> {
        intact(&self.response_body, self.response_digest.as_deref())?;
        intact(&self.inner_body, self.inner_digest.as_deref())?;
        intact(&self.request_payload, Some(&self.request_payload_digest))?;
        intact(&self.event_data, Some(&self.event_data_digest))?;
        let Ok(issued) =
            serde_json::from_value::<SystemEscalationOutcome>(self.response_body.clone())
        else {
            return Ok(None);
        };
        // Never enrich old receipts with the current Owner.
        let Some(owner) = issued.owner_principal_id else {
            return Ok(None);
        };
        if !issued.escalated
            || owner != self.owner
            || issued.assistance_case_id != self.assistance_case_id
            || issued.workflow_state_version != self.workflow_state_version
            || issued.event_sequence != self.workflow_state_version
            || serde_json::to_value(&issued).map_err(|_| Unavailable)? != self.response_body
            || hex::encode(Sha256::digest(self.inner_key.as_bytes())) != self.inner_hash
            || self.inner_body != json!({"source":"execution_policy"})
            || self.request_payload["supportingPayload"]
                != json!({"source":"execution_policy",
                "reason":REASON,"attemptCount":q.attempt_count,"lastAttemptId":q.last_attempt_id,
                "dispatchIntentId":q.dispatch_intent_id})
            || self.event_data
                != json!({"assistanceCaseId":self.assistance_case_id,
                "previousStatus":null,"newStatus":"OWNER_PENDING","payloadDigest":self.request_payload_digest})
        {
            return Ok(None);
        }
        Ok(Some(Evidence {
            coordinates: q.clone(),
            reason: REASON,
            assistance_case_id: self.assistance_case_id,
            owner_principal_id: owner,
            requested_by_principal_id: actor,
            workflow_state_version: issued.workflow_state_version,
            event_sequence: issued.event_sequence,
        }))
    }
}

pub(crate) async fn matching(
    tx: &mut Tx<'_>,
    actor: Uuid,
    q: &Lookup,
    hash: &str,
) -> Result<Option<Evidence>, Unavailable> {
    // 0037 writer order: shared identity, then shared Domain. A fresh
    // READ COMMITTED statement *after* the wait reads all business facts.
    let domain: Option<Uuid> = sqlx::query_scalar(
        "SELECT w.domain_id FROM workflow_instances w
          JOIN workflow_command_receipts o ON o.principal_id=$2 AND o.idempotency_key=$3
         WHERE w.workflow_instance_id=$1 AND o.command_type=$4 AND o.request_hash=$5
           AND o.receipt_status='COMPLETED' AND o.response_status=200",
    )
    .bind(q.workflow_instance_id)
    .bind(actor)
    .bind(&q.idempotency_key)
    .bind(COMMAND_TYPE_SYSTEM_EXECUTION_ESCALATION)
    .bind(hash)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(domain) = domain else {
        return Ok(None);
    };
    sqlx::query("SELECT pg_advisory_xact_lock_shared(51304,hashtext($1::uuid::text))")
        .bind(domain)
        .execute(&mut **tx)
        .await?;
    // Uniqueness follows from 0001 (Owner), 0005 (actor/key), 0006
    // (event/command), 0021 (request/case, open case) and 0023 (Visit).
    let rows = sqlx::query_as::<_, Chain>(
        "SELECT o.response_body,o.response_digest,
                i.idempotency_key AS inner_key,i.request_hash AS inner_hash,
                i.response_body AS inner_body,i.response_digest AS inner_digest,
                c.request_payload,c.request_payload_digest,c.assistance_case_id,
                e.event_data,e.event_data_digest,b.principal_id AS owner,w.workflow_state_version
           FROM workflow_command_receipts o
           JOIN workflow_command_receipts i ON i.principal_id=o.principal_id
            AND i.idempotency_key='policy-req:'||o.command_id::text
            AND i.command_type='REQUEST_WORKFLOW_ASSISTANCE' AND i.receipt_status='COMPLETED'
            AND i.response_status=200
           JOIN workflow_assistance_cases c ON c.request_command_id=i.command_id
            AND c.requested_by_principal_id=i.principal_id
           JOIN workflow_instances w ON w.workflow_instance_id=c.workflow_instance_id
            AND w.current_node_visit_id=c.node_visit_id
           JOIN workflow_node_visits n ON n.workflow_instance_id=w.workflow_instance_id
            AND n.node_visit_id=w.current_node_visit_id
           JOIN workflow_node_definitions nd ON nd.node_id=n.node_id
            AND nd.definition_version_id=w.definition_version_id AND nd.node_type<>'TERMINAL'
           JOIN workflow_activations a ON a.workflow_instance_id=w.workflow_instance_id
            AND a.node_visit_id=n.node_visit_id AND a.owner_principal_id=n.assignee_principal_id
            AND a.activation_kind='DISPATCH_INTENT'
           JOIN domains d ON w.domain_id=d.domain_id AND d.enabled
           JOIN domain_role_bindings b ON b.domain_id=w.domain_id AND b.role_key='DOMAIN_OWNER' AND b.enabled
           JOIN principals p ON p.principal_id=b.principal_id AND p.enabled
           JOIN workflow_events e ON e.command_id=i.command_id AND e.event_type='ASSISTANCE_REQUESTED'
            AND e.workflow_instance_id=c.workflow_instance_id AND e.actor_principal_id=i.principal_id
            AND e.source_node_visit_id=c.node_visit_id AND e.target_node_visit_id=c.node_visit_id
            AND e.event_sequence=w.workflow_state_version AND e.new_workflow_state_version=e.event_sequence
            AND e.old_workflow_state_version=e.event_sequence-1 AND e.event_schema_version=$9
          WHERE o.principal_id=$1 AND o.idempotency_key=$2 AND o.command_type=$3 AND o.request_hash=$4
            AND o.receipt_status='COMPLETED' AND o.response_status=200
            AND w.workflow_instance_id=$5 AND c.node_visit_id=$6 AND a.activation_id=$7 AND w.domain_id=$8
            AND w.execution_class='BUSINESS' AND NOT w.cancelled AND w.archived_at IS NULL
            AND NOT EXISTS(SELECT FROM workflow_activation_closures ac WHERE ac.activation_id=a.activation_id)
            AND c.status='OWNER_PENDING' AND c.escalation_command_id IS NULL
            AND c.resolution_command_id IS NULL AND c.voided_by_command_id IS NULL
          LIMIT 2",
    )
        .bind(actor).bind(&q.idempotency_key).bind(COMMAND_TYPE_SYSTEM_EXECUTION_ESCALATION).bind(hash)
        .bind(q.workflow_instance_id).bind(q.node_visit_id).bind(q.dispatch_intent_id).bind(domain)
        .bind(EVENT_SCHEMA_VERSION).fetch_all(&mut **tx).await?;
    if rows.len() > 1 {
        return Err(Unavailable);
    }
    match rows.into_iter().next() {
        Some(row) => row.checked(actor, q),
        None => Ok(None),
    }
}

// The internal 0040 audit sink accepts verified actors without a local
// principal row and expires them after 8760 hours. This disjoint operation
// neither consults M5 grants nor participates in M5 repair.
pub(crate) struct Audit {
    id: Uuid,
    actor: Uuid,
    operation: String,
    decision: &'static str,
}

impl Audit {
    pub(crate) async fn committed(&self, tx: &mut Tx<'_>) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar("SELECT EXISTS(SELECT FROM m5r_audits WHERE audit_id=$1 AND actor=$2
            AND operation=$3 AND decision=$4 AND created_at>clock_timestamp()-interval '8760 hours' FOR SHARE)")
            .bind(self.id).bind(self.actor).bind(&self.operation).bind(self.decision).fetch_one(&mut **tx).await
    }
}

pub(crate) async fn record(
    tx: &mut Tx<'_>,
    actor: Uuid,
    query: Option<&Lookup>,
    decision: &Decision,
) -> Result<Audit, Unavailable> {
    let mut operation = "execution_escalation_receipt.read".to_owned();
    if let Some(q) = query {
        use std::fmt::Write;
        write!(
            &mut operation,
            "/{}/{}/{}",
            q.workflow_instance_id,
            q.node_visit_id,
            hex::encode(Sha256::digest(q.idempotency_key.as_bytes()))
        )
        .map_err(|_| Unavailable)?;
    }
    let decision = match decision {
        Decision::Allowed(Some(_)) => "AUTHORIZED_EVIDENCE",
        Decision::Allowed(None) => "AUTHORIZED_EMPTY",
        Decision::NoScope => "SCOPE_REQUIRED",
        Decision::Indirect => "DIRECT_REQUIRED",
        Decision::Disabled => "ENABLED_AGENT_REQUIRED",
        Decision::Unbound => "SCHEDULER_BINDING_REQUIRED",
        Decision::Malformed => "INVALID_QUERY",
    };
    record_read(tx, actor, operation, decision).await
}

pub(super) async fn record_read(
    tx: &mut Tx<'_>,
    actor: Uuid,
    operation: String,
    decision: &'static str,
) -> Result<Audit, Unavailable> {
    let audit = Audit {
        id: Uuid::new_v4(),
        actor,
        operation,
        decision,
    };
    sqlx::query(
        "INSERT INTO m5r_audits(audit_id,request_id,actor,operation,decision)
         VALUES($1,$2,$3,$4,$5)",
    )
    .bind(audit.id)
    .bind(Uuid::new_v4())
    .bind(actor)
    .bind(&audit.operation)
    .bind(decision)
    .execute(&mut **tx)
    .await?;
    if !audit.committed(tx).await? {
        return Err(Unavailable);
    }
    Ok(audit)
}
