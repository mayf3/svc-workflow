//! Stable error types for the Workflow Instance domain.

use std::fmt;

use crate::auth::admission::AdmissionError;

/// Top-level error type for workflow instance creation operations.
#[derive(Debug, Clone)]
pub enum CreateWorkflowInstanceError {
    /// Principal does not exist.
    PrincipalNotFound,
    /// Principal exists but is disabled.
    PrincipalDisabled,
    /// Domain does not exist.
    DomainNotFound,
    /// Domain exists but is disabled.
    DomainDisabled,
    /// Caller has no membership binding for the target domain.
    DomainMembershipRequired,
    /// Marking NON_BUSINESS_TEST requires an enabled DOMAIN_OWNER binding
    /// (SVC_WORKFLOW_WORK_EXECUTION_CLASS_V1 / CTR-WEC-002).
    NotDomainOwner,
    /// Workflow definition version not found.
    DefinitionVersionNotFound,
    /// The version is not in PUBLISHED state.
    VersionNotPublished,
    /// The definition version does not belong to the specified domain.
    CrossDomainViolation,
    /// Context payload failed schema validation.
    ContextValidationFailed(String),
    /// Request payload exceeds size limits.
    SizeLimitExceeded(String),
    /// Assignee could not be resolved (not found, disabled, or ambiguous).
    AssigneeResolutionFailed(String),
    /// Canonical identity admission rejected the command (CTR-CIR-003):
    /// the directory observation failed an acceptance predicate, the
    /// admission window was exhausted, or a directory read failed. The whole
    /// transaction rolls back — zero business delta.
    AdmissionFailed(AdmissionError),
    /// An active (non-cancelled, non-archived) instance with the same
    /// (domain_id, external_reference) already exists — enforced by the
    /// partial unique index `uq_active_external_reference_per_domain`
    /// (migration 0036). Deterministic 409 at the HTTP edge.
    DuplicateActiveExternalReference,
    /// T69 (WF-GS-02, owner-frozen semantics): COMMIT exceeded the remaining
    /// admission-through-commit budget — the server-side outcome is
    /// UNCERTAIN. Fails closed as outcome-unknown; never claimed as success,
    /// never blindly retried.
    CommitOutcomeUnknown { budget_ms: u64 },
    /// Idempotency key conflict: same key, different request hash.
    IdempotencyConflict {
        original_command_id: uuid::Uuid,
        original_request_hash: String,
    },
    /// A previous request with this idempotency key is still processing.
    CommandStillProcessing,
    /// Internal consistency error (defensive check failed).
    InternalConsistency(String),
    /// Generic storage or infrastructure error.
    StorageError(String),
}

impl fmt::Display for CreateWorkflowInstanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PrincipalNotFound => write!(f, "principal not found"),
            Self::PrincipalDisabled => write!(f, "principal is disabled"),
            Self::DomainNotFound => write!(f, "domain not found"),
            Self::DomainDisabled => write!(f, "domain is disabled"),
            Self::DomainMembershipRequired => {
                write!(f, "caller must have an active domain membership binding")
            }
            Self::NotDomainOwner => {
                write!(f, "marking NON_BUSINESS_TEST requires an enabled domain owner")
            }
            Self::CommitOutcomeUnknown { budget_ms } => write!(
                f,
                "commit exceeded the remaining admission-through-commit budget ({budget_ms} ms); server-side outcome uncertain"
            ),
            Self::DefinitionVersionNotFound => write!(f, "definition version not found"),
            Self::DuplicateActiveExternalReference => {
                write!(f, "duplicate active external_reference in domain")
            }
            Self::VersionNotPublished => write!(f, "definition version is not PUBLISHED"),
            Self::CrossDomainViolation => {
                write!(
                    f,
                    "definition version does not belong to the specified domain"
                )
            }
            Self::ContextValidationFailed(detail) => {
                write!(f, "context validation failed: {}", detail)
            }
            Self::SizeLimitExceeded(detail) => write!(f, "size limit exceeded: {}", detail),
            Self::AssigneeResolutionFailed(detail) => {
                write!(f, "assignee resolution failed: {}", detail)
            }
            Self::AdmissionFailed(error) => {
                write!(f, "admission failed: {}", error.sanitized_code())
            }
            Self::IdempotencyConflict {
                original_command_id,
                original_request_hash,
            } => {
                write!(
                    f,
                    "idempotency conflict: original command_id={}, request_hash={}",
                    original_command_id, original_request_hash
                )
            }
            Self::CommandStillProcessing => {
                write!(f, "command with this idempotency key is still processing")
            }
            Self::InternalConsistency(detail) => {
                write!(f, "internal consistency error: {}", detail)
            }
            Self::StorageError(detail) => write!(f, "storage error: {}", detail),
        }
    }
}

