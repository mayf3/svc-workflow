//! Create and detail endpoints.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::Json;

use crate::application::workflow_instance::authorized_actions::ActionCredential;
use crate::application::workflow_instance::create::create_workflow_instance;
use crate::application::workflow_instance::query_types::{
    GetWorkflowInstanceDetail, ListDomainInstances, ListGlobalInstances, StatusFilter,
    TimeUuidCursor,
};
use crate::auth::AuthenticatedPrincipal;
use crate::domain::enums::WorkflowExecutionClass;
use crate::domain::ids::{DefinitionVersionId, DomainId, WorkflowInstanceId};
use crate::domain::workflow_instance::commands::CreateWorkflowInstanceCommand;
use crate::http::dto::{
    parse_current_executor_type_param, parse_lifecycle_param, parse_status_param,
    CreateWorkflowInstanceRequest, CreateWorkflowInstanceResponse, DomainInstanceQuery,
    GlobalInstanceQuery,
};
use crate::http::error::ApiError;
use crate::http::AppState;
use crate::store::postgres::admission_gate::AdmissionGate;

use super::{idempotency_key, path_uuid, require_scope};

pub(crate) async fn create(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    headers: HeaderMap,
    payload: Result<Json<CreateWorkflowInstanceRequest>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let key = idempotency_key(&headers)?;
    let Json(payload) = payload.map_err(ApiError::from_json_rejection)?;
    if payload
        .external_reference
        .as_ref()
        .is_some_and(|value| value.chars().count() > 512)
    {
        return Err(ApiError::unprocessable(
            "invalid_input",
            "externalReference must not exceed 512 characters",
        ));
    }
    // Work execution class (SVC_WORKFLOW_WORK_EXECUTION_CLASS_V1). The
    // closed-enum check is handler-side on purpose: serde-level enum typing
    // would surface 400, but the frozen contract is 422 invalid_input.
    let execution_class = match payload.execution_class.as_deref() {
        None | Some("BUSINESS") => WorkflowExecutionClass::Business,
        Some("NON_BUSINESS_TEST") => WorkflowExecutionClass::NonBusinessTest,
        Some(_) => {
            return Err(ApiError::unprocessable(
                "invalid_input",
                "executionClass must be BUSINESS or NON_BUSINESS_TEST",
            ));
        }
    };
    let command = CreateWorkflowInstanceCommand {
        principal_id: principal.principal_id,
        idempotency_key: key,
        command_schema_version: "v1".to_string(),
        domain_id: DomainId::from_uuid(payload.domain_id),
        definition_version_id: DefinitionVersionId::from_uuid(payload.definition_version_id),
        execution_class,
        external_reference: payload.external_reference,
        external_url: payload.external_url,
        metadata: payload.metadata,
        context_payload: payload.context_payload,
    };
    // Canonical identity admission gate (CTR-CIR-003): `Some` only when the
    // deployment enabled admission; dormant mode keeps existing behavior.
    let admission =
        AdmissionGate::new(state.admission_client.as_ref()).with_pool(Some(&state.pool));
    let result = create_workflow_instance(&state.pool, admission, command)
        .await
        .map_err(ApiError::from_create)?;
    let response = CreateWorkflowInstanceResponse::from(result);
    let location = format!(
        "/internal/v1/workflow-instances/{}",
        response.workflow_instance_id
    );
    let location = HeaderValue::from_str(&location).map_err(|_| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_consistency_error",
            "failed to construct response location",
        )
    })?;
    Ok((
        StatusCode::CREATED,
        [("location", location)],
        Json(response),
    ))
}

