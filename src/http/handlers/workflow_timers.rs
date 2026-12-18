//! GET /internal/v1/workflow-execution/timers?workflowInstanceId=<uuid>
//! Exact-instance operational status only. No discovery or bulk HR polling.

use axum::extract::{rejection::QueryRejection, Query, State};
use axum::http::header::CACHE_CONTROL;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use uuid::Uuid;

use crate::application::workflow_instance::query_types::WorkflowQueryError;
use crate::auth::AuthenticatedPrincipal;
use crate::http::{error::ApiError, AppState};
use crate::store::postgres::timer_projection;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TimerQuery {
    workflow_instance_id: Uuid,
}

fn read_error(error: WorkflowQueryError) -> ApiError {
    match error {
        WorkflowQueryError::PrincipalNotFound
        | WorkflowQueryError::PrincipalDisabled
        | WorkflowQueryError::SchedulerReadRoleRequired => {
            ApiError::from_query(WorkflowQueryError::SchedulerReadRoleRequired)
        }
        _ => ApiError::service_unavailable("service_unavailable", "timer status unavailable"),
    }
}

pub(crate) async fn read(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    query: Result<Query<TimerQuery>, QueryRejection>,
) -> Result<impl IntoResponse, ApiError> {
    super::require_scope(&principal, "workflow.execute")?;
    super::definitions::require_direct_token(&principal)?;
    let Query(query) = query.map_err(|_| {
        ApiError::bad_request(
            "invalid_timer_query",
            "one workflowInstanceId UUID is required",
        )
    })?;
    let projection = timer_projection::read(
        &state.pool,
        principal.principal_id.into_uuid(),
        query.workflow_instance_id,
    )
    .await
    .map_err(read_error)?;
    Ok(([(CACHE_CONTROL, "no-store")], Json(projection)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode, Uri},
    };
    use sqlx::postgres::PgPoolOptions;
    use tower::ServiceExt;

    use crate::application::provisioning::ProvisioningConfig;
    use crate::auth::{admission::AdmissionConfig, AuthContext, JwksConfig};
    use crate::domain::ids::PrincipalId;
    use crate::http::{router, ExecutionControlConfig, HttpConfig};

    const PATH: &str = "/internal/v1/workflow-execution/timers";

    fn fixture() -> (AppState, HttpConfig) {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://127.0.0.1/unused")
            .unwrap();
        let config = HttpConfig {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            request_body_max_bytes: 1024,
            request_timeout_seconds: 1,
            jwks_config: JwksConfig {
                jwks_url: "http://127.0.0.1:0/jwks".into(),
                issuer: "auth-service".into(),
                audience: "svc-workflow".into(),
                cache_ttl_secs: 300,
                http_timeout_secs: 1,
                max_stale_secs: 600,
                clock_skew_seconds: 60,
            },
            provisioning_config: ProvisioningConfig::new(vec![]),
            auth_v1_canary_config: Default::default(),
            admission: AdmissionConfig::disabled(),
            execution_control: ExecutionControlConfig {
                max_returns_per_edge: 3,
                max_assistance_per_node: 5,
            },
        };
        (AppState::new(pool, &config), config)
    }

    fn actor(scope: &str, delegated: bool) -> AuthenticatedPrincipal {
        let subject = PrincipalId::new();
        AuthenticatedPrincipal::new_with_context(
            subject,
            [scope.to_owned()].into(),
            AuthContext {
                subject,
                principal_type: "agent".into(),
                token_use: "access".into(),
                delegating_principal_id: delegated.then(PrincipalId::new),
                authorized_party: None,
                client_id: None,
                token_id: None,
                audience: "svc-workflow".into(),
                scope: scope.into(),
            },
        )
    }

    #[tokio::test]
    async fn timer_route_requires_auth_before_read_and_has_no_write_method() {
        let (state, config) = fixture();
        let app = router(state.clone(), &config);
        let id = Uuid::new_v4();
        let uri = format!("{PATH}?workflowInstanceId={id}");
        for (method, expected) in [
            ("GET", StatusCode::UNAUTHORIZED),
            ("POST", StatusCode::METHOD_NOT_ALLOWED),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(&uri)
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), expected);
            let body = axum::body::to_bytes(response.into_body(), 1024)
                .await
                .unwrap();
            assert!(!String::from_utf8_lossy(&body).contains(&id.to_string()));
        }
        for principal in [
            actor("workflow.read", false),
            actor("workflow.execute", true),
        ] {
            let response = read(
                State(state.clone()),
                principal,
                Ok(Query(TimerQuery {
                    workflow_instance_id: id,
                })),
            )
            .await
            .into_response();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
        for denial in [
            WorkflowQueryError::SchedulerReadRoleRequired,
            WorkflowQueryError::PrincipalDisabled,
            WorkflowQueryError::PrincipalNotFound,
        ] {
            assert_eq!(
                read_error(denial).into_response().status(),
                StatusCode::FORBIDDEN
            );
        }
    }

    #[test]
    fn timer_request_spans_exclude_raw_query_headers_and_body() {
        for path in [PATH, crate::http::UNRUNNABLE_PATH] {
            let request = Request::builder()
                .uri(format!("{path}?token=secret-query"))
                .header("authorization", "Bearer secret-token")
                .header("x-request-id", "secret-header")
                .body(Body::from("secret-body"))
                .unwrap();
            let audit = crate::timer_reconciler::capture_audit(|| {
                crate::http::request_span(&request).in_scope(|| tracing::info!("timer audit test"));
            });
            assert!(audit.contains(path));
            assert!(!audit.contains("secret"));
        }
    }

    #[test]
    fn timer_query_requires_one_exact_instance_and_refuses_bulk_filters() {
        let id = Uuid::new_v4();
        let parse = |query: &str| {
            Query::<TimerQuery>::try_from_uri(&format!("{PATH}?{query}").parse::<Uri>().unwrap())
        };
        assert_eq!(
            parse(&format!("workflowInstanceId={id}"))
                .unwrap()
                .workflow_instance_id,
            id
        );
        for query in [
            String::new(),
            "workflowInstanceId=*".into(),
            format!("workflowInstanceId={id}&limit=100"),
            format!("workflowInstanceId={id}&workflowInstanceId={id}"),
        ] {
            assert!(parse(&query).is_err());
        }
    }
}
