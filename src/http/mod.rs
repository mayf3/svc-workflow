//! Axum adapter for the internal workflow API.
//!
//! Auth V1 is the only authentication path.  A write gate middleware
//! blocks write endpoints when `AUTH_V1_CANARY_WRITE_ENABLED` is false.

pub mod canary_guard;
pub mod dto;
pub mod error;
mod handlers;
mod m5;
pub mod m5_channel;
pub mod work_item_channel;
mod admission_diagnostic;
mod state;

use std::time::Duration;

use axum::error_handling::HandleErrorLayer;
use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::http::{HeaderName, StatusCode};
use axum::middleware;
use axum::routing::{delete, get, post, put};
use axum::{BoxError, Router};
use tower::ServiceBuilder;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::{DefaultMakeSpan, MakeSpan, TraceLayer};

pub use state::{AppState, ExecutionControlConfig, HttpConfig};

pub const API_CONTRACT_VERSION: &str = "internal-v0";
pub const SERVICE_VERSION: &str = "0.3.1";
pub const SCHEMA_VERSION: &str = "0023";
pub const EXPECTED_MIGRATION_VERSION: i64 = 54;

const TIMER_PATH: &str = "/internal/v1/workflow-execution/timers";
const UNRUNNABLE_PATH: &str = "/internal/v1/workflow-execution/execution-unrunnable";

pub(crate) fn is_timer_route(path: &str) -> bool {
    matches!(path, TIMER_PATH | UNRUNNABLE_PATH)
}

pub(crate) fn is_execution_receipt(path: &str) -> bool {
    path.starts_with("/internal/v1/workflow-instances/")
        && path.ends_with("/execution-escalation-receipt")
}

pub(crate) fn is_delivery_read(path: &str) -> bool {
    path.starts_with("/internal/v1/workflow-instances/") && path.ends_with("/delivery")
}

pub(crate) fn is_sealed_wake(path: &str) -> bool {
    path == "/internal/v1/workflow-subscriptions"
        || path.starts_with("/internal/v1/workflow-subscriptions/")
        || path.starts_with("/internal/v1/workflow-wakes/")
}

fn request_span(request: &axum::extract::Request) -> tracing::Span {
    let path = request.uri().path();
    if is_sealed_wake(path) {
        tracing::debug_span!("request", method = %request.method(), route = "sealed-wake")
    } else if is_execution_receipt(path) {
        tracing::debug_span!("request", method = %request.method(), route = "execution-escalation-receipt")
    } else if is_delivery_read(path) {
        tracing::debug_span!("request", method = %request.method(), route = "delivery")
    } else if is_timer_route(path) {
        // A rejected query can contain arbitrary secrets, even at debug level.
        tracing::debug_span!("request", method = %request.method(), path)
    } else {
        DefaultMakeSpan::new().make_span(request)
    }
}

