//! Atomic ReviseContextAndTransition transaction.

use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::definition::digest;
use crate::domain::enums::NodeType;
use crate::domain::workflow_instance::combined_errors::{
    error_code, error_label, ReviseContextAndTransitionError,
};
use crate::domain::workflow_instance::commands::ReviseContextAndTransitionCommand;
use crate::store::postgres::admission_gate::{self as admission_gate_module, AdmissionGate};

use super::combined_helpers::{self};
pub(crate) use super::combined_helpers::{CombinedOutcome, CombinedResult};
use super::combined_receipt::{self, CombinedReplayResult};
use super::{revise_validation, transition_helpers, transition_validation};

/// Execute a context revision and the DRAFT primary ADVANCE as one transaction.
pub(crate) async fn revise_context_and_transition_atomically(
    pool: &PgPool,
    admission: AdmissionGate<'_>,
    command: ReviseContextAndTransitionCommand,
    request_hash: &str,
) -> Result<CombinedOutcome, ReviseContextAndTransitionError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| ReviseContextAndTransitionError::StorageError(error.to_string()))?;

    // CTR-CIR-003: the database statement deadline must be no later than the
    // 5-second admission-through-commit bound. No-op in dormant mode.
    admission
        .bind_statement_deadline(&mut tx)
        .await
        .map_err(|error| ReviseContextAndTransitionError::StorageError(error.to_string()))?;

    let principal_id = command.principal_id.into_uuid();
    let instance_id = command.workflow_instance_id.into_uuid();
    let transition_id = command.transition_definition_id.into_uuid();
    let command_id = Uuid::new_v4();

    let actual_command_id = match combined_receipt::try_insert_receipt(
        &mut tx,
        command_id,
        principal_id,
        &command.idempotency_key,
        request_hash,
    )
    .await?
    {
        Some(inserted_id) => inserted_id,
        None => {
            let replay = combined_receipt::replay_receipt(
                &mut tx,
                principal_id,
                &command.idempotency_key,
                request_hash,
            )
            .await?;
            match replay {
                CombinedReplayResult::CompletedMatch {
                    response_status: 200,
                    response_body,
                } => {
                    let result = combined_helpers::parse_replayed_response(&response_body)?;
                    tx.commit().await.map_err(|error| {
                        ReviseContextAndTransitionError::StorageError(error.to_string())
                    })?;
                    return Ok(CombinedOutcome::Replayed(result));
                }
                CombinedReplayResult::CompletedMatch {
                    response_status,
                    response_body,
                } => {
                    tx.commit().await.map_err(|error| {
                        ReviseContextAndTransitionError::StorageError(error.to_string())
                    })?;
                    return Ok(CombinedOutcome::ReplayedFailure(
                        response_status,
                        response_body,
                    ));
                }
                CombinedReplayResult::CompletedConflict {
                    command_id: original_command_id,
                    original_request_hash,
                } => {
                    combined_receipt::write_attempt_audit(
                        &mut tx,
                        original_command_id,
                        principal_id,
                        &command.idempotency_key,
                        request_hash,
                        &original_request_hash,
                    )
                    .await?;
                    tx.commit().await.map_err(|error| {
                        ReviseContextAndTransitionError::StorageError(error.to_string())
                    })?;
                    return Err(ReviseContextAndTransitionError::IdempotencyConflict {
                        original_command_id,
                        original_request_hash,
                    });
                }
                CombinedReplayResult::StillProcessing => {
                    tx.commit().await.map_err(|error| {
                        ReviseContextAndTransitionError::StorageError(error.to_string())
                    })?;
                    return Err(ReviseContextAndTransitionError::CommandStillProcessing);
                }
            }
        }
    };

    macro_rules! deterministic_failure {
        ($error:expr) => {{
            let error = $error;
            let response_body = error_response_body(&error);
            let response_digest = digest::compute_json_digest(&response_body)
                .map_err(ReviseContextAndTransitionError::StorageError)?;
            combined_receipt::complete_receipt(
                &mut tx,
                actual_command_id,
                error_code(&error),
                &response_body,
                &response_digest,
            )
            .await?;
            tx.commit().await.map_err(|commit_error| {
                ReviseContextAndTransitionError::StorageError(commit_error.to_string())
            })?;
            return Err(error);
        }};
    }

    macro_rules! domain_result {
        ($result:expr) => {{
            match $result {
                Ok(value) => value,
                Err(ReviseContextAndTransitionError::StorageError(detail)) => {
                    return Err(ReviseContextAndTransitionError::StorageError(detail));
                }
                Err(error) => deterministic_failure!(error),
            }
        }};
    }

    super::super::publication::instance(&mut tx, instance_id)
        .await.map_err(|e| ReviseContextAndTransitionError::StorageError(e.to_string()))?;
    // Fixed lock order: Receipt -> publication -> Instance -> DefinitionVersion.
    let instance = domain_result!(transition_validation::lock_instance(&mut tx, instance_id)
        .await
        .map_err(ReviseContextAndTransitionError::from));
    domain_result!(transition_validation::validate_definition_version_status(
        &mut tx,
        instance.definition_version_id,
    )
    .await
    .map_err(ReviseContextAndTransitionError::from));

    // VISIT_ACTIVATION_V1 instances never take the Legacy combined
    // revise-and-transition semantics (CTR-VAI-012, deterministic fail-closed).
    let (semantic_model_version,): (i16,) = sqlx::query_as(
        "SELECT wdv.semantic_model_version \
         FROM workflow_instances wi \
         JOIN workflow_definition_versions wdv \
           ON wdv.definition_version_id = wi.definition_version_id \
         WHERE wi.workflow_instance_id = $1",
    )
    .bind(instance_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| {
        ReviseContextAndTransitionError::from(
            crate::domain::workflow_instance::errors::ExecuteWorkflowTransitionError::StorageError(
                e.to_string(),
            ),
        )
    })?;
    if semantic_model_version == 3 {
        deterministic_failure!(ReviseContextAndTransitionError::LegacyCommandNotSupported);
    }

    if command.expected_workflow_state_version != instance.workflow_state_version {
        deterministic_failure!(
            ReviseContextAndTransitionError::WorkflowStateVersionConflict {
                expected: command.expected_workflow_state_version,
                actual: instance.workflow_state_version,
            }
        );
    }

    // Cancelled instances are closed to any further ADVANCE, exactly like the
    // plain transition path (transition_transaction.rs). Without this guard the
    // combined revise+advance command could still move a cancelled instance.
    if instance.cancelled {
        deterministic_failure!(ReviseContextAndTransitionError::CurrentNodeNotDraft);
    }

    let current_visit = domain_result!(transition_validation::read_current_visit(
        &mut tx,
        instance_id,
        instance.current_node_visit_id,
    )
    .await
    .map_err(ReviseContextAndTransitionError::from));
    if instance.created_by_principal_id != principal_id {
        deterministic_failure!(ReviseContextAndTransitionError::PrincipalNotCreator);
    }
    let effective_assignee = match super::query_visibility::actor_is_effective_current_assignee(
        &mut tx,
        current_visit.assignee_principal_id,
        principal_id,
    )
    .await
    {
        Ok(matches) => matches,
        Err(error) => {
            return Err(ReviseContextAndTransitionError::StorageError(
                error.to_string(),
            ));
        }
    };
    if !effective_assignee {
        deterministic_failure!(ReviseContextAndTransitionError::PrincipalNotAssignee);
    }
    match super::assistance_transaction::has_open_assistance(&mut tx, current_visit.node_visit_id)
        .await
    {
        Ok(true) => deterministic_failure!(ReviseContextAndTransitionError::AssistanceOpen),
        Ok(false) => {}
        Err(error) => {
            return Err(ReviseContextAndTransitionError::StorageError(
                error.to_string(),
            ))
        }
    }
    if current_visit.node_type_enum() != NodeType::DRAFT {
        deterministic_failure!(ReviseContextAndTransitionError::CurrentNodeNotDraft);
    }

    if let Some(error) = domain_result!(transition_validation::validate_principal_enabled(
        &mut tx,
        principal_id
    )
    .await
    .map_err(ReviseContextAndTransitionError::from))
    {
        deterministic_failure!(ReviseContextAndTransitionError::from(error));
    }

    let current_context = domain_result!(revise_validation::read_current_context(
        &mut tx,
        instance_id,
        instance.current_context_revision_id,
    )
    .await
    .map_err(ReviseContextAndTransitionError::from));
    let source_node = domain_result!(transition_validation::read_source_node(
        &mut tx,
        current_visit.node_id,
        instance.definition_version_id,
    )
    .await
    .map_err(ReviseContextAndTransitionError::from));
    let transition = domain_result!(transition_validation::read_transition(
        &mut tx,
        transition_id,
        instance.definition_version_id,
    )
    .await
    .map_err(ReviseContextAndTransitionError::from));

    if transition.source_node_id != current_visit.node_id {
        deterministic_failure!(ReviseContextAndTransitionError::TransitionNotApplicable(
            "transition source node does not match the current DRAFT".to_string(),
        ));
    }
    if transition.transition_effect != "ADVANCE"
        || source_node.primary_advance_transition_id != Some(transition.transition_id)
    {
        deterministic_failure!(ReviseContextAndTransitionError::TransitionNotApplicable(
            "combined command requires the current DRAFT primary ADVANCE transition".to_string(),
        ));
    }

    // ---------------------------------------------------------------
    // SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V1 (CTR-ACB-004): no ordinary
    // command may evade the successful-ADVANCE gate by calling combined
    // revise-and-transition. The selected persisted schema is resolved under
    // this Instance's exact Definition Version; ANY occurrence of the
    // reserved key at any depth — including malformed or null values — fails
    // the command closed before any write. Model3 instances are already
    // refused above (LegacyCommandNotSupported); publication likewise forbids
    // the annotation outside a model3 primary ADVANCE, so a combined-visible
    // annotated schema is drift or an old-binary artifact and must never
    // commit.
    // ---------------------------------------------------------------
    if let Some(schema) = transition.submission_schema.as_ref() {
        if crate::domain::definition::delivery::contains(
            schema, crate::domain::definition::delivery::OPT_IN,
        ) {
            deterministic_failure!(ReviseContextAndTransitionError::SubmissionValidationFailed(
                "delivery requires a separate review of the current context".into(),
            ));
        }
        if crate::domain::definition::acceptance_binding::contains_annotation_at_any_depth(schema) {
            deterministic_failure!(ReviseContextAndTransitionError::SubmissionValidationFailed(
                "combined revise-and-transition is not permitted while the bound \
                 transition schema carries the acceptance binding annotation"
                    .to_string(),
            ));
        }
    }

    let target_node = domain_result!(transition_validation::read_target_node(
        &mut tx,
        transition.target_node_id,
        instance.definition_version_id,
    )
    .await
    .map_err(ReviseContextAndTransitionError::from));

    if let Err(error) = validate_payload_size("context_payload", &command.context_payload) {
        deterministic_failure!(error);
    }
    if let Err(error) = validate_payload_size("submission_payload", &command.submission_payload) {
        deterministic_failure!(error);
    }

    let context_schema: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT context_schema FROM workflow_definition_versions WHERE definition_version_id = $1",
    )
    .bind(instance.definition_version_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| ReviseContextAndTransitionError::StorageError(error.to_string()))?;
    if let Err(error) = validate_schema(&context_schema, &command.context_payload, "context") {
        deterministic_failure!(error);
    }
    // Control-plane thinning guard (CTR-TCP-001): evaluated before schema
    // validation so the structured rejection is deterministic; only active
    // when the edge schema declares the reference-only `x-control-plane`
    // policy.
    if let Err(violation) = crate::domain::definition::control_plane::enforce_submission_policy(
        &transition.submission_schema,
        &command.submission_payload,
    ) {
        deterministic_failure!(ReviseContextAndTransitionError::SubmissionValidationFailed(
            format!("{}: {}", violation.code(), match &violation {
                crate::domain::definition::control_plane::ControlPlaneViolation::InlineBodyForbidden { field } => {
                    format!("inline body carrier key '{}' is forbidden", field)
                }
                crate::domain::definition::control_plane::ControlPlaneViolation::PayloadTooLarge { size, limit } => {
                    format!("payload is {size} bytes, over the {limit} byte bound")
                }
            })
        ));
    }
    if let Err(error) = validate_schema(
        &transition.submission_schema,
        &command.submission_payload,
        "submission",
    ) {
        deterministic_failure!(error);
    }

    let domain_id: Uuid = sqlx::query_scalar(
        "SELECT domain_id FROM workflow_instances WHERE workflow_instance_id = $1",
    )
    .bind(instance_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| ReviseContextAndTransitionError::StorageError(error.to_string()))?;
    let target_assignee = domain_result!(transition_validation::resolve_assignee(
        &mut tx,
        &target_node,
        &instance,
        domain_id,
        Some(&command.context_payload),
        false, // combined accepts only ADVANCE; never a historical RETURN bridge
    )
    .await
    .map_err(ReviseContextAndTransitionError::from));
    let target_visit_number: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(visit_number), 0) + 1 FROM workflow_node_visits \
         WHERE workflow_instance_id = $1 AND node_id = $2",
    )
    .bind(instance_id)
    .bind(target_node.node_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| ReviseContextAndTransitionError::StorageError(error.to_string()))?;

    // ---------------------------------------------------------------
    // CTR-CIR-003: canonical identity admission, inside the committing
    // transaction and before the first runtime-fact write. The combined
    // command persists BOTH a new context revision and the target visit, so
    // the set is the resolved target-visit assignee (WORKFLOW_CREATOR
    // resolutions included — an assignment fact) plus every
    // INSTANCE_INPUT_PRINCIPAL identity value carried by the NEW context
    // payload. A present-but-invalid identity value is deterministic invalid
    // input (fail with a durable failure receipt); any admission failure
    // itself rolls the whole transaction back (zero business delta).
    // ---------------------------------------------------------------
    let input_keys = admission_gate_module::required_input_principal_keys(
        &mut tx,
        instance.definition_version_id,
    )
    .await
    .map_err(|error| ReviseContextAndTransitionError::StorageError(error.to_string()))?;
    let input_principal_ids = match admission_gate_module::extract_required_input_principal_ids(
        &input_keys,
        &command.context_payload,
    ) {
        Ok(ids) => ids,
        Err(detail) => deterministic_failure!(
            ReviseContextAndTransitionError::AssigneeResolutionFailed(detail)
        ),
    };
    {
        let mut admission_principals = input_principal_ids;
        if let Some(assignee) = target_assignee {
            admission_principals.push(assignee);
        }
        admission
            .admit_on_tx(&mut tx, admission_principals)
            .await
            .map_err(ReviseContextAndTransitionError::AdmissionFailed)?;
    }

    if let Err(error) =
        super::assistance_transaction::governance_child::validate_selected_submission(
            &mut tx,
            instance_id,
            transition_id,
            Some(&command.submission_payload),
        )
        .await
    {
        match error {
            crate::domain::workflow_instance::assistance::AssistanceError::InvalidPayload(
                detail,
            ) => deterministic_failure!(
                ReviseContextAndTransitionError::SubmissionValidationFailed(detail)
            ),
            _ => {
                return Err(ReviseContextAndTransitionError::StorageError(
                    error.to_string(),
                ))
            }
        }
    }
    let terminal_event_id = Uuid::new_v4();
    let new_context_revision_id = Uuid::new_v4();
    let submission_id = Uuid::new_v4();
    let target_visit_id = Uuid::new_v4();
    let new_context_digest = digest::compute_json_digest(&command.context_payload)
        .map_err(ReviseContextAndTransitionError::StorageError)?;
    let submission_digest = digest::compute_json_digest(&command.submission_payload)
        .map_err(ReviseContextAndTransitionError::StorageError)?;
    let new_state_version = instance.workflow_state_version + 1;

    combined_helpers::insert_context_revision(
        &mut tx,
        new_context_revision_id,
        instance_id,
        current_context.revision_number + 1,
        current_context.context_revision_id,
        &command.context_payload,
        &new_context_digest,
        principal_id,
    )
    .await?;
    transition_helpers::insert_submission(
        &mut tx,
        submission_id,
        instance_id,
        instance.current_node_visit_id,
        new_context_revision_id,
        principal_id,
        transition.transition_id,
        &command.submission_payload,
    )
    .await
    .map_err(ReviseContextAndTransitionError::from)?;
    transition_helpers::insert_node_visit(
        &mut tx,
        target_visit_id,
        instance_id,
        target_node.node_id,
        target_visit_number,
        target_assignee,
        transition.transition_id,
    )
    .await
    .map_err(ReviseContextAndTransitionError::from)?;
    combined_helpers::update_instance(
        &mut tx,
        instance_id,
        new_context_revision_id,
        target_visit_id,
        new_state_version,
        instance.workflow_state_version,
        instance.current_context_revision_id,
        instance.current_node_visit_id,
    )
    .await?;
    combined_helpers::insert_event(
        &mut tx,
        terminal_event_id,
        instance_id,
        actual_command_id,
        instance.current_node_visit_id,
        target_visit_id,
        new_context_revision_id,
        submission_id,
        principal_id,
        source_node.node_id,
        target_node.node_id,
        instance.workflow_state_version,
        new_state_version,
        current_context.context_revision_id,
        &current_context.payload_digest,
        &new_context_digest,
        &transition,
        &submission_digest,
    )
    .await?;

    if target_node.node_type_enum() == NodeType::TERMINAL {
        super::assistance_transaction::governance_child::record_terminal(
            &mut tx,
            instance_id,
            terminal_event_id,
        )
        .await
        .map_err(|e| ReviseContextAndTransitionError::StorageError(e.to_string()))?;
    }
    let response_body = serde_json::json!({
        "workflowInstanceId": instance_id,
        "workflowStateVersion": new_state_version,
        "currentContextRevisionId": new_context_revision_id,
        "sourceNodeVisitId": instance.current_node_visit_id,
        "currentNodeVisitId": target_visit_id,
        "submissionId": submission_id,
        "eventSequence": new_state_version,
    });
    let response_digest = digest::compute_json_digest(&response_body)
        .map_err(ReviseContextAndTransitionError::StorageError)?;
    combined_receipt::complete_receipt(
        &mut tx,
        actual_command_id,
        200,
        &response_body,
        &response_digest,
    )
    .await?;
    // CTR-CIR-003: total admission-through-commit is bounded to 5 seconds —
    // an exhausted budget must not commit (fail closed, zero writes).
    admission
        .check_commit_budget()
        .map_err(ReviseContextAndTransitionError::AdmissionFailed)?;
    tx.commit()
        .await
        .map_err(|error| ReviseContextAndTransitionError::StorageError(error.to_string()))?;

    Ok(CombinedOutcome::Executed(CombinedResult {
        workflow_instance_id: instance_id,
        workflow_state_version: new_state_version,
        current_context_revision_id: new_context_revision_id,
        source_node_visit_id: instance.current_node_visit_id,
        current_node_visit_id: target_visit_id,
        submission_id,
        event_sequence: new_state_version,
    }))
}

