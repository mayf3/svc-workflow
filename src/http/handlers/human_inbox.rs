//! CTR-HIA-003/005. Only this read route accepts both token profiles.
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use uuid::Uuid;

use crate::http::error::ApiError;
use crate::http::AppState;
use crate::store::postgres::human_inbox::{self, Reader};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ActionableInboxQuery {
    domain_id: Option<Uuid>,
    limit: Option<usize>,
    offset: Option<usize>,
    snapshot_id: Option<String>,
}

pub(crate) async fn list_actionable_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<ActionableInboxQuery>, QueryRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let token = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::unauthorized("unauthenticated", "bearer token is required"))?;
    let principal = state.auth_verifier.verify_inbox(token).await?;
    principal
        .auth_context
        .log_audit("GET /internal/v1/human-inbox/actionable-items", "-");
    let Query(q) = query.map_err(ApiError::from_query_rejection)?;
    let actor = principal.principal_id.into_uuid();
    let reader = match principal.auth_context.token_use.as_str() {
        "workflow_decision_human" if principal.has_scope("workflow.decision.read") => {
            let domain = q.domain_id.ok_or_else(|| {
                ApiError::bad_request(
                    "missing_domain_id",
                    "domainId is required for decision readers",
                )
            })?;
            Reader::Human { actor, domain }
        }
        "access" | "workflow_obo" if principal.has_scope("workflow.read") => Reader::Agent {
            actor,
            domain: q.domain_id,
        },
        _ => return Err(ApiError::forbidden()),
    };
    let page = human_inbox::list_actionable_human_items(
        &state.pool,
        reader,
        q.limit.unwrap_or(100),
        q.offset.unwrap_or(0),
        q.snapshot_id.as_deref(),
    )
    .await?;
    Ok(([(CACHE_CONTROL, "no-store")], Json(page)))
}