impl std::error::Error for CreateWorkflowInstanceError {}

/// Error type for workflow context revision operations.
#[derive(Debug, Clone)]
pub enum ReviseWorkflowContextError {
    /// Principal does not exist.
    PrincipalNotFound,
    /// Principal exists but is disabled.
    PrincipalDisabled,
    /// Workflow instance not found.
    InstanceNotFound,
    /// Current node visit not found for the instance.
    CurrentVisitNotFound,
    /// Current node is not of type DRAFT.
    CurrentNodeNotDraft,
    /// Definition version is REVOKED (blocks normal commands).
    DefinitionVersionRevoked,
    /// Definition version is DRAFT (defensive — instance should not reference it).
    DefinitionVersionDraft,
    /// VISIT_ACTIVATION_V1: legacy-only command on a new-model instance
    /// (deterministic 422, CTR-VAI-012).
    LegacyCommandNotSupported,
    /// Expected workflow state version does not match current.
    WorkflowStateVersionConflict { expected: i32, actual: i32 },
    /// Context payload failed schema validation.
    ContextValidationFailed(String),
    /// Request payload exceeds size limits.
    SizeLimitExceeded(String),
    /// Canonical identity admission rejected the command (CTR-CIR-003).
    /// The whole transaction rolls back — zero business delta.
    AdmissionFailed(AdmissionError),
    /// Internal consistency error (defensive check failed).
    InternalConsistency(String),
    /// Idempotency key conflict: same key, different request hash.
    IdempotencyConflict {
        original_command_id: uuid::Uuid,
        original_request_hash: String,
    },
    /// A previous request with this idempotency key is still processing.
    CommandStillProcessing,
    /// Generic storage or infrastructure error.
    StorageError(String),
}

impl fmt::Display for ReviseWorkflowContextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PrincipalNotFound => write!(f, "principal not found"),
            Self::PrincipalDisabled => write!(f, "principal is disabled"),
            Self::InstanceNotFound => write!(f, "workflow instance not found"),
            Self::CurrentVisitNotFound => write!(f, "current node visit not found"),
            Self::CurrentNodeNotDraft => write!(f, "current node is not DRAFT"),
            Self::DefinitionVersionRevoked => write!(f, "definition version is REVOKED"),
            Self::DefinitionVersionDraft => write!(f, "definition version is DRAFT"),
            Self::LegacyCommandNotSupported => {
                write!(
                    f,
                    "legacy-only command is not defined for VISIT_ACTIVATION_V1 instances"
                )
            }
            Self::WorkflowStateVersionConflict { expected, actual } => {
                write!(
                    f,
                    "workflow state version conflict: expected={}, actual={}",
                    expected, actual
                )
            }
            Self::ContextValidationFailed(detail) => {
                write!(f, "context validation failed: {}", detail)
            }
            Self::SizeLimitExceeded(detail) => write!(f, "size limit exceeded: {}", detail),
            Self::AdmissionFailed(error) => {
                write!(f, "admission failed: {}", error.sanitized_code())
            }
            Self::InternalConsistency(detail) => {
                write!(f, "internal consistency error: {}", detail)
            }
            Self::IdempotencyConflict {
                original_command_id,
                original_request_hash,
            } => {
                write!(
                    f,
                    "idempotency conflict: original command_id={}, request_hash={}",
                    original_command_id, original_request_hash
                )
            }
            Self::CommandStillProcessing => {
                write!(f, "command with this idempotency key is still processing")
            }
            Self::StorageError(detail) => write!(f, "storage error: {}", detail),
        }
    }
}

