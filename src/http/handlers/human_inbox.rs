//! GET /internal/v1/human-inbox/actionable-items
//!
//! Unified Phase 0 SSOT projection endpoint merging:
//!   - Active `WORKFLOW_CREATOR` `human_gate` visits (`surface = personal_workbench`)
//!   - Active `HUMAN_REQUIRED` assistance cases (including auto-synthesized fallback
//!     decision options when no explicit `workflow_decision_questions` row was published)
//!   - SLA-expired `OWNER_PENDING` backstop cases
//! Carries `fault_domain` for GAP-5 quotient anti-flooding in `personal` (18768).

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use uuid::Uuid;

use crate::auth::AuthenticatedPrincipal;
use crate::http::error::ApiError;
use crate::http::AppState;
use crate::store::postgres::human_inbox::{self, ActionableHumanInboxPage};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ActionableInboxQuery {
    pub domain_id: Option<String>,
    pub limit: Option<i64>,
}

pub(crate) async fn list_actionable_items(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    query: Result<Query<ActionableInboxQuery>, QueryRejection>,
) -> Result<Json<ActionableHumanInboxPage>, ApiError> {
    if !principal.has_scope("workflow.read") && !principal.has_scope("workflow.decision.read") {
        return Err(ApiError::forbidden());
    }
    let Query(q) = query.map_err(ApiError::from_query_rejection)?;
    let domain_filter = match q.domain_id.as_deref() {
        None | Some("") => None,
        Some(raw) => Some(Uuid::parse_str(raw).map_err(|_| {
            ApiError::bad_request("invalid_domain_id", "domainId must be a valid UUID")
        })?),
    };
    let limit = q.limit.unwrap_or(100);
    if !(1..=200).contains(&limit) {
        return Err(ApiError::bad_request(
            "invalid_limit",
            "limit must be between 1 and 200",
        ));
    }

    let page = human_inbox::list_actionable_human_items(
        &state.pool,
        principal.principal_id.into_uuid(),
        domain_filter,
        limit,
    )
    .await
    .map_err(|_| {
        ApiError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "storage_error",
            "human inbox query failed",
        )
    })?;

    Ok(Json(page))
}
