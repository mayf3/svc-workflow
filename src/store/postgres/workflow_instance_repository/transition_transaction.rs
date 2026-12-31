//! Atomic workflow transition execution transaction.
//!
//! Implements the core atomic transaction that:
//! 1. Handles idempotency (CommandReceipt)
//! 2. Locks the WorkflowInstance
//! 3. Validates assignee, state version, definition version, transition validity
//! 4. Handles optional/required submission (schema validation, size limits, RETURN refs)
//! 5. Creates target NodeVisit with resolved assignee
//! 6. Updates instance projection (current_node_visit_id, state_version)
//! 7. Creates WORKFLOW_TRANSITION_COMMITTED WorkflowEvent
//! 8. Completes the CommandReceipt

use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::admission::AdmissionError;
use crate::domain::definition::digest;
use crate::domain::enums::NodeType;
use crate::domain::workflow_instance::commands::ExecuteWorkflowTransitionCommand;
use crate::domain::workflow_instance::errors::ExecuteWorkflowTransitionError;
use crate::store::postgres::admission_gate::AdmissionGate;

use super::activation_facts;
use super::transition_helpers::{self};
pub(crate) use super::transition_helpers::{TransitionOutcome, TransitionResult};
use super::transition_receipt::{
    self, complete_transition_receipt, try_insert_transition_receipt,
    write_transition_attempt_audit, TransitionReplayResult,
};
use super::transition_validation;
use super::transition_validation::{
    compile_submission_schema, lock_instance, read_current_visit, read_semantic_model_version,
    read_source_node, read_target_node, read_transition, resolve_assignee,
    validate_control_plane_policy, validate_definition_version_status, validate_principal_enabled,
    validate_return_input, validate_return_ownership, validate_submission_input,
    validate_submission_size, validate_transition_hard_gates,
};

/// Execute the full atomic transition workflow inside a single transaction.
///
/// This implements the complete workflow transition per PR 3C:
/// ADVANCE, RETURN, or TERMINATE with optional submission handling.
pub(crate) async fn execute_workflow_transition_atomically(
    pool: &PgPool,
    admission: AdmissionGate<'_>,
    cmd: ExecuteWorkflowTransitionCommand,
    request_hash: &str,
    max_returns_per_edge: u32,
    context_payload: Option<&serde_json::Value>,
) -> Result<TransitionOutcome, ExecuteWorkflowTransitionError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;

    // CTR-CIR-003: the database statement deadline must be no later than the
    // 5-second admission-through-commit bound. No-op in dormant mode.
    admission
        .bind_statement_deadline(&mut tx)
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;

    let principal_uuid = cmd.principal_id.into_uuid();
    // A proven, pre-effect admission rejection can leave technical custody
    // only. Roll back this scope (including the receipt) before observing it.
    sqlx::query("SAVEPOINT before_transition_receipt")
        .execute(&mut *tx).await.map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
    let command_id = Uuid::new_v4();
    let audit_id = Uuid::new_v4();
    // ---------------------------------------------------------------
    // Step 1: Insert command receipt (idempotency gate)
    // ---------------------------------------------------------------
    let receipt_owned = try_insert_transition_receipt(
        &mut tx,
        command_id,
        principal_uuid,
        &cmd.idempotency_key,
        request_hash,
    )
    .await?;

    let _actual_command_id: Uuid = match receipt_owned {
        Some(cmd_id) => cmd_id,
        None => {
            // Must use explicit match (not ?) to commit tx on both Ok and Err
            let replay_result = transition_helpers::handle_receipt_replay(
                &mut tx,
                principal_uuid,
                &cmd.idempotency_key,
                request_hash,
                audit_id,
                command_id,
            )
            .await;

            match replay_result {
                Ok(Some(TransitionOutcome::Replayed(result))) => {
                    tx.commit()
                        .await
                        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
                    return Ok(TransitionOutcome::Replayed(result));
                }
                Ok(Some(TransitionOutcome::ReplayedFailure(status, body))) => {
                    tx.commit()
                        .await
                        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
                    return Ok(TransitionOutcome::ReplayedFailure(status, body));
                }
                Ok(_) => {
                    tx.commit()
                        .await
                        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
                    return Err(ExecuteWorkflowTransitionError::InternalConsistency(
                        "unexpected replay state".to_string(),
                    ));
                }
                Err(e) => {
                    // IdempotencyConflict or StillProcessing — commit so audit persists
                    tx.commit().await.map_err(|e2| {
                        ExecuteWorkflowTransitionError::StorageError(e2.to_string())
                    })?;
                    return Err(e);
                }
            }
        }
    };

    finish_reserved_transition(
        tx,
        admission,
        cmd,
        max_returns_per_edge,
        context_payload,
        _actual_command_id,
        None,
    )
    .await
}