impl std::error::Error for ReviseWorkflowContextError {}

/// Error type for workflow instance cancellation operations.
#[derive(Debug, Clone)]
pub enum CancelWorkflowInstanceError {
    /// Principal does not exist.
    PrincipalNotFound,
    /// Principal exists but is disabled.
    PrincipalDisabled,
    /// Workflow instance not found.
    InstanceNotFound,
    /// Current node visit not found for the instance.
    CurrentVisitNotFound,
    /// Caller is not the domain owner.
    NotDomainOwner,
    /// Instance source node is TERMINAL (already terminal — nothing to cancel).
    SourceNodeTerminal,
    /// Instance is already cancelled.
    AlreadyCancelled,
    /// Instance is archived (cannot cancel an archived instance).
    InstanceArchived,
    /// Expected workflow state version does not match current.
    WorkflowStateVersionConflict { expected: i32, actual: i32 },
    /// Reason is invalid.
    InvalidReason(String),
    /// Internal consistency error (defensive check failed).
    InternalConsistency(String),
    /// Idempotency key conflict.
    IdempotencyConflict {
        original_command_id: uuid::Uuid,
        original_request_hash: String,
    },
    /// A previous request with this idempotency key is still processing.
    CommandStillProcessing,
    /// Generic storage or infrastructure error.
    StorageError(String),
}

impl std::fmt::Display for CancelWorkflowInstanceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PrincipalNotFound => write!(f, "principal not found"),
            Self::PrincipalDisabled => write!(f, "principal is disabled"),
            Self::InstanceNotFound => write!(f, "workflow instance not found"),
            Self::CurrentVisitNotFound => write!(f, "current node visit not found"),
            Self::NotDomainOwner => write!(f, "caller is not a domain owner"),
            Self::SourceNodeTerminal => write!(f, "instance source node is TERMINAL"),
            Self::AlreadyCancelled => write!(f, "instance is already cancelled"),
            Self::InstanceArchived => write!(f, "instance is archived"),
            Self::WorkflowStateVersionConflict { expected, actual } => {
                write!(
                    f,
                    "workflow state version conflict: expected={}, actual={}",
                    expected, actual
                )
            }
            Self::InvalidReason(detail) => write!(f, "invalid reason: {}", detail),
            Self::InternalConsistency(detail) => {
                write!(f, "internal consistency error: {}", detail)
            }
            Self::IdempotencyConflict {
                original_command_id,
                original_request_hash,
            } => {
                write!(
                    f,
                    "idempotency conflict: original command_id={}, request_hash={}",
                    original_command_id, original_request_hash
                )
            }
            Self::CommandStillProcessing => {
                write!(f, "command with this idempotency key is still processing")
            }
            Self::StorageError(detail) => write!(f, "storage error: {}", detail),
        }
    }
}

impl std::error::Error for CancelWorkflowInstanceError {}