pub(crate) async fn detail(
    State(state): State<AppState>,
    principal: Result<AuthenticatedPrincipal, ApiError>,
    Path(workflow_instance_id): Path<String>,
    headers: HeaderMap,
    peer: Option<axum::Extension<crate::http::m5_channel::Peer>>,
    uri: axum::http::Uri,
    method: axum::http::Method,
) -> Result<axum::response::Response, ApiError> {
    if crate::http::m5::negotiated(&headers) {
        return Ok(crate::http::m5::detail(
            &state,
            principal,
            peer,
            headers,
            &workflow_instance_id,
            uri.query().is_none() && method == axum::http::Method::GET,
        )
        .await);
    }
    let principal = principal?;
    require_scope(&principal, "workflow.read")?;
    let workflow_instance_id = path_uuid(&workflow_instance_id)?;
    let detail = state
        .query_service
        .get_workflow_instance_detail_with_authorized_actions(
            GetWorkflowInstanceDetail {
                actor_principal_id: principal.principal_id.into_uuid(),
                workflow_instance_id,
            },
            ActionCredential {
                execute_scope: principal.has_scope("workflow.execute"),
                write_gate_open: state.auth_v1_canary_config.write_enabled,
                max_returns_per_edge: state.execution_control.max_returns_per_edge,
            },
        )
        .await
        .map_err(ApiError::from_query)?;
    Ok(Json(detail).into_response())
}

/// GET /internal/v1/workflow-instances/domain
///
/// Returns a paginated, filtered list of all instances in a domain.
/// Only callable by principals with the DOMAIN_OWNER role for the
/// specified domain.
pub(crate) async fn domain_list(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    query: Result<Query<DomainInstanceQuery>, QueryRejection>,
) -> Result<
    Json<
        crate::application::workflow_instance::query_types::Page<
            crate::application::workflow_instance::query_types::DomainInstanceSummary,
        >,
    >,
    ApiError,
> {
    require_scope(&principal, "workflow.read")?;
    let Query(query) = query.map_err(ApiError::from_query_rejection)?;

    // Validate lifecycle parameter (422 for invalid values)
    let lifecycle = query
        .parse_lifecycle()
        .map_err(|(code, msg)| ApiError::unprocessable(code, msg))?;

    // Validate status parameter (422 for invalid values)
    let status_explicit = query
        .parse_status()
        .map_err(|(code, msg)| ApiError::unprocessable(code, msg))?;

    // Resolve default status:
    // - status explicitly provided → use it
    // - status omitted, lifecycle provided → status=all (keep existing
    //   lifecycle callers' results unchanged)
    // - both omitted → status=active (new default: hide cancelled/archived)
    let status = status_explicit.unwrap_or(match lifecycle {
        Some(_) => StatusFilter::All,
        None => StatusFilter::Active,
    });

    // Parse cursor
    let before = parse_domain_cursor(query.before_created_at, query.before_id)?;

    let result = state
        .query_service
        .list_domain_instances(ListDomainInstances {
            actor_principal_id: principal.principal_id.into_uuid(),
            domain_id: query.domain_id,
            before,
            limit: query.limit,
            definition_key: query.definition_key,
            lifecycle,
            current_node_key: query.current_node_key,
            assignee_principal_id: query.assignee_principal_id,
            status,
        })
        .await
        .map_err(ApiError::from_query)?;

    Ok(Json(result))
}

/// GET /internal/v1/workflow-instances/global
///
/// Returns a paginated, filtered list of instance summaries across ALL
/// domains. Only callable by principals holding the formal
/// `GLOBAL_WORKFLOW_COORDINATOR` role (enforced server-side by the query
/// service). The projection is `GlobalInstanceSummary` — instance detail
/// and submission payloads are never returned.
pub(crate) async fn global_list(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    query: Result<Query<GlobalInstanceQuery>, QueryRejection>,
) -> Result<
    Json<
        crate::application::workflow_instance::query_types::Page<
            crate::application::workflow_instance::query_types::GlobalInstanceSummary,
        >,
    >,
    ApiError,
