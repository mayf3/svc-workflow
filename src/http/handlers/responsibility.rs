//! WPB-B2/B-3 责任链 internal 端点（阶段 1.3 G1 + 阶段 2B M2 接线）。
//!
//! 路由（`/internal/v1/responsibilities/...`）——鉴权与 wake 完全同型：
//! `workflow.execute` scope + 服务端 `GLOBAL_SCHEDULER_READ` 绑定校验
//! （wake.rs 的 `has_global_scheduler_read` 复用；OBO poller 不要求 direct token）。
//!
//! 契约：`wpb-cross-stack-data-contract-v1.json` —— register 请求体 = CP1
//! 12 键 snake_case wire（`toResponsibilityRegistration` 输出），逐字段落
//! `workflow_responsibility_records`（0033）。零臆造字段。
//!
//! 全部写路径委托 `store::postgres::responsibility_chain`（唯一持久实现，
//! 无第二套 Schema）。

use axum::extract::{Path, State};
use axum::Json;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::AuthenticatedPrincipal;
use crate::http::error::ApiError;
use crate::http::handlers::require_scope;
use crate::http::handlers::wake::has_global_scheduler_read;
use crate::http::AppState;
use crate::store::postgres::responsibility_chain::{
    self, AckOutcome, ClaimOutcome, EffectEvidence, RegisterOutcome, ResponsibilityRegistration,
};

async fn authorize(
    state: &AppState,
    principal: &AuthenticatedPrincipal,
    operation: &'static str,
) -> Result<String, ApiError> {
    let actor = principal.principal_id.into_uuid();
    let (reason, error) = if let Err(e) = require_scope(principal, "workflow.execute") {
        ("scope_required", e)
    } else if !has_global_scheduler_read(state, principal).await? {
        (
            "scheduler_read_role_required",
            ApiError::new(
                axum::http::StatusCode::FORBIDDEN,
                "scheduler_read_role_required",
                "caller must hold the GLOBAL_SCHEDULER_READ role",
            ),
        )
    } else {
        return Ok(actor.to_string());
    };

    let audit = sqlx::query(
        "INSERT INTO workflow_security_audits
             (audit_id, principal_id, action, resource_type, details)
         VALUES ($1, $2, 'RESPONSIBILITY_WRITE_DENIED', 'RESPONSIBILITY', $3)",
    )
    .bind(Uuid::new_v4())
    .bind(actor)
    .bind(json!({"operation":operation, "reason":reason}))
    .execute(&state.pool)
    .await;
    // A known denial stays a 403 even when its audit cannot be confirmed.
    // Do not log a token, a body or the database's rendering of a failed row.
    if !matches!(audit, Ok(ref row) if row.rows_affected() == 1) {
        tracing::error!(operation, reason, "responsibility denial audit unavailable");
        return Err(error.with_details(json!({"audit":"unavailable"})));
    }
    Err(error)
}

fn registration(mut body: Value) -> Result<ResponsibilityRegistration, ApiError> {
    let fields = body
        .as_object_mut()
        .ok_or_else(|| missing_field("request_body"))?;
    if !fields.get("effect_evidence").is_some_and(|v| {
        v.is_string() && serde_json::from_value::<EffectEvidence>(v.clone()).is_ok()
    }) {
        return Err(ApiError::unprocessable(
            "invalid_effect_evidence",
            "invalid effect_evidence",
        ));
    }
    if !fields.contains_key("original_op_key") {
        return Err(missing_field("original_op_key"));
    }
    // Preserve absent-field defaults only where the contract allows them.
    // Supplied coordinates must be decoded exactly, never narrowed or erased.
    fields
        .entry("recovery_owner_role")
        .or_insert_with(|| json!("domain_owner"));
    if fields.get("effect_evidence").and_then(Value::as_str) != Some("effect_unknown") {
        fields
            .entry("wait_reason")
            .or_insert_with(|| json!("unspecified"));
    }
    let reg: ResponsibilityRegistration = serde_json::from_value(body).map_err(|_| {
        ApiError::unprocessable(
            "invalid_responsibility_registration",
            "invalid responsibility registration",
        )
    })?;
    if reg.generation.is_some_and(|g| g <= 0) {
        return Err(ApiError::unprocessable(
            "invalid_generation",
            "generation must be positive",
        ));
    }
    Ok(reg)
}

fn request_lease(body: &Value) -> Result<i64, ApiError> {
    if body.is_object() && body.get("lease_secs").is_none() {
        return Ok(30);
    }
    body.get("lease_secs")
        .and_then(Value::as_i64)
        .filter(|s| responsibility_chain::lease_interval(*s).is_some())
        .ok_or_else(|| ApiError::unprocessable("invalid_lease", "invalid lease_secs"))
}

/// POST /internal/v1/responsibilities —— CP1 失败登记（12 键 wire 原样落 0033）。
pub(crate) async fn register(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let actor = authorize(&state, &principal, "register").await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let reg = registration(body)?;
    if reg.effect_evidence == EffectEvidence::MissingPreconditionOrAuth
        && reg
            .wake_condition
            .as_deref()
            .unwrap_or_default()
            .trim()
            .is_empty()
    {
        return Err(missing_field("wake_condition"));
    }
    if reg.effect_evidence == EffectEvidence::EffectUnknown && reg.wait_reason.trim().is_empty() {
        return Err(missing_field("wait_reason"));
    }
    let outcome = responsibility_chain::register_failure(&state.pool, &reg)
        .await
        .map_err(storage_error)?;
    // WPBC-LEAK-V1：终态实例 → 200 terminal_noop 零行写入；同键 open 已存在
    // → 幂等返回原记录（调用方仅断言 2xx + 宽松 JSON，零报错风暴）。
    let (record, is_noop) = match outcome {
        RegisterOutcome::Inserted(ref r) => (r, false),
        RegisterOutcome::Existing(ref r) => (r, true),
        RegisterOutcome::TerminalNoop => {
            tracing::info!(actor = %actor, instance = %reg.workflow_instance_id, "wpb responsibility register noop — terminal instance");
            return Ok(Json(json!({
                "responsibilityId": Value::Null,
                "status": "terminal_noop",
                "claimEpoch": 0,
                "effectEvidence": reg.effect_evidence.as_db(),
                "originalOpKey": reg.original_op_key,
            })));
        }
    };
    tracing::info!(responsibility_id = %record.responsibility_id, actor = %actor, idempotent = is_noop, "wpb responsibility registered");
    Ok(Json(json!({
        "responsibilityId": record.responsibility_id,
        "status": record.status,
        "claimEpoch": record.claim_epoch,
        "effectEvidence": record.effect_evidence,
        "originalOpKey": record.original_op_key,
    })))
}