/// Error type for workflow instance archive operations.
#[derive(Debug, Clone)]
pub enum ArchiveWorkflowInstanceError {
    /// Principal does not exist.
    PrincipalNotFound,
    /// Principal exists but is disabled.
    PrincipalDisabled,
    /// Workflow instance not found.
    InstanceNotFound,
    /// Caller is not the domain owner.
    NotDomainOwner,
    /// Instance is not in a terminal state (must be completed, cancelled, or failed).
    InstanceNotTerminal,
    /// Instance is already archived (archive is a one-shot lifecycle change).
    AlreadyArchived,
    /// VISIT_ACTIVATION_V1: the current work is still active, so the
    /// instance must not be archived (deterministic fail-closed).
    ActiveActivationExists,
    /// Expected workflow state version does not match current.
    WorkflowStateVersionConflict { expected: i32, actual: i32 },
    /// Reason is invalid.
    InvalidReason(String),
    /// Internal consistency error (defensive check failed).
    InternalConsistency(String),
    /// Idempotency key conflict.
    IdempotencyConflict {
        original_command_id: uuid::Uuid,
        original_request_hash: String,
    },
    /// A previous request with this idempotency key is still processing.
    CommandStillProcessing,
    /// Generic storage or infrastructure error.
    StorageError(String),
}

impl std::fmt::Display for ArchiveWorkflowInstanceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PrincipalNotFound => write!(f, "principal not found"),
            Self::PrincipalDisabled => write!(f, "principal is disabled"),
            Self::InstanceNotFound => write!(f, "workflow instance not found"),
            Self::NotDomainOwner => write!(f, "caller is not a domain owner"),
            Self::InstanceNotTerminal => write!(f, "instance is not in a terminal state"),
            Self::AlreadyArchived => write!(f, "instance is already archived"),
            Self::ActiveActivationExists => {
                write!(
                    f,
                    "instance has an active canonical activation and cannot be archived"
                )
            }
            Self::WorkflowStateVersionConflict { expected, actual } => {
                write!(
                    f,
                    "workflow state version conflict: expected={}, actual={}",
                    expected, actual
                )
            }
            Self::InvalidReason(detail) => write!(f, "invalid reason: {}", detail),
            Self::InternalConsistency(detail) => {
                write!(f, "internal consistency error: {}", detail)
            }
            Self::IdempotencyConflict {
                original_command_id,
                original_request_hash,
            } => {
                write!(
                    f,
                    "idempotency conflict: original command_id={}, request_hash={}",
                    original_command_id, original_request_hash
                )
            }
            Self::CommandStillProcessing => {
                write!(f, "command with this idempotency key is still processing")
            }
            Self::StorageError(detail) => write!(f, "storage error: {}", detail),
        }
    }
}

impl std::error::Error for ArchiveWorkflowInstanceError {}

/// Map a ReviseWorkflowContextError to an HTTP-style status code.
pub fn revise_error_code(err: &ReviseWorkflowContextError) -> i32 {
    match err {
        ReviseWorkflowContextError::PrincipalNotFound => 404,
        ReviseWorkflowContextError::PrincipalDisabled => 403,
        ReviseWorkflowContextError::InstanceNotFound => 404,
        ReviseWorkflowContextError::CurrentVisitNotFound => 404,
        ReviseWorkflowContextError::CurrentNodeNotDraft => 409,
        ReviseWorkflowContextError::DefinitionVersionRevoked => 409,
        ReviseWorkflowContextError::DefinitionVersionDraft => 500,
        ReviseWorkflowContextError::LegacyCommandNotSupported => 422,
        ReviseWorkflowContextError::WorkflowStateVersionConflict { .. } => 409,
        ReviseWorkflowContextError::ContextValidationFailed(_) => 422,
        ReviseWorkflowContextError::SizeLimitExceeded(_) => 413,
        ReviseWorkflowContextError::AdmissionFailed(error) => error.sanitized_status(),
        ReviseWorkflowContextError::InternalConsistency(_) => 500,
        ReviseWorkflowContextError::IdempotencyConflict { .. } => 409,
        ReviseWorkflowContextError::CommandStillProcessing => 425,
        ReviseWorkflowContextError::StorageError(_) => 500,
    }
}

