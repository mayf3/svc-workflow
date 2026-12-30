//! Internal CTR-CIR-003 diagnostics. The HTTP response remains redacted.
//! Do not format AdmissionError itself: upstream strings may contain secrets.
use axum::{
    extract::{MatchedPath, Request},
    middleware::Next,
    response::Response,
};
use uuid::Uuid;

use crate::auth::admission::{AdmissionError, RejectionReason};

tokio::task_local! {
    static CORRELATION: (Option<Uuid>, Option<MatchedPath>);
}

// Runs inside SetRequestIdLayer. Keep only a parsed UUID and the route
// template. Never record the actual URI, query, bearer or request payload.
pub(super) async fn correlate(request: Request, next: Next) -> Response {
    let id = request
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<Uuid>().ok());
    let route = request.extensions().get::<MatchedPath>().cloned();
    CORRELATION.scope((id, route), next.run(request)).await
}

pub(super) fn record(error: &AdmissionError) {
    let (id, route) = CORRELATION.try_with(Clone::clone).unwrap_or_default();
    let mut endpoint = None;
    let mut status = None;
    let mut principal = None;
    let mut upstream_code = None;
    let reason = match error {
        AdmissionError::Denied {
            endpoint: source,
            status: http,
            code,
        } => {
            endpoint = Some(*source);
            status = Some(*http);
            upstream_code = match code.as_str() {
                "invalid_client"
                | "unauthorized_client"
                | "invalid_grant"
                | "invalid_target"
                | "invalid_request"
                | "invalid_scope"
                | "invalid_token"
                | "insufficient_scope"
                | "forbidden"
                | "access_denied"
                | "not_found"
                | "server_error"
                | "temporarily_unavailable"
                | "rate_limit_exceeded"
                | "too_many_requests"
                | "unsupported_grant_type" => Some(code.as_str()),
                _ => None,
            };
            if *http == 429 {
                "rate_limited"
            } else {
                "directory_denied"
            }
        }
        AdmissionError::Rejected {
            principal: subject,
            reason,
        } => {
            principal = Some(*subject);
            match reason {
                RejectionReason::AgentMissing => "agent_missing",
                RejectionReason::AgentDisabled => "agent_disabled",
                RejectionReason::LegacyInput => "legacy_input",
                RejectionReason::CanonicalBindingMismatch => "canonical_binding_mismatch",
                RejectionReason::PrincipalNotActive(s) if s == "disabled" => "principal_disabled",
                RejectionReason::PrincipalNotActive(s) if s == "revoked" => "principal_revoked",
                RejectionReason::PrincipalNotActive(_) => "principal_not_active",
            }
        }
        AdmissionError::MalformedResponse {
            endpoint: source, ..
        } => {
            endpoint = Some(*source);
            "malformed_response"
        }
        AdmissionError::Config(_) => "configuration",
        AdmissionError::Timeout => "deadline_exceeded",
        AdmissionError::CommitOutcomeUnknown { .. } => "commit_outcome_unknown",
        AdmissionError::Unavailable => "unavailable",
    };
    tracing::warn!(
        // The DEBUG transport span can contain the unredacted request URI.
        parent: None,
        request_id = id.as_ref().map(tracing::field::display),
        route = route.as_ref().map(MatchedPath::as_str),
        admission_reason = reason,
        upstream = endpoint.as_ref().map(tracing::field::display),
        upstream_status = status,
        upstream_code,
        target_principal = principal.as_ref().map(tracing::field::display),
        public_code = error.sanitized_code(),
        "workflow admission failed"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::admission::Endpoint;
    use crate::domain::workflow_instance::errors::ExecuteWorkflowTransitionError;
    use crate::http::error::ApiError;
    use axum::{
        body::{to_bytes, Body},
        http::StatusCode,
        routing::post,
        Router,
    };
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;

    #[derive(Clone, Default)]
    struct Buffer(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn only_internal_diagnostics_distinguish_rejected_requests() {
        let log = Buffer::default();
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(move || writer.clone())
            .without_time()
            .with_ansi(false)
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        let target = Uuid::new_v4();
        let app = Router::new()
            .route(
                "/apply/{item}",
                post(move |req: Request| async move {
                    let err = if req.uri().query().is_some() {
                        AdmissionError::Denied {
                            endpoint: Endpoint::Token,
                            status: 429,
                            code: "invalid_client".into(),
                        }
                    } else {
                        AdmissionError::Rejected {
                            principal: target,
                            reason: RejectionReason::AgentDisabled,
                        }
                    };
                    ApiError::from_transition(ExecuteWorkflowTransitionError::AdmissionFailed(err))
                }),
            )
            .layer(axum::middleware::from_fn(correlate))
            .layer(
                tower_http::trace::TraceLayer::new_for_http()
                    .make_span_with(crate::http::request_span),
            );
        let request_id = Uuid::new_v4().to_string();
        for (path, id, code) in [
            (
                "/apply/private_material?private_context",
                request_id.as_str(),
                "admission_denied",
            ),
            (
                "/apply/private_material",
                "private_caller_input",
                "admission_target_disabled",
            ),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::post(path)
                        .header("x-request-id", id)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
                serde_json::json!({"error":{"code":code,"message":"workflow assignment was not admitted"}})
            );
        }
        record(&AdmissionError::Denied {
            endpoint: Endpoint::AuthRead,
            status: 403,
            code: "private_body".into(),
        });
        record(&AdmissionError::MalformedResponse {
            endpoint: Endpoint::CoreRead,
            reason: "private_response".into(),
        });
        record(&AdmissionError::Config("private_config".into()));
        let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        let lines: Vec<_> = text
            .lines()
            .filter(|s| s.contains("workflow admission failed"))
            .collect();
        assert_eq!(lines.len(), 5);
        assert!(lines.iter().all(|line| !line.contains("private_")));
        for value in [
            request_id.as_str(),
            "/apply/{item}",
            "rate_limited",
            "upstream=token",
            "upstream_status=429",
            "invalid_client",
        ] {
            assert!(lines[0].contains(value), "missing {value}");
        }
        assert!(lines[1].contains("agent_disabled") && lines[1].contains(&target.to_string()));
        assert!(!lines[1].contains(&request_id));
        assert!(lines[2].contains("upstream_status=403"));
        assert!(lines[3].contains("malformed_response"));
    }
}
