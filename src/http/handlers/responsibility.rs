//! WPB-B2/B-3 责任链 internal 端点（阶段 1.3 G1 + 阶段 2B M2 接线）。
//!
//! 路由（`/internal/v1/responsibilities/...`）——鉴权与 wake 完全同型：
//! `workflow.execute` scope + 服务端 `GLOBAL_SCHEDULER_READ` 绑定校验
//! （wake.rs 的 `require_global_scheduler_read` 复用；OBO poller 不要求 direct token）。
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
use crate::http::handlers::wake::require_global_scheduler_read;
use crate::http::AppState;
use crate::store::postgres::responsibility_chain::{
    self, AckOutcome, ClaimOutcome, EffectEvidence, RegisterOutcome, ResponsibilityRegistration,
};

async fn authorize(state: &AppState, principal: &AuthenticatedPrincipal) -> Result<String, ApiError> {
    require_scope(principal, "workflow.execute")?;
    require_global_scheduler_read(state, principal).await?;
    Ok(principal.principal_id.into_uuid().to_string())
}

fn parse_evidence(value: &Value) -> Result<EffectEvidence, ApiError> {
    match value.as_str() {
        Some("trusted_not_executed") => Ok(EffectEvidence::TrustedNotExecuted),
        Some("effect_observed") => Ok(EffectEvidence::EffectObserved),
        Some("effect_unknown") => Ok(EffectEvidence::EffectUnknown),
        Some("missing_precondition_or_auth") => Ok(EffectEvidence::MissingPreconditionOrAuth),
        _ => Err(ApiError::new(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_effect_evidence",
            "effect_evidence must be one of the four contract values",
        )),
    }
}

/// POST /internal/v1/responsibilities —— CP1 失败登记（12 键 wire 原样落 0033）。
pub(crate) async fn register(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let actor = authorize(&state, &principal).await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let reg = ResponsibilityRegistration {
        workflow_instance_id: uuid_of(&body, "workflow_instance_id")?,
        node_visit_id: opt_uuid(&body, "node_visit_id"),
        dispatch_intent_id: opt_uuid(&body, "dispatch_intent_id"),
        attempt_id: opt_string(&body, "attempt_id"),
        generation: body.get("generation").and_then(|v| v.as_i64()).map(|v| v as i32),
        recovery_owner_role: body
            .get("recovery_owner_role")
            .and_then(|v| v.as_str())
            .unwrap_or("domain_owner")
            .to_string(),
        wait_reason: body
            .get("wait_reason")
            .and_then(|v| v.as_str())
            .unwrap_or("unspecified")
            .to_string(),
        effect_evidence: parse_evidence(body.get("effect_evidence").unwrap_or(&Value::Null))?,
        wake_event_id: opt_uuid(&body, "wake_event_id"),
        wake_condition: opt_string(&body, "wake_condition"),
        original_op_key: body
            .get("original_op_key")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ApiError::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, "missing_field", "required field missing: original_op_key"))?
            .to_string(),
        next_eligible_at: opt_time(&body, "next_eligible_at"),
    };
    let outcome = responsibility_chain::register_failure(&state.pool, &reg)
        .await
        .map_err(storage_error)?;
    // WPBC-LEAK-V1：终态实例 → 200 terminal_noop 零行写入；同键 open 已存在
    // → 幂等返回原记录（调用方仅断言 2xx + 宽松 JSON，零报错风暴）。
    let (record, is_noop) = match outcome {
        responsibility_chain::RegisterOutcome::Inserted(ref r)
        | responsibility_chain::RegisterOutcome::Existing(ref r) => (r, false),
        responsibility_chain::RegisterOutcome::TerminalNoop => {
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
    let actor = authorize(&state, &principal).await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let expected_epoch = body
        .get("expected_epoch")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| ApiError::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, "missing_field", "required field missing: expected_epoch"))?;
    let lease_secs = body.get("lease_secs").and_then(|v| v.as_i64()).unwrap_or(30);
    match responsibility_chain::claim(&state.pool, responsibility_id, expected_epoch, &actor, lease_secs)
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
    let actor = authorize(&state, &principal).await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let ack_epoch = body
        .get("ack_epoch")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| ApiError::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, "missing_field", "required field missing: ack_epoch"))?;
    match responsibility_chain::acknowledge(&state.pool, responsibility_id, ack_epoch, &actor)
        .await
        .map_err(storage_error)?
    {
        AckOutcome::Applied { claim_epoch } => Ok(Json(json!({
            "outcome": "applied", "claimEpoch": claim_epoch,
        }))),
        AckOutcome::LateRejected { ack_epoch, current_epoch } => {
            Ok(Json(json!({
                "outcome": "late_ack_rejected",
                "ackEpoch": ack_epoch,
                "currentEpoch": current_epoch,
                "audit": "late_ack_rejected persisted",
            })))
        }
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
    let actor = authorize(&state, &principal).await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let lease_secs = body.get("lease_secs").and_then(|v| v.as_i64()).unwrap_or(30);
    let epoch = responsibility_chain::take_over_timeout(&state.pool, responsibility_id, &actor, lease_secs)
        .await
        .map_err(storage_error)?;
    Ok(Json(json!({"takenOver": epoch.is_some(), "claimEpoch": epoch})))
}

/// POST /internal/v1/responsibilities/{id}/rewind —— CP4 资格回卷
/// （仅 `trusted_not_executed` 的已接受合同重入路径；58 归档/取消硬围栏内建）。
pub(crate) async fn rewind(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(responsibility_id): Path<Uuid>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let actor = authorize(&state, &principal).await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let command_id = body
        .get("command_id")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(Uuid::new_v4);
    let rewound = responsibility_chain::rewind_original_eligibility(&state.pool, responsibility_id, &actor, command_id)
        .await
        .map_err(storage_error)?;
    Ok(Json(json!({"rewound": rewound, "keyConstraint": "original_op_key_only"})))
}

/// POST /internal/v1/responsibilities/{id}/close-ac —— CP4 原 AC 闭环
/// （仅当原 visit 激活已闭包 = 原 AC 满足时置 resolved）。
pub(crate) async fn close_ac(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(responsibility_id): Path<Uuid>,
    payload: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let actor = authorize(&state, &principal).await?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let expected_epoch = body
        .get("expected_epoch")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| ApiError::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, "missing_field", "required field missing: expected_epoch"))?;
    let closed = responsibility_chain::close_on_ac_satisfied(&state.pool, responsibility_id, expected_epoch, &actor)
        .await
        .map_err(storage_error)?;
    Ok(Json(json!({"closed": closed})))
}

fn missing_field(name: &'static str) -> ApiError {
    ApiError::new(
        axum::http::StatusCode::UNPROCESSABLE_ENTITY,
        "missing_field",
        concat!("required field missing (see detail): ", ""),
    )
}

fn storage_error(e: sqlx::Error) -> ApiError {
    tracing::error!(error = %e, "responsibility chain storage failure");
    ApiError::service_unavailable("service_unavailable", "storage is unavailable")
}

fn uuid_of(body: &Value, key: &str) -> Result<Uuid, ApiError> {
    body.get(key)
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| ApiError::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, "missing_field", "required uuid field missing"))
}

fn opt_uuid(body: &Value, key: &str) -> Option<Uuid> {
    body.get(key).and_then(|v| v.as_str()).and_then(|s| s.parse().ok())
}

fn opt_string(body: &Value, key: &str) -> Option<String> {
    body.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn opt_time(body: &Value, key: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    body.get(key)
        .and_then(|v| v.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.with_timezone(&chrono::Utc))
}
