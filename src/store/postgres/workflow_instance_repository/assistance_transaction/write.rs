//! Assistance request, escalation, and resolution transactions.

use super::*;
use crate::store::postgres::decision_handoff::escalation;
use crate::store::postgres::timers::{
    cancel_timer_by_key, register_timer, TimerKind, TimerRegistration,
};

const DEFAULT_OWNER_ASSISTANCE_SLA_SECONDS: i64 = 1_800;

fn owner_assistance_sla_seconds() -> i64 {
    std::env::var("WORKFLOW_OWNER_ASSISTANCE_SLA_SECONDS")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .map(|v| v.clamp(60, 86_400))
        .unwrap_or(DEFAULT_OWNER_ASSISTANCE_SLA_SECONDS)
}

fn owner_assistance_sla_target_key(case_id: Uuid) -> String {
    format!("owner-assistance-sla:{case_id}")
}
use sqlx::Acquire;

pub(crate) async fn request_assistance(
    pool: &PgPool,
    command: RequestAssistanceCommand,
    request_hash: &str,
    max_per_node: u32,
) -> Result<AssistanceCommandResult, AssistanceError> {
    let actor = command.principal_id.into_uuid();
    let instance_id = command.workflow_instance_id.into_uuid();
    let requested_visit = command.current_node_visit_id.into_uuid();
    let mut tx = pool.begin().await.map_err(storage)?;
    let acquired = acquire_receipt(
        &mut tx,
        actor,
        &command.idempotency_key,
        COMMAND_TYPE_REQUEST_WORKFLOW_ASSISTANCE,
        request_hash,
    )
    .await?;
    let (mut tx, command_id) = match replay_or_ownership(tx, acquired).await {
        Ok(owned) => owned,
        Err(result) => return result,
    };
    let payload = match validate_payload(&command.request) {
        Ok(payload) => payload,
        Err(error) => return deterministic_failure(tx, command_id, error).await,
    };
    let payload_digest =
        digest::compute_json_digest(&payload).map_err(AssistanceError::InternalConsistency)?;

    super::super::owner_obligation::intents::fence(&mut tx, instance_id)
        .await
        .map_err(storage)?;
    let instance = match lock_instance(&mut tx, instance_id).await {
        Ok(row) => row,
        Err(error) => return deterministic_failure(tx, command_id, error).await,
    };
    if command.expected_workflow_state_version != instance.workflow_state_version {
        return deterministic_failure(
            tx,
            command_id,
            AssistanceError::WorkflowStateVersionConflict {
                expected: command.expected_workflow_state_version,
                actual: instance.workflow_state_version,
            },
        )
        .await;
    }
    if instance.current_node_visit_id != Some(requested_visit) {
        return deterministic_failure(tx, command_id, AssistanceError::CurrentNodeVisitMismatch)
            .await;
    }
    if let Err(error) = super::checks::request_lifecycle(&instance) {
        return deterministic_failure(tx, command_id, error).await;
    }
    if let Err(error) = validate_actor_enabled(&mut tx, actor).await {
        return deterministic_failure(tx, command_id, error).await;
    }
    if let Err(error) = super::checks::request_assignee(&instance, actor) {
        return deterministic_failure(tx, command_id, error).await;
    }
    let owner = match effective_owner(&mut tx, instance.domain_id).await {
        Ok(owner) => owner,
        Err(error) => return deterministic_failure(tx, command_id, error).await,
    };
    if actor == owner && !super::super::sealed_wake::allow_assistance(&mut tx, instance_id)
        .await.map_err(storage)? {
        return deterministic_failure(tx, command_id, AssistanceError::InvalidPayload(
            "independent assistance required for a subscribed instance".into())).await;
    }
    let open_exists = has_open_assistance(&mut tx, requested_visit).await?;
    if let Err(error) = super::checks::request_open_case(open_exists) {
        return deterministic_failure(tx, command_id, error).await;
    }
    // CTR-T12b: cumulative per-(instance, node) assistance cap — every prior
    // request on this node (any visit generation) counts toward aMax; the
    // (aMax)-th attempt is refused fail-closed with a deterministic 409.
    let node_id = instance.node_id.ok_or(AssistanceError::CurrentVisitNotFound)?;
    let prior_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_assistance_cases c
         JOIN workflow_node_visits nv ON nv.node_visit_id = c.node_visit_id
         WHERE c.workflow_instance_id = $1 AND nv.node_id = $2",
    )
    .bind(instance_id)
    .bind(node_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(storage)?;
    if prior_count >= max_per_node as i64 {
        return deterministic_failure(
            tx,
            command_id,
            AssistanceError::AssistanceLimitExceeded { limit: max_per_node },
        )
        .await;
    }

    let case_id = Uuid::new_v4();
    let created_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO workflow_assistance_cases
         (assistance_case_id, workflow_instance_id, node_visit_id, status,
          requested_by_principal_id, request_payload, request_payload_digest, request_command_id)
         VALUES ($1,$2,$3,'OWNER_PENDING',$4,$5,$6,$7)
         RETURNING created_at",
    )
    .bind(case_id)
    .bind(instance_id)
    .bind(requested_visit)
    .bind(actor)
    .bind(&payload)
    .bind(&payload_digest)
    .bind(command_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| {
        if error.as_database_error().and_then(|e| e.constraint())
            == Some("uq_assistance_one_open_per_visit")
        {
            AssistanceError::AssistanceAlreadyOpen
        } else {
            storage(error)
        }
    })?;
    let (new_version, _) = increment_instance_and_event(
        &mut tx,
        &instance,
        command_id,
        actor,
        case_id,
        ASSISTANCE_REQUESTED_EVENT_TYPE,
        None,
        "OWNER_PENDING",
        &payload_digest,
        None,
    )
    .await?;
    // CTR-SWEC-008: assistance lifecycle is projected to the canonical forum
    // thread via the outbox.
    super::super::super::outbox::queue_forum_event(
        &mut tx,
        instance_id,
        &format!("assistance_requested:{case_id}"),
        serde_json::json!({
            "eventType": "assistance_requested",
            "workflowInstanceId": instance_id,
            "nodeVisitId": requested_visit,
            "assistanceCaseId": case_id,
            "ownerPrincipalId": owner,
        }),
    )
    .await
    .map_err(storage)?;
    if !super::super::owner_obligation::intents::request(&mut tx, case_id, command_id).await? {
        super::super::super::outbox::queue_owner_assistance_wake(
            &mut tx,
            instance_id,
            requested_visit,
            case_id,
            owner,
            "ASSISTANCE_REQUESTED",
        )
        .await
        .map_err(storage)?;
    }
    // CTR-WTE-001 liveness: arm a durable HR escalation SLA timer atomically
    // with the OWNER_PENDING assistance case so an unresponsive Domain Owner
    // cannot strand a workflow indefinitely once timer escalation is enabled.
    let sla_deadline = created_at + chrono::Duration::seconds(owner_assistance_sla_seconds());
    register_timer(
        &mut tx,
        &TimerRegistration {
            timer_kind: TimerKind::HrEscalationSla,
            target_key: owner_assistance_sla_target_key(case_id),
            workflow_instance_id: instance_id,
            node_visit_id: requested_visit,
            owner_principal_id: Some(owner),
            target_agent_id: None,
            execution_class: instance.execution_class.clone(),
            next_fire_at: sla_deadline,
            hard_deadline_at: Some(sla_deadline),
            max_attempts: 5,
            escalation_reason: Some("SLA_EXHAUSTED".to_string()),
            generation: 1,
        },
    )
    .await
    .map_err(storage)?;
    let result = AssistanceCommandResult {
        assistance_case_id: case_id,
        workflow_instance_id: instance_id,
        node_visit_id: requested_visit,
        status: AssistanceCaseStatus::OwnerPending,
        workflow_state_version: new_version,
        event_sequence: new_version,
        created_at,
        replayed: false,
    };
    let body = serde_json::to_value(&result)
        .map_err(|error| AssistanceError::InternalConsistency(error.to_string()))?;
    complete_receipt(&mut tx, command_id, 201, &body).await?;
    tx.commit().await.map_err(storage)?;
    Ok(result)
}