fn validate_payload_size(
    field: &str,
    payload: &serde_json::Value,
) -> Result<(), ReviseContextAndTransitionError> {
    let size = serde_json::to_vec(payload)
        .map_err(|error| ReviseContextAndTransitionError::StorageError(error.to_string()))?
        .len();
    if size > 1024 * 1024 {
        Err(ReviseContextAndTransitionError::SizeLimitExceeded(format!(
            "{} exceeds 1 MiB",
            field
        )))
    } else {
        Ok(())
    }
}

fn validate_schema(
    schema: &Option<serde_json::Value>,
    payload: &serde_json::Value,
    kind: &str,
) -> Result<(), ReviseContextAndTransitionError> {
    let Some(schema) = schema else {
        return Ok(());
    };
    let validator = jsonschema::validator_for(schema).map_err(|error| match kind {
        "context" => ReviseContextAndTransitionError::ContextValidationFailed(format!(
            "context schema compilation failed: {}",
            error
        )),
        _ => ReviseContextAndTransitionError::SubmissionValidationFailed(format!(
            "submission schema compilation failed: {}",
            error
        )),
    })?;
    validator.validate(payload).map_err(|error| match kind {
        "context" => ReviseContextAndTransitionError::ContextValidationFailed(format!(
            "context payload failed schema validation: {}",
            error
        )),
        _ => ReviseContextAndTransitionError::SubmissionValidationFailed(format!(
            "submission payload failed schema validation: {}",
            error
        )),
    })
}

fn error_response_body(error: &ReviseContextAndTransitionError) -> serde_json::Value {
    match error {
        ReviseContextAndTransitionError::WorkflowStateVersionConflict { expected, actual } => {
            serde_json::json!({
                "error": error_label(error),
                "expected": expected,
                "actual": actual,
            })
        }
        ReviseContextAndTransitionError::TransitionNotApplicable(detail)
        | ReviseContextAndTransitionError::ContextValidationFailed(detail)
        | ReviseContextAndTransitionError::SubmissionValidationFailed(detail)
        | ReviseContextAndTransitionError::SizeLimitExceeded(detail)
        | ReviseContextAndTransitionError::AssigneeResolutionFailed(detail)
        | ReviseContextAndTransitionError::InternalConsistency(detail) => {
            serde_json::json!({"error": error_label(error), "detail": detail})
        }
        _ => serde_json::json!({"error": error_label(error)}),
    }
}
