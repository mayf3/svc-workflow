//! Endpoint-only response types for WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1.
//! Shared Full detail, worklists and current-task-input retain their old types.
use serde::Serialize;
use uuid::Uuid;

use super::query_types::{FullWorkflowInstanceDetail, ParticipantWorkflowInstanceDetail};

#[derive(Debug, Clone, Copy)]
pub struct ActionCredential {
    pub execute_scope: bool,
    pub write_gate_open: bool,
    pub max_returns_per_edge: u32,
}

#[derive(Debug, Serialize)]
#[serde(tag = "visibility", content = "detail", rename_all = "snake_case")]
pub enum AuthorizedInstanceDetail {
    Full(Box<InstanceDetailWithAuthorizedActionsV1>),
    HistoricalParticipant(
        #[serde(serialize_with = "serialize_participant")] ParticipantWorkflowInstanceDetail,
    ),
}

// CTR-AA-008 / MAP-AA-04. The restricted wire contract is a closed set.
// Extending the internal summary must never silently extend this read grant.
// A public node's terminal flag alone cannot establish an active order.
fn serialize_participant<S: serde::Serializer>(
    detail: &ParticipantWorkflowInstanceDetail,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Restricted<'a> {
        instance: Summary<'a>,
    }
    #[derive(Serialize)]
    struct Summary<'a> {
        workflow_instance_id: Uuid,
        domain_id: Uuid,
        definition_version_id: Uuid,
        definition_version_status: &'a str,
        workflow_state_version: i32,
        created_at: &'a chrono::DateTime<chrono::Utc>,
        domain_enabled: bool,
        is_terminal: bool,
        current_node: &'a super::query_types::PublicNodeSummary,
    }
    let row = &detail.instance;
    Restricted {
        instance: Summary {
            workflow_instance_id: row.workflow_instance_id,
            domain_id: row.domain_id,
            definition_version_id: row.definition_version_id,
            definition_version_status: &row.definition_version_status,
            workflow_state_version: row.workflow_state_version,
            created_at: &row.created_at,
            domain_enabled: row.domain_enabled,
            is_terminal: row.is_terminal,
            current_node: &row.current_node,
        },
    }
    .serialize(serializer)
}

#[derive(Debug, Serialize)]
pub struct InstanceDetailWithAuthorizedActionsV1 {
    #[serde(flatten)]
    pub full: FullWorkflowInstanceDetail,
    pub authorized_actions_scope: &'static str,
    pub authorized_actions_status: AuthorizedActionsStatus,
    pub authorized_actions: Vec<AuthorizedAction>,
    pub current_task_type: CurrentTaskType,
}

#[derive(Debug, Serialize)]
pub struct CurrentTaskType {
    pub source: &'static str,
    pub node_type: String,
    pub business_task_type: Option<()>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AuthorizedActionsStatus {
    Available,
    NoneForActor,
    MissingExecuteScope,
    WriteGateClosed,
    UnsupportedModel,
}

#[derive(Debug, Serialize)]
pub enum RequestValidation {
    #[serde(rename = "REQUIRED_AT_EXECUTION")]
    RequiredAtExecution,
}

#[derive(Debug, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum AuthorizedAction {
    Transition {
        transition_id: Uuid,
        transition_effect: String,
        request_validation: RequestValidation,
    },
    RequestAssistance {
        request_validation: RequestValidation,
    },
    EscalateAssistance {
        assistance_case_id: Uuid,
        request_validation: RequestValidation,
    },
    ResolveAssistance {
        assistance_case_id: Uuid,
        request_validation: RequestValidation,
    },
    Cancel {
        request_validation: RequestValidation,
    },
    Archive {
        request_validation: RequestValidation,
    },
}