> {
    require_scope(&principal, "workflow.read")?;
    let Query(query) = query.map_err(ApiError::from_query_rejection)?;

    // Validate lifecycle parameter (422 for invalid values)
    let lifecycle = parse_lifecycle_param(&query.lifecycle)
        .map_err(|(code, msg)| ApiError::unprocessable(code, msg))?;

    // Validate status parameter (422 for invalid values)
    let status_explicit = parse_status_param(&query.status)
        .map_err(|(code, msg)| ApiError::unprocessable(code, msg))?;

    // Resolve default status (same semantics as the domain list):
    // - status explicitly provided → use it
    // - status omitted, lifecycle provided → status=all
    // - both omitted → status=active (hide cancelled/archived)
    let status = status_explicit.unwrap_or(match lifecycle {
        Some(_) => StatusFilter::All,
        None => StatusFilter::Active,
    });

    let current_executor_type = parse_current_executor_type_param(&query.current_executor_type)
        .map_err(|(code, msg)| ApiError::unprocessable(code, msg))?;

    // Parse cursor
    let before = parse_domain_cursor(query.before_created_at, query.before_id)?;

    let result = state
        .query_service
        .list_global_instances(ListGlobalInstances {
            actor_principal_id: principal.principal_id.into_uuid(),
            before,
            limit: query.limit,
            definition_key: query.definition_key,
            lifecycle,
            current_node_key: query.current_node_key,
            assignee_principal_id: query.assignee_principal_id,
            status,
            current_executor_type,
        })
        .await
        .map_err(ApiError::from_query)?;

    Ok(Json(result))
}

/// Parse the composite cursor for domain instance pagination.
///
/// Both `beforeCreatedAt` and `beforeId` must be present together, or both
/// absent. Invalid or malformed values produce a 422 Unprocessable Entity.
fn parse_domain_cursor(
    before_created_at: Option<String>,
    before_id: Option<String>,
) -> Result<Option<TimeUuidCursor>, ApiError> {
    match (before_created_at, before_id) {
        (None, None) => Ok(None),
        (Some(created_at), Some(id)) => {
            let created_at = chrono::DateTime::parse_from_rfc3339(&created_at)
                .map_err(|_| {
                    ApiError::unprocessable(
                        "invalid_cursor",
                        "beforeCreatedAt must be an RFC 3339 timestamp",
                    )
                })?
                .with_timezone(&chrono::Utc);
            let id = uuid::Uuid::parse_str(&id).map_err(|_| {
                ApiError::unprocessable("invalid_cursor", "beforeId must be a valid UUID")
            })?;
            Ok(Some(TimeUuidCursor { created_at, id }))
        }
        (Some(_), None) => Err(ApiError::unprocessable(
            "invalid_cursor",
            "beforeCreatedAt requires beforeId",
        )),
        (None, Some(_)) => Err(ApiError::unprocessable(
            "invalid_cursor",
            "beforeId requires beforeCreatedAt",
        )),
    }
}

pub(crate) async fn readiness(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(instance): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_scope(&principal, "workflow.read")?;
    let id = path_uuid(&instance)?;
    crate::store::postgres::workflow_instance_repository::prerequisite::read(
        &state.pool,
        principal.principal_id.into_uuid(),
        id,
    )
    .await
    .map(Json)
    .map_err(ApiError::from_query)
}

pub(crate) async fn delivery(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    request: axum::extract::Request,
) -> Result<axum::response::Response, ApiError> {
    use crate::application::workflow_instance::query_types::WorkflowQueryError;
    use crate::store::postgres::workflow_instance_repository::delivery_read::{read, Read};
    let (parts, body) = request.into_parts();
    let id = if parts.method == axum::http::Method::GET
        && parts.uri.query().is_none()
        && axum::body::to_bytes(body, 0).await.is_ok()
    {
        parts
            .uri
            .path()
            .strip_prefix("/internal/v1/workflow-instances/")
            .and_then(|p| p.strip_suffix("/delivery"))
            .and_then(|s| {
                uuid::Uuid::parse_str(s)
                    .ok()
                    .filter(|id| id.to_string() == s)
            })
    } else {
        None
    };
    let result = read(
        &state.pool,
        principal.principal_id.into_uuid(),
        principal.has_scope("workflow.read"),
        id,
    )
    .await
    .map_err(|_| {
        ApiError::service_unavailable("delivery_unavailable", "delivery read unavailable")
    })?;
    match result {
        Read::Allowed(value) => Ok((
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(value),
        )
            .into_response()),
        Read::Malformed => Err(ApiError::bad_request(
            "invalid_request",
            "invalid delivery query",
        )),
        Read::NoScope => Err(ApiError::forbidden()),
        Read::Invisible => Err(ApiError::from_query(
            WorkflowQueryError::WorkflowInstanceNotFoundOrNotVisible,
        )),
    }
}