/// POST /internal/v1/responsibilities/{id}/claim —— CP2 CAS 认领（恰一胜）。
pub(crate) async fn claim(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(responsibility_id): Path<Uuid>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let actor = authorize(&state, &principal, "claim").await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let expected_epoch = body
        .get("expected_epoch")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                "missing_field",
                "required field missing: expected_epoch",
            )
        })?;
    let lease_secs = request_lease(&body)?;
    match responsibility_chain::claim(
        &state.pool,
        responsibility_id,
        expected_epoch,
        &actor,
        lease_secs,
    )
    .await
    .map_err(storage_error)?
    {
        ClaimOutcome::Won { claim_epoch } => Ok(Json(json!({
            "outcome": "won", "claimEpoch": claim_epoch, "actor": actor,
        }))),
        ClaimOutcome::Lost { current_epoch } => Ok(Json(json!({
            "outcome": "lost", "currentEpoch": current_epoch,
        }))),
    }
}

/// POST /internal/v1/responsibilities/{id}/ack —— CP2 ACK 版本仲裁
/// （旧 epoch 迟到 ACK → 响应 outcome=late_ack_rejected；审计已由持久层同事务落盘）。
pub(crate) async fn ack(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(responsibility_id): Path<Uuid>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let actor = authorize(&state, &principal, "ack").await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let ack_epoch = body
        .get("ack_epoch")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                "missing_field",
                "required field missing: ack_epoch",
            )
        })?;
    match responsibility_chain::acknowledge(&state.pool, responsibility_id, ack_epoch, &actor)
        .await
        .map_err(storage_error)?
    {
        AckOutcome::Applied { claim_epoch } => Ok(Json(json!({
            "outcome": "applied", "claimEpoch": claim_epoch,
        }))),
        AckOutcome::LateRejected {
            ack_epoch,
            current_epoch,
        } => Ok(Json(json!({
            "outcome": "late_ack_rejected",
            "ackEpoch": ack_epoch,
            "currentEpoch": current_epoch,
            "audit": "late_ack_rejected persisted",
        }))),
    }
}

/// POST /internal/v1/responsibilities/{id}/takeover —— CP2 租约超时接管
/// （仅责任转移 epoch+1；绝不改写 effect 语义、绝不重发）。
pub(crate) async fn takeover(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(responsibility_id): Path<Uuid>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let actor = authorize(&state, &principal, "takeover").await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let lease_secs = request_lease(&body)?;
    let epoch =
        responsibility_chain::take_over_timeout(&state.pool, responsibility_id, &actor, lease_secs)
            .await
            .map_err(storage_error)?;
    Ok(Json(
        json!({"takenOver": epoch.is_some(), "claimEpoch": epoch}),
    ))
}

/// POST /internal/v1/responsibilities/{id}/rewind —— CP4 资格回卷
/// （仅 `trusted_not_executed` 的已接受合同重入路径；58 归档/取消硬围栏内建）。
pub(crate) async fn rewind(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(responsibility_id): Path<Uuid>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let actor = authorize(&state, &principal, "rewind").await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let command_id = body
        .get("command_id")
        .map(|value| {
            value
                .as_str()
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| {
                    ApiError::new(
                        axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                        "invalid_command_id",
                        "command_id must be a UUID string",
                    )
                })
        })
        .transpose()?;
    let rewound = responsibility_chain::rewind_with_command(
        &state.pool,
        responsibility_id,
        &actor,
        command_id,
    )
    .await
    .map_err(storage_error)?;
    Ok(Json(
        json!({"rewound": rewound, "keyConstraint": "original_op_key_only"}),
    ))
}

/// POST /internal/v1/responsibilities/{id}/close-ac —— CP4 原 AC 闭环
/// （仅当原 visit 激活已闭包 = 原 AC 满足时置 resolved）。
pub(crate) async fn close_ac(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(responsibility_id): Path<Uuid>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let actor = authorize(&state, &principal, "close-ac").await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let expected_epoch = body
        .get("expected_epoch")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                "missing_field",
                "required field missing: expected_epoch",
            )
        })?;
    let closed = responsibility_chain::close_on_ac_satisfied(
        &state.pool,
        responsibility_id,
        expected_epoch,
        &actor,
    )
    .await
    .map_err(storage_error)?;
    Ok(Json(json!({"closed": closed})))
}

fn missing_field(name: &'static str) -> ApiError {
    ApiError::new(
        axum::http::StatusCode::UNPROCESSABLE_ENTITY,
        "missing_field",
        "required field missing",
    )
    .with_details(json!({"field":name}))
}

fn storage_error(e: sqlx::Error) -> ApiError {
    tracing::error!(error = %e, "responsibility chain storage failure");
    ApiError::service_unavailable("service_unavailable", "storage is unavailable")
}
