//! READY-only due poll (12-19 production contract, minimal HEAD adaptation).
//!
//! The baseline gated candidates through owner_obligation/prerequisite
//! subsystems whose domain contracts were removed in the 2b refactor; the
//! agent-core poller contract only requires the reachable due-intent list
//! under /dispatch-intents/ready with the same envelope. Visibility, role and
//! intent-state filtering are enforced by list_due_dispatch_intents.
use super::query_dispatch_intents::{list_due_dispatch_intents, DueDispatchIntent};
use crate::application::workflow_instance::query_types::WorkflowQueryError;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyDispatchIntent {
    #[serde(flatten)]
    pub due: DueDispatchIntent,
    pub readiness_status: &'static str,
}

pub async fn list(
    pool: &PgPool,
    actor: Uuid,
    limit: i64,
    cursor: Option<(chrono::DateTime<chrono::Utc>, Uuid)>,
) -> Result<Vec<ReadyDispatchIntent>, WorkflowQueryError> {
    let due = list_due_dispatch_intents(pool, actor, limit, cursor).await?;
    Ok(due
        .into_iter()
        .map(|due| ReadyDispatchIntent {
            due,
            readiness_status: "READY",
        })
        .collect())
}