/// Error type for workflow transition execution operations.
#[derive(Debug, Clone)]
pub enum ExecuteWorkflowTransitionError {
    /// Principal does not exist.
    PrincipalNotFound,
    /// Principal exists but is disabled.
    PrincipalDisabled,
    /// Workflow instance not found.
    InstanceNotFound,
    /// Current node visit not found for the instance.
    CurrentVisitNotFound,
    /// Caller is not the current node visit's assignee.
    PrincipalNotAssignee,
    /// Current visit has an unresolved assistance case.
    AssistanceOpen,
    /// Current source node is TERMINAL (cannot transition from a terminal node).
    SourceNodeTerminal,
    /// Definition version is REVOKED (blocks normal commands).
    DefinitionVersionRevoked,
    /// Definition version is DRAFT (defensive — instance should not reference it).
    DefinitionVersionDraft,
    /// Definition version is DEPRECATED (allowed for existing instances).
    DefinitionVersionDeprecated,
    /// Expected workflow state version does not match current.
    WorkflowStateVersionConflict {
        expected: i32,
        actual: i32,
    },
    /// The requested transition definition was not found or is not applicable.
    TransitionNotApplicable(String),
    /// Submission is required but none was provided.
    SubmissionRequired,
    /// Submission payload failed schema validation.
    SubmissionValidationFailed(String),
    /// Control-plane guard (CTR-TCP-001): the transition schema declares
    /// reference-only mode and the payload carries an inline body carrier key.
    ControlPlaneInlineBodyForbidden {
        field: String,
    },
    /// Control-plane guard (CTR-TCP-001): the transition schema declares
    /// reference-only mode and the payload serialization exceeds the bound.
    ControlPlanePayloadTooLarge {
        size: usize,
        limit: u32,
    },
    InvalidInput(String),
    ContextValidationFailed(String),
    /// Submission payload exceeds size limits.
    SizeLimitExceeded(String),
    /// RETURN submission references are invalid (cross-instance or not found).
    InvalidReturnReferences(String),
    /// WORKFLOW_EXECUTION_CONTROL_V1 (CTR-SWEC-005): the RETURN edge has hit
    /// the configured maxReturnsPerEdge. REQUIRE_HUMAN semantics: the loop is
    /// blocked; the escalation case was created when the limit was reached.
    ReturnPolicyExhausted {
        limit: i32,
    },
    /// Assignee could not be resolved for target node.
    AssigneeResolutionFailed(String),
    /// Canonical identity admission rejected the command (CTR-CIR-003).
    /// The whole transaction rolls back — zero business delta.
    AdmissionFailed(AdmissionError),
    /// Internal consistency error (defensive check failed).
    InternalConsistency(String),
    /// Idempotency key conflict: same key, different request hash.
    IdempotencyConflict {
        original_command_id: uuid::Uuid,
        original_request_hash: String,
    },
    /// A previous request with this idempotency key is still processing.
    CommandStillProcessing,
    /// Generic storage or infrastructure error.
    StorageError(String),
}

