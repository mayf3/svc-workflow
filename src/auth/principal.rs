//! Authenticated workflow principal with auth context.

use std::collections::HashSet;

use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;

use crate::domain::ids::PrincipalId;
use crate::http::error::ApiError;
use crate::http::AppState;

use super::auth_context::AuthContext;

/// Authenticated principal extracted from a verified Auth V1 JWT.
///
/// Carries both the domain identity (`principal_id`) and the structured
/// authentication context for audit logging.
#[derive(Debug, Clone)]
pub struct AuthenticatedPrincipal {
    pub principal_id: PrincipalId,
    scopes: HashSet<String>,
    pub auth_context: AuthContext,
}

impl AuthenticatedPrincipal {
    /// Internal constructor used by verifiers.
    pub(crate) fn new_with_context(
        principal_id: PrincipalId,
        scopes: HashSet<String>,
        auth_context: AuthContext,
    ) -> Self {
        Self {
            principal_id,
            scopes,
            auth_context,
        }
    }

    pub fn has_scope(&self, required: &str) -> bool {
        self.scopes.contains(required)
    }
}

impl FromRequestParts<AppState> for AuthenticatedPrincipal {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let value = parts
            .headers
            .get(AUTHORIZATION)
            .ok_or_else(|| ApiError::unauthorized("unauthenticated", "bearer token is required"))?;
        let value = value.to_str().map_err(|_| {
            ApiError::unauthorized("unauthenticated", "authorization header is invalid")
        })?;
        let token = value.strip_prefix("Bearer ").ok_or_else(|| {
            ApiError::unauthorized("unauthenticated", "authorization scheme must be Bearer")
        })?;
        if token.is_empty() {
            return Err(ApiError::unauthorized(
                "unauthenticated",
                "bearer token is required",
            ));
        }

        let principal = state.auth_verifier.verify(token).await?;
        let path = parts.uri.path();
        if crate::http::is_execution_receipt(path) || crate::http::is_delivery_read(path)
            || crate::http::is_sealed_wake(path) {
            // The receipt reader owns durable, redacted audit. Malformed query
            // fields and caller-controlled request IDs must stay out of traces.
            return Ok(principal);
        }
        if crate::http::is_timer_route(path) {
            // Keep caller-supplied request IDs, queries and arbitrary token
            // claims out of the timer and fast-feedback audit trail.
            tracing::info!(event = "timer_request_authenticated", path, sub = %principal.principal_id);
            return Ok(principal);
        }

        let request_id = parts
            .headers
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("-")
            .to_string();

        let endpoint = parts
            .uri
            .path_and_query()
            .map(|pq| {
                format!(
                    "{} {} {}",
                    parts.method.as_str(),
                    pq.path(),
                    pq.query().unwrap_or("")
                )
            })
            .unwrap_or_else(|| parts.method.to_string());

        // Structured audit logging.
        principal.auth_context.log_audit(&endpoint, &request_id);

        Ok(principal)
    }
}

/// CTR-ADH-002/003: Authenticated canonical human caller for `/decision-questions*`
/// and `/answers*` routes only (`token_use=workflow_decision_human`, `principal_type=human`).
#[derive(Debug, Clone)]
pub struct AuthenticatedDecisionHuman(pub AuthenticatedPrincipal);

impl FromRequestParts<AppState> for AuthenticatedDecisionHuman {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let value = parts
            .headers
            .get(AUTHORIZATION)
            .ok_or_else(|| ApiError::unauthorized("unauthenticated", "bearer token is required"))?;
        let value = value.to_str().map_err(|_| {
            ApiError::unauthorized("unauthenticated", "authorization header is invalid")
        })?;
        let token = value.strip_prefix("Bearer ").ok_or_else(|| {
            ApiError::unauthorized("unauthenticated", "authorization scheme must be Bearer")
        })?;
        if token.is_empty() {
            return Err(ApiError::unauthorized(
                "unauthenticated",
                "bearer token is required",
            ));
        }
        let principal = state.auth_verifier.verify_decision_human(token).await?;
        let request_id = parts
            .headers
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("-")
            .to_string();
        let endpoint = parts
            .uri
            .path_and_query()
            .map(|pq| format!("{} {}", parts.method.as_str(), pq.path()))
            .unwrap_or_else(|| parts.method.to_string());
        principal.auth_context.log_audit(&endpoint, &request_id);
        Ok(Self(principal))
    }
}