#[derive(Clone)]
pub(crate) enum OwnerAction {
    Escalate(AssistancePayload),
    Resolve(AssistancePayload),
}

// Do not disclose original receipt status (including conflict or in-flight)
// to a former reader. Check again after any wait on the idempotency key.
async fn require_case_readback(
    tx: &mut Transaction<'_, Postgres>,
    case: Uuid,
    actor: Uuid,
) -> Result<(), AssistanceError> {
    validate_actor_enabled(tx, actor).await?;
    let readable: Option<bool> = sqlx::query_scalar(
        "SELECT c.requested_by_principal_id=$2 OR (d.enabled AND EXISTS(
            SELECT FROM domain_role_bindings b WHERE b.domain_id=d.domain_id
            AND b.principal_id=$2 AND b.role_key='DOMAIN_OWNER' AND b.enabled))
         FROM workflow_assistance_cases c JOIN workflow_instances w USING(workflow_instance_id)
         JOIN domains d USING(domain_id) WHERE c.assistance_case_id=$1",
    )
    .bind(case)
    .bind(actor)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    match readable {
        Some(true) => Ok(()),
        Some(false) => Err(AssistanceError::NotDomainOwner),
        None => Err(AssistanceError::AssistanceCaseNotFoundOrNotVisible),
    }
}