impl fmt::Display for ExecuteWorkflowTransitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PrincipalNotFound => write!(f, "principal not found"),
            Self::PrincipalDisabled => write!(f, "principal is disabled"),
            Self::InstanceNotFound => write!(f, "workflow instance not found"),
            Self::CurrentVisitNotFound => write!(f, "current node visit not found"),
            Self::PrincipalNotAssignee => write!(f, "caller is not the current assignee"),
            Self::AssistanceOpen => write!(f, "current visit has an open assistance case"),
            Self::ReturnPolicyExhausted { limit } => {
                write!(
                    f,
                    "RETURN policy limit reached ({limit} returns per edge) — human required"
                )
            }
            Self::SourceNodeTerminal => write!(f, "cannot transition from a terminal node"),
            Self::DefinitionVersionRevoked => write!(f, "definition version is REVOKED"),
            Self::DefinitionVersionDraft => write!(f, "definition version is DRAFT"),
            Self::DefinitionVersionDeprecated => write!(f, "definition version is DEPRECATED"),
            Self::WorkflowStateVersionConflict { expected, actual } => {
                write!(
                    f,
                    "workflow state version conflict: expected={}, actual={}",
                    expected, actual
                )
            }
            Self::TransitionNotApplicable(detail) => {
                write!(f, "transition not applicable: {}", detail)
            }
            Self::InvalidInput(detail) => write!(f, "invalid input: {detail}"),
            Self::ContextValidationFailed(detail) => {
                write!(f, "context validation failed: {detail}")
            }
            Self::SubmissionRequired => write!(f, "submission is required for this transition"),
            Self::SubmissionValidationFailed(detail) => {
                write!(f, "submission validation failed: {}", detail)
            }
            Self::ControlPlaneInlineBodyForbidden { field } => {
                write!(
                    f,
                    "control-plane policy forbids inline body carrier key '{}'",
                    field
                )
            }
            Self::ControlPlanePayloadTooLarge { size, limit } => {
                write!(
                    f,
                    "control-plane payload is {} bytes, over the {} byte bound",
                    size, limit
                )
            }
            Self::SizeLimitExceeded(detail) => write!(f, "size limit exceeded: {}", detail),
            Self::InvalidReturnReferences(detail) => {
                write!(f, "invalid RETURN references: {}", detail)
            }
            Self::AssigneeResolutionFailed(detail) => {
                write!(f, "assignee resolution failed: {}", detail)
            }
            Self::AdmissionFailed(error) => {
                write!(f, "admission failed: {}", error.sanitized_code())
            }
            Self::InternalConsistency(detail) => {
                write!(f, "internal consistency error: {}", detail)
            }
            Self::IdempotencyConflict {
                original_command_id,
                original_request_hash,
            } => {
                write!(
                    f,
                    "idempotency conflict: original command_id={}, request_hash={}",
                    original_command_id, original_request_hash
                )
            }
            Self::CommandStillProcessing => {
                write!(f, "command with this idempotency key is still processing")
            }
            Self::StorageError(detail) => write!(f, "storage error: {}", detail),
        }
    }
}

impl std::error::Error for ExecuteWorkflowTransitionError {}

/// Map an ExecuteWorkflowTransitionError to an HTTP-style status code.
pub fn transition_error_code(err: &ExecuteWorkflowTransitionError) -> i32 {
    match err {
        ExecuteWorkflowTransitionError::PrincipalNotFound => 404,
        ExecuteWorkflowTransitionError::PrincipalDisabled => 403,
        ExecuteWorkflowTransitionError::InstanceNotFound => 404,
        ExecuteWorkflowTransitionError::CurrentVisitNotFound => 404,
        ExecuteWorkflowTransitionError::PrincipalNotAssignee => 403,
        ExecuteWorkflowTransitionError::AssistanceOpen => 409,
        ExecuteWorkflowTransitionError::SourceNodeTerminal => 409,
        ExecuteWorkflowTransitionError::DefinitionVersionRevoked => 409,
        ExecuteWorkflowTransitionError::DefinitionVersionDraft => 500,
        ExecuteWorkflowTransitionError::DefinitionVersionDeprecated => 200, // allowed
        ExecuteWorkflowTransitionError::WorkflowStateVersionConflict { .. } => 409,
        ExecuteWorkflowTransitionError::TransitionNotApplicable(_) => 409,
        ExecuteWorkflowTransitionError::InvalidInput(_)
        | ExecuteWorkflowTransitionError::ContextValidationFailed(_) => 422,
        ExecuteWorkflowTransitionError::SubmissionRequired => 422,
        ExecuteWorkflowTransitionError::SubmissionValidationFailed(_) => 422,
        ExecuteWorkflowTransitionError::ControlPlaneInlineBodyForbidden { .. } => 422,
        ExecuteWorkflowTransitionError::ControlPlanePayloadTooLarge { .. } => 422,
        ExecuteWorkflowTransitionError::SizeLimitExceeded(_) => 413,
        ExecuteWorkflowTransitionError::InvalidReturnReferences(_) => 422,
        ExecuteWorkflowTransitionError::ReturnPolicyExhausted { .. } => 409,
        ExecuteWorkflowTransitionError::AssigneeResolutionFailed(_) => 422,
        ExecuteWorkflowTransitionError::AdmissionFailed(error) => error.sanitized_status(),
        ExecuteWorkflowTransitionError::InternalConsistency(_) => 500,
        ExecuteWorkflowTransitionError::IdempotencyConflict { .. } => 409,
        ExecuteWorkflowTransitionError::CommandStillProcessing => 425,
        ExecuteWorkflowTransitionError::StorageError(_) => 500,
    }
}

