//! Strict transport DTOs for the internal API.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::application::workflow_instance::create::CreateWorkflowInstanceResult;
use crate::application::workflow_instance::execute_transition::ExecuteWorkflowTransitionResult;
use crate::application::workflow_instance::query_types::{
    WorkflowEventItem, WorkflowInstanceDetail,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateWorkflowInstanceRequest {
    pub domain_id: Uuid,
    pub definition_version_id: Uuid,
    pub execution_class: Option<String>,
    pub external_reference: Option<String>,
    pub external_url: Option<String>,
    pub metadata: serde_json::Value,
    pub context_payload: serde_json::Value,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowInstanceResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admission_observation: Option<serde_json::Value>,
    pub workflow_instance_id: Uuid,
    pub workflow_state_version: i32,
    pub current_context_revision_id: Uuid,
    pub current_node_visit_id: Uuid,
    pub event_sequence: i32,
}

impl From<CreateWorkflowInstanceResult> for CreateWorkflowInstanceResponse {
    fn from(value: CreateWorkflowInstanceResult) -> Self {
        Self {
            admission_observation: value.admission_observation,
            workflow_instance_id: value.workflow_instance_id,
            workflow_state_version: value.workflow_state_version,
            current_context_revision_id: value.current_context_revision_id,
            current_node_visit_id: value.current_node_visit_id,
            event_sequence: value.event_sequence,
        }
    }
}

fn present_context_payload<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<serde_json::Value>, D::Error> {
    serde::Deserialize::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecuteWorkflowTransitionRequest {
    #[serde(default, deserialize_with = "present_context_payload")]
    pub context_payload: Option<serde_json::Value>,
    pub transition_definition_id: Uuid,
    pub expected_workflow_state_version: i32,
    pub submission_payload: Option<serde_json::Value>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteWorkflowTransitionResponse {
    pub workflow_instance_id: Uuid,
    pub workflow_state_version: i32,
    pub current_context_revision_id: Uuid,
    pub source_node_visit_id: Uuid,
    pub current_node_visit_id: Uuid,
    pub submission_id: Option<Uuid>,
    pub event_sequence: i32,
    /// WORKFLOW_EXECUTION_CONTROL_V1: present when this transition was the
    /// limit-reaching RETURN and escalated its target visit to
    /// HUMAN_REQUIRED (CTR-SWEC-005).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub return_policy_escalation: Option<ReturnPolicyEscalation>,
}

/// POST /internal/v1/workflow-instances/{id}/execution-escalations response
/// (CTR-SWEC-004). `escalated=false` means an open case already existed
/// (idempotent replay of the same visit).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionEscalationResponse {
    pub escalated: bool,
    pub assistance_case_id: Uuid,
    pub owner_principal_id: Option<Uuid>,
    pub workflow_state_version: i32,
    pub event_sequence: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnerAssistanceResumeEvidenceEnvelope {
    pub evidence: Option<OwnerAssistanceResumeEvidenceDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnerAssistanceResumeEvidenceDto {
    pub dispatch_intent_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub owner_principal_id: Uuid,
    pub activation_state: OwnerAssistanceActivationState,
    pub workflow_state_version: i32,
    pub assistance_case_id: Uuid,
    pub request_event_sequence: i32,
    pub resolution_event_sequence: i32,
    pub requester_principal_id: Uuid,
    pub resolver_principal_id: Uuid,
    pub ingress: OwnerAssistanceIngress,
    pub reason: Option<OwnerAssistancePolicyReason>,
    pub last_attempt_id: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OwnerAssistanceActivationState {
    Active,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnerAssistanceIngress {
    Assignee,
    ExecutionPolicy,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OwnerAssistancePolicyReason {
    AttemptsExhausted,
    StaleLoopExhausted,
}

impl TryFrom<
    crate::store::postgres::workflow_instance_repository::query_owner_assistance_resume_evidence::OwnerAssistanceResumeEvidence,
> for OwnerAssistanceResumeEvidenceDto {
    type Error = ();

    fn try_from(
        value: crate::store::postgres::workflow_instance_repository::query_owner_assistance_resume_evidence::OwnerAssistanceResumeEvidence,
    ) -> Result<Self, Self::Error> {
        let ingress = match value.ingress.as_str() {
            "assignee" => OwnerAssistanceIngress::Assignee,
            "execution_policy" => OwnerAssistanceIngress::ExecutionPolicy,
            _ => return Err(()),
        };
        let reason = value
            .reason
            .as_deref()
            .map(|reason| match reason {
                "ATTEMPTS_EXHAUSTED" => Ok(OwnerAssistancePolicyReason::AttemptsExhausted),
                "STALE_LOOP_EXHAUSTED" => Ok(OwnerAssistancePolicyReason::StaleLoopExhausted),
                _ => Err(()),
            })
            .transpose()?;
        let (reason, last_attempt_id) = match ingress {
            OwnerAssistanceIngress::Assignee => {
                if reason.is_some() || value.last_attempt_id.is_some() {
                    return Err(());
                }
                (None, None)
            }
            OwnerAssistanceIngress::ExecutionPolicy => {
                let reason = reason.ok_or(())?;
                let attempt_id = value.last_attempt_id.filter(|id| !id.is_empty()).ok_or(())?;
                (Some(reason), Some(attempt_id))
            }
        };
        if value.activation_state != "ACTIVE" {
            return Err(());
        }

        Ok(Self {
            dispatch_intent_id: value.dispatch_intent_id,
            workflow_instance_id: value.workflow_instance_id,
            node_visit_id: value.node_visit_id,
            owner_principal_id: value.owner_principal_id,
            activation_state: OwnerAssistanceActivationState::Active,
            workflow_state_version: value.workflow_state_version,
            assistance_case_id: value.assistance_case_id,
            request_event_sequence: value.request_event_sequence,
            resolution_event_sequence: value.resolution_event_sequence,
            requester_principal_id: value.requester_principal_id,
            resolver_principal_id: value.resolver_principal_id,
            ingress,
            reason,
            last_attempt_id,
        })
    }
}

/// The escalation attached to a limit-reaching RETURN (CTR-SWEC-005).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReturnPolicyEscalation {
    pub assistance_case_id: Uuid,
    pub reason: &'static str,
}

impl From<ExecuteWorkflowTransitionResult> for ExecuteWorkflowTransitionResponse {
    fn from(value: ExecuteWorkflowTransitionResult) -> Self {
        Self {
            workflow_instance_id: value.workflow_instance_id,
            workflow_state_version: value.workflow_state_version,
            current_context_revision_id: value.current_context_revision_id,
            source_node_visit_id: value.source_node_visit_id,
            current_node_visit_id: value.current_node_visit_id,
            submission_id: value.submission_id,
            event_sequence: value.event_sequence,
            return_policy_escalation: value.assistance_case_id.map(|assistance_case_id| {
                ReturnPolicyEscalation {
                    assistance_case_id,
                    reason: "RETURN_POLICY_EXHAUSTED",
                }
            }),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TimelineQuery {
    pub after: Option<i32>,
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorklistQuery {
    pub before_created_at: Option<String>,
    pub before_id: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmissionHistoryQuery {
    pub after_created_at: Option<String>,
    pub after_id: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DomainInstanceQuery {
    pub domain_id: Uuid,
    pub before_created_at: Option<String>,
    pub before_id: Option<String>,
    pub limit: Option<u32>,
    pub definition_key: Option<String>,
    /// One of `active`, `terminal`, `all`. Invalid values produce a 422
    /// at the handler layer.
    pub lifecycle: Option<String>,
    pub current_node_key: Option<String>,
    pub assignee_principal_id: Option<Uuid>,
    /// One of `active`, `cancelled`, `archived`, `all`. Invalid values
    /// produce a 422 at the handler layer.
    pub status: Option<String>,
}

/// Query DTO for the global (cross-domain) instance list. Same filters as
/// `DomainInstanceQuery` minus `domainId` — the caller's coordinator role
/// replaces the domain scope.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GlobalInstanceQuery {
    pub before_created_at: Option<String>,
    pub before_id: Option<String>,
    pub limit: Option<u32>,
    pub definition_key: Option<String>,
    /// One of `active`, `terminal`, `all`. Invalid values produce a 422
    /// at the handler layer.
    pub lifecycle: Option<String>,
    pub current_node_key: Option<String>,
    pub assignee_principal_id: Option<Uuid>,
    /// One of `active`, `cancelled`, `archived`, `all`. Invalid values
    /// produce a 422 at the handler layer.
    pub status: Option<String>,
    /// Canonical current Visit assignee Principal type. Only exact
    /// `HUMAN` and `AGENT` values are accepted.
    pub current_executor_type: Option<String>,
}

pub(crate) fn parse_current_executor_type_param(
    current_executor_type: &Option<String>,
) -> Result<
    Option<crate::application::workflow_instance::query_types::CurrentExecutorType>,
    (&'static str, &'static str),
> {
    use crate::application::workflow_instance::query_types::CurrentExecutorType;

    match current_executor_type.as_deref() {
        None => Ok(None),
        Some("HUMAN") => Ok(Some(CurrentExecutorType::Human)),
        Some("AGENT") => Ok(Some(CurrentExecutorType::Agent)),
        Some(_) => Err((
            "invalid_current_executor_type",
            "currentExecutorType must be 'HUMAN' or 'AGENT'",
        )),
    }
}

/// Validate and convert a lifecycle string to the strong type.
/// Returns an error code + message tuple for invalid values.
pub(crate) fn parse_lifecycle_param(
    lifecycle: &Option<String>,
) -> Result<
    Option<crate::application::workflow_instance::query_types::LifecycleFilter>,
    (&'static str, &'static str),
> {
    match lifecycle.as_deref() {
        None => Ok(None),
        Some("active") => Ok(Some(
            crate::application::workflow_instance::query_types::LifecycleFilter::Active,
        )),
        Some("terminal") => Ok(Some(
            crate::application::workflow_instance::query_types::LifecycleFilter::Terminal,
        )),
        Some("all") => Ok(Some(
            crate::application::workflow_instance::query_types::LifecycleFilter::All,
        )),
        Some(_) => Err((
            "invalid_lifecycle",
            "lifecycle must be 'active', 'terminal', or 'all'",
        )),
    }
}

/// Validate and convert a status string to the strong type.
/// Returns an error code + message tuple for invalid values.
pub(crate) fn parse_status_param(
    status: &Option<String>,
) -> Result<
    Option<crate::application::workflow_instance::query_types::StatusFilter>,
    (&'static str, &'static str),
> {
    match status.as_deref() {
        None => Ok(None),
        Some("active") => Ok(Some(
            crate::application::workflow_instance::query_types::StatusFilter::Active,
        )),
        Some("cancelled") => Ok(Some(
            crate::application::workflow_instance::query_types::StatusFilter::Cancelled,
        )),
        Some("archived") => Ok(Some(
            crate::application::workflow_instance::query_types::StatusFilter::Archived,
        )),
        Some("all") => Ok(Some(
            crate::application::workflow_instance::query_types::StatusFilter::All,
        )),
        Some(_) => Err((
            "invalid_status",
            "status must be 'active', 'cancelled', 'archived', or 'all'",
        )),
    }
}

impl DomainInstanceQuery {
    /// Validate and convert the lifecycle string to the strong type.
    /// Returns an error code + message tuple for invalid values.
    pub(crate) fn parse_lifecycle(
        &self,
    ) -> Result<
        Option<crate::application::workflow_instance::query_types::LifecycleFilter>,
        (&'static str, &'static str),
    > {
        parse_lifecycle_param(&self.lifecycle)
    }

    /// Validate and convert the status string to the strong type.
    /// Returns an error code + message tuple for invalid values.
    pub(crate) fn parse_status(
        &self,
    ) -> Result<
        Option<crate::application::workflow_instance::query_types::StatusFilter>,
        (&'static str, &'static str),
    > {
        parse_status_param(&self.status)
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineResponse {
    pub items: Vec<WorkflowEventItem>,
    pub next_cursor: Option<i32>,
}

pub fn detail_response(detail: WorkflowInstanceDetail) -> serde_json::Value {
    match detail {
        WorkflowInstanceDetail::Full(detail) => {
            serde_json::json!({ "visibility": "full", "detail": detail })
        }
        WorkflowInstanceDetail::HistoricalParticipant(detail) => {
            use crate::application::workflow_instance::authorized_actions::AuthorizedInstanceDetail;
            serde_json::json!(AuthorizedInstanceDetail::HistoricalParticipant(detail))
        }
    }
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionResponse {
    pub service: &'static str,
    pub version: &'static str,
    pub git_sha: &'static str,
    /// "clean" | "dirty" | "unknown" — "clean" only if the binary was built
    /// from a Git tree with no uncommitted/untracked entries.
    pub git_tree_state: &'static str,
    /// UTC ISO-8601 build timestamp.
    pub build_timestamp: &'static str,
    pub schema_version: &'static str,
    pub api_contract_version: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_fields_are_rejected() {
        let value = serde_json::json!({
            "domainId": Uuid::new_v4(),
            "definitionVersionId": Uuid::new_v4(),
            "metadata": {},
            "contextPayload": {},
            "principalId": Uuid::new_v4()
        });
        assert!(serde_json::from_value::<CreateWorkflowInstanceRequest>(value).is_err());
    }
}

// ---------------------------------------------------------------------------
// Provisioning DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProvisionPrincipalRequest {
    pub principal_id: Uuid,
    pub principal_type: String,
    pub enabled: bool,
    pub source: String,
    pub source_revision: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvisionPrincipalResponse {
    pub principal_id: Uuid,
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProvisionDomainRequest {
    pub domain_id: Uuid,
    pub domain_key: String,
    pub display_name: Option<String>,
    pub enabled: bool,
}

/// Agent-facing canonical domain create
/// (SVC_WORKFLOW_DOMAIN_CREATE_CANONICAL_CONTRACT_V1): business inputs
/// only. `domainId` is deliberately absent — the server generates it and
/// `deny_unknown_fields` turns any caller-supplied `domainId` into a
/// 400 `unknown_field`, so the legacy caller-supplied path exits without
/// a compatibility track.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateDomainRequest {
    pub domain_key: String,
    pub display_name: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvisionDomainResponse {
    pub domain_id: Uuid,
    pub domain_key: String,
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProvisionRoleBindingRequest {
    pub role_key: String,
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProvisionGlobalRoleBindingRequest {
    pub role_key: String,
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RevokeGlobalRoleBindingRequest {
    pub role_key: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReplaceOwnerRequest {
    pub new_owner_principal_id: Uuid,
}

/// PATCH /internal/v1/domains/{domainId} — V1 allows displayName only
/// (SVC_WORKFLOW_COORDINATOR_CONTROL_PLANE_V1 DEC-CP-003).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateDomainRequest {
    pub display_name: String,
}

/// POST /internal/v1/domains/{domainId}/binding-reconcile/{plan|apply}.
/// Both principal ids are exact canonical UUIDs (downstream canonical
/// discovery; never name-derived).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BindingReconcileRequest {
    pub role: String,
    pub from_principal_id: Uuid,
    pub to_principal_id: Uuid,
    pub reason: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RevokeRoleBindingRequest {
    pub role_key: String,
}

// ---------------------------------------------------------------------------
// VISIT_ACTIVATION_V1 (SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V1)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WakeDispatchIntentRequest {
    pub expected_workflow_state_version: i32,
    #[serde(default)]
    pub cause: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WakeDispatchIntentResponse {
    pub wake_applied: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_state_version: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_sequence: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_eligible_at: Option<String>,
}