/// Same native transaction for both ingress paths. The dedicated human caller
/// has already reserved the receipt, locked the instance and verified its choice.
pub(super) async fn finish_reserved_transition(
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    admission: AdmissionGate<'_>,
    cmd: ExecuteWorkflowTransitionCommand,
    max_returns_per_edge: u32,
    context_payload: Option<&serde_json::Value>,
    _actual_command_id: Uuid,
    human_deadline: Option<i64>,
) -> Result<TransitionOutcome, ExecuteWorkflowTransitionError> {
    let principal_uuid = cmd.principal_id.into_uuid();
    let instance_uuid = cmd.workflow_instance_id.into_uuid();
    let transition_uuid = cmd.transition_definition_id.into_uuid();
    let new_node_visit_id = Uuid::new_v4();
    let event_id = Uuid::new_v4();
    let submission_id = Uuid::new_v4();
    let target_activation_id = Uuid::new_v4();

    // Every deterministic check below runs before the first runtime fact write.
    macro_rules! deterministic_failure {
        ($err:expr) => {{
            let err = $err;
            transition_validation::persist_deterministic_failure(tx, _actual_command_id, &err)
                .await?;
            return Err(err);
        }};
    }
    macro_rules! validation_result {
        ($result:expr) => {{
            match $result {
                Ok(value) => value,
                Err(err) if transition_validation::is_deterministic_error(&err) => {
                    deterministic_failure!(err)
                }
                Err(err) => return Err(err),
            }
        }};
    }

    // ---------------------------------------------------------------
    // Step 2: Lock WorkflowInstance FOR UPDATE
    // ---------------------------------------------------------------
    super::owner_obligation::intents::fence(&mut tx, instance_uuid)
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
    let instance = validation_result!(lock_instance(&mut tx, instance_uuid).await);

    // Read domain_id for assignee resolution
    let domain_row: Option<(Uuid,)> =
        sqlx::query_as("SELECT domain_id FROM workflow_instances WHERE workflow_instance_id = $1")
            .bind(instance_uuid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;

    let domain_uuid = domain_row
        .ok_or_else(|| {
            ExecuteWorkflowTransitionError::InternalConsistency(
                "instance has no domain".to_string(),
            )
        })?
        .0;

    // ---------------------------------------------------------------
    // Step 3: Validate expectedWorkflowStateVersion
    // ---------------------------------------------------------------
    if cmd.expected_workflow_state_version != instance.workflow_state_version {
        deterministic_failure!(
            ExecuteWorkflowTransitionError::WorkflowStateVersionConflict {
                expected: cmd.expected_workflow_state_version,
                actual: instance.workflow_state_version,
            }
        );
    }

    // ---------------------------------------------------------------
    // Step 4: Check instance is not cancelled
    // ---------------------------------------------------------------
    validation_result!(super::transition_checks::validate_not_cancelled(
        instance.cancelled
    ));

    // ---------------------------------------------------------------
    // Step 5: Read and validate current NodeVisit
    // ---------------------------------------------------------------
    let current_visit = validation_result!(
        read_current_visit(&mut tx, instance_uuid, instance.current_node_visit_id).await
    );
    // ---------------------------------------------------------------
    // Step 5: A Terminal visit is canonically unassigned and cannot transition.
    // ---------------------------------------------------------------
    validation_result!(super::transition_checks::validate_nonterminal_source(
        current_visit.node_type_enum()
    ));

    // ---------------------------------------------------------------
    // Step 6: Validate caller principal enabled
    // ---------------------------------------------------------------
    if let Some(err) = validation_result!(validate_principal_enabled(&mut tx, principal_uuid).await)
    {
        deterministic_failure!(err);
    }

    // ---------------------------------------------------------------
    // Step 7: Validate caller is current visit assignee
    // ---------------------------------------------------------------
    let effective_assignee = match super::query_visibility::actor_is_effective_current_assignee(
        &mut tx,
        current_visit.assignee_principal_id,
        principal_uuid,
    )
    .await
    {
        Ok(matches) => matches,
        Err(error) => {
            return Err(ExecuteWorkflowTransitionError::StorageError(
                error.to_string(),
            ));
        }
    };
    validation_result!(super::transition_checks::validate_assignee(
        effective_assignee
    ));

    // Assistance is a side-band Visit state, but an open case fail-closes all
    // normal transitions. This check runs under the same Instance lock and
    // before any Submission, Visit, or projection write.
    match super::assistance_transaction::has_open_assistance(&mut tx, current_visit.node_visit_id)
        .await
    {
        Ok(true) => deterministic_failure!(ExecuteWorkflowTransitionError::AssistanceOpen),
        Ok(false) => {}
        Err(error) => {
            return Err(ExecuteWorkflowTransitionError::StorageError(
                error.to_string(),
            ))
        }
    }

    // ---------------------------------------------------------------
    // Step 8: Validate Definition Version status (with FOR UPDATE lock)
    // ---------------------------------------------------------------
    validation_result!(
        validate_definition_version_status(&mut tx, instance.definition_version_id).await
    );

    // ---------------------------------------------------------------
    // Step 8b: Semantic model dispatch (source of truth = definition version)
    // ---------------------------------------------------------------
    let semantic_model_version = validation_result!(
        read_semantic_model_version(&mut tx, instance.definition_version_id).await
    );
    let is_minimal = semantic_model_version == 2;
    let is_visit_activation = semantic_model_version == 3;

    // One ingress per Visit. An opt-in TASK is either assigned to a machine,
    // or all of its choices require the dedicated human command. The ordinary
    // path cannot select a sibling edge to avoid this requirement.
    let admit_after_validation = if is_visit_activation && human_deadline.is_none() {
        // CTR-TIA-001. A binding anywhere in this version's context schema
        // preserves its original receipt discipline, even for a null marker.
        let (dedicated, unbound): (bool, bool) = sqlx::query_as(
            r#"SELECT EXISTS (
               SELECT FROM workflow_activations a
               WHERE a.node_visit_id=$1 AND a.activation_kind='HUMAN_WORK_ITEM'
                 AND EXISTS (SELECT FROM workflow_transition_definitions t
                   WHERE t.source_node_id=$2 AND t.definition_version_id=$3
                     AND t.metadata ? 'humanWorkItem')),
               NOT COALESCE(v.context_schema @? '$.**."x-workflow-delivery-binding-v1"', false)
             FROM workflow_definition_versions v
             WHERE v.definition_version_id=$3 AND v.semantic_model_version=3"#,
        )
        .bind(current_visit.node_visit_id)
        .bind(current_visit.node_id)
        .bind(instance.definition_version_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
        if dedicated {
            deterministic_failure!(ExecuteWorkflowTransitionError::TransitionNotApplicable(
                "current activation requires a confirmed human submission".into()
            ));
        }
        unbound
    } else {
        false
    };

    // Only a fresh reservation reaches this point. Existing keys are resolved
    // above the instance lock. Never delete a receipt or classify by HTTP status.
    macro_rules! input_result {
        (reject $failure:expr) => {{
            let err = $failure;
            if admit_after_validation {
                tx.rollback()
                    .await
                    .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
            } else if transition_validation::is_deterministic_error(&err) {
                deterministic_failure!(err);
            }
            return Err(err);
        }};
        ($result:expr) => {{
            match $result {
                Ok(value) => value,
                Err(err) => input_result!(reject err),
            }
        }};
    }

    // Validate all declarations, including edges that were not selected.
    validation_result!(
        super::delivery::validate_version(
            &mut tx,
            instance.definition_version_id,
            semantic_model_version,
        )
        .await
    );

    // Step 9: Read source node definition (for primary check)
    // ---------------------------------------------------------------
    let source_node = validation_result!(
        read_source_node(
            &mut tx,
            current_visit.node_id,
            instance.definition_version_id,
        )
        .await
    );

    // ---------------------------------------------------------------
    // Step 10: Read and validate TransitionDefinition
    // ---------------------------------------------------------------
    let transition = validation_result!(
        read_transition(&mut tx, transition_uuid, instance.definition_version_id).await
    );

    validation_result!(super::transition_checks::validate_source_and_effect(
        &transition,
        &current_visit,
        &source_node,
        is_minimal,
    ));
    let effect = transition.transition_effect.clone();

    // ---------------------------------------------------------------
    // Step 11: Read target node and validate node type vs effect
    // ---------------------------------------------------------------
    let target_node = validation_result!(
        read_target_node(
            &mut tx,
            transition.target_node_id,
            instance.definition_version_id,
        )
        .await
    );

    validation_result!(super::transition_checks::validate_target(
        &effect,
        &target_node,
        &source_node,
        is_minimal,
    ));

    // ---------------------------------------------------------------
    // Step 11c: WORKFLOW_EXECUTION_CONTROL_V1 RETURN policy (CTR-SWEC-005).
    // The count is computed from authoritative workflow_events under the
    // instance lock — nothing agent-maintained, fully rebuildable. At the
    // limit the RETURN is refused fail-closed (deterministic 409); the
    // OWNER_PENDING assistance was opened when the limit-reaching RETURN
    // committed (below, after the transition event).
    // ---------------------------------------------------------------
    let (prior_return_count, max_returns_per_edge) = validation_result!(
        super::transition_checks::return_budget(
            &mut tx,
            instance_uuid,
            transition.transition_id,
            &effect,
            max_returns_per_edge,
        )
        .await
    );

    // ---------------------------------------------------------------
    // Step 11b: VISIT_ACTIVATION_V1 fail-closed node-kind checks
    // ---------------------------------------------------------------
    // Preserve this guard's original explicit failure-receipt path, including
    // its InternalConsistency branch (which is not in is_deterministic_error).
    if let Err(error) = super::transition_checks::validate_activation_node_types(
        &source_node,
        &target_node,
        is_visit_activation,
    ) {
        deterministic_failure!(error);
    }

    // Check only the envelope here. A well-formed context rejected by the
    // managed transition rules below remains an authoritative decision.
    if context_payload.is_some_and(|v| !v.is_object()) {
        input_result!(reject ExecuteWorkflowTransitionError::InvalidInput("invalid_input".into()));
    }

    let changed_context = match super::owner_obligation::transition_context::validate(
        &mut tx,
        instance_uuid,
        instance.definition_version_id,
        instance.current_context_revision_id,
        transition.target_node_id,
        &effect,
        context_payload,
    )
    .await
    {
        Ok(v) => v,
        Err(e) if e.status >= 500 => {
            return Err(ExecuteWorkflowTransitionError::StorageError(e.code))
        }
        Err(e) if e.code == "invalid_input" => {
            deterministic_failure!(ExecuteWorkflowTransitionError::InvalidInput(e.code))
        }
        Err(e) => deterministic_failure!(ExecuteWorkflowTransitionError::ContextValidationFailed(
            e.code
        )),
    };

    if let Err(e) = super::owner_obligation::guards::before_transition(
        &mut tx,
        principal_uuid,
        instance_uuid,
        transition.target_node_id,
        &effect,
        context_payload,
        cmd.submission_payload.as_ref(),
    )
    .await
    {
        if e.status >= 500 {
            return Err(ExecuteWorkflowTransitionError::StorageError(e.code));
        }
        if e.code.starts_with("owner_node_gate_") {
            deterministic_failure!(ExecuteWorkflowTransitionError::ContextValidationFailed(
                e.code
            ));
        }
        deterministic_failure!(ExecuteWorkflowTransitionError::SubmissionValidationFailed(
            e.code
        ));
    }
    // ---------------------------------------------------------------
    // Step 12: Handle Submission
    // ---------------------------------------------------------------
    let has_submission_schema = transition.submission_schema.is_some();
    let final_submission_id: Option<Uuid>;

    match (&cmd.submission_payload, has_submission_schema) {
        (None, true) => {
            input_result!(reject ExecuteWorkflowTransitionError::SubmissionRequired);
        }
        (None, false) => {
            // No schema, no payload — no submission
            final_submission_id = None;
        }
        (Some(payload), _) => {
            // Payload provided — validate and create submission

            // Size check
            input_result!(validate_submission_size(payload));

            // Control-plane thinning guard (CTR-TCP-001): evaluated before
            // schema validation so the structured `inline_body_forbidden` /
            // `control_plane_payload_too_large` codes are deterministic even
            // when the schema itself would reject the unknown keys generically.
            // Only active when the edge schema declares the reference-only
            // `x-control-plane` policy.
            input_result!(validate_control_plane_policy(
                &transition.submission_schema,
                payload,
            ));

            let validator =
                validation_result!(compile_submission_schema(&transition.submission_schema));
            input_result!(validate_submission_input(validator.as_ref(), payload));

            if effect == "RETURN" {
                let root = input_result!(validate_return_input(payload));
                validation_result!(
                    validate_return_ownership(&mut tx, payload, instance_uuid, root).await
                );
            }
            final_submission_id = Some(submission_id);
        }
    }

    // ---------------------------------------------------------------
    // Step 13: Resolve target assignee
    // ---------------------------------------------------------------
    // INSTANCE_INPUT_PRINCIPAL nodes resolve their assignee from the instance's
    // current context payload, so read it before resolution.
    let current_context_payload: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT payload FROM workflow_context_revisions \
         WHERE context_revision_id = $1 AND workflow_instance_id = $2",
    )
    .bind(instance.current_context_revision_id)
    .bind(instance_uuid)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;

    // ---------------------------------------------------------------
    // SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V1 (CTR-ACB-003): the
    // successful-ADVANCE binding predicate. Runs under the Instance lock,
    // after every ordinary gate above, and before any workflow-fact write
    // below. A present annotation is validated strictly; a malformed one
    // never means absence (CTR-ACB-001). The catalog is re-checked from the
    // Context row fetched by this locked Instance's exact
    // `current_context_revision_id` (CTR-ACB-003.2); the client-supplied
    // catalog is never authority. Report failures are deterministic
    // `submission_validation_failed` 422s with the existing failure-receipt
    // semantics; a missing or corrupt authoritative Context linkage is an
    // internal consistency failure and never an unchecked success
    // (CTR-ACB-004). The validator compares the canonical UUID, literal ID
    // coverage and literal PASS verdicts only — it does not interpret
    // evidence meaning (CTR-ACB-003).
    // ---------------------------------------------------------------
    if let Some(schema) = transition.submission_schema.as_ref() {
        use crate::domain::definition::acceptance_binding;

        match acceptance_binding::inspect_submission_schema(schema) {
            Err(detail) => {
                deterministic_failure!(ExecuteWorkflowTransitionError::SubmissionValidationFailed(
                    format!("acceptance binding annotation invalid: {detail}")
                ));
            }
            Ok(Some(_binding)) => {
                // Placement re-check: the annotation is publishable only on a
                // model3 primary ADVANCE from a TASK; Steps 10/11b above
                // already enforce primary/TASK for model3 — the effect and
                // model conditions are restated here so an annotation that
                // drifted into any other transition fails closed.
                if effect != "ADVANCE" || !is_visit_activation {
                    deterministic_failure!(
                        ExecuteWorkflowTransitionError::SubmissionValidationFailed(
                            "acceptance binding annotation is not allowed on this transition"
                                .to_string(),
                        )
                    );
                }
                let Some(context_payload) = current_context_payload.as_ref() else {
                    return Err(ExecuteWorkflowTransitionError::InternalConsistency(
                        "acceptance binding: current context revision payload is missing"
                            .to_string(),
                    ));
                };
                // F1 (ACB-SOURCE-SNAPSHOT-A1-INDEPENDENT-REVIEW): the
                // authoritative Context row exists and is correctly linked to
                // this Instance (the composite FK fences wrong-instance
                // linkage), so a missing or malformed catalog is rejected
                // through the existing deterministic failure path — public
                // 422 `submission_validation_failed` with the failure
                // Receipt and same-key replay — not as an internal error.
                // Details are sanitized and never echo Context text.
                let catalog = match context_payload.get(acceptance_binding::CATALOG_MEMBER) {
                    Some(catalog) => catalog,
                    None => deterministic_failure!(
                        ExecuteWorkflowTransitionError::SubmissionValidationFailed(
                            "the instance's formal Context has no acceptanceCriteria catalog at \"/acceptanceCriteria\""
                                .to_string(),
                        )
                    ),
                };
                let catalog_ids = match acceptance_binding::validate_catalog(catalog) {
                    Ok(catalog_ids) => catalog_ids,
                    Err(_) => deterministic_failure!(
                        ExecuteWorkflowTransitionError::SubmissionValidationFailed(
                            "the instance's formal Context acceptanceCriteria catalog is missing, empty, or malformed"
                                .to_string(),
                        )
                    ),
                };
                let Some(payload) = cmd.submission_payload.as_ref() else {
                    // Unreachable in practice: a schema present with no payload
                    // failed `submission_required` at Step 12. Fail closed anyway.
                    deterministic_failure!(
                        ExecuteWorkflowTransitionError::SubmissionValidationFailed(
                            "acceptance binding requires the submission payload".to_string(),
                        )
                    );
                };
                if let Err(detail) = acceptance_binding::validate_acceptance_report(
                    payload,
                    instance.current_context_revision_id,
                    &catalog_ids,
                ) {
                    deterministic_failure!(
                        ExecuteWorkflowTransitionError::SubmissionValidationFailed(format!(
                            "acceptance report validation failed: {detail}"
                        ))
                    );
                }
            }
            Ok(None) => {}
        }
    }

    if let Err(error) =
        super::assistance_transaction::governance_child::validate_selected_submission(
            &mut tx,
            instance_uuid,
            transition_uuid,
            cmd.submission_payload.as_ref(),
        )
        .await
    {
        match error {
            crate::domain::workflow_instance::assistance::AssistanceError::InvalidPayload(
                detail,
            ) => deterministic_failure!(
                ExecuteWorkflowTransitionError::SubmissionValidationFailed(detail)
            ),
            _ => {
                return Err(ExecuteWorkflowTransitionError::StorageError(
                    error.to_string(),
                ))
            }
        }
    }

    if is_minimal
        && target_node.assignee_ref_type_enum()
            == Some(crate::domain::enums::AssigneeRefType::DomainOwner)
    {
        deterministic_failure!(ExecuteWorkflowTransitionError::AssigneeResolutionFailed(
            "Minimal (V2) target uses forbidden DOMAIN_OWNER assignee".to_string(),
        ));
    }
    let target_assignee_id = validation_result!(
        resolve_assignee(
            &mut tx,
            &target_node,
            &instance,
            domain_uuid,
            current_context_payload.as_ref(),
            effect == "RETURN",
        )
        .await
    );
    // A RETURN source is historical evidence, not the new target. Validate
    // its exact prior responsibility and canonical successor before applying
    // the shared enabled-target checks to the responsibility we will persist.
    macro_rules! admitted_target {
        ($result:expr,$original:expr) => {{
            match $result.and_then(|checked| checked.responsibility($original)) {
                Ok(id) => Some(id),
                Err(error) => {
                    if human_deadline.is_none() && is_visit_activation {
                        super::sealed_wake::observe_rejection(tx, _actual_command_id, &cmd, &error).await
                            .map_err(|_| ExecuteWorkflowTransitionError::StorageError("admission readback unavailable".into()))?;
                    }
                    return Err(ExecuteWorkflowTransitionError::AdmissionFailed(error));
                }
            }
        }};
    }
    let target_assignee_id = if effect == "RETURN" {
        if let Some(original) = target_assignee_id {
            admitted_target!(admission
                .admit_historical_target_on_tx(
                    &mut tx,
                    instance_uuid,
                    target_node.node_id,
                    original,
                )
                .await, original)
        } else {
            None
        }
    } else {
        target_assignee_id
    };
    if semantic_model_version == 1 {
        if let Some(assignee_id) = target_assignee_id {
            validation_result!(
                transition_validation::verify_principal_enabled_for_transition(
                    &mut tx,
                    assignee_id,
                    false,
                )
                .await
            );
        }
    }
    // CTR-WPE-005: Minimal creator resolution snapshots a new assignment.
    // Preserve Fixed/Input checks and the independent Legacy/model3 paths.
    if is_minimal
        && target_node.assignee_ref_type_enum()
            == Some(crate::domain::enums::AssigneeRefType::WorkflowCreator)
    {
        if let Some(assignee_id) = target_assignee_id {
            let enabled =
                crate::store::postgres::write_path_enabled::principal_enabled(&mut tx, assignee_id)
                    .await
                    .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
            if enabled != Some(true) {
                let err = ExecuteWorkflowTransitionError::AssigneeResolutionFailed(
                    if enabled.is_none() {
                        "resolved principal not found"
                    } else {
                        "resolved principal is disabled"
                    }
                    .to_string(),
                );
                crate::store::postgres::write_path_enabled::audit_denial(
                    &mut tx,
                    _actual_command_id,
                    "assignee_resolution_failed",
                    &serde_json::json!({
                        "domainId": domain_uuid, "workflowInstanceId": instance_uuid,
                        "checkedPrincipalId": assignee_id, "checkObject": "target"
                    }),
                )
                .await
                .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
                let body = transition_validation::error_response_body(&err);
                let response_digest = digest::compute_json_digest(&body)
                    .map_err(ExecuteWorkflowTransitionError::StorageError)?;
                complete_transition_receipt(
                    &mut tx,
                    _actual_command_id,
                    422,
                    &body,
                    &response_digest,
                )
                .await?;
                crate::store::postgres::write_path_enabled::verify_denial_receipt(
                    &mut tx,
                    _actual_command_id,
                    422,
                    &body,
                )
                .await
                .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
                tx.commit()
                    .await
                    .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
                return Err(err);
            }
        }
    }
    if is_visit_activation && effect != "RETURN" {
        if let Some(owner_id) = target_assignee_id {
            let owner_type_check =
                activation_facts::validate_owner_is_human_or_agent(&mut tx, owner_id)
                    .await
                    .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
            if let Err(reason) = owner_type_check {
                deterministic_failure!(ExecuteWorkflowTransitionError::AssigneeResolutionFailed(
                    reason
                ));
            }
        }
    }

    // ---------------------------------------------------------------
    // Step 13b: CTR-CIR-003 canonical identity admission — inside the
    // committing transaction and before the first runtime-fact write. The
    // transition's Agent Principal set is the resolved target-visit assignee
    // (a TERMINAL target resolves to None: no assignment fact is persisted,
    // so the acceptance set is empty). A WORKFLOW_CREATOR resolution is an
    // assignment fact and is admitted. Any admission failure rolls the whole
    // transaction back (zero business delta — no deterministic failure
    // receipt, which would be a forbidden cached cross-command result).
    // ---------------------------------------------------------------
    // T72 (WF-GS-07): resolve lineage through the COMMITTING transaction —
    // never borrow a second pool connection while this transaction holds one
    // (self-starves a max_connections=1 deployment until acquire timeout).
    let target_assignee_id = if effect != "RETURN" {
        if let Some(original) = target_assignee_id {
            admitted_target!(admission
                .admit_on_tx(&mut tx, [original])
                .await, original)
        } else {
            None
        }
    } else {
        target_assignee_id
    };
    if is_visit_activation && effect == "RETURN" {
        if let Some(owner) = target_assignee_id {
            let checked = activation_facts::validate_owner_is_human_or_agent(&mut tx, owner)
                .await
                .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
            if let Err(reason) = checked {
                return Err(ExecuteWorkflowTransitionError::AssigneeResolutionFailed(
                    reason,
                ));
            }
        }
    }

    // ---------------------------------------------------------------
    // Step 13c: Host-runner receipt & separation-of-duties hard gates
    // Runs after canonical target_assignee_id resolution and before any
    // runtime fact write (fail-closed deterministic 422).
    // ---------------------------------------------------------------
    validation_result!(
        validate_transition_hard_gates(
            &mut tx,
        instance_uuid,
            target_node.metadata.as_ref(),
            cmd.submission_payload.as_ref(),
            principal_uuid,
            target_assignee_id,
        )
        .await
    );

    // ---------------------------------------------------------------
    // Step 14: Compute target visit_number
    // ---------------------------------------------------------------
    let visit_number: (Option<i32>,) = sqlx::query_as(
        "SELECT COALESCE(MAX(visit_number), 0) + 1 \
         FROM workflow_node_visits \
         WHERE workflow_instance_id = $1 AND node_id = $2",
    )
    .bind(instance_uuid)
    .bind(target_node.node_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;

    let target_visit_number = visit_number.0.unwrap_or(1);

    let seal = validation_result!(
        super::delivery::verify(
            &mut tx,
            super::delivery::Review {
                instance: instance_uuid,
                visit: instance.current_node_visit_id,
                actor: principal_uuid,
                schema: transition.submission_schema.as_ref(),
                payload: cmd.submission_payload.as_ref(),
                confirmed_human: human_deadline.is_some(),
                primary_terminal: is_visit_activation
                    && effect == "ADVANCE"
                    && source_node.node_type_enum() == NodeType::TASK
                    && source_node.primary_advance_transition_id == Some(transition_uuid)
                    && target_node.node_type_enum() == NodeType::TERMINAL
                    && changed_context.is_none()
                    && final_submission_id.is_some(),
            },
        )
        .await
    );

    // All deterministic validation is complete. Runtime fact writes start here;
    // any following error rolls back the receipt and all partial facts.
    //
    // VISIT_ACTIVATION_V1: close the source TASK activation in this same
    // transaction before any new fact is written. A missing or already
    // closed activation is invariant drift and aborts the command.
    if is_visit_activation {
        let closed = activation_facts::close_activation_by_visit_required(
            &mut tx,
            instance_uuid,
            instance.current_node_visit_id,
            activation_facts::CLOSURE_REASON_TRANSITIONED,
            _actual_command_id,
            Some(event_id),
        )
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
        if !closed {
            deterministic_failure!(ExecuteWorkflowTransitionError::InternalConsistency(
                "VISIT_ACTIVATION_V1 source visit has no active activation to close".to_string(),
            ));
        }
    }

    let effective_context_revision_id = if let Some(payload) = changed_context.as_ref() {
        super::owner_obligation::transition_context::append(
            &mut tx,
            instance_uuid,
            instance.current_context_revision_id,
            principal_uuid,
            payload,
        )
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.code))?
    } else {
        instance.current_context_revision_id
    };

    if let Some(payload) = &cmd.submission_payload {
        transition_helpers::insert_submission(
            &mut tx,
            submission_id,
            instance_uuid,
            instance.current_node_visit_id,
            instance.current_context_revision_id,
            principal_uuid,
            transition.transition_id,
            payload,
        )
        .await?;
    }

    // Cancel any armed SLA / visit timers on the departing source visit
    // atomically within the transition transaction.
    crate::store::postgres::timers::cancel_visit_timers(
        &mut tx,
        instance_uuid,
        instance.current_node_visit_id,
    )
    .await
    .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;

    transition_helpers::insert_node_visit(
        &mut tx,
        new_node_visit_id,
        instance_uuid,
        target_node.node_id,
        target_visit_number,
        target_assignee_id,
        transition.transition_id,
    )
    .await?;

    if target_assignee_id.is_some() {
        crate::store::postgres::human_inbox::arm_visit_sla_timer_on_tx(
            &mut tx,
            domain_uuid,
            instance.definition_version_id,
            instance_uuid,
            new_node_visit_id,
            target_node.node_id,
            effective_context_revision_id,
        )
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
    }

    // VISIT_ACTIVATION_V1: the target TASK gets its canonical activation in
    // this same transaction; TERMINAL targets create none. The kind derives
    // only from the resolved canonical Principal type.
    if is_visit_activation && target_assignee_id.is_some() {
        let owner_id = target_assignee_id.unwrap();
        let owner_type: (String,) =
            sqlx::query_as("SELECT principal_type::text FROM principals WHERE principal_id = $1")
                .bind(owner_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
        let activation_kind = if owner_type.0 == "AGENT" {
            crate::domain::enums::ActivationKind::DispatchIntent
        } else {
            crate::domain::enums::ActivationKind::HumanWorkItem
        };
        activation_facts::insert_activation(
            &mut tx,
            target_activation_id,
            instance_uuid,
            new_node_visit_id,
            activation_kind,
            owner_id,
            _actual_command_id,
        )
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
        // CTR-SWEC-007: push-first — a fresh DISPATCH_INTENT queues an
        // execution kick; the due poll stays the correctness fallback.
        if activation_kind == crate::domain::enums::ActivationKind::DispatchIntent {
            super::super::outbox::queue_execution_kick(
                &mut tx,
                instance_uuid,
                new_node_visit_id,
                target_activation_id,
            )
            .await
            .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
        }
    }

    // ---------------------------------------------------------------
    // Step 16: Update WorkflowInstance projection
    // ---------------------------------------------------------------
    let old_state_version = instance.workflow_state_version;
    let new_state_version = old_state_version + 1;

    transition_helpers::update_instance(
        &mut tx,
        instance_uuid,
        new_node_visit_id,
        new_state_version,
        old_state_version,
        instance.current_node_visit_id,
    )
    .await?;

    // ---------------------------------------------------------------
    // Step 17: Insert WORKFLOW_TRANSITION_COMMITTED Event
    // ---------------------------------------------------------------
    let event_sequence = new_state_version;

    let submission_payload_digest = match &cmd.submission_payload {
        Some(payload) => {
            let dig = digest::compute_json_digest(payload)
                .map_err(ExecuteWorkflowTransitionError::StorageError)?;
            Some(dig)
        }
        None => None,
    };

    transition_helpers::insert_event(
        &mut tx,
        event_id,
        instance_uuid,
        event_sequence,
        _actual_command_id,
        &effect,
        instance.current_node_visit_id,
        new_node_visit_id,
        instance.current_context_revision_id,
        final_submission_id,
        principal_uuid,
        source_node.node_id,
        target_node.node_id,
        old_state_version,
        new_state_version,
        &transition,
        submission_payload_digest,
        (effective_context_revision_id != instance.current_context_revision_id)
            .then_some(effective_context_revision_id),
    )
    .await?;

    if let Some(approval) = seal {
        approval.insert(&mut tx, instance_uuid, event_id, principal_uuid, submission_id).await?;
    }

    // ---------------------------------------------------------------
    // Step 17b: WORKFLOW_EXECUTION_CONTROL_V1 outbox facts (CTR-SWEC-007/008).
    // All rows are queued inside this committing transaction; delivery is the
    // reconciler's concern and can never roll business back.
    // ---------------------------------------------------------------
    super::super::outbox::queue_forum_event(
        &mut tx,
        instance_uuid,
        &format!("transition_committed:{event_id}"),
        serde_json::json!({
            "eventType": "transition_committed",
            "workflowInstanceId": instance_uuid,
            "effect": effect,
            "transitionDefinitionId": transition.transition_id,
            "transitionKey": transition.transition_key,
            "sourceNodeId": source_node.node_id,
            "targetNodeId": target_node.node_id,
            "sourceNodeVisitId": instance.current_node_visit_id,
            "targetNodeVisitId": new_node_visit_id,
            "returnCountPerEdge": if effect == "RETURN" { Some(prior_return_count + 1) } else { None },
        }),
    )
    .await
    .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;

    if target_node.node_type_enum() == NodeType::TERMINAL {
        super::assistance_transaction::governance_child::record_terminal(
            &mut tx,
            instance_uuid,
            event_id,
        )
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
        super::super::outbox::queue_forum_event(
            &mut tx,
            instance_uuid,
            &format!("workflow_completed:{instance_uuid}"),
            serde_json::json!({
                "eventType": "workflow_completed",
                "workflowInstanceId": instance_uuid,
                "finalNodeVisitId": new_node_visit_id,
            }),
        )
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
    }

    // CTR-SWEC-005: the limit-REACHING RETURN escalates its TARGET visit to
    // OWNER_PENDING in this same transaction (owner attention; nothing
    // force-advances). Further RETURNs on the edge are refused fail-closed
    // by Step 11c. The escalation bumps the version once more (v+2): the
    // receipt reports the FINAL state version, keeping the invariant that
    // every event_sequence equals its committed state version.
    let policy_escalation = if effect == "RETURN"
        && prior_return_count + 1 == max_returns_per_edge as i64
    {
        // workflow_events carries at most ONE event per command (0006) and the
        // 0022 governance requires per-stage assistance receipts — the
        // escalation helper mints its OWN compliant receipts inside this tx.
        let escalation = crate::store::postgres::workflow_instance_repository::execution_escalation::open_owner_pending_visit_tx(
            &mut tx,
            instance_uuid,
            new_node_visit_id,
            principal_uuid,
            _actual_command_id,
            &format!(
                "RETURN policy limit reached: transition {} recorded return {} of {} — Domain Owner attention required",
                transition.transition_key,
                prior_return_count + 1,
                max_returns_per_edge,
            ),
            serde_json::json!({
                "source": "return_policy",
                "reason": "RETURN_POLICY_EXHAUSTED",
                "transitionDefinitionId": transition.transition_id,
                "nodeVisitId": new_node_visit_id,
            }),
        )
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
        super::super::outbox::queue_forum_event(
            &mut tx,
            instance_uuid,
            &format!(
                "return_policy_reached:{instance_uuid}:{}",
                transition.transition_id
            ),
            serde_json::json!({
                "eventType": "return_policy_reached",
                "workflowInstanceId": instance_uuid,
                "nodeVisitId": new_node_visit_id,
                "assistanceCaseId": escalation.assistance_case_id,
                "assistanceStatus": "OWNER_PENDING",
                "transitionDefinitionId": transition.transition_id,
                "reason": "RETURN_POLICY_EXHAUSTED",
            }),
        )
        .await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
        Some(escalation)
    } else {
        None
    };

    let final_state_version = policy_escalation
        .as_ref()
        .map(|e| e.workflow_state_version)
        .unwrap_or(new_state_version);
    let final_event_sequence = policy_escalation
        .as_ref()
        .map(|e| e.event_sequence)
        .unwrap_or(event_sequence);

    // ---------------------------------------------------------------
    // Step 17c: System B — Cross-instance dependency cascade wake
    // ---------------------------------------------------------------
    let child_reached_terminal = target_node.node_type_enum() == NodeType::TERMINAL;
    let cascade_decisions = super::dependency_cascade::satisfy_child_dependencies_and_evaluate_wakes(
        &mut tx,
        crate::domain::ids::WorkflowInstanceId::from_uuid(instance_uuid),
        child_reached_terminal,
    )
    .await
    .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;

    for decision in &cascade_decisions {
        if let crate::domain::workflow_instance::dependency_dag::ParentWakeDecision::Wake {
            parent_id,
            next_wake_epoch,
            next_workflow_state_version,
            activation_pending,
        } = decision
        {
            tracing::info!(
                child_instance_id = %instance_uuid,
                parent_instance_id = %parent_id,
                next_wake_epoch = %next_wake_epoch,
                next_workflow_state_version = %next_workflow_state_version,
                activation_pending = %activation_pending,
                "system_b_dependency_cascade_wake_ready"
            );
        }
    }

    // ---------------------------------------------------------------
    // Step 18: Complete the command receipt
    // ---------------------------------------------------------------
    let response_body = serde_json::json!({
        "workflowInstanceId": instance_uuid,
        "workflowStateVersion": final_state_version,
        "currentContextRevisionId": effective_context_revision_id,
        "sourceNodeVisitId": instance.current_node_visit_id,
        "currentNodeVisitId": new_node_visit_id,
        "submissionId": final_submission_id,
        "eventSequence": final_event_sequence,
        "returnPolicyEscalation": policy_escalation.as_ref().map(|e| serde_json::json!({
            "assistanceCaseId": e.assistance_case_id,
            "reason": "RETURN_POLICY_EXHAUSTED",
        })),
    });

    let response_digest = digest::compute_json_digest(&response_body)
        .map_err(ExecuteWorkflowTransitionError::StorageError)?;

    complete_transition_receipt(
        &mut tx,
        _actual_command_id,
        200,
        &response_body,
        &response_digest,
    )
    .await?;

    if let Some(expires) = human_deadline {
        // A confirmed command must close its own source activation. A losing
        // contender, missing closure, or expired confirmation rolls it all back.
        let linked = sqlx::query(
            "UPDATE workflow_human_work_item_commands h SET successful_activation_id=h.activation_id
               FROM workflow_activation_closures c
              WHERE h.command_id=$1 AND c.activation_id=h.activation_id
                AND c.command_id=h.command_id AND c.closure_reason='TRANSITIONED'
                AND extract(epoch FROM clock_timestamp()) < $2::bigint",
        )
        .bind(_actual_command_id).bind(expires)
        .execute(&mut *tx).await
        .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
        if linked.rows_affected() != 1 {
            return Err(ExecuteWorkflowTransitionError::StorageError(
                "work item confirmation expired or closure inconsistent".into(),
            ));
        }
    }

    // Step 19: Commit
    // ---------------------------------------------------------------
    // CTR-CIR-003: total admission-through-commit is bounded to 5 seconds —
    // an exhausted budget must not commit (fail closed, zero writes).
    admission
        .check_commit_budget()
        .map_err(ExecuteWorkflowTransitionError::AdmissionFailed)?;

    // T69 (WF-GS-02, owner-frozen semantics): the remaining absolute budget
    // governs COMMIT itself. statement_timeout does not cover the COMMIT
    // phase, so arm a client-side commit deadline instead: if COMMIT exceeds
    // the remaining budget the outcome is UNCERTAIN (the server may still
    // complete it) — fail closed as outcome-unknown; never claim success
    // after the deadline, never blindly retry.
    let commit_deadline_ms = if admission.is_enabled() {
        admission.remaining_budget_ms()
    } else {
        0
    };
    let commit_guard = (commit_deadline_ms > 0).then(|| commit_deadline_ms);
    let commit_started = std::time::Instant::now();
    match commit_guard {
        Some(budget_ms) => {
            match tokio::time::timeout(std::time::Duration::from_millis(budget_ms), tx.commit())
                .await
            {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    return Err(ExecuteWorkflowTransitionError::StorageError(e.to_string()));
                }
                Err(_) => {
                    return Err(ExecuteWorkflowTransitionError::AdmissionFailed(
                        AdmissionError::CommitOutcomeUnknown { budget_ms },
                    ));
                }
            }
        }
        None => {
            tx.commit()
                .await
                .map_err(|e| ExecuteWorkflowTransitionError::StorageError(e.to_string()))?;
        }
    }
    let _ = commit_started;

    Ok(TransitionOutcome::Executed(TransitionResult {
        workflow_instance_id: instance_uuid,
        workflow_state_version: final_state_version,
        current_context_revision_id: effective_context_revision_id,
        source_node_visit_id: instance.current_node_visit_id,
        current_node_visit_id: new_node_visit_id,
        submission_id: final_submission_id,
        event_sequence: final_event_sequence,
        assistance_case_id: policy_escalation.as_ref().map(|e| e.assistance_case_id),
    }))
}