pub fn router(state: AppState, config: &HttpConfig) -> Router {
    let request_id = HeaderName::from_static("x-request-id");
    Router::new()
        .merge(m5::routes())
        .route("/healthz", get(handlers::health::healthz))
        .route("/readyz", get(handlers::health::readyz))
        .route("/version", get(handlers::health::version))
        // These commands own their redacted audit, including authenticated
        // write-gate denials. The same canary write flag is checked in-tx.
        .route("/internal/v1/workflow-subscriptions", post(handlers::sealed_wake::handle))
        .route("/internal/v1/workflow-subscriptions/{id}", axum::routing::patch(handlers::sealed_wake::handle))
        .route("/internal/v1/workflow-wakes/{wakeId}",get(handlers::sealed_wake::handle))
        .route("/internal/v1/workflow-wakes/{wakeId}/rearm",post(handlers::sealed_wake::handle))
        .route(
            "/internal/v1/workflow-instances",
            post(handlers::instances::create).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}",
            get(handlers::instances::detail),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/delivery",
            get(handlers::instances::delivery),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/readiness",
            get(handlers::instances::readiness),
        )
        .route("/internal/v1/workflow-instances/{workflowInstanceId}/owner-obligation",get(handlers::owner_obligation::read))
        .route("/internal/v1/workflow-instances/{workflowInstanceId}/operation-effects/{effectId}",get(handlers::owner_obligation::read_effect))
        .route("/internal/v1/workflow-instances/{workflowInstanceId}/node-visits/{nodeVisitId}/operation-effects/{slotAction}",post(handlers::owner_obligation::execute).layer(middleware::from_fn_with_state(state.clone(),canary_guard::canary_write_guard)))
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/transitions",
            post(handlers::transitions::execute).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/assistance-cases",
            post(handlers::assistance::request).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/adopt-stock-owner-intake",
            post(handlers::assistance::adopt_stock_owner_intake).layer(middleware::from_fn_with_state(
                state.clone(), canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/escalate-to-human",
            post(handlers::assistance::escalate).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/governance-child",
            post(handlers::assistance::bind_governance_child).layer(
                middleware::from_fn_with_state(state.clone(), canary_guard::canary_write_guard),
            ),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/governance-child:create-and-bind",
            post(handlers::assistance::create_and_bind).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/resolve",
            post(handlers::assistance::resolve).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/assistance-cases/owner-inbox",
            get(handlers::assistance::owner_inbox),
        )
        .route(
            "/internal/v1/assistance-cases/human-required",
            get(handlers::assistance::human_required),
        )
        .route(
            "/internal/v1/assistance-cases/requested-by-me",
            get(handlers::assistance::requested_by_me),
        )
        .route(
            "/internal/v1/assistance-cases/decision-questions",
            get(handlers::decision_handoff::list_decision_questions),
        )
        .route("/internal/v1/human-work-items", get(handlers::human_work_items::list))
        .route("/internal/v1/human-work-items/{activationId}", get(handlers::human_work_items::one))
        .route(
            "/internal/v1/human-work-items/{activationId}/submissions",
            post(handlers::human_work_items::submit).layer(middleware::from_fn_with_state(
                state.clone(), canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/human-work-items/{activationId}/submissions/receipt",
            get(handlers::human_work_items::receipt),
        )
        .route(
            "/internal/v1/human-inbox/actionable-items",
            get(handlers::human_inbox::list_actionable_items),
        )
        .route(
            "/internal/v1/domains/{domainId}/decision-cohort",
            put(handlers::decision_handoff::set_domain_cohort).layer(
                middleware::from_fn_with_state(state.clone(), canary_guard::canary_write_guard),
            ),
        )
        .route(
            "/internal/v1/domains/{domainId}/decision-designations",
            put(handlers::decision_handoff::set_human_designation).layer(
                middleware::from_fn_with_state(state.clone(), canary_guard::canary_write_guard),
            ),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/decision-routing",
            get(handlers::decision_handoff::get_decision_routing).put(
                handlers::decision_handoff::put_decision_routing.layer(
                    middleware::from_fn_with_state(state.clone(), canary_guard::canary_write_guard),
                ),
            ),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/decision-routing/{decisionRevision}/custody/{requestId}",
            put(handlers::decision_handoff::put_custody).layer(
                middleware::from_fn_with_state(state.clone(), canary_guard::canary_write_guard),
            ),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/decision-questions/{questionId}",
            get(handlers::decision_handoff::get_decision_question).put(
                handlers::decision_handoff::supersede_decision_question.layer(
                    middleware::from_fn_with_state(state.clone(), canary_guard::canary_write_guard),
                ),
            ),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/decision-questions/{questionId}/answers",
            post(handlers::decision_handoff::submit_decision_answer).layer(
                middleware::from_fn_with_state(state.clone(), canary_guard::canary_write_guard),
            ),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/decision-questions/{questionId}/answers/{requestId}",
            get(handlers::decision_handoff::readback_decision_answer),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/decision-questions/{questionId}/answers/{requestId}/resolve",
            post(handlers::decision_handoff::resolve_with_decision_answer).layer(
                middleware::from_fn_with_state(state.clone(), canary_guard::canary_write_guard),
            ),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}/decision-questions/{questionId}/answers/{requestId}/resolution",
            get(handlers::decision_handoff::get_decision_resolution),
        )
        .route(
            "/internal/v1/assistance-cases/{assistanceCaseId}",
            get(handlers::assistance::detail),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/cancel",
            post(handlers::cancel::cancel).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/archive",
            post(handlers::archive::archive).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/timeline",
            get(handlers::timeline::list),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/submissions",
            get(handlers::submissions::list),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/current-task-input",
            get(handlers::current_task_input::read),
        )
        .route(
            "/internal/v1/workflow-instances/domain",
            get(handlers::instances::domain_list),
        )
        .route(
            "/internal/v1/workflow-instances/global",
            get(handlers::instances::global_list),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/node-visits/{nodeVisitId}/wake",
            post(handlers::wake::wake),
        )
        .route(
            "/internal/v1/responsibilities",
            post(handlers::responsibility::register).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/responsibilities/{responsibilityId}/claim",
            post(handlers::responsibility::claim).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/responsibilities/{responsibilityId}/ack",
            post(handlers::responsibility::ack).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/responsibilities/{responsibilityId}/takeover",
            post(handlers::responsibility::takeover).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/responsibilities/{responsibilityId}/rewind",
            post(handlers::responsibility::rewind).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/responsibilities/{responsibilityId}/close-ac",
            post(handlers::responsibility::close_ac).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/execution-escalation-receipt",
            get(handlers::execution_receipt::read),
        )
        .route(
            "/internal/v1/workflow-instances/{workflowInstanceId}/execution-escalations",
            post(handlers::escalations::create),
        )
        .route(UNRUNNABLE_PATH, post(handlers::execution_unrunnable::report))
        .route(TIMER_PATH, get(handlers::workflow_timers::read))
        .route(
            "/internal/v1/dispatch-intents",
            get(handlers::dispatch_intents::list_due),
        )
        .route(
            "/internal/v1/dispatch-intents/ready",
            get(handlers::dispatch_intents::list_ready),
        )
        .route(
            "/internal/v1/dispatch-intents/{dispatchIntentId}/owner-assistance-resume-evidence",
            get(handlers::dispatch_intents::owner_assistance_resume_evidence),
        )
        .route(
            "/internal/v1/worklists/assigned-to-me",
            get(handlers::worklists::assigned_to_me),
        )
        .route(
            "/internal/v1/worklists/creator-owned-drafts",
            get(handlers::worklists::creator_owned_drafts),
        )
        // Self-projection
        .route(
            "/internal/v1/principals/me",
            put(handlers::self_projection::self_project_handler),
        )
        // Caller-scoped domain discovery
        .route(
            "/internal/v1/principals/me/domains",
            get(handlers::self_projection::list_my_domains_handler),
        )
        // Domain member management
        .route(
            "/internal/v1/domains/{domainId}/members",
            get(handlers::domain_members::list_members),
        )
        .route(
            "/internal/v1/domains/{domainId}/members/{principalId}",
            put(handlers::domain_members::add_member),
        )
        .route(
            "/internal/v1/domains/{domainId}/members/{principalId}",
            delete(handlers::domain_members::remove_member),
        )
        // GLOBAL_WORKFLOW_COORDINATOR domain management (agent-facing,
        // non-admin): create domain / set domain owner. Scope
        // `workflow.execute` + server-side role verification.
        // SVC_WORKFLOW_COORDINATOR_CONTROL_PLANE_V1 adds the control-plane
        // surfaces: list/get (read), PATCH displayName, GET owner, and
        // binding-reconcile plan/apply. Read methods are NOT layered under
        // the write guard; writes are (same gate as create/set-owner).
        .route(
            "/internal/v1/domains",
            get(handlers::coordinator_domains::list_domains).post(
                handlers::coordinator_domains::create_domain.layer(middleware::from_fn_with_state(
                    state.clone(),
                    canary_guard::canary_write_guard,
                )),
            ),
        )
        .route(
            "/internal/v1/domains/{domainId}",
            get(handlers::coordinator_domains::get_domain).patch(
                handlers::coordinator_domains::update_domain.layer(middleware::from_fn_with_state(
                    state.clone(),
                    canary_guard::canary_write_guard,
                )),
            ),
        )
        .route(
            "/internal/v1/domains/{domainId}/owner",
            get(handlers::coordinator_domains::get_domain_owner).put(
                handlers::coordinator_domains::set_domain_owner.layer(
                    middleware::from_fn_with_state(state.clone(), canary_guard::canary_write_guard),
                ),
            ),
        )
        .route(
            "/internal/v1/domains/{domainId}/binding-reconcile/plan",
            post(handlers::coordinator_domains::binding_reconcile_plan),
        )
        .route(
            "/internal/v1/domains/{domainId}/binding-reconcile/apply",
            post(
                handlers::coordinator_domains::binding_reconcile_apply.layer(
                    middleware::from_fn_with_state(state.clone(), canary_guard::canary_write_guard),
                ),
            ),
        )
        // Domain Owner Definition management
        .route(
            "/internal/v1/domains/{domainId}/definitions",
            get(handlers::definitions::list_definitions),
        )
        .route(
            "/internal/v1/domains/{domainId}/definitions/{definitionId}",
            get(handlers::definitions::get_definition_detail),
        )
        .route(
            "/internal/v1/domains/{domainId}/definitions/{definitionId}/versions/{versionId}",
            get(handlers::definitions::get_definition_version_detail),
        )
        .route(
            "/internal/v1/domains/{domainId}/definitions",
            post(handlers::definitions::create_definition).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/domains/{domainId}/definitions/{definitionId}/versions",
            post(handlers::definitions::create_draft_version).layer(
                middleware::from_fn_with_state(state.clone(), canary_guard::canary_write_guard),
            ),
        )
        .route(
            "/internal/v1/domains/{domainId}/definitions/{definitionId}/draft",
            put(handlers::definitions::replace_draft_graph).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/domains/{domainId}/definitions/{definitionId}/publish",
            post(handlers::definitions::publish_version).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        .route(
            "/internal/v1/domains/{domainId}/definitions/{definitionId}/archive",
            post(handlers::definitions::archive_definition).layer(middleware::from_fn_with_state(
                state.clone(),
                canary_guard::canary_write_guard,
            )),
        )
        // Provisioning endpoints
        .route(
            "/internal/v1/admin/principals",
            post(handlers::provisioning::principals::create),
        )
        .route(
            "/internal/v1/admin/principals/{principalId}",
            get(handlers::provisioning::principals::get),
        )
        .route(
            "/internal/v1/admin/domains",
            post(handlers::provisioning::domains::create),
        )
        .route(
            "/internal/v1/admin/domains/{domainId}",
            get(handlers::provisioning::domains::get),
        )
        .route(
            "/internal/v1/admin/domains/{domainId}/role-bindings/{principalId}",
            put(handlers::provisioning::role_bindings::create),
        )
        .route(
            "/internal/v1/admin/domains/{domainId}/role-bindings/{principalId}",
            delete(handlers::provisioning::role_bindings::delete),
        )
        .route(
            "/internal/v1/admin/domains/{domainId}/owner",
            put(handlers::provisioning::role_bindings::replace_domain_owner),
        )
        // Global (domain-independent) role bindings
        .route(
            "/internal/v1/admin/global-role-bindings/{principalId}",
            put(handlers::provisioning::global_role_bindings::create),
        )
        .route(
            "/internal/v1/admin/global-role-bindings/{principalId}",
            delete(handlers::provisioning::global_role_bindings::delete),
        )
        .route(
            "/internal/v1/admin/definition-versions/{definitionVersionId}",
            get(handlers::provisioning::definitions::get),
        )
        // SVC_WORKFLOW_DEFINITION_INPUT_CONTRACT_MEMBER_READ_V1: caller-scoped
        // read of a PUBLISHED version's input contract, gated server-side by
        // the exact create-instance admission predicate. Not an admin route;
        // no management data in the payload.
        .route(
            "/internal/v1/definition-versions/{definitionVersionId}/input-contract",
            get(handlers::definitions::get_definition_version_input_contract),
        )
        .fallback(|| async {
            error::ApiError::new(StatusCode::NOT_FOUND, "route_not_found", "route not found")
        })
        .method_not_allowed_fallback(|| async {
            error::ApiError::new(
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "method not allowed",
            )
        })
        .layer(middleware::from_fn(admission_diagnostic::correlate))
        .layer(PropagateRequestIdLayer::new(request_id.clone()))
        .layer(SetRequestIdLayer::new(request_id, MakeRequestUuid))
        .layer(
            ServiceBuilder::new()
                .layer(HandleErrorLayer::new(handle_service_error))
                .timeout(Duration::from_secs(config.request_timeout_seconds)),
        )
        .layer(DefaultBodyLimit::max(config.request_body_max_bytes))
        .layer(TraceLayer::new_for_http().make_span_with(request_span))
        .with_state(state)
}

async fn handle_service_error(error: BoxError) -> error::ApiError {
    if error.is::<tower::timeout::error::Elapsed>() {
        error::ApiError::new(
            StatusCode::REQUEST_TIMEOUT,
            "request_timeout",
            "request timed out",
        )
    } else {
        tracing::error!(error = %error, "unhandled HTTP service error");
        error::ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "internal service error",
        )
    }
}