/// Map an ExecuteWorkflowTransitionError to a stable string label.
pub fn transition_error_label(err: &ExecuteWorkflowTransitionError) -> &'static str {
    match err {
        ExecuteWorkflowTransitionError::PrincipalNotFound => "principal_not_found",
        ExecuteWorkflowTransitionError::PrincipalDisabled => "principal_disabled",
        ExecuteWorkflowTransitionError::InstanceNotFound => "instance_not_found",
        ExecuteWorkflowTransitionError::CurrentVisitNotFound => "current_visit_not_found",
        ExecuteWorkflowTransitionError::PrincipalNotAssignee => "principal_not_assignee",
        ExecuteWorkflowTransitionError::AssistanceOpen => "assistance_open",
        ExecuteWorkflowTransitionError::SourceNodeTerminal => "source_node_terminal",
        ExecuteWorkflowTransitionError::DefinitionVersionRevoked => "definition_version_revoked",
        ExecuteWorkflowTransitionError::DefinitionVersionDraft => "definition_version_draft",
        ExecuteWorkflowTransitionError::DefinitionVersionDeprecated => {
            "definition_version_deprecated"
        }
        ExecuteWorkflowTransitionError::WorkflowStateVersionConflict { .. } => {
            "workflow_state_version_conflict"
        }
        ExecuteWorkflowTransitionError::TransitionNotApplicable(_) => "transition_not_applicable",
        ExecuteWorkflowTransitionError::InvalidInput(_) => "invalid_input",
        ExecuteWorkflowTransitionError::ContextValidationFailed(_) => "context_validation_failed",
        ExecuteWorkflowTransitionError::SubmissionRequired => "submission_required",
        ExecuteWorkflowTransitionError::SubmissionValidationFailed(_) => {
            "submission_validation_failed"
        }
        ExecuteWorkflowTransitionError::ControlPlaneInlineBodyForbidden { .. } => {
            "inline_body_forbidden"
        }
        ExecuteWorkflowTransitionError::ControlPlanePayloadTooLarge { .. } => {
            "control_plane_payload_too_large"
        }
        ExecuteWorkflowTransitionError::SizeLimitExceeded(_) => "size_limit_exceeded",
        ExecuteWorkflowTransitionError::InvalidReturnReferences(_) => "invalid_return_references",
        ExecuteWorkflowTransitionError::ReturnPolicyExhausted { .. } => "return_policy_exhausted",
        ExecuteWorkflowTransitionError::AssigneeResolutionFailed(_) => "assignee_resolution_failed",
        ExecuteWorkflowTransitionError::AdmissionFailed(error) => error.sanitized_code(),
        ExecuteWorkflowTransitionError::InternalConsistency(_) => "internal_consistency_error",
        ExecuteWorkflowTransitionError::IdempotencyConflict { .. } => "idempotency_conflict",
        ExecuteWorkflowTransitionError::CommandStillProcessing => "command_still_processing",
        ExecuteWorkflowTransitionError::StorageError(_) => "storage_error",
    }
}