async fn owner_action(
    pool: &PgPool,
    actor: Uuid,
    idempotency_key: &str,
    case_id: Uuid,
    expected_version: i32,
    action: OwnerAction,
    request_hash: &str,
) -> Result<AssistanceCommandResult, AssistanceError> {
    let (command_type, _event_type, _payload_ref, _target_status) = match &action {
        OwnerAction::Escalate(payload) => (
            COMMAND_TYPE_ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN,
            ASSISTANCE_ESCALATED_TO_HUMAN_EVENT_TYPE,
            payload,
            AssistanceCaseStatus::HumanRequired,
        ),
        OwnerAction::Resolve(payload) => (
            COMMAND_TYPE_RESOLVE_WORKFLOW_ASSISTANCE,
            ASSISTANCE_RESOLVED_EVENT_TYPE,
            payload,
            AssistanceCaseStatus::Resolved,
        ),
    };
    let mut tx = pool.begin().await.map_err(storage)?;
    let escalating = matches!(action, OwnerAction::Escalate(_));
    if escalating {
        require_case_readback(&mut tx, case_id, actor).await?;
    }
    let acquired =
        acquire_receipt(&mut tx, actor, idempotency_key, command_type, request_hash).await?;
    if escalating && !matches!(acquired, ReceiptAcquire::Owned(_)) {
        crate::store::postgres::publication::case(&mut tx, case_id).await.map_err(storage)?;
        require_case_readback(&mut tx, case_id, actor).await?;
    }
    let (mut tx, command_id) = match replay_or_ownership(tx, acquired).await {
        Ok(owned) => owned,
        Err(result) => return result,
    };
    let mut facts = tx.begin().await.map_err(storage)?;
    match owner_action_on_tx(
        &mut facts,
        actor,
        case_id,
        expected_version,
        action,
        command_id,
    )
    .await
    {
        Ok(result) => {
            facts.commit().await.map_err(storage)?;
            let body = serde_json::to_value(&result)
                .map_err(|e| AssistanceError::InternalConsistency(e.to_string()))?;
            complete_receipt(&mut tx, command_id, 200, &body).await?;
            tx.commit().await.map_err(storage)?;
            Ok(result)
        }
        Err(e) => {
            facts.rollback().await.map_err(storage)?;
            if matches!(
                e,
                AssistanceError::StorageError(_) | AssistanceError::InternalConsistency(_)
                    | AssistanceError::UnprovenCaseBirth
            ) {
                return Err(e);
            }
            deterministic_failure(tx, command_id, e).await
        }
    }
}
pub(crate) async fn owner_action_on_tx(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    case_id: Uuid,
    expected_version: i32,
    action: OwnerAction,
    command_id: Uuid,
) -> Result<AssistanceCommandResult, AssistanceError> {
    let (result, _) =
        owner_action_on_tx_with_event(tx, actor, case_id, expected_version, action, command_id)
            .await?;
    Ok(result)
}

