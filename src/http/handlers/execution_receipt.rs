//! CTR-SWER-001. Authenticate before parsing untrusted coordinates and retain
//! malformed requests for the same mandatory audit as other authenticated denials.
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::{header, Method, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use uuid::Uuid;

use crate::{
    application::workflow_instance::execution_receipt::{self, Caller, Decision, Lookup},
    auth::AuthenticatedPrincipal,
    http::{error::ApiError, AppState},
};

fn lower_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn canonical_id(text: &str) -> Option<Uuid> {
    let id = Uuid::parse_str(text).ok()?;
    (id.to_string() == text).then_some(id)
}

// Do not normalize duplicate fields, percent escapes, leading zeros or UUID aliases.
async fn coordinates(request: Request) -> Option<Lookup> {
    let (parts, body) = request.into_parts();
    if parts.method != Method::GET || parts.headers.get_all("idempotency-key").iter().count() != 1 {
        return None;
    }
    let key = parts.headers.get("idempotency-key")?.to_str().ok()?;
    if !lower_hex(key, 64) || !to_bytes(body, 0).await.ok()?.is_empty() {
        return None;
    }
    let instance = parts
        .uri
        .path()
        .strip_prefix("/internal/v1/workflow-instances/")?
        .strip_suffix("/execution-escalation-receipt")?;
    let (mut visit, mut intent, mut count, mut last) = (None, None, None, None);
    for field in parts.uri.query()?.split('&') {
        let (name, value) = field.split_once('=')?;
        match name {
            "nodeVisitId" if visit.is_none() => visit = Some(canonical_id(value)?),
            "dispatchIntentId" if intent.is_none() => intent = Some(canonical_id(value)?),
            "attemptCount" if count.is_none() => {
                let n = value.parse::<i64>().ok()?;
                if !(1..=9_007_199_254_740_991).contains(&n) || n.to_string() != value {
                    return None;
                }
                count = Some(n);
            }
            "lastAttemptId" if last.is_none() && lower_hex(value.strip_prefix("wfeat-")?, 24) => {
                last = Some(value.to_owned())
            }
            _ => return None,
        }
    }
    Some(Lookup {
        idempotency_key: key.to_owned(),
        workflow_instance_id: canonical_id(instance)?,
        node_visit_id: visit?,
        dispatch_intent_id: intent?,
        attempt_count: count?,
        last_attempt_id: last?,
    })
}

pub(crate) async fn read(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    request: Request,
) -> Result<Response, ApiError> {
    let caller = Caller {
        actor: principal.principal_id.into_uuid(),
        execute: principal.has_scope("workflow.execute"),
        direct: principal.auth_context.token_use == "access"
            && principal.auth_context.delegating_principal_id.is_none()
            && principal.auth_context.principal_type == "agent",
    };
    let query = coordinates(request).await;
    let result = execution_receipt::read(&state.pool, caller, query)
        .await
        .map_err(|_| {
            ApiError::service_unavailable("service_unavailable", "receipt read unavailable")
        })?;
    match result {
        Decision::Allowed(evidence) => Ok((
            [(header::CACHE_CONTROL, "no-store")],
            Json(serde_json::json!({"evidence":evidence})),
        )
            .into_response()),
        Decision::NoScope => Err(ApiError::forbidden()),
        Decision::Indirect => Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "direct_token_required",
            "direct access required",
        )),
        Decision::Disabled => Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "principal_disabled",
            "an enabled Agent is required",
        )),
        Decision::Unbound => Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "scheduler_read_role_required",
            "GLOBAL_SCHEDULER_READ required",
        )),
        Decision::Malformed => Err(ApiError::bad_request(
            "invalid_receipt_query",
            "exact receipt coordinates required",
        )),
    }
}