/// Map a ReviseWorkflowContextError to a stable string label.
pub fn revise_error_label(err: &ReviseWorkflowContextError) -> &'static str {
    match err {
        ReviseWorkflowContextError::PrincipalNotFound => "principal_not_found",
        ReviseWorkflowContextError::PrincipalDisabled => "principal_disabled",
        ReviseWorkflowContextError::InstanceNotFound => "instance_not_found",
        ReviseWorkflowContextError::CurrentVisitNotFound => "current_visit_not_found",
        ReviseWorkflowContextError::CurrentNodeNotDraft => "current_node_not_draft",
        ReviseWorkflowContextError::DefinitionVersionRevoked => "definition_version_revoked",
        ReviseWorkflowContextError::DefinitionVersionDraft => "definition_version_draft",
        ReviseWorkflowContextError::WorkflowStateVersionConflict { .. } => {
            "workflow_state_version_conflict"
        }
        ReviseWorkflowContextError::ContextValidationFailed(_) => "context_validation_failed",
        ReviseWorkflowContextError::SizeLimitExceeded(_) => "size_limit_exceeded",
        ReviseWorkflowContextError::AdmissionFailed(error) => error.sanitized_code(),
        ReviseWorkflowContextError::LegacyCommandNotSupported => {
            "legacy_command_not_supported_for_semantic_model"
        }
        ReviseWorkflowContextError::InternalConsistency(_) => "internal_consistency_error",
        ReviseWorkflowContextError::IdempotencyConflict { .. } => "idempotency_conflict",
        ReviseWorkflowContextError::CommandStillProcessing => "command_still_processing",
        ReviseWorkflowContextError::StorageError(_) => "storage_error",
    }
}

// ---------------------------------------------------------------------------
// VISIT_ACTIVATION_V1 (SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V1)
// ---------------------------------------------------------------------------

/// Errors for the WAKE_DISPATCH_INTENT command.
#[derive(Debug)]
pub enum WakeDispatchIntentError {
    /// Principal does not exist.
    PrincipalNotFound,
    /// Principal exists but is disabled.
    PrincipalDisabled,
    /// Workflow instance not found.
    InstanceNotFound,
    /// The (instance, nodeVisitId) pair carries no DISPATCH_INTENT
    /// activation (either unknown visit, or a HUMAN_WORK_ITEM visit).
    DispatchIntentNotFound,
    /// Caller holds no enabled GLOBAL_SCHEDULER_READ binding.
    SchedulerReadRoleRequired,
    /// Client-supplied wake cause is invalid.
    InvalidCause(String),
    /// Idempotency key conflict.
    IdempotencyConflict {
        original_command_id: uuid::Uuid,
        original_request_hash: String,
    },
    /// A previous request with this idempotency key is still processing.
    CommandStillProcessing,
    /// Internal consistency error (defensive check failed).
    InternalConsistency(String),
    /// Generic storage or infrastructure error.
    StorageError(String),
}

impl std::fmt::Display for WakeDispatchIntentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PrincipalNotFound => write!(f, "principal not found"),
            Self::PrincipalDisabled => write!(f, "principal is disabled"),
            Self::InstanceNotFound => write!(f, "workflow instance not found"),
            Self::DispatchIntentNotFound => {
                write!(
                    f,
                    "no DISPATCH_INTENT activation for the given instance and node visit"
                )
            }
            Self::SchedulerReadRoleRequired => {
                write!(f, "caller must hold the GLOBAL_SCHEDULER_READ role")
            }
            Self::InvalidCause(detail) => write!(f, "invalid wake cause: {}", detail),
            Self::IdempotencyConflict {
                original_command_id,
                original_request_hash,
            } => write!(
                f,
                "idempotency key conflict: original_command_id={}, original_request_hash={}",
                original_command_id, original_request_hash
            ),
            Self::CommandStillProcessing => write!(f, "command is still processing"),
            Self::InternalConsistency(detail) => {
                write!(f, "internal consistency error: {}", detail)
            }
            Self::StorageError(detail) => write!(f, "storage error: {}", detail),
        }
    }
}

impl std::error::Error for WakeDispatchIntentError {}