pub(crate) async fn owner_action_on_tx_with_event(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    case_id: Uuid,
    expected_version: i32,
    action: OwnerAction,
    command_id: Uuid,
) -> Result<(AssistanceCommandResult, Uuid), AssistanceError> {
    let (_command_type, event_type, payload_ref, target_status) = match &action {
        OwnerAction::Escalate(payload) => (
            COMMAND_TYPE_ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN,
            ASSISTANCE_ESCALATED_TO_HUMAN_EVENT_TYPE,
            payload,
            AssistanceCaseStatus::HumanRequired,
        ),
        OwnerAction::Resolve(payload) => (
            COMMAND_TYPE_RESOLVE_WORKFLOW_ASSISTANCE,
            ASSISTANCE_RESOLVED_EVENT_TYPE,
            payload,
            AssistanceCaseStatus::Resolved,
        ),
    };
    let payload = match validate_payload(payload_ref) {
        Ok(payload) => payload,
        Err(error) => return Err(error),
    };
    let payload_digest =
        digest::compute_json_digest(&payload).map_err(AssistanceError::InternalConsistency)?;
    let instance_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT workflow_instance_id FROM workflow_assistance_cases WHERE assistance_case_id = $1",
    )
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let instance_id = match instance_id {
        Some(instance_id) => instance_id,
        None => return Err(AssistanceError::AssistanceCaseNotFoundOrNotVisible),
    };
    super::super::owner_obligation::intents::fence(tx, instance_id)
        .await
        .map_err(storage)?;
    let instance = match lock_instance(tx, instance_id).await {
        Ok(row) => row,
        Err(error) => return Err(error),
    };
    if expected_version != instance.workflow_state_version {
        return Err(AssistanceError::WorkflowStateVersionConflict {
            expected: expected_version,
            actual: instance.workflow_state_version,
        });
    }
    validate_actor_enabled(tx, actor).await?;
    let owner = match effective_owner(tx, instance.domain_id).await {
        Ok(owner) => owner,
        Err(error) => return Err(error),
    };
    super::checks::owner_actor(owner, actor)?;
    let case = super::checks::load_case(tx, case_id, true).await?;
    super::checks::owner_case(
        OwnerActionKind::from(&action),
        instance_id,
        instance.current_node_visit_id,
        &case,
    )?;
    let previous_status = case.status.clone();

    // Guard-A may retire an intake. A REVIEW must instead finish its own
    // declared operation. A client cancellation ref is never its provenance.
    use super::super::owner_obligation::intents;
    if let OwnerAction::Escalate(payload) = &action {
        let active: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT intent_id,kind FROM workflow_owner_obligation_intents
             WHERE case_id=$1 AND kind IN ('INTAKE','REVIEW')
             AND state IN ('PENDING','MATERIALIZED') FOR UPDATE",
        )
        .bind(case_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(storage)?;
        let cancel_ref = payload.supporting_payload.as_ref()
            .and_then(|v| v.get("intentCancelRef"));
        match active.as_slice() {
            [] => {}
            [(intent, kind)] if kind == "REVIEW" => {
                intents::require_effect(tx, case_id, command_id, OwnerActionKind::Escalate).await?;
                if cancel_ref.is_some_and(|v| v.as_str() != Some(intent.to_string().as_str())) {
                    return Err(AssistanceError::IntentActive);
                }
            }
            [(intent, _)] if cancel_ref.and_then(|v| v.as_str())
                .and_then(|v| Uuid::parse_str(v).ok()) == Some(*intent) => {
                intents::stop_for_human_escalation(tx, case_id, *intent, command_id).await?;
            }
            _ => return Err(AssistanceError::IntentActive),
        }
    }
    intents::require_effect(tx, case_id, command_id, OwnerActionKind::from(&action)).await?;
    // CTR-ADH-007: For opt-in cohort domains, enforce pre-escalation PERSONAL_DECISION
    // classification + active human designation atomically inside the escalation tx.
    let approved_decision_draft = if let OwnerAction::Escalate(ref esc_payload) = action {
        escalation::verify_escalation_guard_on_tx(
            tx,
            actor,
            case_id,
            esc_payload,
        )
        .await?
    } else {
        None
    };
    let governance_review = if matches!(action, OwnerAction::Resolve(_)) {
        match super::governance_child::validate_resolve(tx, case_id, &payload).await {
            Ok(review) => review,
            Err(error) => {
                if matches!(
                    error,
                    AssistanceError::StorageError(_) | AssistanceError::InternalConsistency(_)
                ) {
                    return Err(error);
                }
                return Err(error);
            }
        }
    } else {
        None
    };

    let (affected, escalated_at_opt) = match action {
        OwnerAction::Escalate(_) => {
            // Evaluate time exactly once in the final conditional Case write.
            // Original Case, route, designation, and domain writer locks survive
            // the facts savepoint. Keep legacy timestamps unchanged.
            let window = approved_decision_draft.as_ref();
            let row: Option<DateTime<Utc>> = sqlx::query_scalar(
                "WITH tick AS MATERIALIZED (SELECT clock_timestamp() AS t)
                 UPDATE workflow_assistance_cases
                 SET status='HUMAN_REQUIRED', escalated_by_principal_id=$2,
                     escalation_payload=$3, escalation_payload_digest=$4,
                     escalation_command_id=$5,
                     escalated_at=CASE WHEN $6::timestamptz IS NULL THEN now() ELSE tick.t END,
                     updated_at=CASE WHEN $6 IS NULL THEN now() ELSE tick.t END
                 FROM tick
                 WHERE assistance_case_id=$1 AND status='OWNER_PENDING'
                   AND (($6 IS NULL AND $7::timestamptz IS NULL AND $9::bigint IS NULL)
                     OR (workflow_m5_witness_current($6,$7,tick.t)
                         AND EXISTS (SELECT 1 FROM workflow_m5_epochs e
                             WHERE e.domain_id=$8 AND e.authority_epoch=$9)))
                 RETURNING escalated_at",
            )
            .bind(case_id)
            .bind(actor)
            .bind(&payload)
            .bind(&payload_digest)
            .bind(command_id)
            .bind(window.map(|w| w.issued_at))
            .bind(window.map(|w| w.expires_at))
            .bind(instance.domain_id)
            .bind(window.map(|w| w.authority_epoch))
            .fetch_optional(&mut **tx)
            .await
            .map_err(storage)?;
            match row {
                Some(ts) => (1u64, Some(ts)),
                None if window.is_some() => return Err(AssistanceError::DecisionRoutingGuardFailed(
                    "decision routing guard failed".into(),
                )),
                None => (0u64, None),
            }
        }
        OwnerAction::Resolve(_) => {
            let n = sqlx::query(
                "UPDATE workflow_assistance_cases
                 SET status='RESOLVED', resolved_by_principal_id=$2,
                     resolution_payload=$3, resolution_payload_digest=$4,
                     resolution_command_id=$5, resolved_at=now(), updated_at=now()
                 WHERE assistance_case_id=$1 AND status IN ('OWNER_PENDING','HUMAN_REQUIRED')",
            )
            .bind(case_id)
            .bind(actor)
            .bind(&payload)
            .bind(&payload_digest)
            .bind(command_id)
            .execute(&mut **tx)
            .await
            .map_err(storage)?
            .rows_affected();
            (n, None)
        }
    };
    if affected != 1 {
        return Err(AssistanceError::InternalConsistency(
            "assistance update affected unexpected row count".to_string(),
        ));
    }
    let (new_version, event_id) = increment_instance_and_event(
        tx,
        &instance,
        command_id,
        actor,
        case_id,
        event_type,
        Some(&previous_status),
        target_status.as_str(),
        &payload_digest,
        governance_review.as_ref(),
    )
    .await?;
    if let (Some(draft), Some(escalated_at)) = (&approved_decision_draft, escalated_at_opt) {
        crate::store::postgres::decision_handoff::create_question_on_tx(
            tx,
            instance.domain_id,
            case.workflow_instance_id,
            case.node_visit_id,
            case_id,
            event_id,
            command_id,
            escalated_at,
            draft,
        )
        .await?;
    }
    // CTR-WTE-001: once the Domain Owner resolves or escalates the assistance
    // case, atomically cancel its armed HR escalation SLA timer.
    cancel_timer_by_key(
        tx,
        TimerKind::HrEscalationSla,
        &owner_assistance_sla_target_key(case_id),
    )
    .await
    .map_err(storage)?;
    // CTR-SWEC-008: escalate/resolve projected to the canonical forum thread.
    let lifecycle_event_type = match action {
        OwnerAction::Escalate(_) => "assistance_escalated",
        OwnerAction::Resolve(_) => "assistance_resolved",
    };
    super::super::super::outbox::queue_forum_event(
        tx,
        case.workflow_instance_id,
        &format!("{lifecycle_event_type}:{case_id}"),
        serde_json::json!({
            "eventType": lifecycle_event_type,
            "workflowInstanceId": case.workflow_instance_id,
            "nodeVisitId": case.node_visit_id,
            "assistanceCaseId": case_id,
            "previousStatus": previous_status,
            "newStatus": target_status.as_str(),
        }),
    )
    .await
    .map_err(storage)?;
    let result = AssistanceCommandResult {
        assistance_case_id: case.assistance_case_id,
        workflow_instance_id: case.workflow_instance_id,
        node_visit_id: case.node_visit_id,
        status: target_status,
        workflow_state_version: new_version,
        event_sequence: new_version,
        created_at: case.created_at,
        replayed: false,
    };
    Ok((result, event_id))
}

