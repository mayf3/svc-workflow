//! Only this route family accepts the dedicated human work-item credentials.
use crate::auth::work_item::Actor;
use crate::http::{error::ApiError, work_item_channel::ClientBinding, AppState};
use crate::store::postgres::{
    admission_gate::AdmissionGate, workflow_instance_repository::human_work_items as items,
};
use axum::{
    extract::{
        rejection::{JsonRejection, QueryRejection},
        Path, Query, State,
    },
    http::{header::CACHE_CONTROL, HeaderMap},
    response::{IntoResponse, Response},
    Extension, Json,
};

fn unique<'a>(h: &'a HeaderMap, k: &'static str) -> Option<&'a str> {
    let mut v = h.get_all(k).iter();
    let s = v.next()?.to_str().ok()?;
    (v.next().is_none() && !s.is_empty()).then_some(s)
}

fn key(headers: &HeaderMap) -> Result<String, ApiError> {
    unique(headers, "idempotency-key").ok_or_else(|| {
        ApiError::bad_request(
            "invalid_idempotency_key",
            "exactly one Idempotency-Key is required",
        )
    })?;
    super::idempotency_key(headers)
}

async fn actor(
    s: &AppState,
    h: &HeaderMap,
    peer: Option<Extension<ClientBinding>>,
) -> Result<(Actor, i64), ApiError> {
    // No credential precedence: this route never accepts a general bearer,
    // including when the caller also supplies a valid dedicated attestation.
    let missing = || ApiError::unauthorized("unauthenticated", "work item attestation required");
    if h.contains_key("authorization") {
        return Err(missing());
    }
    let Extension(binding) = peer.ok_or_else(missing)?;
    let token = unique(h, "work-item-attestation").ok_or_else(missing)?;
    let actor = s
        .auth_verifier
        .work_item_actor(token, &s.auth_v1_canary_config)
        .await?;
    if binding.client != actor.client
        || binding.domain != actor.domain
        || actor.expires > binding.expires
    {
        return Err(ApiError::forbidden());
    }
    Ok((actor, binding.expires))
}

pub(crate) async fn list(
    State(s): State<AppState>,
    h: HeaderMap,
    peer: Option<Extension<ClientBinding>>,
    page: Result<Query<items::Page>, QueryRejection>,
) -> Result<Response, ApiError> {
    let (a, _) = actor(&s, &h, peer).await?;
    if h.contains_key("work-item-confirmation") {
        return Err(ApiError::unauthorized(
            "unexpected_confirmation",
            "read requires attestation only",
        ));
    }
    let Query(p) =
        page.map_err(|_| ApiError::bad_request("invalid_page", "invalid work item query"))?;
    let out = items::list(
        &s.pool,
        &a,
        p,
        s.execution_control.max_returns_per_edge,
        &s.work_item_authority,
    )
    .await?;
    Ok(([(CACHE_CONTROL, "no-store")], Json(out)).into_response())
}

pub(crate) async fn one(
    State(s): State<AppState>,
    h: HeaderMap,
    peer: Option<Extension<ClientBinding>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let (a, _) = actor(&s, &h, peer).await?;
    if h.contains_key("work-item-confirmation") {
        return Err(ApiError::unauthorized(
            "unexpected_confirmation",
            "read requires attestation only",
        ));
    }
    let out = items::one(
        &s.pool,
        &a,
        super::path_uuid(&id)?,
        s.execution_control.max_returns_per_edge,
        &s.work_item_authority,
    )
    .await?;
    Ok(([(CACHE_CONTROL, "no-store")], Json(out)).into_response())
}

pub(crate) async fn receipt(
    State(s): State<AppState>,
    h: HeaderMap,
    peer: Option<Extension<ClientBinding>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let (a, _) = actor(&s, &h, peer).await?;
    if h.contains_key("work-item-confirmation") {
        return Err(ApiError::unauthorized(
            "unexpected_confirmation",
            "read requires attestation only",
        ));
    }
    let (_, out) = items::receipt(&s.pool, &a, super::path_uuid(&id)?, &key(&h)?).await?;
    Ok(([(CACHE_CONTROL, "no-store")], Json(out)).into_response())
}

pub(crate) async fn submit(
    State(s): State<AppState>,
    h: HeaderMap,
    peer: Option<Extension<ClientBinding>>,
    Path(id): Path<String>,
    body: Result<Json<items::Choice>, JsonRejection>,
) -> Result<Response, ApiError> {
    let (a, expires) = actor(&s, &h, peer).await?;
    let proof = unique(&h, "work-item-confirmation").ok_or_else(|| {
        ApiError::unauthorized("missing_confirmation", "one signed confirmation required")
    })?;
    let c = s.auth_verifier.work_item_confirmation(proof, &a).await?;
    if c.exp > expires {
        return Err(ApiError::forbidden());
    }
    let Json(b) =
        body.map_err(|_| ApiError::bad_request("invalid_choice", "invalid submission body"))?;
    b.matches(super::path_uuid(&id)?, &key(&h)?, &c)?;
    let admission = AdmissionGate::new(s.admission_client.as_ref()).with_pool(Some(&s.pool));
    let (status, out) = items::submit(
        &s.pool,
        admission,
        &a,
        c,
        b,
        s.execution_control.max_returns_per_edge,
        &s.work_item_authority,
    )
    .await?;
    Ok((status, [(CACHE_CONTROL, "no-store")], Json(out)).into_response())
}
