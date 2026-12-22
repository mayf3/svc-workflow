//! OWNER_PENDING TTL reconcile endpoints (Formal Module 12 runtime).
//!
//! POST /internal/v1/execution-escalations/reconcile
//!   Sweeps all open assistance cases through the bounded-exit decision
//!   table (wake within SLA / arbiter reassign past 4h / deterministic exit
//!   past 24h). Idempotent per pass: tiered wake keys and reconcile receipts
//!   converge, so repeated calls are safe. This REPLACES the old no-op
//!   semantics of replaying /execution-escalations on open OWNER_PENDING
//!   cases (which never woke anyone and never exited).
//!
//! GET /internal/v1/execution-escalations/owner-pending
//!   Report-only listing: fault class, age, ttlExpiresAt, decision — no
//!   side effects (patrol/cockpit read model).
//!
//! Gate mirrors the system escalation ingress exactly: `workflow.execute`
//! scope + direct token + server-side `GLOBAL_SCHEDULER_READ` binding.

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use crate::application::workflow_instance::owner_pending_reconcile::{
    owner_pending_report, reconcile_owner_pending_cases,
};
use crate::auth::AuthenticatedPrincipal;
use crate::http::error::ApiError;
use crate::http::AppState;

use super::wake::require_global_scheduler_read;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReconcileResponse {
    reconciled: usize,
    outcomes: Vec<crate::application::workflow_instance::owner_pending_reconcile::ReconcileOutcome>,
}

pub(crate) async fn reconcile(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
) -> Result<Json<ReconcileResponse>, ApiError> {
    require_scope_workflow_execute(&principal)?;
    crate::http::handlers::definitions::require_direct_token(&principal)?;
    require_global_scheduler_read(&state, &principal).await?;

    let outcomes = reconcile_owner_pending_cases(&state.pool, principal.principal_id.into_uuid())
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "owner-pending reconcile failed");
            ApiError::from_assistance(e)
        })?;
    Ok(Json(ReconcileResponse {
        reconciled: outcomes.len(),
        outcomes,
    }))
}

pub(crate) async fn owner_pending(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
) -> Result<Json<Vec<crate::application::workflow_instance::owner_pending_reconcile::ReconcileOutcome>>, ApiError>
{
    require_scope_workflow_execute(&principal)?;
    crate::http::handlers::definitions::require_direct_token(&principal)?;
    require_global_scheduler_read(&state, &principal).await?;

    let outcomes = owner_pending_report(&state.pool).await.map_err(|e| {
        tracing::error!(error = %e, "owner-pending report failed");
        ApiError::from_assistance(e)
    })?;
    Ok(Json(outcomes))
}

fn require_scope_workflow_execute(principal: &AuthenticatedPrincipal) -> Result<(), ApiError> {
    super::require_scope(principal, "workflow.execute")
}
