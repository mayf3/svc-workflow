//! Internal durable producer; no model/API policy-execute surface.
use super::{intents, storage, OwnerError};
use crate::{
    domain::{
        enums::WorkflowExecutionClass,
        ids::*,
        workflow_instance::{
            commands::CreateWorkflowInstanceCommand, governance_child::BindGovernanceChildCommand,
        },
    },
    store::postgres::{
        admission_gate::AdmissionGate,
        provisioning_repository::{acquire_receipt, complete_receipt, AcquireReceipt},
    },
};
use serde_json::{json, Value};
use sqlx::{Acquire, PgPool};
use std::future::Future;
use uuid::Uuid;
fn id(v: &Value, k: &str) -> Result<Uuid, OwnerError> {
    v[k].as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| OwnerError::new(503, "authoritative_reference_unavailable"))
}
/// Traversal hints only: the database remains the sole responsibility ledger.
/// Keep this across producer ticks. Restarting from an empty cursor is safe,
/// but progress past a failed prefix needs enough uninterrupted bounded passes.
#[derive(Debug, Default)]
pub struct ReconcileCursor {
    actor_mismatches: Option<Uuid>,
    retirements: Option<Uuid>,
    retired_children: Option<Uuid>,
    pending: Option<Uuid>,
}

/// Each query has LIMIT 64. An empty tail permits one wrap query, never an
/// unbounded scan. Advance before processing so a failing page cannot pin the
/// next pass. Low-key insertions are picked up on the next wrap.
async fn page<T, F, Fut, K>(
    cursor: &mut Option<Uuid>,
    query: F,
    key: K,
) -> Result<Vec<T>, OwnerError>
where
    F: Fn(Option<Uuid>) -> Fut,
    Fut: Future<Output = Result<Vec<T>, sqlx::Error>>,
    K: Fn(&T) -> Uuid,
{
    let mut rows = query(*cursor).await.map_err(storage)?;
    if rows.is_empty() && cursor.is_some() {
        rows = query(None).await.map_err(storage)?;
    }
    *cursor = rows.last().map(key);
    Ok(rows)
}

/// A single-pass compatibility API; long-running producers must retain a
/// cursor and use `reconcile_configured_with_cursor` across ticks.
pub async fn reconcile_configured(
    pool: &PgPool,
    actor: Option<Uuid>,
    admission: AdmissionGate<'_>,
) -> Result<Vec<Value>, OwnerError> {
    reconcile_configured_with_cursor(pool, actor, admission, &mut ReconcileCursor::default()).await
}