pub(crate) async fn escalate_assistance(
    pool: &PgPool,
    command: EscalateAssistanceCommand,
    request_hash: &str,
) -> Result<AssistanceCommandResult, AssistanceError> {
    owner_action(
        pool,
        command.principal_id.into_uuid(),
        &command.idempotency_key,
        command.assistance_case_id.into_uuid(),
        command.expected_workflow_state_version,
        OwnerAction::Escalate(command.escalation),
        request_hash,
    )
    .await
}

pub(crate) async fn resolve_assistance(
    pool: &PgPool,
    command: ResolveAssistanceCommand,
    request_hash: &str,
) -> Result<AssistanceCommandResult, AssistanceError> {
    owner_action(
        pool,
        command.principal_id.into_uuid(),
        &command.idempotency_key,
        command.assistance_case_id.into_uuid(),
        command.expected_workflow_state_version,
        OwnerAction::Resolve(command.resolution),
        request_hash,
    )
    .await
}

/// Owner-only, exactly-one-case adoption for stock HUMAN_REQUIRED cases.
pub(crate) async fn adopt_stock_owner_intake(
    pool: &PgPool,
    command: AdoptStockOwnerIntakeCommand,
    request_hash: &str,
) -> Result<AssistanceCommandResult, AssistanceError> {
    let actor = command.principal_id.into_uuid();
    let case_id = command.assistance_case_id.into_uuid();
    let visit_id = command.current_node_visit_id.into_uuid();
    let mut tx = pool.begin().await.map_err(storage)?;
    let acquired = acquire_receipt(
        &mut tx,
        actor,
        &command.idempotency_key,
        COMMAND_TYPE_ADOPT_STOCK_OWNER_INTAKE,
        request_hash,
    )
    .await?;
    let (mut tx, command_id) = match replay_or_ownership(tx, acquired).await {
        Ok(v) => v,
        Err(v) => return v,
    };
    crate::store::postgres::publication::case(&mut tx, case_id).await.map_err(storage)?;
    let row: Option<(Uuid, Uuid, Uuid, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT assistance_case_id, workflow_instance_id, node_visit_id, status, created_at
         FROM workflow_assistance_cases WHERE assistance_case_id=$1 FOR UPDATE",
    )
    .bind(case_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage)?;
    let (_, instance_id, case_visit, status, created_at) = match row {
        Some(v) => v,
        None => {
            return deterministic_failure(
                tx,
                command_id,
                AssistanceError::AssistanceCaseNotFoundOrNotVisible,
            )
            .await
        }
    };
    let instance = match lock_instance(&mut tx, instance_id).await {
        Ok(v) => v,
        Err(e) => return deterministic_failure(tx, command_id, e).await,
    };
    if command.expected_workflow_state_version != instance.workflow_state_version {
        return deterministic_failure(
            tx,
            command_id,
            AssistanceError::WorkflowStateVersionConflict {
                expected: command.expected_workflow_state_version,
                actual: instance.workflow_state_version,
            },
        )
        .await;
    }
    if case_visit != visit_id
        || instance.current_node_visit_id != Some(visit_id)
        || status != "HUMAN_REQUIRED"
    {
        return deterministic_failure(tx, command_id, AssistanceError::AssistanceStatusConflict)
            .await;
    }
    if let Err(e) = validate_actor_enabled(&mut tx, actor).await {
        return deterministic_failure(tx, command_id, e).await;
    }
    let owner = match effective_owner(&mut tx, instance.domain_id).await {
        Ok(v) => v,
        Err(e) => return deterministic_failure(tx, command_id, e).await,
    };
    if owner != actor {
        return deterministic_failure(tx, command_id, AssistanceError::NotDomainOwner).await;
    }
    let approved: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM workflow_owner_policy_approvals WHERE source_definition_version_id=$1)")
        .bind(instance_definition_version(&instance, &mut tx).await?).fetch_one(&mut *tx).await.map_err(storage)?;
    if !approved {
        return deterministic_failure(tx, command_id, AssistanceError::OwnerPolicyApprovalMissing)
            .await;
    }
    let inserted = sqlx::query("INSERT INTO workflow_owner_obligation_intents(intent_id,kind,case_id,source_instance_id,source_node_visit_id,request_event_id,request_context_revision_id,source_definition_version_id,request_digest,policy_digest,policy_source_version_id,selected_definition_version_id,selected_transition_id,state) SELECT $2,'INTAKE',c.assistance_case_id,wi.workflow_instance_id,c.node_visit_id,e.event_id,e.context_revision_id,wi.definition_version_id,c.request_payload_digest,a.policy_digest,a.source_definition_version_id,a.intake_definition_version_id,a.intake_acceptance_transition_id,'PENDING' FROM workflow_assistance_cases c JOIN workflow_instances wi USING(workflow_instance_id) JOIN workflow_owner_policy_approvals a ON a.source_definition_version_id=wi.definition_version_id JOIN workflow_events e ON e.command_id=c.request_command_id AND e.event_type='ASSISTANCE_REQUESTED' AND e.workflow_instance_id=wi.workflow_instance_id WHERE c.assistance_case_id=$1 ON CONFLICT DO NOTHING")
        .bind(case_id).bind(Uuid::new_v4()).execute(&mut *tx).await.map_err(storage)?.rows_affected();
    if inserted == 0 {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM workflow_owner_obligation_intents WHERE case_id=$1 AND kind='INTAKE')").bind(case_id).fetch_one(&mut *tx).await.map_err(storage)?;
        if !exists {
            return deterministic_failure(
                tx,
                command_id,
                AssistanceError::OwnerPolicyApprovalMissing,
            )
            .await;
        }
    }
    let result = AssistanceCommandResult {
        assistance_case_id: case_id,
        workflow_instance_id: instance_id,
        node_visit_id: visit_id,
        status: AssistanceCaseStatus::HumanRequired,
        workflow_state_version: instance.workflow_state_version,
        event_sequence: instance.workflow_state_version,
        created_at,
        replayed: false,
    };
    let mut body = serde_json::to_value(&result)
        .map_err(|e| AssistanceError::InternalConsistency(e.to_string()))?;
    body["adoptionMetadata"] = serde_json::json!({
        "adopted_via": COMMAND_TYPE_ADOPT_STOCK_OWNER_INTAKE,
        "adopted_at": Utc::now(),
        "prior_status": "HUMAN_REQUIRED"
    });
    complete_receipt(&mut tx, command_id, 200, &body).await?;
    tx.commit().await.map_err(storage)?;
    Ok(result)
}

async fn instance_definition_version(
    instance: &LockedInstance,
    tx: &mut Transaction<'_, Postgres>,
) -> Result<Uuid, AssistanceError> {
    sqlx::query_scalar(
        "SELECT definition_version_id FROM workflow_instances WHERE workflow_instance_id=$1",
    )
    .bind(instance.workflow_instance_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)
}
