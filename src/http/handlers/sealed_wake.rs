//! CTR-CW-001. Authenticated failures also reach the durable audit sink.
use crate::{
    auth::AuthenticatedPrincipal,
    domain::workflow_instance::escalation_import::parse_strict_json,
    http::{error::ApiError, AppState},
    store::postgres::workflow_instance_repository::sealed_wake::{
        self, Caller, Problem, Request as Operation,
    },
};
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::{Method, StatusCode},
    Json,
};
use serde_json::Value;

fn operation(method: &Method, path: &str) -> Option<Operation> {
    let parts: Vec<_> = path.strip_prefix("/internal/v1/")?.split('/').collect();
    match (method, parts.as_slice()) {
        (&Method::POST, ["workflow-subscriptions"]) => Some(Operation::Create),
        (&Method::PATCH, ["workflow-subscriptions", id]) => {
            Some(Operation::Change(id.parse().ok()?))
        }
        (&Method::POST, ["workflow-wakes", id, "rearm"]) => {
            Some(Operation::Rearm(id.parse().ok()?))
        }
        (&Method::GET, ["workflow-wakes", id]) => Some(Operation::Read(id.parse().ok()?)),
        _ => None,
    }
}

pub(crate) async fn handle(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    req: Request,
) -> Result<Json<Value>, ApiError> {
    let write = req.method() != Method::GET;
    let caller = Caller {
        actor: principal.principal_id.into_uuid(),
        direct: super::definitions::require_direct_token(&principal).is_ok()
            && matches!(
                principal.auth_context.principal_type.as_str(),
                "agent" | "human"
            ),
        human: principal.auth_context.principal_type == "human",
        scoped: principal.has_scope(if write {
            "workflow.execute"
        } else {
            "workflow.read"
        }),
        writes: state.auth_v1_canary_config.write_enabled,
    };
    let route = operation(req.method(), req.uri().path());
    let key = if write && req.headers().get_all("idempotency-key").iter().count() == 1 {
        super::idempotency_key(req.headers()).ok()
    } else {
        None
    };
    let allowed = req.uri().query().is_none()
        && (!write
            || req
                .headers()
                .get("content-type")
                .and_then(|s| s.to_str().ok())
                .and_then(|s| s.split(';').next())
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json")));
    let body = if allowed {
        match to_bytes(req.into_body(), 65536).await {
            Ok(bytes) if write => parse_strict_json(&bytes).ok(),
            Ok(bytes) if bytes.is_empty() => Some(Value::Null),
            _ => None,
        }
    } else {
        None
    };
    sealed_wake::execute(&state.pool, caller, route, body, key)
        .await
        .map(Json)
        .map_err(|err| match err {
            Problem::Malformed => {
                ApiError::bad_request("invalid_request", "invalid subscription request")
            }
            Problem::Forbidden => ApiError::forbidden(),
            Problem::Invisible => {
                ApiError::new(StatusCode::NOT_FOUND, "not_found", "resource unavailable")
            }
            Problem::Conflict => ApiError::new(
                StatusCode::CONFLICT,
                "conflict",
                "request conflicts with current state",
            ),
            Problem::Invalid => {
                ApiError::unprocessable("invalid_subscription", "invalid subscription")
            }
            Problem::Unavailable => {
                ApiError::service_unavailable("service_unavailable", "operation unavailable")
            }
        })
}