/// Configuration is trusted service state; no actor credential is manufactured here.
pub async fn reconcile_configured_with_cursor(
    pool: &PgPool,
    actor: Option<Uuid>,
    admission: AdmissionGate<'_>,
    cursor: &mut ReconcileCursor,
) -> Result<Vec<Value>, OwnerError> {
    let first_error = stop_actor_mismatches(pool, actor, &mut cursor.actor_mismatches)
        .await
        .err();
    let result = if let Some(actor) = actor {
        reconcile_pending_inner(pool, actor, admission, cursor).await
    } else {
        Ok(Vec::new())
    };
    match first_error {
        Some(error) => Err(error),
        None => result,
    }
}
async fn stop_actor_mismatches(
    pool: &PgPool,
    actor: Option<Uuid>,
    cursor: &mut Option<Uuid>,
) -> Result<(), OwnerError> {
    let rows: Vec<(Uuid,Uuid,Option<Uuid>,bool)> = page(cursor, |after| sqlx::query_as("SELECT i.intent_id,i.source_instance_id,i.managed_instance_id,(p.configured_policy_actor_principal_id IS NOT DISTINCT FROM $1 AND EXISTS(SELECT 1 FROM principals a WHERE a.principal_id=p.configured_policy_actor_principal_id AND a.enabled AND a.principal_type='AGENT')) FROM workflow_owner_obligation_intents i JOIN workflow_owner_policy_approvals p ON p.source_definition_version_id=i.policy_source_version_id WHERE i.kind IN ('INTAKE','REVIEW') AND i.state IN ('PENDING','MATERIALIZED') AND (p.configured_policy_actor_principal_id IS DISTINCT FROM $1 OR NOT EXISTS(SELECT 1 FROM principals a WHERE a.principal_id=p.configured_policy_actor_principal_id AND a.enabled AND a.principal_type='AGENT')) AND ($2::uuid IS NULL OR i.intent_id>$2) ORDER BY i.intent_id LIMIT 64").bind(actor).bind(after).fetch_all(pool), |row: &(Uuid,Uuid,Option<Uuid>,bool)| row.0).await?;
    let mut first_error = None;
    for (intent, source, managed, valid) in rows {
        if valid {
            continue;
        }
        let stopped = async {
        let mut tx = pool.begin().await.map_err(storage)?;
        intents::fence(&mut tx, source).await.map_err(storage)?;
        let invalid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM workflow_owner_obligation_intents i JOIN workflow_owner_policy_approvals p ON p.source_definition_version_id=i.policy_source_version_id WHERE i.intent_id=$1 AND i.state IN ('PENDING','MATERIALIZED') AND (p.configured_policy_actor_principal_id IS DISTINCT FROM $2 OR NOT EXISTS(SELECT 1 FROM principals a WHERE a.principal_id=p.configured_policy_actor_principal_id AND a.enabled AND a.principal_type='AGENT')))").bind(intent).bind(actor).fetch_one(&mut *tx).await.map_err(storage)?;
        if invalid {
            if let Some(managed) = managed {
                intents::stop(
                    &mut tx,
                    managed,
                    "POLICY_ACTOR_MISMATCH",
                    None,
                    None,
                    None,
                    None,
                )
                .await?;
            } else {
                sqlx::query("UPDATE workflow_owner_obligation_intents SET state='STOPPED',stop_code='POLICY_ACTOR_MISMATCH',outcome='POLICY_ACTOR_MISMATCH' WHERE intent_id=$1").bind(intent).execute(&mut *tx).await.map_err(storage)?;
            }
        }
        tx.commit().await.map_err(storage)?;
        Ok::<(), OwnerError>(())
        }.await;
        if let Err(error) = stopped {
            record_item_error(&mut first_error, "stop_actor_mismatch", intent, error);
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
pub async fn reconcile_pending(
    pool: &PgPool,
    actor: Uuid,
    admission: AdmissionGate<'_>,
) -> Result<Vec<Value>, OwnerError> {
    reconcile_configured(pool, Some(actor), admission).await
}
async fn reconcile_pending_inner(
    pool: &PgPool,
    actor: Uuid,
    admission: AdmissionGate<'_>,
    cursor: &mut ReconcileCursor,
) -> Result<Vec<Value>, OwnerError> {
    // Retirement and birth each recheck their own source/actor facts inside
    // their transaction. A failed item must remain retryable without hiding
    // the error or preventing independent responsibilities in this batch.
    let mut first_error = cleanup_retired(pool, actor, cursor).await.err();
    let ids: Vec<Uuid> = page(&mut cursor.pending, |after| sqlx::query_scalar("SELECT intent_id FROM workflow_owner_obligation_intents WHERE kind IN ('INTAKE','REVIEW') AND state='PENDING' AND ($1::uuid IS NULL OR intent_id>$1) ORDER BY intent_id LIMIT 64").bind(after).fetch_all(pool), |id: &Uuid| *id).await?;
    let mut result = Vec::new();
    for intent in ids {
        match materialize(pool, actor, admission, intent).await {
            Ok(Some(value)) => result.push(value),
            Ok(None) => {}
            Err(error) => record_item_error(&mut first_error, "materialize", intent, error),
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(result),
    }
}
async fn materialize(
    pool: &PgPool,
    actor: Uuid,
    admission: AdmissionGate<'_>,
    intent: Uuid,
) -> Result<Option<Value>, OwnerError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    // Same Domain fence as actual Owner replacement, before taking responsibility.
    let domain:Uuid=sqlx::query_scalar("SELECT d.domain_id FROM workflow_owner_obligation_intents i JOIN workflow_instances w ON w.workflow_instance_id=i.source_instance_id JOIN domains d USING(domain_id) WHERE i.intent_id=$1 FOR UPDATE OF d").bind(intent).fetch_one(&mut *tx).await.map_err(storage)?;
    let i: Value = sqlx::query_scalar(
        "SELECT to_jsonb(i) FROM workflow_owner_obligation_intents i WHERE intent_id=$1 FOR UPDATE",
    )
    .bind(intent)
    .fetch_one(&mut *tx)
    .await
    .map_err(storage)?;
    if i["state"] != "PENDING" {
        tx.commit().await.map_err(storage)?;
        return Ok(None);
    }
    let valid_actor:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM workflow_owner_policy_approvals a JOIN principals p ON p.principal_id=$2 AND p.enabled AND p.principal_type='AGENT' JOIN domains d ON d.domain_id=a.domain_id AND d.enabled WHERE a.source_definition_version_id=$1 AND a.configured_policy_actor_principal_id=$2 AND a.policy_digest=$3)").bind(id(&i,"policy_source_version_id")?).bind(actor).bind(i["policy_digest"].as_str()).fetch_one(&mut *tx).await.map_err(storage)?;
    if !valid_actor {
        sqlx::query("UPDATE workflow_owner_obligation_intents SET state='STOPPED',stop_code='POLICY_ACTOR_MISMATCH',outcome='POLICY_ACTOR_MISMATCH' WHERE intent_id=$1").bind(intent).execute(&mut *tx).await.map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        return Ok(None);
    }
    let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM workflow_assistance_cases c JOIN workflow_instances w USING(workflow_instance_id) JOIN domain_role_bindings b ON b.domain_id=w.domain_id AND b.role_key='DOMAIN_OWNER' AND b.enabled JOIN principals p ON p.principal_id=b.principal_id AND p.enabled WHERE c.assistance_case_id=$1 AND c.status='OWNER_PENDING' AND c.node_visit_id=w.current_node_visit_id AND NOT w.cancelled AND w.archived_at IS NULL)").bind(id(&i,"case_id")?).fetch_one(&mut *tx).await.map_err(storage)?;
    if !active {
        sqlx::query("UPDATE workflow_owner_obligation_intents SET state='RETIRED',outcome='SOURCE_NOT_CURRENT' WHERE intent_id=$1").bind(intent).execute(&mut *tx).await.map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        return Ok(None);
    }
    let kind = i["kind"]
        .as_str()
        .ok_or_else(|| OwnerError::new(503, "authoritative_reference_unavailable"))?;
    let command_type = if kind == "INTAKE" {
        "AUTO_CREATE_AND_BIND_OWNER_INTAKE"
    } else {
        "AUTO_CREATE_OWNER_REVIEW"
    };
    let key = format!("owner-auto:{intent}");
    let hash=crate::domain::definition::digest::compute_json_digest(&json!({"intentId":intent,"policyDigest":i["policy_digest"],"target":i["selected_definition_version_id"]})).map_err(storage)?;
    let command = match acquire_receipt(&mut tx, actor, &key, command_type, &hash)
        .await
        .map_err(storage)?
    {
        AcquireReceipt::Owned(command_id) => command_id,
        AcquireReceipt::Replay {
            response_status,
            response_body,
            ..
        } => {
            tx.commit().await.map_err(storage)?;
            return if (200..300).contains(&response_status) {
                Ok(Some(response_body))
            } else {
                Ok(None)
            };
        }
        _ => return Err(OwnerError::new(409, "idempotency_conflict")),
    };
    sqlx::query(
        "UPDATE workflow_owner_obligation_intents SET last_command_id=$2 WHERE intent_id=$1",
    )
    .bind(intent)
    .bind(command)
    .execute(&mut *tx)
    .await
    .map_err(storage)?;
    let context: Value = sqlx::query_scalar(
        "SELECT payload FROM workflow_context_revisions WHERE context_revision_id=$1",
    )
    .bind(id(&i, "request_context_revision_id")?)
    .fetch_one(&mut *tx)
    .await
    .map_err(storage)?;
    let selected_context = context[if kind == "INTAKE" {
        "ownerIntakeContext"
    } else {
        "ownerReviewContext"
    }]
    .clone();
    let source = id(&i, "source_instance_id")?;
    let case = id(&i, "case_id")?;
    let target = id(&i, "selected_definition_version_id")?;
    let mut facts = tx.begin().await.map_err(storage)?;
    let create = CreateWorkflowInstanceCommand {
        principal_id: PrincipalId::from_uuid(actor),
        idempotency_key: key.clone(),
        command_schema_version: "v1".into(),
        domain_id: DomainId::from_uuid(domain),
        definition_version_id: DefinitionVersionId::from_uuid(target),
        execution_class: WorkflowExecutionClass::Business,
        external_reference: None,
        external_url: None,
        metadata: json!({}),
        context_payload: selected_context,
    };
    let attempt=async {
  if !create.context_payload.is_object(){return Err(OwnerError::new(422,"POLICY_INITIAL_CONTEXT_INVALID"))}
  let child=super::super::create_transaction::create_on_tx(&mut facts,admission,&create,command).await.map_err(|e|{use crate::domain::workflow_instance::errors::CreateWorkflowInstanceError as E;match e{E::ContextValidationFailed(ref detail)=>OwnerError::new(422,"POLICY_INITIAL_CONTEXT_INVALID").with_body(json!({"error":"policy_initial_context_invalid","detail":detail})),_ if super::super::validation_helpers::is_deterministic_error(&e)=>OwnerError::new(super::super::validation_helpers::deterministic_error_code(&e) as u16,super::super::validation_helpers::deterministic_error_label(&e)).with_body(super::super::validation_helpers::deterministic_error_body(&e)),_=>storage(e)}})?;
  let mut binding=id(&i,"binding_id").ok();
  let mut body=json!({"workflowInstanceId":child.workflow_instance_id,"workflowStateVersion":child.workflow_state_version,"currentContextRevisionId":child.current_context_revision_id,"currentNodeVisitId":child.current_node_visit_id,"eventSequence":child.event_sequence});
  if let Some(v)=&child.admission_observation{body["admissionObservation"]=v.clone()}
  if kind=="INTAKE" {
   let expected:i32=sqlx::query_scalar("SELECT workflow_state_version FROM workflow_instances WHERE workflow_instance_id=$1 FOR UPDATE").bind(source).fetch_one(&mut *facts).await.map_err(storage)?;
   let cmd=BindGovernanceChildCommand{principal_id:PrincipalId::from_uuid(actor),idempotency_key:key,command_schema_version:"v1".into(),assistance_case_id:AssistanceCaseId::from_uuid(case),governance_child_instance_id:WorkflowInstanceId::from_uuid(child.workflow_instance_id),acceptance_transition_id:TransitionId::from_uuid(id(&i,"selected_transition_id")?),expected_workflow_state_version:expected};
   body=super::super::assistance_transaction::governance_child::bind_on_tx(&mut facts,&cmd,command,actor,case,child.workflow_instance_id).await.map_err(OwnerError::from)?;
   binding=Some(id(&body,"bindingId")?);if let Some(v)=child.prerequisite_readiness {body["prerequisiteReadiness"]=v}
  }
  sqlx::query("INSERT INTO workflow_owner_managed_instances(workflow_instance_id,kind,case_id,policy_source_version_id,policy_digest,binding_id,child_terminal_event_id,creation_command_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8)").bind(child.workflow_instance_id).bind(kind).bind(case).bind(id(&i,"policy_source_version_id")?).bind(i["policy_digest"].as_str()).bind(binding).bind(i["child_terminal_event_id"].as_str().and_then(|s|s.parse::<Uuid>().ok())).bind(command).execute(&mut *facts).await.map_err(storage)?;
  sqlx::query("UPDATE workflow_owner_obligation_intents SET state='MATERIALIZED',managed_instance_id=$2,binding_id=$3,updated_at=now() WHERE intent_id=$1").bind(intent).bind(child.workflow_instance_id).bind(binding).execute(&mut *facts).await.map_err(storage)?;
  Ok::<_,OwnerError>(body)
 }.await;
    match attempt {
        Ok(body) => {
            facts.commit().await.map_err(storage)?;
            complete_receipt(
                &mut tx,
                command,
                if kind == "INTAKE" { 201 } else { 200 },
                &body,
            )
            .await
            .map_err(storage)?;
            admission.check_commit_budget().map_err(storage)?;
            tx.commit().await.map_err(storage)?;
            Ok(Some(body))
        }
        Err(e) if e.status < 500 => {
            facts.rollback().await.map_err(storage)?;
            complete_receipt(&mut tx, command, e.status as i32, &e.body())
                .await
                .map_err(storage)?;
            sqlx::query("UPDATE workflow_owner_obligation_intents SET state='BLOCKED_KNOWN',outcome=$2 WHERE intent_id=$1").bind(intent).bind(&e.code).execute(&mut *tx).await.map_err(storage)?;
            tx.commit().await.map_err(storage)?;
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Reconstruct stale responsibility from real source facts; each child closes via its own receipt.
async fn cleanup_retired(
    pool: &PgPool,
    actor: Uuid,
    cursor: &mut ReconcileCursor,
) -> Result<(), OwnerError> {
    let candidates: Vec<(Uuid,Uuid)> = page(&mut cursor.retirements, |after| sqlx::query_as("SELECT i.intent_id,i.source_instance_id FROM workflow_owner_obligation_intents i JOIN workflow_assistance_cases c ON c.assistance_case_id=i.case_id JOIN workflow_instances w ON w.workflow_instance_id=i.source_instance_id WHERE i.kind IN ('INTAKE','REVIEW') AND i.state IN ('PENDING','MATERIALIZED') AND (w.cancelled OR w.archived_at IS NOT NULL OR w.current_node_visit_id<>i.source_node_visit_id OR c.status IN ('RESOLVED','VOIDED','HUMAN_REQUIRED')) AND NOT (i.kind='REVIEW' AND EXISTS(SELECT 1 FROM workflow_operation_effects e WHERE e.managed_instance_id=i.managed_instance_id AND e.state='SUCCEEDED' AND e.command_id=COALESCE(c.resolution_command_id,c.escalation_command_id))) AND ($1::uuid IS NULL OR i.intent_id>$1) ORDER BY i.intent_id LIMIT 64").bind(after).fetch_all(pool), |row: &(Uuid,Uuid)| row.0).await?;
    let mut first_error = None;
    for (intent, source) in candidates {
        let retired = async {
        let mut tx = pool.begin().await.map_err(storage)?;
        intents::fence(&mut tx, source).await.map_err(storage)?;
        let stale:Option<Uuid>=sqlx::query_scalar("SELECT COALESCE(c.voided_by_command_id,c.resolution_command_id,c.escalation_command_id) FROM workflow_owner_obligation_intents i JOIN workflow_assistance_cases c ON c.assistance_case_id=i.case_id JOIN workflow_instances w ON w.workflow_instance_id=i.source_instance_id WHERE i.intent_id=$1 AND (w.cancelled OR w.archived_at IS NOT NULL OR w.current_node_visit_id<>i.source_node_visit_id OR c.status IN ('RESOLVED','VOIDED','HUMAN_REQUIRED')) AND NOT (i.kind='REVIEW' AND EXISTS(SELECT 1 FROM workflow_operation_effects e WHERE e.managed_instance_id=i.managed_instance_id AND e.state='SUCCEEDED' AND e.command_id=COALESCE(c.resolution_command_id,c.escalation_command_id)))").bind(intent).fetch_optional(&mut *tx).await.map_err(storage)?.flatten();
        if let Some(command) = stale {
            intents::retire(&mut tx, source, command, "SOURCE_NOT_CURRENT").await?;
        }
        tx.commit().await.map_err(storage)?;
        Ok::<(), OwnerError>(())
        }.await;
        if let Err(error) = retired {
            record_item_error(&mut first_error, "retire", intent, error);
        }
    }
    let children: Vec<(Uuid,Uuid)> = page(&mut cursor.retired_children, |after| sqlx::query_as("SELECT m.workflow_instance_id,i.intent_id FROM workflow_owner_managed_instances m JOIN workflow_owner_obligation_intents i ON i.managed_instance_id=m.workflow_instance_id AND i.kind=m.kind JOIN workflow_owner_policy_approvals p ON p.source_definition_version_id=m.policy_source_version_id JOIN workflow_instances w ON w.workflow_instance_id=m.workflow_instance_id JOIN workflow_node_visits v ON v.node_visit_id=w.current_node_visit_id JOIN workflow_node_definitions n USING(node_id) WHERE i.state='RETIRED' AND p.configured_policy_actor_principal_id=$1 AND NOT w.cancelled AND w.archived_at IS NULL AND n.node_type<>'TERMINAL' AND ($2::uuid IS NULL OR i.intent_id>$2) ORDER BY i.intent_id LIMIT 64").bind(actor).bind(after).fetch_all(pool), |row: &(Uuid,Uuid)| row.1).await?;
    for (instance, intent) in children {
        let cancelled = async {
            let key = format!("owner-cleanup:{intent}");
            let reason = "Parent owner-obligation responsibility retired";
            let hash = crate::domain::definition::digest::compute_json_digest(
                &json!({"workflowInstanceId":instance,"reason":reason}),
            )
            .map_err(storage)?;
            let cmd = crate::domain::workflow_instance::commands::CancelWorkflowInstanceCommand {
                principal_id: PrincipalId::from_uuid(actor),
                idempotency_key: key,
                command_schema_version: "v1".into(),
                workflow_instance_id: WorkflowInstanceId::from_uuid(instance),
                expected_workflow_state_version: 0,
                reason: reason.into(),
            };
            super::super::cancel_transaction::cancel_workflow_instance_atomically(pool, cmd, &hash)
                .await
                .map_err(storage)?;
            Ok::<(), OwnerError>(())
        }
        .await;
        if let Err(error) = cancelled {
            record_item_error(&mut first_error, "cancel_retired_child", intent, error);
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

fn record_item_error(
    first_error: &mut Option<OwnerError>,
    phase: &'static str,
    intent: Uuid,
    error: OwnerError,
) {
    tracing::warn!(phase, %intent, code = %error.code, "owner obligation item deferred; continuing batch");
    first_error.get_or_insert(error);
}

#[cfg(test)]
mod pagination_tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[tokio::test]
    async fn page_empty_tail_wrap_is_bounded_and_preserves_low_key_insertions() {
        let queries = Cell::new(0_usize);
        let candidates = RefCell::new(Vec::<Uuid>::new());
        let query = |after: Option<Uuid>| {
            queries.set(queries.get() + 1);
            let rows = candidates
                .borrow()
                .iter()
                .copied()
                .filter(|id| after.is_none_or(|after| *id > after))
                .take(64)
                .collect::<Vec<_>>();
            std::future::ready(Ok::<_, sqlx::Error>(rows))
        };
        let mut cursor = None;
        assert!(page(&mut cursor, &query, |id| *id)
            .await
            .unwrap()
            .is_empty());
        assert_eq!(queries.replace(0), 1);
        cursor = Some(Uuid::from_u128(100));
        assert!(page(&mut cursor, &query, |id| *id)
            .await
            .unwrap()
            .is_empty());
        assert_eq!(
            queries.replace(0),
            2,
            "an empty tail permits exactly one wrap"
        );
        assert_eq!(cursor, None);
        candidates
            .borrow_mut()
            .extend((2..=66).map(Uuid::from_u128));
        assert_eq!(page(&mut cursor, &query, |id| *id).await.unwrap().len(), 64);
        assert_eq!(cursor, Some(Uuid::from_u128(65)));
        assert_eq!(queries.replace(0), 1);
        candidates.borrow_mut().insert(0, Uuid::from_u128(1));
        assert_eq!(
            page(&mut cursor, &query, |id| *id).await.unwrap(),
            vec![Uuid::from_u128(66)]
        );
        assert_eq!(queries.replace(0), 1);
        let wrapped = page(&mut cursor, &query, |id| *id).await.unwrap();
        assert_eq!(wrapped.len(), 64);
        assert_eq!(wrapped[0], Uuid::from_u128(1));
        assert_eq!(queries.get(), 2);
    }
}
