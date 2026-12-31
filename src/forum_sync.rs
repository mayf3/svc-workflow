//! The durable outbox reconciler — four independent delivery channels over
//! one reconciler with channel-local polling loops:
//!
//!   - `EXECUTION_KICK` push-first poll trigger for freshly created dispatch
//!     intents (latency-only; the Agent Core due-poll loop stays the
//!     correctness path)
//!   - `FORUM_EVENT` canonical forum thread ensure + event projection
//!   - `OWNER_ASSISTANCE_WAKE` durable Domain Owner assistance wakes
//!   - `HR_ESCALATION_WAKE` durable HR exception escalation wakes
//!     (CTR-WTE-003/006, gated by WORKFLOW_TIMER_ESCALATION_ENABLED=false)
//!
//! Channel independence (the reason this module exists):
//!   - Each channel has its own enable flag, credentials and endpoint; a
//!     missing FORUM credential set can no longer keep EXECUTION_KICK rows
//!     queued forever (the 2026-11 production F1 root cause, where the whole
//!     reconciler was gated on `WORKFLOW_FORUM_SYNC_ENABLED` plus the forum
//!     credential trio).
//!   - Rows are claimed per kind with `FOR UPDATE SKIP LOCKED` inside the
//!     delivery transaction: concurrent workers never double-deliver, and a
//!     crashed worker's row lock dies with its connection (lock-based lease;
//!     recovery is immediate, not timeout-bound).
//!   - A disabled channel never claims, attempts or rewrites its rows — no
//!     attempt_count, backoff or delivered_at drift from a channel that is
//!     off.
//!   - Delivery errors are isolated per row and per channel: one channel's
//!     failure never blocks another enabled channel in the same pass. The
//!     shared pass task is panic-contained (logged, loop continues). All
//!     pool-touching preparation (governance wake coordination, forum thread
//!     ensure) happens BEFORE the claim; the claim transaction itself is
//!     HTTP-only plus the row settlement, so even a one-connection pool can
//!     deliver every channel (verified by a dedicated regression test).
//!
//! Delivery semantics:
//!   - Delivery is at-least-once; rows are never deleted. The dedupe identity
//!     is `uq_outbox_kind_event_key` (queuing) plus the per-service
//!     idempotency protocols (draining).
//!   - EXECUTION_KICK failure classes: 2xx delivered; 401/403 (auth or
//!     permission failure — repairable, never treated as a successful
//!     delivery) and 408/409/429/5xx/transport failures retry with
//!     exponential backoff and dead-letter after
//!     `outbox::EXECUTION_KICK_MAX_ATTEMPTS`; every other 4xx (the receiver
//!     deterministically rejected the payload — e.g. 400 invalid_arguments)
//!     is permanent and dead-letters immediately. The kicks contract has no
//!     409 semantics; a 409 is therefore treated as an unexpected retryable
//!     condition, bounded by the dead-letter cap. Blind replay is safe for
//!     kicks by contract: a kick only triggers one coalesced engine poll,
//!     kicks never stack, and the one-attempt fence makes a double trigger
//!     harmless. A stable `Idempotency-Key` header (the outbox event key)
//!     rides every request for auditability.
//!   - FORUM_EVENT and OWNER_ASSISTANCE_WAKE keep their existing
//!     correctness-path discipline: every non-2xx retries with backoff and
//!     rows are never dead-lettered (no silent loss of the forum projection
//!     or the Domain Owner notification).
//!   - Dead-lettered rows keep payload, attempt_count and last_error; the
//!     recovery entry is the documented requeue statement in
//!     `migrations/0032_outbox_dead_letter.sql`.
//!   - The kind-scoped batches never select any other outbox_kind. Current
//!     writers emit only the four kinds above; a row written by a NEWER
//!     binary and read by a downgraded one would sit invisible to the drain
//!     (visible in SQL) instead of being blindly marked delivered.
//!
//! Dormancy: without any channel configuration the loop never starts and
//! startup logs the honest disabled line.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::workflow_instance::owner_followup::{
    classify_followup_response, FollowupResponseClass, OwnerFollowupRequest,
};
use crate::store::postgres::outbox;
use crate::store::postgres::owner_followup::{self, FollowupScope};

const FORUM_HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const OWNER_WAKE_PATH: &str = "/workflow-execution/owner-assistance-wakes";
const OWNER_FOLLOWUP_HTTP_TIMEOUT: Duration = Duration::from_secs(5);
const OWNER_FOLLOWUP_ENABLED_ENV: &str = "WORKFLOW_OWNER_FOLLOWUP_ENABLED";

#[cfg(test)]
static CONFIG_ENV_LOCK: Mutex<()> = Mutex::new(());

/// Forum projection channel: canonical thread ensure + event posting.
pub struct ForumEventConfig {
    pub auth_base_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub forum_origin: String,
    pub audience: String,
}

/// Execution kick channel: POSTs to the Agent Core product-api
/// `POST /workflow-execution/kicks` with a static bearer token carrying the
/// `workflow.execute` scope. Latency-only — never a correctness dependency.
pub struct ExecutionKickConfig {
    pub url: String,
    pub token_source: KickTokenSource,
}

/// KICK 通道凭证来源（WPBC-L3A T4）：
/// - `ClientCredentials`：生产路径——用正规机读凭据向 Auth 4001 签发
///   `workflow.execute` scope 的 JWKS JWT（带缓存与过期前刷新，绝不打印密钥）；
/// - `Static`：隔离测试/回滚兜底（静态 Bearer，现网已由 agent-core 侧 JWKS
///   校验废弃，静态 token 只会得到 401）。
pub enum KickTokenSource {
    Static(String),
    ClientCredentials {
        auth_base_url: String,
        client_id: String,
        client_secret: String,
        resource: String,
        scope: String,
    },
}

/// Dedicated client-credentials path for durable Owner Assistance wakes.
pub struct OwnerAssistanceWakeConfig {
    pub url: String,
    pub auth_base_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub audience: String,
}

/// CTR-WTE-003: durable HR escalation wake channel. Uses the verified
/// loopback wake base URL with path `/workflow-execution/hr-escalation-wakes`
/// and dedicated client-credentials only (no static/kick/admission fallback).
pub struct HrEscalationWakeConfig {
    pub url: String,
    pub auth_base_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub audience: String,
}

const HR_ESCALATION_WAKE_PATH: &str = "/workflow-execution/hr-escalation-wakes";
const HR_ESCALATION_WAKE_CONFIG_ERROR: &str =
    "hr escalation wake configuration is incomplete or invalid";

impl HrEscalationWakeConfig {
    fn from_values(values: [Option<std::ffi::OsString>; 5]) -> Result<Option<Self>, &'static str> {
        if values.iter().all(Option::is_none) {
            return Ok(None);
        }
        let [Some(url), Some(auth_base_url), Some(client_id), Some(client_secret), Some(audience)] =
            values
        else {
            return Err(HR_ESCALATION_WAKE_CONFIG_ERROR);
        };
        let (Ok(url), Ok(auth_base_url), Ok(client_id), Ok(client_secret), Ok(audience)) = (
            url.into_string(),
            auth_base_url.into_string(),
            client_id.into_string(),
            client_secret.into_string(),
            audience.into_string(),
        ) else {
            return Err(HR_ESCALATION_WAKE_CONFIG_ERROR);
        };
        if [
            url.as_str(),
            auth_base_url.as_str(),
            client_id.as_str(),
            client_secret.as_str(),
            audience.as_str(),
        ]
        .iter()
        .any(|value| value.trim().is_empty())
        {
            return Err(HR_ESCALATION_WAKE_CONFIG_ERROR);
        }
        validate_hr_escalation_wake_url(&url)?;
        validate_auth_base_url(&auth_base_url).map_err(|_| HR_ESCALATION_WAKE_CONFIG_ERROR)?;
        Ok(Some(Self {
            url,
            auth_base_url,
            client_id,
            client_secret,
            audience,
        }))
    }

    /// Resolve the HR escalation wake configuration:
    /// 1. URL: explicit `WORKFLOW_HR_ESCALATION_WAKE_URL`, else the verified
    ///    `WORKFLOW_OWNER_ASSISTANCE_WAKE_URL` with only its path replaced to
    ///    `/workflow-execution/hr-escalation-wakes`.
    /// 2. Credentials: dedicated `WORKFLOW_HR_ESCALATION_WAKE_*`, else the
    ///    verified owner-wake dedicated client credentials. Never falls back
    ///    to static/kick/admission credentials.
    fn from_env() -> Result<Option<Self>, &'static str> {
        let dedicated_url = std::env::var_os("WORKFLOW_HR_ESCALATION_WAKE_URL");
        let dedicated_auth = [
            std::env::var_os("WORKFLOW_HR_ESCALATION_WAKE_AUTH_BASE_URL"),
            std::env::var_os("WORKFLOW_HR_ESCALATION_WAKE_CLIENT_ID"),
            std::env::var_os("WORKFLOW_HR_ESCALATION_WAKE_CLIENT_SECRET"),
            std::env::var_os("WORKFLOW_HR_ESCALATION_WAKE_AUDIENCE"),
        ];
        let any_dedicated_auth = dedicated_auth.iter().any(Option::is_some);
        let needs_owner = dedicated_url.is_none() || !any_dedicated_auth;
        let owner_wake = if needs_owner {
            Some(
                OwnerAssistanceWakeConfig::from_env()
                    .map_err(|_| HR_ESCALATION_WAKE_CONFIG_ERROR)?,
            )
        } else {
            None
        };

        let url = match dedicated_url {
            Some(url) => url
                .into_string()
                .map_err(|_| HR_ESCALATION_WAKE_CONFIG_ERROR)?,
            None => {
                let owner = owner_wake
                    .as_ref()
                    .and_then(|owner| owner.as_ref())
                    .ok_or(HR_ESCALATION_WAKE_CONFIG_ERROR)?;
                let mut parsed = reqwest::Url::parse(&owner.url)
                    .map_err(|_| HR_ESCALATION_WAKE_CONFIG_ERROR)?;
                parsed.set_path(HR_ESCALATION_WAKE_PATH);
                parsed.to_string()
            }
        };
        validate_hr_escalation_wake_url(&url)?;

        let (auth_base_url, client_id, client_secret, audience) = if any_dedicated_auth {
            let [Some(auth), Some(client_id), Some(client_secret), Some(audience)] = dedicated_auth
            else {
                return Err(HR_ESCALATION_WAKE_CONFIG_ERROR);
            };
            (
                auth.into_string()
                    .map_err(|_| HR_ESCALATION_WAKE_CONFIG_ERROR)?,
                client_id
                    .into_string()
                    .map_err(|_| HR_ESCALATION_WAKE_CONFIG_ERROR)?,
                client_secret
                    .into_string()
                    .map_err(|_| HR_ESCALATION_WAKE_CONFIG_ERROR)?,
                audience
                    .into_string()
                    .map_err(|_| HR_ESCALATION_WAKE_CONFIG_ERROR)?,
            )
        } else {
            let owner = owner_wake
                .as_ref()
                .and_then(|owner| owner.as_ref())
                .ok_or(HR_ESCALATION_WAKE_CONFIG_ERROR)?;
            (
                owner.auth_base_url.clone(),
                owner.client_id.clone(),
                owner.client_secret.clone(),
                owner.audience.clone(),
            )
        };
        if [auth_base_url.as_str(), client_id.as_str(), client_secret.as_str(), audience.as_str()]
            .iter()
            .any(|value| value.trim().is_empty())
        {
            return Err(HR_ESCALATION_WAKE_CONFIG_ERROR);
        }
        validate_auth_base_url(&auth_base_url).map_err(|_| HR_ESCALATION_WAKE_CONFIG_ERROR)?;
        Ok(Some(Self {
            url,
            auth_base_url,
            client_id,
            client_secret,
            audience,
        }))
    }
}

/// The reconciler's per-channel configuration. Built once at startup; the
/// loop is spawned only when `any_channel_enabled()` is true.
pub struct OutboxReconcilerConfig {
    pub forum: Option<ForumEventConfig>,
    pub kick: Option<ExecutionKickConfig>,
    /// An error is retained so each outbox attempt fails closed with a
    /// sanitized configuration error rather than disabling the reconciler.
    pub owner_assistance_wake: Result<Option<OwnerAssistanceWakeConfig>, &'static str>,
    /// CTR-WTE-003/006 HR escalation wake channel, gated by
    /// WORKFLOW_TIMER_ESCALATION_ENABLED (default false).
    pub hr_escalation_wake: Result<Option<HrEscalationWakeConfig>, &'static str>,
    pub poll_interval_ms: u64,
}

impl OwnerAssistanceWakeConfig {
    fn from_env() -> Result<Option<Self>, &'static str> {
        Self::from_values([
            std::env::var_os("WORKFLOW_OWNER_ASSISTANCE_WAKE_URL"),
            std::env::var_os("WORKFLOW_OWNER_ASSISTANCE_WAKE_AUTH_BASE_URL"),
            std::env::var_os("WORKFLOW_OWNER_ASSISTANCE_WAKE_CLIENT_ID"),
            std::env::var_os("WORKFLOW_OWNER_ASSISTANCE_WAKE_CLIENT_SECRET"),
            std::env::var_os("WORKFLOW_OWNER_ASSISTANCE_WAKE_AUDIENCE"),
        ])
    }

    fn from_values(values: [Option<std::ffi::OsString>; 5]) -> Result<Option<Self>, &'static str> {
        if values.iter().all(Option::is_none) {
            return Ok(None);
        }
        let [Some(url), Some(auth_base_url), Some(client_id), Some(client_secret), Some(audience)] =
            values
        else {
            return Err("owner assistance wake configuration is incomplete or invalid");
        };
        let (Ok(url), Ok(auth_base_url), Ok(client_id), Ok(client_secret), Ok(audience)) = (
            url.into_string(),
            auth_base_url.into_string(),
            client_id.into_string(),
            client_secret.into_string(),
            audience.into_string(),
        ) else {
            return Err("owner assistance wake configuration is incomplete or invalid");
        };
        if [
            url.as_str(),
            auth_base_url.as_str(),
            client_id.as_str(),
            client_secret.as_str(),
            audience.as_str(),
        ]
        .iter()
        .any(|value| value.trim().is_empty())
        {
            return Err("owner assistance wake configuration is incomplete or invalid");
        }
        validate_wake_url(&url)?;
        validate_auth_base_url(&auth_base_url)?;
        Ok(Some(Self {
            url,
            auth_base_url,
            client_id,
            client_secret,
            audience,
        }))
    }
}

fn validate_wake_url(value: &str) -> Result<(), &'static str> {
    let url = reqwest::Url::parse(value)
        .map_err(|_| "owner assistance wake configuration is incomplete or invalid")?;
    if url.scheme() != "http"
        || url.host_str() != Some("127.0.0.1")
        || url.path() != OWNER_WAKE_PATH
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("owner assistance wake configuration is incomplete or invalid");
    }
    Ok(())
}

fn validate_hr_escalation_wake_url(value: &str) -> Result<(), &'static str> {
    let url = reqwest::Url::parse(value).map_err(|_| HR_ESCALATION_WAKE_CONFIG_ERROR)?;
    if url.scheme() != "http"
        || url.host_str() != Some("127.0.0.1")
        || url.path() != HR_ESCALATION_WAKE_PATH
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(HR_ESCALATION_WAKE_CONFIG_ERROR);
    }
    Ok(())
}

/// CTR-OF-007 keeps the paired authority and origin but separates follow-up
/// receipts from the initial wake outbox. The caller cannot select another path.
fn derive_owner_followup_url(wake_url: &str) -> Result<String, &'static str> {
    validate_wake_url(wake_url)?;
    let mut url = reqwest::Url::parse(wake_url)
        .map_err(|_| "owner assistance wake configuration is incomplete or invalid")?;
    url.set_path("/workflow-execution/owner-assistance-followups");
    Ok(url.to_string())
}

fn owner_followup_channel_enabled(flag: Option<&str>, wake_config_valid: bool) -> bool {
    matches!(flag, Some("1") | Some("true") | Some("TRUE")) && wake_config_valid
}

/// One atomic switch. A truncated installation cannot silently turn into a
/// global enable. Old binaries do not recognize the scoped form and stay off.
fn owner_followup_scope(flag: Option<&str>, wake_config_valid: bool) -> Option<FollowupScope> {
    if owner_followup_channel_enabled(flag, wake_config_valid) {
        return Some(FollowupScope::All);
    }
    if !wake_config_valid {
        return None;
    }
    let flag = flag?;
    if flag.starts_with("technical:") {
        return FollowupScope::technical(flag);
    }
    let (domain, instance) = flag.strip_prefix("instance:")?.split_once(':')?;
    let canonical = |raw: &str| {
        let id = Uuid::parse_str(raw).ok()?;
        (!id.is_nil() && id.to_string() == raw).then_some(id)
    };
    Some(FollowupScope::Instance {
        domain_id: canonical(domain)?,
        workflow_instance_id: canonical(instance)?,
    })
}

fn validate_kick_url(value: &str) -> Result<(), &'static str> {
    // Same boundary discipline as the owner wake endpoint: the product-api
    // binds loopback only (the transport boundary), so a non-loopback or
    // wrong-path kick URL is a misconfiguration, not a deployment option.
    // Loopback-host parity with validate_auth_base_url (localhost and
    // loopback literals in IPv4/IPv6); trailing slashes are tolerated.
    let url = reqwest::Url::parse(value)
        .map_err(|_| "execution kick configuration is incomplete or invalid")?;
    let host = url.host_str().unwrap_or_default();
    let loopback_host = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|address| address.is_loopback())
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::Ipv6Addr>()
            .is_ok_and(|address| address.is_loopback());
    let path = url.path().trim_end_matches('/');
    if url.scheme() != "http"
        || !loopback_host
        || path != "/workflow-execution/kicks"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("execution kick configuration is incomplete or invalid");
    }
    Ok(())
}

fn validate_auth_base_url(value: &str) -> Result<(), &'static str> {
    let url = reqwest::Url::parse(value)
        .map_err(|_| "owner assistance wake configuration is incomplete or invalid")?;
    let host = url.host_str().unwrap_or_default();
    let loopback_host = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|address| address.is_loopback())
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::Ipv6Addr>()
            .is_ok_and(|address| address.is_loopback());
    let loopback_http = url.scheme() == "http" && loopback_host;
    if !(url.scheme() == "https" || loopback_http)
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("owner assistance wake configuration is incomplete or invalid");
    }
    Ok(())
}

fn env_flag(name: &str) -> Option<bool> {
    match std::env::var(name).as_deref() {
        Ok("1") | Ok("true") | Ok("TRUE") => Some(true),
        Ok(_) => Some(false),
        Err(_) => None,
    }
}

impl OutboxReconcilerConfig {
    pub fn from_env() -> Self {
        let legacy_forum_enabled = env_flag("WORKFLOW_FORUM_SYNC_ENABLED") == Some(true);
        let forum = if legacy_forum_enabled {
            match (
                std::env::var("WORKFLOW_FORUM_AUTH_BASE_URL"),
                std::env::var("WORKFLOW_FORUM_CLIENT_ID"),
                std::env::var("WORKFLOW_FORUM_CLIENT_SECRET"),
            ) {
                (Ok(a), Ok(id), Ok(secret))
                    if !a.is_empty() && !id.is_empty() && !secret.is_empty() =>
                {
                    Some(ForumEventConfig {
                        auth_base_url: a,
                        client_id: id,
                        client_secret: secret,
                        forum_origin: std::env::var("WORKFLOW_FORUM_ORIGIN")
                            .unwrap_or_else(|_| "http://127.0.0.1:3460".to_string()),
                        audience: std::env::var("WORKFLOW_FORUM_AUDIENCE")
                            .unwrap_or_else(|_| "svc-forum".to_string()),
                    })
                }
                _ => {
                    tracing::warn!("forum sync enabled but WORKFLOW_FORUM_AUTH_BASE_URL/CLIENT_ID/CLIENT_SECRET incomplete — forum channel stays dormant");
                    None
                }
            }
        } else {
            None
        };
        let kick = Self::kick_from_env(legacy_forum_enabled);
        let owner_assistance_wake = Self::wake_from_env(legacy_forum_enabled);
        let hr_escalation_wake = if crate::timer_reconciler::timer_escalation_enabled() {
            HrEscalationWakeConfig::from_env()
        } else {
            Ok(None)
        };
        Self {
            forum,
            kick,
            owner_assistance_wake,
            hr_escalation_wake,
            poll_interval_ms: std::env::var("WORKFLOW_OUTBOX_INTERVAL_MS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|v| *v >= 250)
                .unwrap_or(5_000),
        }
    }

    /// Kick channel switch. Explicit `WORKFLOW_EXECUTION_KICK_ENABLED` wins;
    /// when it is absent the legacy nesting applies (the forum master switch
    /// enabled kicks whenever the kick URL/token were present).
    fn kick_from_env(legacy_forum_enabled: bool) -> Option<ExecutionKickConfig> {
        match env_flag("WORKFLOW_EXECUTION_KICK_ENABLED") {
            Some(false) => return None,
            None if !legacy_forum_enabled => return None,
            _ => {}
        }
        match Self::kick_from_values() {
            Some(config) => Some(config),
            None => {
                tracing::error!(
                    "execution kick channel enabled but WORKFLOW_EXECUTION_KICK_URL/TOKEN missing, blank, or not a loopback /workflow-execution/kicks URL — kick channel stays dormant and kick rows will not be delivered"
                );
                None
            }
        }
    }

    fn kick_from_values() -> Option<ExecutionKickConfig> {
        let env3 = |a: &str, b: &str, c: &str| {
            [
                std::env::var(a).ok(),
                std::env::var(b).ok(),
                std::env::var(c).ok(),
            ]
        };
        Self::kick_from_parts(
            std::env::var("WORKFLOW_EXECUTION_KICK_URL").ok(),
            std::env::var("WORKFLOW_EXECUTION_KICK_TOKEN").ok(),
            // 凭证优先级（2026-12-04 实证校正）：既有的机读身份里，只有 Owner
            // Assistance Wake 客户端持有 svc-workflow 观众 + workflow.execute
            // scope 的正式授权（machine_access_grants 实查）；admission 客户端
            // 仅有目录读/通知投递授权，铸造必然 400。因此：
            //   1) 专用 WORKFLOW_EXECUTION_KICK_AUTH_*（若运维单独配置）
            //   2) 复用 WORKFLOW_OWNER_ASSISTANCE_WAKE_*（scope 完全匹配）
            //   3) 静态 Bearer（仅测试/回滚兜底）
            env3(
                "WORKFLOW_EXECUTION_KICK_AUTH_BASE_URL",
                "WORKFLOW_EXECUTION_KICK_AUTH_CLIENT_ID",
                "WORKFLOW_EXECUTION_KICK_AUTH_CLIENT_SECRET",
            ),
            env3(
                "WORKFLOW_OWNER_ASSISTANCE_WAKE_AUTH_BASE_URL",
                "WORKFLOW_OWNER_ASSISTANCE_WAKE_CLIENT_ID",
                "WORKFLOW_OWNER_ASSISTANCE_WAKE_CLIENT_SECRET",
            ),
        )
    }

    /// WPBC-L3A T4 凭证选择（纯函数，可单测）：优先专用机读凭据，其次复用
    /// wake 客户端（实证持有 svc-workflow/workflow.execute）；两者都无 →
    /// 回退静态 Bearer（仅测试/回滚；现网静态 token 已被 agent-core JWKS 校验淘汰）。
    fn kick_from_parts(
        url: Option<String>,
        static_token: Option<String>,
        dedicated: [Option<String>; 3],
        wake: [Option<String>; 3],
    ) -> Option<ExecutionKickConfig> {
        let url = url?;
        if url.trim().is_empty() {
            return None;
        }
        validate_kick_url(&url).ok()?;
        for trio in [dedicated, wake] {
            let [auth_base_url, client_id, client_secret] = trio;
            if let (Some(auth_base_url), Some(client_id), Some(client_secret)) =
                (auth_base_url, client_id, client_secret)
            {
                if !auth_base_url.trim().is_empty()
                    && !client_id.trim().is_empty()
                    && !client_secret.trim().is_empty()
                {
                    // agent-core 的 /workflow-execution/kicks 验证器 = scheduler
                    // 观众（SCHEDULER_AUTH_AUDIENCE=scheduler, issuer=auth-service）；
                    // 资源/scope 可经 env 覆盖，缺省 scheduler + workflow.execute。
                    let resource = std::env::var("WORKFLOW_EXECUTION_KICK_AUTH_RESOURCE")
                        .ok()
                        .filter(|v| !v.trim().is_empty())
                        .unwrap_or_else(|| "scheduler".to_string());
                    return Some(ExecutionKickConfig {
                        url,
                        token_source: KickTokenSource::ClientCredentials {
                            auth_base_url,
                            client_id,
                            client_secret,
                            resource,
                            scope: "workflow.execute".to_string(),
                        },
                    });
                }
            }
        }
        let token = static_token?;
        if token.trim().is_empty() {
            return None;
        }
        Some(ExecutionKickConfig {
            url,
            token_source: KickTokenSource::Static(token),
        })
    }

    /// Wake channel switch. Explicit `WORKFLOW_OWNER_ASSISTANCE_WAKE_ENABLED`
    /// wins (including an explicit disable over legacy nesting); when it is
    /// absent the legacy nesting applies. A retained partial-configuration
    /// error keeps the channel active so each attempt fails closed with the
    /// sanitized error instead of the channel going silently dark.
    fn wake_from_env(
        legacy_forum_enabled: bool,
    ) -> Result<Option<OwnerAssistanceWakeConfig>, &'static str> {
        match env_flag("WORKFLOW_OWNER_ASSISTANCE_WAKE_ENABLED") {
            Some(true) => OwnerAssistanceWakeConfig::from_env(),
            Some(false) => Ok(None),
            None if legacy_forum_enabled => OwnerAssistanceWakeConfig::from_env(),
            None => Ok(None),
        }
    }

    /// True when at least one channel will claim its rows.
    pub fn any_channel_enabled(&self) -> bool {
        self.forum.is_some()
            || self.kick.is_some()
            || self.wake_channel_active()
            || self.hr_wake_channel_active()
    }

    fn wake_channel_active(&self) -> bool {
        matches!(self.owner_assistance_wake, Ok(Some(_)) | Err(_))
    }

    fn hr_wake_channel_active(&self) -> bool {
        self.hr_wake_enabled_for(crate::timer_reconciler::timer_escalation_enabled())
    }

    fn hr_wake_enabled_for(&self, enabled: bool) -> bool {
        enabled && matches!(self.hr_escalation_wake, Ok(Some(_)) | Err(_))
    }

    /// The channels that will claim rows, for the startup log.
    pub fn enabled_channel_names(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.kick.is_some() {
            names.push("EXECUTION_KICK");
        }
        if self.forum.is_some() {
            names.push("FORUM_EVENT");
        }
        if self.wake_channel_active() {
            names.push("OWNER_ASSISTANCE_WAKE");
        }
        if self.hr_wake_channel_active() {
            names.push("HR_ESCALATION_WAKE");
        }
        names
    }
}

struct CachedToken {
    token: String,
    expires_at: Instant,
}

pub struct ForumClient {
    #[cfg(feature = "wti-isolated")]
    trace: Option<crate::wti::Delivery>,
    http: reqwest::Client,
    kick_http: reqwest::Client,
    owner_wake_http: reqwest::Client,
    config: OutboxReconcilerConfig,
    token: Mutex<Option<CachedToken>>,
    kick_token: Mutex<Option<CachedToken>>,
    owner_wake_tokens: tokio::sync::Mutex<HashMap<OwnerWakeTokenKey, CachedToken>>,
    /// CTR-OF-007 default-off switch, set only on the Owner wake channel
    /// worker when WORKFLOW_OWNER_FOLLOWUP_ENABLED is explicitly on and the
    /// existing Owner wake master config is active.
    owner_followup_scope: Option<FollowupScope>,
}

#[derive(Debug)]
enum OwnerWakeAuthError {
    Retryable(String),
    ProtocolMismatch(String),
}

impl OwnerWakeAuthError {
    fn message(&self) -> &str {
        match self {
            Self::Retryable(message) | Self::ProtocolMismatch(message) => message,
        }
    }
}

#[derive(Debug)]
enum FollowupAttemptFailure {
    Retryable(String),
    DeterministicStop(String),
}

impl FollowupAttemptFailure {
    fn message(&self) -> &str {
        match self {
            Self::Retryable(message) | Self::DeterministicStop(message) => message,
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct OwnerWakeTokenKey {
    client_id: String,
    audience: String,
    scope: String,
}

/// How a failed delivery settles. `Permanent` = the receiver deterministically
/// rejected the request (no retry value); `Retryable` = back off and retry,
/// bounded by the channel's dead-letter cap where one exists.
#[derive(Debug)]
pub(crate) enum ChannelFailure {
    Permanent(String),
    Retryable(String),
}

impl ChannelFailure {
    fn message(&self) -> &str {
        match self {
            Self::Permanent(message) => message,
            Self::Retryable(message) => message,
        }
    }
}

enum OutboxOutcome {
    Delivered,
    RetryScheduled,
    DeadLettered,
}

#[derive(Debug)]
pub(crate) enum ForumError {
    Transport(String),
    Conflict,
    Status(u16, String),
}

impl std::fmt::Display for ForumError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(detail) => write!(f, "forum transport failure: {detail}"),
            Self::Conflict => write!(f, "forum conflict (409)"),
            Self::Status(status, detail) => write!(f, "forum http {status}: {detail}"),
        }
    }
}

impl ForumClient {
    #[cfg(feature = "wti-isolated")]
    pub(crate) fn isolated(
        config: OutboxReconcilerConfig,
        auth: reqwest::Client,
        trace: crate::wti::Delivery,
    ) -> Self {
        let mut client = Self::new(config);
        client.http = auth.clone();
        client.kick_http = auth;
        client.trace = Some(trace);
        client
    }

    // Credential requests never enter the protected source path.
    async fn send_application(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<Result<reqwest::Response, reqwest::Error>, &'static str> {
        #[cfg(feature = "wti-isolated")]
        if let Some(trace) = &self.trace {
            return trace
                .send(request)
                .await
                .map_err(|_| "protected channel unavailable");
        }
        Ok(request.send().await)
    }

    pub fn new(config: OutboxReconcilerConfig) -> Self {
        Self {
            #[cfg(feature = "wti-isolated")]
            trace: None,
            http: reqwest::Client::builder()
                .timeout(FORUM_HTTP_TIMEOUT)
                .build()
                .expect("forum sync http client"),
            // Redirects are not part of the kicks contract; a 3xx from the
            // configured endpoint is classified, never followed.
            kick_http: reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("kick http client"),
            owner_wake_http: reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("owner wake http client"),
            config,
            token: Mutex::new(None),
            kick_token: Mutex::new(None),
            owner_wake_tokens: tokio::sync::Mutex::new(HashMap::new()),
            owner_followup_scope: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn wake_bearer(
        &self,
        label: &str,
        auth_base_url: &str,
        client_id: &str,
        client_secret: &str,
        audience: &str,
    ) -> Result<(OwnerWakeTokenKey, String), OwnerWakeAuthError> {
        const SCOPE: &str = "workflow.execute";
        let key = OwnerWakeTokenKey {
            client_id: client_id.to_string(),
            audience: audience.to_string(),
            scope: SCOPE.to_string(),
        };
        // Hold the async mutex across the fetch so concurrent misses for this
        // exact key coalesce into one Auth request.
        let mut tokens = self.owner_wake_tokens.lock().await;
        if let Some(cached) = tokens.get(&key) {
            if Instant::now() < cached.expires_at {
                return Ok((key, cached.token.clone()));
            }
        }
        tokens.remove(&key);

        let credentials = format!("{client_id}:{client_secret}");
        use base64::Engine;
        let authorization = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(credentials.as_bytes())
        );
        let base = reqwest::Url::parse(auth_base_url).map_err(|_| {
            OwnerWakeAuthError::ProtocolMismatch(format!(
                "{label} configuration is incomplete or invalid"
            ))
        })?;
        let token_path = format!("{}/oauth/token", base.path().trim_end_matches('/'));
        let mut token_url = base;
        token_url.set_path(&token_path);
        let request = self
            .owner_wake_http
            .post(token_url)
            .header(reqwest::header::AUTHORIZATION, authorization)
            .form(&[
                ("grant_type", "client_credentials"),
                ("resource", audience),
                ("scope", SCOPE),
            ]);
        let request_started = Instant::now();
        let response = request.send().await.map_err(|_| {
            OwnerWakeAuthError::Retryable(format!("{label} Auth request failed"))
        })?;
        if response.status() != reqwest::StatusCode::OK {
            let status = response.status().as_u16();
            let message = format!("{label} Auth returned {status}");
            return Err(if matches!(status, 408 | 429 | 500..=599) {
                OwnerWakeAuthError::Retryable(message)
            } else {
                OwnerWakeAuthError::ProtocolMismatch(message)
            });
        }
        #[derive(serde::Deserialize)]
        struct TokenResponse {
            access_token: String,
            token_type: String,
            expires_in: u64,
            scope: String,
        }
        let token: TokenResponse = response.json().await.map_err(|_| {
            OwnerWakeAuthError::ProtocolMismatch(format!(
                "{label} Auth returned an invalid token response"
            ))
        })?;
        if token.token_type != "Bearer"
            || token.access_token.trim().is_empty()
            || token.scope != SCOPE
            || !(1..=600).contains(&token.expires_in)
        {
            return Err(OwnerWakeAuthError::ProtocolMismatch(format!(
                "{label} Auth returned an invalid token response"
            )));
        }
        let renewal_margin = Duration::from_secs_f64((token.expires_in as f64 * 0.10).min(60.0));
        let renew_at = request_started + Duration::from_secs(token.expires_in) - renewal_margin;
        if Instant::now() >= renew_at {
            return Err(OwnerWakeAuthError::ProtocolMismatch(format!(
                "{label} Auth token arrived after its renewal point"
            )));
        }
        let bearer = token.access_token;
        tokens.insert(
            key.clone(),
            CachedToken {
                token: bearer.clone(),
                expires_at: renew_at,
            },
        );
        Ok((key, bearer))
    }

    async fn owner_wake_bearer(
        &self,
        config: &OwnerAssistanceWakeConfig,
    ) -> Result<(OwnerWakeTokenKey, String), OwnerWakeAuthError> {
        self.wake_bearer(
            "owner assistance wake",
            &config.auth_base_url,
            &config.client_id,
            &config.client_secret,
            &config.audience,
        )
        .await
    }

    async fn hr_wake_bearer(
        &self,
        config: &HrEscalationWakeConfig,
    ) -> Result<(OwnerWakeTokenKey, String), String> {
        self.wake_bearer(
            "hr escalation wake",
            &config.auth_base_url,
            &config.client_id,
            &config.client_secret,
            &config.audience,
        )
        .await
        .map_err(|error| error.message().to_string())
    }

    async fn invalidate_owner_wake_bearer(&self, key: &OwnerWakeTokenKey, bearer: &str) {
        let mut tokens = self.owner_wake_tokens.lock().await;
        if tokens.get(key).is_some_and(|cached| cached.token == bearer) {
            tokens.remove(key);
        }
    }

    /// WPBC-L3A T4：KICK 通道 bearer。ClientCredentials 模式向 Auth 4001 铸造
    /// `workflow.execute` JWT（缓存 + 过期前刷新；401/403 时由调用方
    /// invalidate 后下次重铸）。Static 模式原样返回（测试/回滚兜底）。
    async fn kick_bearer(&self, kick: &ExecutionKickConfig) -> Result<String, ChannelFailure> {
        let KickTokenSource::ClientCredentials {
            auth_base_url,
            client_id,
            client_secret,
            resource,
            scope,
        } = &kick.token_source
        else {
            let KickTokenSource::Static(token) = &kick.token_source else {
                unreachable!()
            };
            return Ok(token.clone());
        };
        {
            let cached = self.kick_token.lock().expect("kick token mutex");
            if let Some(entry) = cached.as_ref() {
                if entry.expires_at > Instant::now() {
                    return Ok(entry.token.clone());
                }
            }
        }
        let credentials = format!("{client_id}:{client_secret}");
        use base64::Engine;
        let authorization = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(credentials.as_bytes())
        );
        let url = format!("{auth_base_url}/oauth/token");
        let body = format!("grant_type=client_credentials&resource={resource}&scope={scope}");
        let request_started = Instant::now();
        let response = self
            .kick_http
            .post(&url)
            .header(reqwest::header::AUTHORIZATION, authorization)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(body)
            .send()
            .await
            .map_err(|error| {
                ChannelFailure::Retryable(format!(
                    "kick token mint transport failure: {error}"
                ))
            })?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(ChannelFailure::Retryable(format!(
                "kick token mint rejected by Auth: {}",
                response.status().as_u16()
            )));
        }
        #[derive(serde::Deserialize)]
        struct TokenResponse {
            access_token: String,
            token_type: String,
            expires_in: u64,
            scope: String,
        }
        let token: TokenResponse = response.json().await.map_err(|_| {
            ChannelFailure::Retryable("kick token mint returned an invalid response".to_string())
        })?;
        if token.token_type != "Bearer"
            || token.access_token.trim().is_empty()
            || !token.scope.split_whitespace().any(|s| s == scope)
            || !(1..=3600).contains(&token.expires_in)
        {
            return Err(ChannelFailure::Retryable(
                "kick token mint returned an invalid token (type/scope/expiry)".to_string(),
            ));
        }
        let renewal_margin = Duration::from_secs_f64((token.expires_in as f64 * 0.10).min(60.0));
        let renew_at = request_started + Duration::from_secs(token.expires_in) - renewal_margin;
        if Instant::now() >= renew_at {
            return Err(ChannelFailure::Retryable(
                "kick token arrived after its renewal point".to_string(),
            ));
        }
        let bearer = token.access_token;
        *self.kick_token.lock().expect("kick token mutex") = Some(CachedToken {
            token: bearer.clone(),
            expires_at: renew_at,
        });
        Ok(bearer)
    }

    fn invalidate_kick_bearer(&self, bearer: &str) {
        let mut cached = self.kick_token.lock().expect("kick token mutex");
        if cached.as_ref().is_some_and(|entry| entry.token == bearer) {
            *cached = None;
        }
    }

    async fn bearer(&self) -> Result<String, ForumError> {
        let Some(forum) = self.config.forum.as_ref() else {
            return Err(ForumError::Transport(
                "forum channel is not configured".to_string(),
            ));
        };
        {
            let cached = self.token.lock().expect("token mutex");
            if let Some(entry) = cached.as_ref() {
                if entry.expires_at > Instant::now() {
                    return Ok(entry.token.clone());
                }
            }
        }
        let credentials = format!("{}:{}", forum.client_id, forum.client_secret);
        use base64::Engine;
        let authorization = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(credentials.as_bytes())
        );
        let url = format!("{}/oauth/token", forum.auth_base_url);
        let body = format!(
            "grant_type=client_credentials&resource={}&scope={}",
            forum.audience, "forum.read forum.write"
        );
        let response = self
            .http
            .post(&url)
            .header(reqwest::header::AUTHORIZATION, authorization)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(body)
            .send()
            .await
            .map_err(|e| ForumError::Transport(e.to_string()))?;
        if !response.status().is_success() {
            return Err(ForumError::Status(
                response.status().as_u16(),
                "token endpoint rejected the client".to_string(),
            ));
        }
        let parsed: serde_json::Value = response
            .json()
            .await
            .map_err(|e| ForumError::Transport(format!("malformed token response: {e}")))?;
        let token = parsed["access_token"]
            .as_str()
            .ok_or_else(|| ForumError::Transport("token response has no access_token".to_string()))?
            .to_string();
        let expires_in = parsed["expires_in"].as_u64().unwrap_or(300);
        {
            let mut cached = self.token.lock().expect("token mutex");
            // Refresh 60s before expiry; cache at most the remaining window.
            *cached = Some(CachedToken {
                token: token.clone(),
                expires_at: Instant::now()
                    + Duration::from_secs(expires_in.saturating_sub(60).max(30)),
            });
        }
        Ok(token)
    }

    /// Resolve the canonical thread id by context; Ok(None) = none yet.
    pub(crate) async fn find_thread(
        &self,
        workflow_instance_id: Uuid,
    ) -> Result<Option<String>, ForumError> {
        let token = self.bearer().await?;
        let forum_origin = self
            .config
            .forum
            .as_ref()
            .map(|forum| forum.forum_origin.clone())
            .unwrap_or_default();
        let url = format!(
            "{forum_origin}/api/threads?contextType=workflow_instance&contextId={}&limit=1",
            workflow_instance_id
        );
        let response = self.send_application(self
            .http
            .get(&url)
            .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
            )
            .await
            .map_err(|e| ForumError::Transport(e.into()))?
            .map_err(|e| ForumError::Transport(e.to_string()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(ForumError::Status(
                status.as_u16(),
                "thread lookup failed".to_string(),
            ));
        }
        let body: serde_json::Value = response
            .json()
            .await
            .map_err(|e| ForumError::Transport(format!("malformed thread list: {e}")))?;
        for item in body["items"].as_array().into_iter().flatten() {
            let matches = item["contextType"].as_str() == Some("workflow_instance")
                && item["contextId"].as_str() == Some(&workflow_instance_id.to_string());
            if matches {
                if let Some(id) = item["id"].as_str() {
                    return Ok(Some(id.to_string()));
                }
            }
        }
        Ok(None)
    }

    /// Create the canonical thread; a 409 (lost race) maps to ForumError::Conflict.
    async fn create_thread(
        &self,
        workflow_instance_id: Uuid,
        title: &str,
    ) -> Result<String, ForumError> {
        let token = self.bearer().await?;
        let forum_origin = self
            .config
            .forum
            .as_ref()
            .map(|forum| forum.forum_origin.clone())
            .unwrap_or_default();
        let url = format!("{forum_origin}/api/threads");
        let response = self.send_application(self
            .http
            .post(&url)
            .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
            .json(&serde_json::json!({
                "title": title,
                "type": "discussion",
                "contextType": "workflow_instance",
                "contextId": workflow_instance_id,
            }))
            )
            .await
            .map_err(|e| ForumError::Transport(e.into()))?
            .map_err(|e| ForumError::Transport(e.to_string()))?;
        let status = response.status();
        if status == reqwest::StatusCode::CONFLICT {
            return Err(ForumError::Conflict);
        }
        if !status.is_success() {
            return Err(ForumError::Status(
                status.as_u16(),
                "thread create failed".to_string(),
            ));
        }
        let body: serde_json::Value = response
            .json()
            .await
            .map_err(|e| ForumError::Transport(format!("malformed thread create: {e}")))?;
        body["thread"]["id"]
            .as_str()
            .map(|s| s.to_string())
            .ok_or_else(|| {
                ForumError::Transport("thread create response has no thread.id".to_string())
            })
    }

    pub(crate) async fn post_message(
        &self,
        thread_id: &str,
        content: &str,
        metadata: serde_json::Value,
    ) -> Result<(), ForumError> {
        let token = self.bearer().await?;
        let forum_origin = self
            .config
            .forum
            .as_ref()
            .map(|forum| forum.forum_origin.clone())
            .unwrap_or_default();
        let url = format!("{forum_origin}/api/threads/{thread_id}/messages");
        let response = self.send_application(self
            .http
            .post(&url)
            .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
            .json(&serde_json::json!({
                "content": content,
                "kind": "comment",
                "metadata": metadata,
            }))
            )
            .await
            .map_err(|e| ForumError::Transport(e.into()))?
            .map_err(|e| ForumError::Transport(e.to_string()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(ForumError::Status(
                status.as_u16(),
                "message post failed".to_string(),
            ));
        }
        Ok(())
    }

    pub(crate) fn kick_config(&self) -> Option<&ExecutionKickConfig> {
        self.config.kick.as_ref()
    }
}

/// Human-readable projection text per queued event payload (Goal Scope G).
pub(crate) fn forum_text(payload: &serde_json::Value) -> String {
    let event_type = payload["eventType"].as_str().unwrap_or("workflow_event");
    let instance = payload["workflowInstanceId"]
        .as_str()
        .map(|s| s.get(0..8).unwrap_or(s).to_string())
        .unwrap_or_default();
    match event_type {
        "workflow_created" => format!("🆕 Workflow `{instance}` created"),
        "transition_committed" => {
            let effect = payload["effect"].as_str().unwrap_or("ADVANCE");
            let from = payload["sourceNodeId"]
                .as_str()
                .map(|s| s.get(0..8).unwrap_or(s))
                .unwrap_or("?");
            let to = payload["targetNodeId"]
                .as_str()
                .map(|s| s.get(0..8).unwrap_or(s))
                .unwrap_or("?");
            let returns = payload["returnCountPerEdge"].as_i64();
            match returns {
                Some(n) => format!("✅ Node transition committed: `{effect}` {from} → {to} (RETURN #{n} on this edge)"),
                None => format!("✅ Node transition committed: `{effect}` {from} → {to}"),
            }
        }
        "workflow_completed" => format!("🏁 Workflow `{instance}` completed"),
        "workflow_cancelled" => format!(
            "🛑 Workflow `{instance}` cancelled ({})",
            payload["reason"].as_str().unwrap_or("no reason given")
        ),
        "workflow_archived" => format!("📦 Workflow `{instance}` archived"),
        "assistance_requested" => format!("🙋 Assistance requested on workflow `{instance}`"),
        "assistance_escalated" => {
            format!("🚨 Assistance escalated to HUMAN_REQUIRED on workflow `{instance}`")
        }
        "assistance_resolved" => format!("✔️ Assistance resolved on workflow `{instance}`"),
        "return_policy_reached" => {
            if payload["assistanceStatus"].as_str() == Some("OWNER_PENDING") {
                format!("🧭 RETURN policy limit reached on workflow `{instance}` — Domain Owner attention (OWNER_PENDING)")
            } else {
                // Backward-compatible rendering for historical rows written by
                // the pre-owner-attention build, which auto-escalated to human.
                format!("🚨 RETURN policy limit reached on workflow `{instance}` — HUMAN_REQUIRED")
            }
        }
        "owner_attention_requested" => {
            let n = payload["attemptCount"]
                .as_i64()
                .map(|v| v.to_string())
                .unwrap_or_else(|| "?".to_string());
            format!("🧭 Execution attempts exhausted ({n}) on workflow `{instance}` — Domain Owner attention (OWNER_PENDING)")
        }
        "attempts_exhausted" => {
            let n = payload["attemptCount"]
                .as_i64()
                .map(|v| v.to_string())
                .unwrap_or_else(|| "?".to_string());
            format!("🚨 Execution attempts exhausted ({n}) on workflow `{instance}` — HUMAN_REQUIRED requested")
        }
        other => format!("ℹ️ {other} on workflow `{instance}`"),
    }
}

/// Ensure the canonical thread exists for a PENDING binding and bind it.
async fn ensure_thread(
    pool: &PgPool,
    forum: &ForumClient,
    workflow_instance_id: Uuid,
) -> Result<(), String> {
    let binding = outbox::get_binding(pool, workflow_instance_id)
        .await
        .map_err(|e| e.to_string())?;
    match binding {
        Some(row) if row.binding_state == "BOUND" => Ok(()),
        Some(_) => {
            if let Some(thread_id) = forum
                .find_thread(workflow_instance_id)
                .await
                .map_err(|e| e.to_string())?
            {
                outbox::bind_thread(pool, workflow_instance_id, &thread_id)
                    .await
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
            match forum
                .create_thread(
                    workflow_instance_id,
                    &format!("Workflow {workflow_instance_id}"),
                )
                .await
            {
                Ok(thread_id) => {
                    outbox::bind_thread(pool, workflow_instance_id, &thread_id)
                        .await
                        .map_err(|e| e.to_string())?;
                    Ok(())
                }
                Err(ForumError::Conflict) => {
                    // Lost race — the canonical thread now exists: re-resolve.
                    let thread_id = forum
                        .find_thread(workflow_instance_id)
                        .await
                        .map_err(|e| e.to_string())?
                        .ok_or_else(|| "409 without a resolvable thread".to_string())?;
                    outbox::bind_thread(pool, workflow_instance_id, &thread_id)
                        .await
                        .map_err(|e| e.to_string())?;
                    Ok(())
                }
                Err(other) => Err(other.to_string()),
            }
        }
        None => Err("forum event has no binding row".to_string()),
    }
}

/// ONE reconciler pass. Returns the number of delivered rows.
///
/// Channels are drained independently: a channel that is not configured never
/// claims its rows, and one channel's failure never blocks another enabled
/// channel in the same pass. Public so integration tests can drive exactly
/// one pass and assert on durable row state.
pub async fn run_once(pool: &PgPool, forum: &ForumClient) -> usize {
    let mut delivered = 0usize;

    // Correctness-critical wakes own their batch and run before any optional
    // Forum query or projection preparation. Kick backlog cannot consume it.
    if forum.config.wake_channel_active() {
        delivered += drain_channel(pool, forum, "OWNER_ASSISTANCE_WAKE").await;
    }
    if let Some(scope) = forum.owner_followup_scope {
        // CTR-OF-007 default-off paired follow-up: rediscover bounded original
        // Cases in the primary DB, then deliver due rounds without holding any
        // database lock or connection across HTTP I/O. The original
        // OWNER_ASSISTANCE_WAKE outbox path above is untouched.
        match owner_followup::rediscover_batch_in(pool, scope).await {
            Ok(stats) => {
                if stats.discovered + stats.progressed + stats.frozen > 0 {
                    tracing::info!(
                        discovered = stats.discovered,
                        progressed = stats.progressed,
                        frozen = stats.frozen,
                        "owner followup rediscovery pass"
                    );
                }
            }
            Err(error) => {
                tracing::warn!(error = %error, "owner followup rediscovery batch failed");
            }
        }
        delivered += drain_owner_followups(pool, forum, scope).await;
    }
    if forum.config.hr_wake_channel_active() {
        delivered += drain_channel(pool, forum, "HR_ESCALATION_WAKE").await;
    }
    if forum.config.kick.is_some() {
        delivered += drain_channel(pool, forum, "EXECUTION_KICK").await;
    }

    // 1. Ensure pending bindings (batch of 20, oldest first) — only the Forum
    //    channel owns the binding fact.
    if forum.config.forum.is_some() {
        match outbox::pending_bindings(pool, 20).await {
            Ok(instances) => {
                for instance_id in instances {
                    if let Err(error) = ensure_thread(pool, forum, instance_id).await {
                        tracing::warn!(instance = %instance_id, error = %error, "forum binding ensure failed; retries with backoff");
                    }
                }
            }
            Err(error) => {
                tracing::warn!(error = %error, "pending binding query failed");
            }
        }
        // Forum projection keeps its own batch and claim transaction. The
        // background loop also gives each channel an independent worker.
        delivered += drain_channel(pool, forum, "FORUM_EVENT").await;
    }
    delivered
}

/// Claim-and-deliver every due row of one channel's kind.
async fn drain_channel(pool: &PgPool, forum: &ForumClient, kind: &str) -> usize {
    let rows = match outbox::next_pending_batch(pool, kind, 20).await {
        Ok(rows) => rows,
        Err(_) if kind == outbox::HR_ESCALATION_WAKE_KIND => {
            tracing::warn!(
                channel = kind,
                error_code = "HR_WAKE_BATCH_QUERY_FAILED",
                "outbox batch query failed"
            );
            return 0;
        }
        Err(error) => {
            tracing::warn!(channel = kind, error = %error, "outbox batch query failed");
            return 0;
        }
    };
    let mut delivered = 0usize;
    for candidate in rows {
        // Governance review wakes coordinate their own retirement/refresh
        // transaction — which itself settles the outbox row whenever a wake
        // is retired — so it must run WITHOUT the claim lock held, or its
        // outbox UPDATE would block on our own claim. After it approves
        // delivery the row is claimed and sent under the usual short lock;
        // a concurrent worker settling the row first just skips the send.
        if kind == "OWNER_ASSISTANCE_WAKE" && candidate.payload.get("phase").is_some() {
            match crate::store::postgres::workflow_instance_repository::assistance_transaction::governance_child::prepare_delivery(pool, candidate.outbox_id, &candidate.payload).await {
                Ok(true) => {}
                Ok(false) => continue,
                Err(error) => {
                    let message = error.to_string();
                    settle_attempt_failure(pool, candidate.outbox_id, &message, None).await;
                    continue;
                }
            }
        }
        // Forum events resolve their canonical thread BEFORE claiming: the
        // ensure steps take pool connections of their own and must never run
        // nested inside the claim transaction (a one-connection pool would
        // wait on itself and every delivery would time out). Thread ensure is
        // idempotent and safe to run concurrently — a lost create race is
        // re-resolved inside ensure_thread.
        let mut forum_thread_id: Option<String> = None;
        if kind == "FORUM_EVENT" {
            if let Err(error) = ensure_thread(pool, forum, candidate.workflow_instance_id).await {
                let message = format!("thread ensure failed: {error}");
                settle_attempt_failure(pool, candidate.outbox_id, &message, None).await;
                continue;
            }
            let binding = outbox::get_binding(pool, candidate.workflow_instance_id)
                .await
                .map_err(|e| e.to_string());
            let thread_id = match binding {
                Ok(Some(b)) if b.binding_state == "BOUND" => b
                    .forum_thread_id
                    .ok_or_else(|| "BOUND binding has no thread id".to_string()),
                Ok(_) => Err("binding still pending — forum thread unavailable".to_string()),
                Err(e) => Err(e.to_string()),
            };
            match thread_id {
                Ok(thread_id) => forum_thread_id = Some(thread_id),
                Err(message) => {
                    settle_attempt_failure(pool, candidate.outbox_id, &message, None).await;
                    continue;
                }
            }
        }
        match deliver_claimed(
            pool,
            forum,
            kind,
            candidate.outbox_id,
            forum_thread_id.as_deref(),
        )
        .await
        {
            Ok(true) => delivered += 1,
            Ok(false) => {}
            Err(_) if kind == outbox::HR_ESCALATION_WAKE_KIND => {
                tracing::warn!(channel = kind, outbox_id = %candidate.outbox_id, error_code = "HR_WAKE_DRAIN_FAILED", "outbox drain step failed");
            }
            Err(error) => {
                tracing::warn!(channel = kind, outbox_id = %candidate.outbox_id, error = %error, "outbox drain step failed; row keeps its due state");
            }
        }
    }
    delivered
}

/// Record one retryable attempt failure WITHOUT holding the claim: a short
/// standalone transaction used by the pre-claim preparation steps (governance
/// wake prepare, forum thread ensure). Bounded channels still dead-letter at
/// their cap through the same statement.
async fn settle_attempt_failure(
    pool: &PgPool,
    outbox_id: Uuid,
    message: &str,
    dead_letter_after_attempts: Option<i32>,
) {
    let settled = async {
        let mut tx = pool.begin().await?;
        outbox::mark_attempt_failed(&mut tx, outbox_id, message, dead_letter_after_attempts)
            .await?;
        tx.commit().await
    }
    .await;
    if let Err(error) = settled {
        tracing::warn!(outbox_id = %outbox_id, error = %error, "attempt failure settle failed; row keeps its due state");
    }
}

/// Claim one row (`FOR UPDATE SKIP LOCKED` inside the delivery transaction),
/// deliver it, and settle the outcome in the same transaction. Ok(true) =
/// delivered by this worker; Ok(false) = another worker holds the claim or
/// the row was settled between the batch query and the claim. The claim lock
/// doubles as the lease: a crashed worker's transaction dies with its
/// connection, releasing the row for the next pass. Everything inside the
/// transaction is HTTP-only (plus the row settlement) — all pool-touching
/// preparation happens before the claim, so even a one-connection pool can
/// never wait on itself.
async fn deliver_claimed(
    pool: &PgPool,
    forum: &ForumClient,
    kind: &str,
    outbox_id: Uuid,
    forum_thread_id: Option<&str>,
) -> Result<bool, String> {
    // A pass can span a rollback. Leave all remaining HR rows untouched,
    // including their retry counters, even when the startup config was on.
    if kind == outbox::HR_ESCALATION_WAKE_KIND && !forum.config.hr_wake_channel_active() {
        return Ok(false);
    }
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    let Some(row) = outbox::claim_row(&mut tx, outbox_id, kind)
        .await
        .map_err(|e| e.to_string())?
    else {
        tx.commit().await.map_err(|e| e.to_string())?;
        return Ok(false);
    };
    let started = Instant::now();
    let result: Result<(), ChannelFailure> = match kind {
        "FORUM_EVENT" => match forum_thread_id {
            Some(thread_id) => deliver_forum_event(forum, &row, thread_id)
                .await
                .map_err(ChannelFailure::Retryable),
            None => Err(ChannelFailure::Retryable(
                "forum thread was not resolved before the claim".to_string(),
            )),
        },
        "EXECUTION_KICK" => deliver_kick(forum, &row).await,
        "OWNER_ASSISTANCE_WAKE" => deliver_owner_assistance_wake(forum, &row)
            .await
            .map_err(ChannelFailure::Retryable),
        outbox::HR_ESCALATION_WAKE_KIND => {
            let check = async |visit| {
                let current =
                    outbox::hr_wake_visit_is_current(&mut tx, row.workflow_instance_id, visit)
                        .await
                        .map_err(|_| {
                            ChannelFailure::Retryable("HR_WAKE_CONTEXT_LOOKUP_FAILED".into())
                        })?;
                hr_dispatch_allowed(forum.config.hr_wake_channel_active(), current)
            };
            match send_hr_wake_if_current(forum, &row, check).await {
                // Rollback is a pause, never a delivery or failed attempt.
                Ok(false) => {
                    tx.rollback().await.map_err(|e| e.to_string())?;
                    return Ok(false);
                }
                Ok(true) => Ok(()),
                Err(error) => Err(error),
            }
        }
        other => Err(ChannelFailure::Retryable(format!(
            "unknown outbox kind {other}"
        ))),
    };
    let hr_error = (kind == outbox::HR_ESCALATION_WAKE_KIND)
        .then(|| result.as_ref().err().map(hr_failure_code))
        .flatten();
    let outcome = match &result {
        Ok(()) => {
            outbox::mark_delivered(&mut tx, row.outbox_id)
                .await
                .map_err(|e| e.to_string())?;
            OutboxOutcome::Delivered
        }
        Err(ChannelFailure::Permanent(message)) => {
            outbox::mark_dead_lettered(&mut tx, row.outbox_id, hr_error.unwrap_or(message))
                .await
                .map_err(|e| e.to_string())?;
            OutboxOutcome::DeadLettered
        }
        Err(ChannelFailure::Retryable(message)) => {
            // Only the latency-only kick channel dead-letters at the retry
            // cap; the correctness-path channels keep their never-dead-letter
            // discipline (no silent loss of a forum projection, owner
            // notification, or HR escalation wake). HR_ESCALATION_WAKE uses
            // the bounded 15s/60s/300s/600s schedule (CTR-WTE-006).
            if let Some(code) = hr_error {
                let delay = outbox::hr_escalation_backoff_seconds(row.attempt_count);
                outbox::mark_attempt_failed_scheduled(&mut tx, row.outbox_id, code, delay)
                    .await
                    .map_err(|e| e.to_string())?;
            } else {
                let cap = if kind == "EXECUTION_KICK" {
                    Some(outbox::EXECUTION_KICK_MAX_ATTEMPTS)
                } else {
                    None
                };
                outbox::mark_attempt_failed(&mut tx, row.outbox_id, message, cap)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            OutboxOutcome::RetryScheduled
        }
    };
    tx.commit().await.map_err(|e| e.to_string())?;
    let duration_ms = started.elapsed().as_millis() as u64;
    if kind == outbox::HR_ESCALATION_WAKE_KIND {
        let status = match outcome {
            OutboxOutcome::Delivered => "DELIVERED",
            OutboxOutcome::RetryScheduled => "RETRY_SCHEDULED",
            OutboxOutcome::DeadLettered => "DEAD_LETTERED",
        };
        audit_hr_wake(&row, status, hr_error, Some(duration_ms));
        return Ok(matches!(outcome, OutboxOutcome::Delivered));
    }
    match &outcome {
        OutboxOutcome::Delivered => {
            tracing::info!(channel = kind, outbox_id = %row.outbox_id, event_key = %row.event_key, attempt = row.attempt_count, duration_ms, "outbox row delivered");
        }
        OutboxOutcome::RetryScheduled => {
            tracing::warn!(channel = kind, outbox_id = %row.outbox_id, event_key = %row.event_key, attempt = row.attempt_count, duration_ms, error = result.as_ref().err().map(|failure| failure.message()).unwrap_or_default(), "outbox row delivery failed — retry scheduled with backoff");
        }
        OutboxOutcome::DeadLettered => {
            tracing::error!(channel = kind, outbox_id = %row.outbox_id, event_key = %row.event_key, error = result.as_ref().err().map(|failure| failure.message()).unwrap_or_default(), "outbox row dead-lettered — payload and failure reason retained; recovery via the migrations/0032 requeue statement");
        }
    }
    Ok(matches!(outcome, OutboxOutcome::Delivered))
}

type DeliverResult = Result<(), String>;

/// Post one forum event to its canonical thread. HTTP-only: the binding and
/// thread id were resolved before the claim, so this can never request a
/// second pool connection while the claim transaction holds one.
async fn deliver_forum_event(
    forum: &ForumClient,
    row: &outbox::OutboxRow,
    thread_id: &str,
) -> DeliverResult {
    let content = forum_text(&row.payload);
    forum
        .post_message(
            thread_id,
            &content,
            serde_json::json!({
                "workflowInstanceId": row.workflow_instance_id,
                "eventKey": row.event_key,
                "eventType": row.payload["eventType"],
            }),
        )
        .await
        .map_err(|e| e.to_string())
}

/// Deliver one EXECUTION_KICK row to the Agent Core gateway. The kick is a
/// latency optimization only: 200 (kicked or coalesced) is the only success,
/// 401/403 are auth/permission failures (retryable — the token is repairable
/// and must never be confused with a successful delivery), 408/409/429/5xx
/// and transport failures are retryable, and every other 4xx is a permanent
/// rejection of the payload.
async fn deliver_kick(forum: &ForumClient, row: &outbox::OutboxRow) -> Result<(), ChannelFailure> {
    let kick = forum.kick_config().ok_or_else(|| {
        ChannelFailure::Permanent(
            "kick endpoint not configured (WORKFLOW_EXECUTION_KICK_URL/TOKEN)".to_string(),
        )
    })?;
    let bearer = forum.kick_bearer(kick).await?;
    let started = Instant::now();
    let response = forum.send_application(forum
        .kick_http
        .post(&kick.url)
        .header(
            reqwest::header::AUTHORIZATION,
            format!("Bearer {bearer}"),
        )
        // Stable request identity for audit/replay correlation (the gateway
        // currently ignores it; it must never contradict the payload).
        .header("idempotency-key", row.event_key.as_str())
        .json(&row.payload)
        .timeout(Duration::from_secs(5))
        )
        .await
        .map_err(|e| ChannelFailure::Retryable(e.into()))?;
    let duration_ms = started.elapsed().as_millis() as u64;
    match response {
        Err(error) if error.is_timeout() => Err(ChannelFailure::Retryable(format!(
            "kick request timed out after {duration_ms}ms — delivery result UNKNOWN; replay is safe by contract (a kick only triggers one coalesced poll)"
        ))),
        Err(error) => Err(ChannelFailure::Retryable(format!(
            "kick transport failure: {error}"
        ))),
        Ok(response) => {
            let status = response.status();
            if status.is_success() {
                return Ok(());
            }
            let code = status.as_u16();
            match code {
                401 | 403 => {
                    forum.invalidate_kick_bearer(&bearer);
                    Err(ChannelFailure::Retryable(format!(
                        "kick endpoint {code}: authentication/authorization failure — verify the kick JWT workflow.execute scope (client-credentials minted, WORKFLOW_ADMISSION_* machine client)"
                    )))
                }
                408 | 409 | 429 => Err(ChannelFailure::Retryable(format!(
                    "kick endpoint {code}"
                ))),
                code if (500..600).contains(&code) => Err(ChannelFailure::Retryable(format!(
                    "kick endpoint 5xx: {code}"
                ))),
                _ => Err(ChannelFailure::Permanent(format!(
                    "kick endpoint {code}: permanent rejection — the receiver deterministically rejected the payload"
                ))),
            }
        }
    }
}

async fn deliver_owner_assistance_wake(
    forum: &ForumClient,
    row: &outbox::OutboxRow,
) -> DeliverResult {
    let config = forum
        .config
        .owner_assistance_wake
        .as_ref()
        .map_err(|error| *error)?
        .as_ref()
        .ok_or("owner assistance wake configuration is incomplete or invalid")?;
    let (key, bearer) = forum
        .owner_wake_bearer(config)
        .await
        .map_err(|error| error.message().to_string())?;
    let response = forum
        .owner_wake_http
        .post(&config.url)
        .bearer_auth(&bearer)
        .json(&row.payload)
        .send()
        .await
        .map_err(|_| "owner assistance wake request failed".to_string())?;
    let status = response.status();
    if status.is_success() {
        Ok(())
    } else {
        if status == reqwest::StatusCode::UNAUTHORIZED {
            forum.invalidate_owner_wake_bearer(&key, &bearer).await;
        }
        // Unlike latency-only execution kicks, owner assistance wake is part
        // of the exception-handling correctness path. Keep the durable row
        // pending across every non-2xx so configuration/deployment drift can
        // be repaired without silently losing the Domain Owner notification.
        Err(format!(
            "owner assistance wake endpoint returned {}",
            status.as_u16()
        ))
    }
}

/// CTR-WTE-003: strict acknowledgement decoder. Only the closed JSON object
/// `{"ok":true,"requestId":"<exact expected requestId>"}` counts as durable
/// peer acceptance — extra fields, `ok:false`, a missing/mismatched
/// `requestId`, or malformed JSON are never acknowledged.
fn hr_escalation_ack_matches(body: &[u8], expected_request_id: &str) -> bool {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Ack {
        ok: bool,
        request_id: String,
    }
    serde_json::from_slice::<Ack>(body)
        .is_ok_and(|ack| ack.ok && ack.request_id == expected_request_id)
}

/// CTR-WTE-005/008: a disabled channel preserves pending work. An enabled
/// channel retires obsolete work without posting to the HR endpoint.
fn hr_dispatch_allowed(enabled: bool, current: bool) -> Result<bool, ChannelFailure> {
    if enabled && !current {
        return Err(ChannelFailure::Permanent("HR_WAKE_STALE_VISIT".into()));
    }
    Ok(enabled)
}

fn hr_failure_code(error: &ChannelFailure) -> &'static str {
    match error {
        ChannelFailure::Permanent(message) if message == "HR_WAKE_STALE_VISIT" => {
            "HR_WAKE_STALE_VISIT"
        }
        ChannelFailure::Permanent(message) if message == "HR_WAKE_INVALID_PAYLOAD" => {
            "HR_WAKE_INVALID_PAYLOAD"
        }
        ChannelFailure::Permanent(_) => "HR_WAKE_REJECTED",
        ChannelFailure::Retryable(_) => "HR_WAKE_RETRY",
    }
}

fn audit_hr_wake(
    row: &outbox::OutboxRow,
    outcome: &'static str,
    code: Option<&'static str>,
    duration_ms: Option<u64>,
) {
    // Only an exact canonical request key can appear in the audit. Keep a
    // malformed row traceable by its typed database IDs without echoing it.
    let visit = row.validated_hr_visit();
    tracing::info!(
        event = "hr_escalation_wake",
        outbox_id = %row.outbox_id,
        workflow_instance_id = %row.workflow_instance_id,
        node_visit_id = ?visit,
        request_id = visit.map(|_| row.event_key.as_str()),
        prior_failures = row.attempt_count,
        outcome,
        error_code = code,
        duration_ms,
        "HR escalation wake"
    );
}

/// CTR-WTE-003/006: deliver one HR_ESCALATION_WAKE row. Only HTTP 200 with
/// the exact closed acknowledgement succeeds; 401 invalidates the token cache;
/// deterministic 4xx (non-401/408/429) is permanent (dead-lettered); all other
/// responses are retryable with the bounded 15s/60s/300s/600s schedule.
async fn send_hr_wake_if_current(
    forum: &ForumClient,
    row: &outbox::OutboxRow,
    check: impl AsyncFnOnce(Uuid) -> Result<bool, ChannelFailure>,
) -> Result<bool, ChannelFailure> {
    let visit = row
        .validated_hr_visit()
        .ok_or_else(|| ChannelFailure::Permanent("HR_WAKE_INVALID_PAYLOAD".into()))?;
    let config = forum
        .config
        .hr_escalation_wake
        .as_ref()
        .map_err(|error| ChannelFailure::Retryable((*error).to_string()))?
        .as_ref()
        .ok_or_else(|| ChannelFailure::Retryable(HR_ESCALATION_WAKE_CONFIG_ERROR.to_string()))?;
    let (key, bearer) = forum
        .hr_wake_bearer(config)
        .await
        .map_err(ChannelFailure::Retryable)?;
    // Token acquisition can take seconds. Check the exact current Visit
    // and rollout switch after it, immediately before starting a new wake.
    if !check(visit).await? {
        return Ok(false);
    }
    audit_hr_wake(row, "DISPATCHING", None, None);
    let response = forum
        .owner_wake_http
        .post(&config.url)
        .bearer_auth(&bearer)
        .json(&row.payload)
        .send()
        .await
        .map_err(|_| ChannelFailure::Retryable("hr escalation wake request failed".into()))?;
    let status = response.status();
    let code = status.as_u16();
    if code == 401 {
        forum.invalidate_owner_wake_bearer(&key, &bearer).await;
        return Err(ChannelFailure::Retryable(
            "hr escalation wake endpoint 401: token invalidated; retry scheduled".to_string(),
        ));
    }
    if code == 200 {
        let body = response.bytes().await.map_err(|_| {
            ChannelFailure::Retryable(
                "hr escalation wake endpoint 200 body could not be read".to_string(),
            )
        })?;
        if hr_escalation_ack_matches(&body, &row.event_key) {
            return Ok(true);
        }
        return Err(ChannelFailure::Retryable(
            "hr escalation wake endpoint returned 200 without the exact acknowledgement"
                .to_string(),
        ));
    }
    if (400..500).contains(&code) && code != 408 && code != 429 {
        return Err(ChannelFailure::Permanent(format!(
            "hr escalation wake endpoint {code}: deterministic rejection — retry stopped"
        )));
    }
    Err(ChannelFailure::Retryable(format!(
        "hr escalation wake endpoint returned {code}"
    )))
}

/// Deliver one CTR-OF-007 follow-up round. Reuses ONLY the dedicated Owner
/// wake auth/audience/scope/token cache/boundaries/timeouts; the configured
/// initial wake URL is verified and only its path is replaced with the exact
/// loopback followup route. Every call performs at most one token fetch and
/// one POST, each bounded at 5 seconds.
async fn post_owner_followup_round(
    forum: &ForumClient,
    request: &OwnerFollowupRequest,
    request_key: &str,
    guard: Option<(&PgPool, &owner_followup::FollowupDeliveryClaim)>,
) -> Result<(), FollowupAttemptFailure> {
    let config = match &forum.config.owner_assistance_wake {
        Ok(Some(config)) => config,
        Ok(None) => {
            return Err(FollowupAttemptFailure::DeterministicStop(
                "owner assistance wake configuration is incomplete or invalid".to_string(),
            ))
        }
        Err(error) => {
            return Err(FollowupAttemptFailure::DeterministicStop(
                (*error).to_string(),
            ))
        }
    };
    let url = derive_owner_followup_url(&config.url).map_err(|error| {
        FollowupAttemptFailure::DeterministicStop(error.to_string())
    })?;
    let (token_key, bearer) =
        forum
            .owner_wake_bearer(config)
            .await
            .map_err(|error| match error {
                OwnerWakeAuthError::Retryable(message) => {
                    FollowupAttemptFailure::Retryable(message)
                }
                OwnerWakeAuthError::ProtocolMismatch(message) => {
                    FollowupAttemptFailure::DeterministicStop(message)
                }
            })?;
    let body = request.to_json_bytes().map_err(|error| {
        FollowupAttemptFailure::DeterministicStop(error.to_string())
    })?;
    // Serial batches can outlive a lease. Check the original claim and
    // receiver after the token fetch. Never hold a database lock over HTTP.
    if let Some(scope @ FollowupScope::Technical(_)) = forum.owner_followup_scope {
        let Some((pool, claim)) = guard else {
            return Err(FollowupAttemptFailure::DeterministicStop(
                "Owner followup claim required".into(),
            ));
        };
        if request != &claim.request
            || request_key != claim.request_key
            || !claim.ready_to_send(pool, scope).await.unwrap_or(false)
            || !scope.live_for_send(request.owner_principal_id, chrono::Utc::now())
        {
            return Err(FollowupAttemptFailure::Retryable(
                "Owner followup claim no longer verifiable".into(),
            ));
        }
    }
    let response = forum
        .owner_wake_http
        .post(&url)
        .bearer_auth(&bearer)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body)
        .timeout(OWNER_FOLLOWUP_HTTP_TIMEOUT)
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                FollowupAttemptFailure::Retryable(
                    "owner followup request timed out after 5s".to_string(),
                )
            } else {
                FollowupAttemptFailure::Retryable("owner followup request failed".to_string())
            }
        })?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        forum.invalidate_owner_wake_bearer(&token_key, &bearer).await;
    }
    let status_code = status.as_u16();
    let body = if status == reqwest::StatusCode::OK {
        response
            .bytes()
            .await
            .map_err(|_| {
                FollowupAttemptFailure::Retryable(
                    "owner followup response read failed".to_string(),
                )
            })?
            .to_vec()
    } else {
        Vec::new()
    };
    match classify_followup_response(status_code, &body, request_key) {
        FollowupResponseClass::Accepted => Ok(()),
        FollowupResponseClass::Unauthorized => Err(FollowupAttemptFailure::Retryable(
            "owner followup endpoint returned 401".to_string(),
        )),
        FollowupResponseClass::Retryable => Err(FollowupAttemptFailure::Retryable(format!(
            "owner followup endpoint returned {status_code}"
        ))),
        FollowupResponseClass::DeterministicMismatch => {
            Err(FollowupAttemptFailure::DeterministicStop(format!(
                "owner followup endpoint deterministic protocol/configuration mismatch (status {status_code})"
            )))
        }
    }
}

async fn drain_owner_followups(pool: &PgPool, forum: &ForumClient, scope: FollowupScope) -> usize {
    let config_ready = match &forum.config.owner_assistance_wake {
        Ok(Some(config)) => derive_owner_followup_url(&config.url).is_ok(),
        _ => false,
    };
    if !config_ready {
        tracing::error!(
            "owner followup configuration is incomplete or invalid — no followup delivery attempted"
        );
        return 0;
    }
    let batch = match owner_followup::claim_due_followup_rounds_in(
        pool,
        owner_followup::FOLLOWUP_DELIVERY_BATCH_LIMIT,
        scope,
    )
    .await
    {
        Ok(batch) => batch,
        Err(error) => {
            tracing::warn!(error = %error, "owner followup claim batch failed");
            return 0;
        }
    };
    let mut delivered = 0usize;
    for claim in batch.claims {
        let attempt = post_owner_followup_round(
            forum,
            &claim.request,
            &claim.request_key,
            Some((pool, &claim)),
        )
        .await;
        match attempt {
            Ok(()) => {
                match claim.acknowledge(pool).await {
                    Ok(outcome) => {
                        delivered += 1;
                        tracing::info!(
                            case_id = %claim.case_id,
                            round = claim.round_no,
                            ?outcome,
                            "owner followup round acknowledged"
                        );
                    }
                    Err(error) => {
                        tracing::warn!(
                            case_id = %claim.case_id,
                            round = claim.round_no,
                            error = %error,
                            "owner followup acknowledgement could not be recorded; lease expiry will reconcile"
                        );
                    }
                }
            }
            Err(failure) => {
                let kind = match &failure {
                    FollowupAttemptFailure::Retryable(_) => {
                        crate::store::postgres::owner_followup::FollowupDeliveryFailureKind::Retryable
                    }
                    FollowupAttemptFailure::DeterministicStop(_) => {
                        crate::store::postgres::owner_followup::FollowupDeliveryFailureKind::DeterministicStop
                    }
                };
                if let Err(error) =
                    crate::store::postgres::owner_followup::record_followup_failure(
                        pool,
                        claim.case_id,
                        claim.round_no,
                        claim.attempt_count,
                        kind,
                    )
                    .await
                {
                    tracing::warn!(
                        case_id = %claim.case_id,
                        round = claim.round_no,
                        error = %error,
                        "owner followup delivery failure could not be recorded"
                    );
                }
                tracing::warn!(
                    case_id = %claim.case_id,
                    round = claim.round_no,
                    attempt = claim.attempt_count,
                    error = failure.message(),
                    "owner followup delivery failed"
                );
            }
        }
    }
    if batch.invalidated > 0 {
        // Stale rows were invalidated; continue rediscovery immediately so a
        // replacement round/owner can be scheduled without waiting a full tick.
        if let Err(error) = owner_followup::rediscover_batch_in(pool, scope).await {
            tracing::warn!(error = %error, "owner followup rediscovery after stale invalidation failed");
        }
    }
    delivered
}

/// The background loop. Spawned by main when any channel is enabled.
pub async fn run_loop(pool: PgPool, config: OutboxReconcilerConfig) {
    run_loop_with_wakes(pool, config, None).await;
}

/// Local creation is a separate, opt-in batch. A legacy caller cannot
/// implicitly acquire it by enabling any of the delivery channels.
pub struct SealedWakes {
    client: Option<crate::auth::admission::AdmissionClient>,
}

impl SealedWakes {
    pub fn configured(write_enabled: bool, switch: Option<&str>, client: Option<crate::auth::admission::AdmissionClient>) -> Option<Self> {
        (write_enabled && switch == Some("true")).then_some(Self { client })
    }

    /// One native batch. None indicates a storage failure, never a zero count.
    pub async fn run_once(&self, pool: &PgPool) -> Option<usize> {
        crate::store::postgres::workflow_instance_repository::sealed_wake::batch(pool, self.client.as_ref()).await.ok()
    }

    async fn run(self, pool: PgPool, interval: u64) {
        let mut tick = tokio::time::interval(Duration::from_millis(interval));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut passes = tokio::task::JoinSet::new();
        loop {
            tick.tick().await;
            let pool = pool.clone();
            let pass = Self { client: self.client.clone() };
            // Dropping the parent cancels the outstanding local transaction,
            // just like the other channels; never detach a drain pass.
            passes.spawn(async move { pass.run_once(&pool).await });
            match passes.join_next().await {
                Some(Ok(Some(0))) => {}
                Some(Ok(Some(settled))) => tracing::info!(settled, "sealed wake batch settled"),
                _ => tracing::warn!("sealed wake batch unavailable; retaining original identities"),
            }
        }
    }
}

pub async fn run_loop_with_wakes(pool: PgPool, config: OutboxReconcilerConfig, wakes: Option<SealedWakes>) {
    tracing::info!(channels = ?config.enabled_channel_names(), interval_ms = config.poll_interval_ms, "outbox reconciler loop started");
    // Each worker still drives the same ordered pass, with only its own
    // channel enabled. A slow binding ensure or delivery therefore delays
    // only that channel's next tick. Do not time out an entire pass: claimed
    // rows must keep their original HTTP + settlement transaction semantics.
    let OutboxReconcilerConfig {
        forum,
        kick,
        owner_assistance_wake,
        hr_escalation_wake,
        poll_interval_ms,
    } = config;
    let channels = [
        (
            "EXECUTION_KICK",
            OutboxReconcilerConfig {
                forum: None,
                kick,
                owner_assistance_wake: Ok(None),
                hr_escalation_wake: Ok(None),
                poll_interval_ms,
            },
        ),
        (
            "FORUM_EVENT",
            OutboxReconcilerConfig {
                forum,
                kick: None,
                owner_assistance_wake: Ok(None),
                hr_escalation_wake: Ok(None),
                poll_interval_ms,
            },
        ),
        (
            "OWNER_ASSISTANCE_WAKE",
            OutboxReconcilerConfig {
                forum: None,
                kick: None,
                owner_assistance_wake,
                hr_escalation_wake: Ok(None),
                poll_interval_ms,
            },
        ),
        (
            "HR_ESCALATION_WAKE",
            OutboxReconcilerConfig {
                forum: None,
                kick: None,
                owner_assistance_wake: Ok(None),
                hr_escalation_wake,
                poll_interval_ms,
            },
        ),
    ];
    // JoinSet owns worker lifetimes: cancelling this reconciler aborts its
    // workers, whose own JoinSets also abort any in-flight pass. Ordinary
    // operation never cancels a delivery to enforce a channel time budget.
    let mut workers = tokio::task::JoinSet::new();
    if let Some(wakes) = wakes {
        workers.spawn(wakes.run(pool.clone(), poll_interval_ms));
    }
    for (channel, config) in channels {
        if config.any_channel_enabled() {
            workers.spawn(run_channel_loop(pool.clone(), channel, config));
        }
    }
    while let Some(result) = workers.join_next().await {
        if let Err(error) = result {
            tracing::error!(error = %error, "outbox channel worker stopped; other channels continue");
        }
    }
}

async fn run_channel_loop(pool: PgPool, channel: &'static str, config: OutboxReconcilerConfig) {
    // CTR-OF-007 default-off switch. It is honored only on the existing Owner
    // wake channel worker (so it remains subject to the original Owner wake
    // master switch) and only when the dedicated Wake config is valid.
    let scope = owner_followup_scope(
        std::env::var(OWNER_FOLLOWUP_ENABLED_ENV).ok().as_deref(),
        channel == "OWNER_ASSISTANCE_WAKE" && matches!(config.owner_assistance_wake, Ok(Some(_))),
    );
    let mut client = ForumClient::new(config);
    client.owner_followup_scope = scope;
    let forum = std::sync::Arc::new(client);
    let mut ticker = tokio::time::interval(Duration::from_millis(forum.config.poll_interval_ms));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut passes = tokio::task::JoinSet::new();
    loop {
        ticker.tick().await;
        // Each pass runs in its own supervised task: an unexpected panic in
        // one pass is contained, logged, and the loop continues with the
        // next tick instead of silently killing this channel until process
        // restart. Errors are isolated per row; a panic ends only this pass.
        {
            let pass_pool = pool.clone();
            let pass_forum = forum.clone();
            passes.spawn(async move { run_once(&pass_pool, &pass_forum).await });
        }
        match passes.join_next().await {
            Some(Ok(delivered)) => {
                if delivered > 0 {
                    tracing::info!(channel, delivered, "outbox reconciler delivered rows");
                }
            }
            Some(Err(join_error)) => {
                tracing::error!(channel, error = %join_error, "outbox reconciler pass panicked — contained; the channel continues with the next tick");
            }
            None => unreachable!("the channel owns exactly one supervised pass"),
        }
    }
}

#[cfg(test)]
mod owner_assistance_wake_tests {
    use super::*;
    use axum::{
        extract::State,
        http::{HeaderMap, StatusCode},
        routing::post,
        Json, Router,
    };
    use std::sync::{Arc, Mutex as StdMutex};

    fn config_with_forum_flag(
        flag: Option<&str>,
        core: bool,
        credentials: bool,
    ) -> OutboxReconcilerConfig {
        let _lock = CONFIG_ENV_LOCK.lock().unwrap();
        let values = [
            ("WORKFLOW_FORUM_SYNC_ENABLED", flag),
            ("WORKFLOW_EXECUTION_KICK_ENABLED", core.then_some("1")),
            ("WORKFLOW_OWNER_ASSISTANCE_WAKE_ENABLED", Some("0")),
            (
                "WORKFLOW_FORUM_AUTH_BASE_URL",
                credentials.then_some("http://127.0.0.1:9"),
            ),
            (
                "WORKFLOW_FORUM_CLIENT_ID",
                credentials.then_some("forum-client"),
            ),
            (
                "WORKFLOW_FORUM_CLIENT_SECRET",
                credentials.then_some("forum-secret"),
            ),
            (
                "WORKFLOW_EXECUTION_KICK_URL",
                core.then_some("http://127.0.0.1:9/workflow-execution/kicks"),
            ),
            (
                "WORKFLOW_EXECUTION_KICK_TOKEN",
                core.then_some("push-secret"),
            ),
        ];
        let previous: Vec<_> = values
            .iter()
            .map(|(key, _)| (*key, std::env::var_os(key)))
            .collect();
        for (key, value) in values {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        let config = OutboxReconcilerConfig::from_env();
        for (key, value) in previous {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        config
    }

    #[test]
    fn core_push_configuration_starts_outbox_without_forum_configuration() {
        for flag in [None, Some("false"), Some("true")] {
            let config = config_with_forum_flag(flag, true, false);
            assert!(config.any_channel_enabled());
            assert!(config.forum.is_none());
            assert!(matches!(
                config.kick.unwrap().token_source,
                KickTokenSource::Static(ref token) if token == "push-secret"
            ));
        }
    }

    #[test]
    fn unconfigured_destinations_stay_dormant_and_forum_can_run_alone() {
        assert!(!config_with_forum_flag(None, false, false).any_channel_enabled());
        assert!(!config_with_forum_flag(Some("true"), false, false).any_channel_enabled());
        let forum = config_with_forum_flag(Some("true"), false, true);
        assert!(forum.forum.is_some());
        assert!(forum.kick.is_none());
    }

    async fn outbox_pool(with_bindings: bool) -> PgPool {
        let url = std::env::var("TEST_DATABASE_URL")
            .expect("TEST_DATABASE_URL must name an isolated test database");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .unwrap();
        sqlx::query("CREATE TEMP TABLE workflow_outbox (
            outbox_id UUID PRIMARY KEY, workflow_instance_id UUID NOT NULL,
            outbox_kind TEXT NOT NULL, event_key TEXT NOT NULL, payload JSONB NOT NULL,
            attempt_count INT NOT NULL DEFAULT 0, next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            delivered_at TIMESTAMPTZ, dead_lettered_at TIMESTAMPTZ,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(), last_error TEXT,
            UNIQUE (outbox_kind, event_key)
        )").execute(&pool).await.unwrap();
        sqlx::query("CREATE TEMP TABLE workflow_instances (workflow_instance_id UUID PRIMARY KEY, execution_class TEXT NOT NULL)")
            .execute(&pool).await.unwrap();
        if with_bindings {
            sqlx::query(
                "CREATE TEMP TABLE workflow_forum_bindings (
                workflow_instance_id UUID PRIMARY KEY, forum_thread_id TEXT,
                binding_state TEXT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now()
            )",
            )
            .execute(&pool)
            .await
            .unwrap();
        }
        pool
    }

    async fn insert_wake(pool: &PgPool) -> Uuid {
        let id = Uuid::new_v4();
        let instance = Uuid::new_v4();
        sqlx::query("INSERT INTO workflow_instances VALUES ($1,'BUSINESS')")
            .bind(instance).execute(pool).await.unwrap();
        sqlx::query(
            "INSERT INTO workflow_outbox
            (outbox_id, workflow_instance_id, outbox_kind, event_key, payload)
            VALUES ($1,$2,'OWNER_ASSISTANCE_WAKE',$3,'{}'::jsonb)",
        )
        .bind(id)
        .bind(instance)
        .bind(format!("owner-assistance:{id}"))
        .execute(pool)
        .await
        .unwrap();
        id
    }

    #[tokio::test]
    async fn core_wake_is_delivered_before_a_failing_forum_query() {
        let capture = Capture::default();
        let app = Router::new()
            .route("/oauth/token", post(token_handler))
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(capture_handler),
            )
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let pool = outbox_pool(false).await;
        sqlx::query(
            "INSERT INTO workflow_outbox
            (outbox_id, workflow_instance_id, outbox_kind, event_key, payload)
            VALUES ($1,$2,'FORUM_EVENT','missing-binding-table','{}'::jsonb)",
        )
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4())
        .execute(&pool)
        .await
        .unwrap();
        insert_wake(&pool).await;
        let forum = client(
            format!("http://{addr}/workflow-execution/kicks"),
            "push-secret",
        );
        assert_eq!(run_once(&pool, &forum).await, 1);
        assert!(capture.body.lock().unwrap().is_some());
        server.abort();
    }

    #[tokio::test]
    async fn forum_backlog_does_not_fill_the_core_wake_batch() {
        let capture = Capture::default();
        let app = Router::new()
            .route("/oauth/token", post(token_handler))
            .route(
                "/workflow-execution/kicks",
                post(|| async { StatusCode::SERVICE_UNAVAILABLE }),
            )
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(capture_handler),
            )
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let pool = outbox_pool(true).await;
        for index in 0..21 {
            sqlx::query(
                "INSERT INTO workflow_outbox
                (outbox_id, workflow_instance_id, outbox_kind, event_key, payload, created_at)
                VALUES ($1,$2,'FORUM_EVENT',$3,'{}'::jsonb,now() - interval '1 day')",
            )
            .bind(Uuid::new_v4())
            .bind(Uuid::new_v4())
            .bind(format!("forum:{index}"))
            .execute(&pool)
            .await
            .unwrap();
        }
        for index in 0..21 {
            sqlx::query(
                "INSERT INTO workflow_outbox
                (outbox_id, workflow_instance_id, outbox_kind, event_key, payload, created_at)
                VALUES ($1,$2,'EXECUTION_KICK',$3,'{}'::jsonb,now() - interval '1 day')",
            )
            .bind(Uuid::new_v4())
            .bind(Uuid::new_v4())
            .bind(format!("kick:{index}"))
            .execute(&pool)
            .await
            .unwrap();
        }
        let wake = insert_wake(&pool).await;
        let mut forum = client(
            format!("http://{addr}/workflow-execution/kicks"),
            "push-secret",
        );
        run_once(&pool, &forum).await;
        assert!(
            capture.body.lock().unwrap().is_some(),
            "older Forum backlog must not consume the Core delivery batch"
        );
        let delivered: bool = sqlx::query_scalar(
            "SELECT delivered_at IS NOT NULL FROM workflow_outbox WHERE outbox_id = $1",
        )
        .bind(wake)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(delivered);
        let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_outbox WHERE outbox_kind = 'FORUM_EVENT' AND delivered_at IS NULL")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(pending, 21);
        let attempts: i64 = sqlx::query_scalar("SELECT sum(attempt_count)::bigint FROM workflow_outbox WHERE outbox_kind = 'FORUM_EVENT'")
            .fetch_one(&pool).await.unwrap();
        forum.config.forum = None;
        insert_wake(&pool).await;
        sqlx::query(
            "INSERT INTO workflow_outbox
            (outbox_id, workflow_instance_id, outbox_kind, event_key, payload)
            VALUES ($1,$2,'FUTURE_KIND','unknown-kind','{}'::jsonb)",
        )
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4())
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(run_once(&pool, &forum).await, 1);
        let unknown: (bool, i32, Option<String>) = sqlx::query_as("SELECT delivered_at IS NULL, attempt_count, last_error FROM workflow_outbox WHERE event_key = 'unknown-kind'")
            .fetch_one(&pool).await.unwrap();
        assert!(
            unknown.0,
            "unsupported kinds must remain pending across forward deployment/rollback"
        );
        assert_eq!(unknown.1, 0);
        assert!(unknown.2.is_none());
        let attempts_after: i64 = sqlx::query_scalar("SELECT sum(attempt_count)::bigint FROM workflow_outbox WHERE outbox_kind = 'FORUM_EVENT'")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(
            attempts_after, attempts,
            "disabled Forum projection must stay queued without another attempt"
        );
        server.abort();
    }

    #[tokio::test]
    async fn unsupported_kind_stays_pending_and_retryable() {
        let pool = outbox_pool(false).await;
        sqlx::query(
            "INSERT INTO workflow_outbox
            (outbox_id, workflow_instance_id, outbox_kind, event_key, payload)
            VALUES ($1,$2,'FUTURE_KIND','future-kind','{}'::jsonb)",
        )
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4())
        .execute(&pool)
        .await
        .unwrap();
        let mut forum = client(
            "http://127.0.0.1:9/workflow-execution/kicks".to_string(),
            "push-secret",
        );
        forum.config.forum = None;
        assert_eq!(run_once(&pool, &forum).await, 0);
        let unknown: (bool, i32, bool, Option<String>) = sqlx::query_as("SELECT delivered_at IS NULL, attempt_count, next_attempt_at > now(), last_error FROM workflow_outbox WHERE event_key = 'future-kind'")
            .fetch_one(&pool).await.unwrap();
        assert!(unknown.0);
        assert_eq!(unknown.1, 0);
        assert!(!unknown.2);
        assert!(unknown.3.is_none());
    }

    #[tokio::test]
    async fn slow_forum_worker_does_not_block_core_wakes_and_keeps_event_pending() {
        let capture = Capture::default();
        let forum_started = Arc::new(tokio::sync::Notify::new());
        let release_forum = Arc::new(tokio::sync::Notify::new());
        let app = Router::new()
            .route("/oauth/token", post(token_handler))
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(capture_handler),
            )
            .route(
                "/api/threads",
                axum::routing::get({
                    let started = forum_started.clone();
                    let release = release_forum.clone();
                    move || {
                        let started = started.clone();
                        let release = release.clone();
                        async move {
                            started.notify_one();
                            release.notified().await;
                            StatusCode::SERVICE_UNAVAILABLE
                        }
                    }
                }),
            )
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let pool = outbox_pool(true).await;
        let instance = Uuid::new_v4();
        let event = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO workflow_forum_bindings
            (workflow_instance_id, binding_state) VALUES ($1,'PENDING')",
        )
        .bind(instance)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO workflow_outbox
            (outbox_id, workflow_instance_id, outbox_kind, event_key, payload)
            VALUES ($1,$2,'FORUM_EVENT','slow-forum-event','{}'::jsonb)",
        )
        .bind(event)
        .bind(instance)
        .execute(&pool)
        .await
        .unwrap();
        let mut forum = client(
            format!("http://{addr}/workflow-execution/kicks"),
            "push-secret",
        );
        forum.config.forum.as_mut().unwrap().forum_origin = format!("http://{addr}");
        forum.config.kick = None;
        forum.config.poll_interval_ms = 20;
        let reconciler = tokio::spawn(run_loop(pool.clone(), forum.config));
        tokio::time::timeout(Duration::from_secs(2), forum_started.notified())
            .await
            .expect("test must reach a real blocked optional Forum HTTP query");

        // Queue the wake only after Forum is blocked. A separate channel
        // worker must deliver it without cancelling Forum's HTTP/claim work.
        let wake = insert_wake(&pool).await;
        tokio::time::timeout(Duration::from_millis(500), async {
            loop {
                let delivered: bool = sqlx::query_scalar(
                    "SELECT delivered_at IS NOT NULL FROM workflow_outbox WHERE outbox_id = $1",
                )
                .bind(wake)
                .fetch_one(&pool)
                .await
                .unwrap();
                if delivered {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("blocked optional Forum work must not delay the independent wake worker");
        let event_after: (bool, String, i32) = sqlx::query_as(
            "SELECT delivered_at IS NULL, event_key, attempt_count FROM workflow_outbox WHERE outbox_id = $1",
        )
        .bind(event)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(event_after.0);
        assert_eq!(event_after.1, "slow-forum-event");
        assert_eq!(
            event_after.2, 0,
            "blocked preparation has not attempted the row"
        );
        assert_eq!(
            capture.wake_calls.load(std::sync::atomic::Ordering::SeqCst),
            1
        );

        reconciler.abort();
        let _ = reconciler.await;
        release_forum.notify_waiters();
        server.abort();
        let _ = server.await;
    }

    #[derive(Clone, Default)]
    struct Capture {
        authorization: Arc<StdMutex<Option<String>>>,
        body: Arc<StdMutex<Option<serde_json::Value>>>,
        auth_authorization: Arc<StdMutex<Option<String>>>,
        auth_body: Arc<StdMutex<Option<String>>>,
        idempotency_key: Arc<StdMutex<Option<String>>>,
        auth_calls: Arc<std::sync::atomic::AtomicUsize>,
        wake_calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    fn client(url: String, token: &str) -> ForumClient {
        let parsed = reqwest::Url::parse(&url).unwrap();
        let auth_base_url = format!(
            "{}://{}:{}",
            parsed.scheme(),
            parsed.host_str().unwrap(),
            parsed.port().unwrap()
        );
        ForumClient::new(OutboxReconcilerConfig {
            forum: Some(ForumEventConfig {
                auth_base_url: auth_base_url.clone(),
                client_id: "unused".to_string(),
                client_secret: "unused".to_string(),
                forum_origin: "http://127.0.0.1:9".to_string(),
                audience: "svc-forum".to_string(),
            }),
            poll_interval_ms: 5_000,
            kick: Some(ExecutionKickConfig {
                url,
                token_source: KickTokenSource::Static(token.to_string()),
            }),
            owner_assistance_wake: Ok(Some(OwnerAssistanceWakeConfig {
                url: format!(
                    "{}://{}:{}/workflow-execution/owner-assistance-wakes",
                    parsed.scheme(),
                    parsed.host_str().unwrap(),
                    parsed.port().unwrap()
                ),
                auth_base_url,
                client_id: "owner-wake-client".to_string(),
                client_secret: "owner-wake-secret".to_string(),
                audience: "svc-workflow".to_string(),
            })),
            hr_escalation_wake: Ok(None),
        })
    }
    fn row(payload: serde_json::Value) -> outbox::OutboxRow {
        outbox::OutboxRow {
            outbox_id: Uuid::new_v4(),
            workflow_instance_id: Uuid::new_v4(),
            outbox_kind: "OWNER_ASSISTANCE_WAKE".to_string(),
            event_key: "owner-assistance:test".to_string(),
            payload,
            attempt_count: 0,
        }
    }

    async fn capture_handler(
        State(capture): State<Capture>,
        headers: HeaderMap,
        Json(body): Json<serde_json::Value>,
    ) -> StatusCode {
        capture
            .wake_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *capture.authorization.lock().unwrap() = headers
            .get(reqwest::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(ToOwned::to_owned);
        *capture.idempotency_key.lock().unwrap() = headers
            .get("idempotency-key")
            .and_then(|value| value.to_str().ok())
            .map(ToOwned::to_owned);
        *capture.body.lock().unwrap() = Some(body);
        StatusCode::OK
    }

    async fn token_handler(
        State(capture): State<Capture>,
        headers: HeaderMap,
        body: String,
    ) -> Json<serde_json::Value> {
        capture
            .auth_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *capture.auth_authorization.lock().unwrap() = headers
            .get(reqwest::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(ToOwned::to_owned);
        *capture.auth_body.lock().unwrap() = Some(body);
        Json(serde_json::json!({
            "access_token": "fresh-token",
            "token_type": "Bearer",
            "expires_in": 600,
            "scope": "workflow.execute"
        }))
    }

    async fn short_token_handler(State(capture): State<Capture>) -> Json<serde_json::Value> {
        capture
            .auth_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Json(serde_json::json!({
            "access_token": "short-token",
            "token_type": "Bearer",
            "expires_in": 1,
            "scope": "workflow.execute"
        }))
    }

    async fn slow_token_handler(State(capture): State<Capture>) -> Json<serde_json::Value> {
        capture
            .auth_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(950)).await;
        Json(serde_json::json!({
            "access_token": "too-late-token",
            "token_type": "Bearer",
            "expires_in": 1,
            "scope": "workflow.execute"
        }))
    }

    async fn invalid_token_handler() -> Json<serde_json::Value> {
        Json(serde_json::json!({
            "access_token": "synthetic-invalid-token",
            "token_type": "Bearer",
            "expires_in": 600,
            "scope": "workflow.read"
        }))
    }

    async fn forum_token_handler(State(capture): State<Capture>) -> Json<serde_json::Value> {
        capture
            .auth_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Json(serde_json::json!({
            "access_token": "forum-token",
            "expires_in": 300
        }))
    }

    async fn unauthorized_then_ok(State(capture): State<Capture>) -> StatusCode {
        let attempt = capture
            .wake_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if attempt == 0 {
            StatusCode::UNAUTHORIZED
        } else {
            StatusCode::OK
        }
    }

    async fn unavailable_then_ok(State(capture): State<Capture>) -> StatusCode {
        let attempt = capture
            .wake_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if attempt == 0 {
            StatusCode::SERVICE_UNAVAILABLE
        } else {
            StatusCode::NO_CONTENT
        }
    }

    async fn redirect_to_wake() -> (StatusCode, [(axum::http::HeaderName, String); 1]) {
        (
            StatusCode::TEMPORARY_REDIRECT,
            [(
                reqwest::header::LOCATION,
                "/workflow-execution/owner-assistance-wakes".to_string(),
            )],
        )
    }

    async fn redirect_to_target() -> axum::response::Redirect {
        axum::response::Redirect::temporary("/redirect-target")
    }

    #[tokio::test]
    async fn owner_wake_uses_dedicated_credentials_and_forwards_payload() {
        let capture = Capture::default();
        let app = Router::new()
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(capture_handler),
            )
            .route("/oauth/token", post(token_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let payload = serde_json::json!({
            "workflowInstanceId": Uuid::new_v4(),
            "nodeVisitId": Uuid::new_v4(),
            "assistanceCaseId": Uuid::new_v4(),
            "ownerPrincipalId": Uuid::new_v4(),
            "reason": "RETURN_POLICY_EXHAUSTED",
        });
        let forum = client(
            format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
            "push-secret",
        );
        deliver_owner_assistance_wake(&forum, &row(payload.clone()))
            .await
            .unwrap();

        assert_eq!(
            capture.authorization.lock().unwrap().as_deref(),
            Some("Bearer fresh-token")
        );
        assert_eq!(capture.body.lock().unwrap().as_ref(), Some(&payload));
        assert_eq!(
            capture.auth_authorization.lock().unwrap().as_deref(),
            Some("Basic b3duZXItd2FrZS1jbGllbnQ6b3duZXItd2FrZS1zZWNyZXQ=")
        );
        assert_eq!(
            capture.auth_body.lock().unwrap().as_deref(),
            Some("grant_type=client_credentials&resource=svc-workflow&scope=workflow.execute")
        );
        server.abort();
    }

    #[tokio::test]
    async fn owner_wake_keeps_non_success_retryable() {
        let app = Router::new()
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(|| async { StatusCode::SERVICE_UNAVAILABLE }),
            )
            .route(
                "/oauth/token",
                post(|| async {
                    Json(serde_json::json!({
                        "access_token": "fresh-token", "token_type": "Bearer", "expires_in": 600,
                        "scope": "workflow.execute"
                    }))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let forum = client(
            format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
            "push-secret",
        );
        let error = deliver_owner_assistance_wake(&forum, &row(serde_json::json!({})))
            .await
            .unwrap_err();
        assert!(error.contains("503"));
        server.abort();
    }

    #[tokio::test]
    async fn owner_wake_cache_is_reused_and_401_only_invalidates_for_later_attempt() {
        let capture = Capture::default();
        let app = Router::new()
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(unauthorized_then_ok),
            )
            .route("/oauth/token", post(token_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let forum = client(
            format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
            "push-secret",
        );
        let row = row(serde_json::json!({"workflowInstanceId": Uuid::new_v4()}));

        let error = deliver_owner_assistance_wake(&forum, &row)
            .await
            .unwrap_err();
        assert!(error.contains("401"));
        assert_eq!(
            capture.auth_calls.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(
            capture.wake_calls.load(std::sync::atomic::Ordering::SeqCst),
            1
        );

        deliver_owner_assistance_wake(&forum, &row).await.unwrap();
        assert_eq!(
            capture.auth_calls.load(std::sync::atomic::Ordering::SeqCst),
            2
        );
        assert_eq!(
            capture.wake_calls.load(std::sync::atomic::Ordering::SeqCst),
            2
        );
        server.abort();
    }

    #[tokio::test]
    async fn owner_wake_reacquires_before_short_token_renewal_point() {
        let capture = Capture::default();
        let app = Router::new()
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(capture_handler),
            )
            .route("/oauth/token", post(short_token_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let forum = client(
            format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
            "push-secret",
        );
        let row = row(serde_json::json!({"workflowInstanceId": Uuid::new_v4()}));

        deliver_owner_assistance_wake(&forum, &row).await.unwrap();
        tokio::time::sleep(Duration::from_millis(950)).await;
        deliver_owner_assistance_wake(&forum, &row).await.unwrap();
        assert_eq!(
            capture.auth_calls.load(std::sync::atomic::Ordering::SeqCst),
            2
        );
        server.abort();
    }

    #[tokio::test]
    async fn owner_wake_does_not_use_token_arriving_after_renewal_point() {
        let capture = Capture::default();
        let app = Router::new()
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(capture_handler),
            )
            .route("/oauth/token", post(slow_token_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let forum = client(
            format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
            "push-secret",
        );
        let error = deliver_owner_assistance_wake(&forum, &row(serde_json::json!({})))
            .await
            .unwrap_err();
        assert!(error.contains("renewal point"));
        assert_eq!(
            capture.wake_calls.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        assert_eq!(forum.owner_wake_tokens.lock().await.len(), 0);
        server.abort();
    }

    #[tokio::test]
    async fn owner_wake_concurrent_cache_misses_share_one_auth_request() {
        let capture = Capture::default();
        let app = Router::new()
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(capture_handler),
            )
            .route("/oauth/token", post(token_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let forum = client(
            format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
            "push-secret",
        );
        let first = row(serde_json::json!({"attempt": 1}));
        let second = row(serde_json::json!({"attempt": 2}));

        let (first_result, second_result) = tokio::join!(
            deliver_owner_assistance_wake(&forum, &first),
            deliver_owner_assistance_wake(&forum, &second),
        );
        first_result.unwrap();
        second_result.unwrap();
        assert_eq!(
            capture.auth_calls.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(
            capture.wake_calls.load(std::sync::atomic::Ordering::SeqCst),
            2
        );
        server.abort();
    }

    #[tokio::test]
    async fn owner_wake_missing_dedicated_config_fails_without_static_fallback() {
        let mut forum = client(
            "http://127.0.0.1:9/workflow-execution/owner-assistance-wakes".to_string(),
            "legacy-static-token",
        );
        forum.config.owner_assistance_wake =
            Err("owner assistance wake configuration is incomplete or invalid");
        let error = deliver_owner_assistance_wake(&forum, &row(serde_json::json!({})))
            .await
            .unwrap_err();
        assert!(error.contains("configuration is incomplete or invalid"));
        assert!(!error.contains("legacy-static-token"));
    }

    #[tokio::test]
    async fn owner_wake_rejects_bad_auth_response_without_leaking_token() {
        let capture = Capture::default();
        let app = Router::new()
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(capture_handler),
            )
            .route("/oauth/token", post(invalid_token_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let forum = client(
            format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
            "push-secret",
        );
        let error = deliver_owner_assistance_wake(&forum, &row(serde_json::json!({})))
            .await
            .unwrap_err();
        assert!(error.contains("invalid token response"));
        assert!(!error.contains("synthetic-invalid-token"));
        assert!(!error.contains("owner-wake-secret"));
        assert_eq!(
            capture.wake_calls.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        server.abort();
    }

    #[tokio::test]
    async fn owner_wake_rejects_auth_redirect_without_following_it() {
        let capture = Capture::default();
        let app = Router::new()
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(capture_handler),
            )
            .route("/oauth/token", post(redirect_to_wake))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let forum = client(
            format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
            "push-secret",
        );
        let error = deliver_owner_assistance_wake(&forum, &row(serde_json::json!({})))
            .await
            .unwrap_err();
        assert!(error.contains("302") || error.contains("307"));
        assert_eq!(
            capture.wake_calls.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        server.abort();
    }

    #[tokio::test]
    async fn owner_wake_rejects_product_redirect_without_following_it() {
        let capture = Capture::default();
        let app = Router::new()
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(redirect_to_target),
            )
            .route("/redirect-target", post(capture_handler))
            .route("/oauth/token", post(token_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let forum = client(
            format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
            "push-secret",
        );
        let error = deliver_owner_assistance_wake(&forum, &row(serde_json::json!({})))
            .await
            .unwrap_err();
        assert!(error.contains("307"));
        assert_eq!(
            capture.wake_calls.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        server.abort();
    }

    #[tokio::test]
    async fn legacy_execution_kick_still_uses_its_static_token() {
        let capture = Capture::default();
        let app = Router::new()
            .route("/workflow-execution/kicks", post(capture_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut forum = client(
            format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
            "legacy-kick-token",
        );
        forum.config.kick.as_mut().unwrap().url = format!("http://{addr}/workflow-execution/kicks");
        let payload = serde_json::json!({"dispatchIntentId": Uuid::new_v4()});
        deliver_kick(&forum, &row(payload.clone())).await.unwrap();
        assert_eq!(
            capture.authorization.lock().unwrap().as_deref(),
            Some("Bearer legacy-kick-token")
        );
        assert_eq!(capture.body.lock().unwrap().as_ref(), Some(&payload));
        server.abort();
    }

    #[tokio::test]
    async fn existing_forum_token_cache_remains_separate_and_reusable() {
        let capture = Capture::default();
        let app = Router::new()
            .route("/oauth/token", post(forum_token_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let forum = client(
            format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
            "legacy-kick-token",
        );

        assert_eq!(forum.bearer().await.unwrap(), "forum-token");
        assert_eq!(forum.bearer().await.unwrap(), "forum-token");
        assert_eq!(
            capture.auth_calls.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        server.abort();
    }

    // ── EXECUTION_KICK failure classification ───────────────────────────────

    fn kick_only_client(url: String) -> ForumClient {
        ForumClient::new(OutboxReconcilerConfig {
            forum: None,
            poll_interval_ms: 5_000,
            kick: Some(ExecutionKickConfig {
                url,
                token_source: KickTokenSource::Static("kick-token".to_string()),
            }),
            owner_assistance_wake: Ok(None),
            hr_escalation_wake: Ok(None),
        })
    }

    fn kick_row(payload: serde_json::Value) -> outbox::OutboxRow {
        outbox::OutboxRow {
            outbox_id: Uuid::new_v4(),
            workflow_instance_id: Uuid::new_v4(),
            outbox_kind: "EXECUTION_KICK".to_string(),
            event_key: format!("kick:{}", Uuid::new_v4()),
            payload,
            attempt_count: 0,
        }
    }

    async fn kick_status_server(status: StatusCode) -> (ForumClient, tokio::task::JoinHandle<()>) {
        let app = Router::new().route(
            "/workflow-execution/kicks",
            post(move || async move { status }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (
            kick_only_client(format!("http://{addr}/workflow-execution/kicks")),
            server,
        )
    }

    #[tokio::test]
    async fn kick_401_and_403_are_retryable_auth_failures_not_deliveries() {
        for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
            let (forum, server) = kick_status_server(status).await;
            let failure = deliver_kick(&forum, &kick_row(serde_json::json!({})))
                .await
                .unwrap_err();
            match failure {
                ChannelFailure::Retryable(message) => {
                    assert!(
                        message.contains("authentication/authorization"),
                        "{message}"
                    );
                }
                other => panic!("{status} must be retryable, got {other:?}"),
            }
            server.abort();
        }
    }

    #[tokio::test]
    async fn kick_409_has_no_contract_semantics_and_is_retryable() {
        let (forum, server) = kick_status_server(StatusCode::CONFLICT).await;
        let failure = deliver_kick(&forum, &kick_row(serde_json::json!({})))
            .await
            .unwrap_err();
        assert!(matches!(failure, ChannelFailure::Retryable(_)));
        server.abort();
    }

    #[tokio::test]
    async fn kick_5xx_is_retryable() {
        let (forum, server) = kick_status_server(StatusCode::BAD_GATEWAY).await;
        let failure = deliver_kick(&forum, &kick_row(serde_json::json!({})))
            .await
            .unwrap_err();
        assert!(matches!(failure, ChannelFailure::Retryable(message) if message.contains("5xx")));
        server.abort();
    }

    #[tokio::test]
    async fn kick_400_is_permanent() {
        let (forum, server) = kick_status_server(StatusCode::BAD_REQUEST).await;
        let failure = deliver_kick(&forum, &kick_row(serde_json::json!({})))
            .await
            .unwrap_err();
        assert!(matches!(failure, ChannelFailure::Permanent(_)));
        server.abort();
    }

    #[tokio::test]
    async fn kick_transport_failure_is_retryable() {
        // Closed port: the delivery result is UNKNOWN from this side.
        let forum = kick_only_client("http://127.0.0.1:1/workflow-execution/kicks".to_string());
        let failure = deliver_kick(&forum, &kick_row(serde_json::json!({})))
            .await
            .unwrap_err();
        assert!(matches!(failure, ChannelFailure::Retryable(_)));
    }

    #[tokio::test]
    async fn kick_success_carries_stable_idempotency_key() {
        let capture = Capture::default();
        let app = Router::new()
            .route("/workflow-execution/kicks", post(capture_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let forum = kick_only_client(format!("http://{addr}/workflow-execution/kicks"));
        let row = kick_row(serde_json::json!({"dispatchIntentId": Uuid::new_v4()}));
        deliver_kick(&forum, &row).await.unwrap();
        assert_eq!(
            capture.authorization.lock().unwrap().as_deref(),
            Some("Bearer kick-token")
        );
        assert_eq!(
            capture.idempotency_key.lock().unwrap().as_deref(),
            Some(row.event_key.as_str())
        );
        server.abort();
    }

    // ── channel configuration matrix ────────────────────────────────────────

    struct EnvGuard(Vec<&'static str>);
    impl EnvGuard {
        fn new(vars: &[&'static str]) -> Self {
            for name in vars {
                std::env::remove_var(name);
            }
            Self(vars.to_vec())
        }
    }
    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for name in &self.0 {
                std::env::remove_var(name);
            }
        }
    }

    const CONFIG_VARS: &[&str] = &[
        "WORKFLOW_FORUM_SYNC_ENABLED",
        "WORKFLOW_FORUM_AUTH_BASE_URL",
        "WORKFLOW_FORUM_CLIENT_ID",
        "WORKFLOW_FORUM_CLIENT_SECRET",
        "WORKFLOW_EXECUTION_KICK_ENABLED",
        "WORKFLOW_EXECUTION_KICK_URL",
        "WORKFLOW_EXECUTION_KICK_TOKEN",
        "WORKFLOW_OWNER_ASSISTANCE_WAKE_ENABLED",
        "WORKFLOW_OWNER_ASSISTANCE_WAKE_URL",
        "WORKFLOW_OWNER_ASSISTANCE_WAKE_AUTH_BASE_URL",
        "WORKFLOW_OWNER_ASSISTANCE_WAKE_CLIENT_ID",
        "WORKFLOW_OWNER_ASSISTANCE_WAKE_CLIENT_SECRET",
        "WORKFLOW_OWNER_ASSISTANCE_WAKE_AUDIENCE",
    ];

    #[test]
    fn kick_only_env_starts_the_reconciler_without_any_forum_dependency() {
        let _lock = CONFIG_ENV_LOCK.lock().unwrap();
        let _env = EnvGuard::new(CONFIG_VARS);
        std::env::set_var("WORKFLOW_EXECUTION_KICK_ENABLED", "1");
        std::env::set_var(
            "WORKFLOW_EXECUTION_KICK_URL",
            "http://127.0.0.1:8080/workflow-execution/kicks",
        );
        std::env::set_var("WORKFLOW_EXECUTION_KICK_TOKEN", "kick-token");

        let config = OutboxReconcilerConfig::from_env();
        assert!(config.kick.is_some());
        assert!(config.forum.is_none());
        assert!(config.any_channel_enabled());
        assert_eq!(config.enabled_channel_names(), vec!["EXECUTION_KICK"]);
    }

    #[test]
    fn legacy_forum_master_switch_nesting_still_enables_kick_and_wake() {
        let _lock = CONFIG_ENV_LOCK.lock().unwrap();
        let _env = EnvGuard::new(CONFIG_VARS);
        std::env::set_var("WORKFLOW_FORUM_SYNC_ENABLED", "1");
        std::env::set_var("WORKFLOW_FORUM_AUTH_BASE_URL", "http://127.0.0.1:4001");
        std::env::set_var("WORKFLOW_FORUM_CLIENT_ID", "forum-client");
        std::env::set_var("WORKFLOW_FORUM_CLIENT_SECRET", "forum-secret");
        std::env::set_var(
            "WORKFLOW_EXECUTION_KICK_URL",
            "http://127.0.0.1:8080/workflow-execution/kicks",
        );
        std::env::set_var("WORKFLOW_EXECUTION_KICK_TOKEN", "kick-token");
        std::env::set_var(
            "WORKFLOW_OWNER_ASSISTANCE_WAKE_URL",
            "http://127.0.0.1:8080/workflow-execution/owner-assistance-wakes",
        );
        std::env::set_var(
            "WORKFLOW_OWNER_ASSISTANCE_WAKE_AUTH_BASE_URL",
            "http://127.0.0.1:4001",
        );
        std::env::set_var("WORKFLOW_OWNER_ASSISTANCE_WAKE_CLIENT_ID", "wake-client");
        std::env::set_var(
            "WORKFLOW_OWNER_ASSISTANCE_WAKE_CLIENT_SECRET",
            "wake-secret",
        );
        std::env::set_var("WORKFLOW_OWNER_ASSISTANCE_WAKE_AUDIENCE", "svc-workflow");

        let config = OutboxReconcilerConfig::from_env();
        assert!(config.forum.is_some());
        assert!(config.kick.is_some());
        assert!(config.wake_channel_active());
        assert_eq!(
            config.enabled_channel_names(),
            vec!["EXECUTION_KICK", "FORUM_EVENT", "OWNER_ASSISTANCE_WAKE"]
        );
    }

    #[test]
    fn explicit_kick_disable_wins_over_legacy_nesting() {
        let _lock = CONFIG_ENV_LOCK.lock().unwrap();
        let _env = EnvGuard::new(CONFIG_VARS);
        std::env::set_var("WORKFLOW_FORUM_SYNC_ENABLED", "1");
        std::env::set_var("WORKFLOW_FORUM_AUTH_BASE_URL", "http://127.0.0.1:4001");
        std::env::set_var("WORKFLOW_FORUM_CLIENT_ID", "forum-client");
        std::env::set_var("WORKFLOW_FORUM_CLIENT_SECRET", "forum-secret");
        std::env::set_var("WORKFLOW_EXECUTION_KICK_ENABLED", "0");
        std::env::set_var(
            "WORKFLOW_EXECUTION_KICK_URL",
            "http://127.0.0.1:8080/workflow-execution/kicks",
        );
        std::env::set_var("WORKFLOW_EXECUTION_KICK_TOKEN", "kick-token");

        let config = OutboxReconcilerConfig::from_env();
        assert!(config.forum.is_some());
        assert!(config.kick.is_none());
        assert_eq!(config.enabled_channel_names(), vec!["FORUM_EVENT"]);
    }

    #[test]
    fn kick_enabled_without_credentials_stays_dormant() {
        let _lock = CONFIG_ENV_LOCK.lock().unwrap();
        let _env = EnvGuard::new(CONFIG_VARS);
        std::env::set_var("WORKFLOW_EXECUTION_KICK_ENABLED", "1");

        let config = OutboxReconcilerConfig::from_env();
        assert!(config.kick.is_none());
        assert!(!config.any_channel_enabled());
    }

    #[test]
    fn kick_url_must_be_loopback_kicks_path() {
        assert!(validate_kick_url("http://127.0.0.1:8080/workflow-execution/kicks").is_ok());
        assert!(validate_kick_url("http://localhost:8788/workflow-execution/kicks").is_ok());
        assert!(validate_kick_url("http://127.0.0.1:8080/workflow-execution/kicks/").is_ok());
        assert!(validate_kick_url("http://[::1]:8080/workflow-execution/kicks").is_ok());
        assert!(validate_kick_url("http://example.test/workflow-execution/kicks").is_err());
        assert!(validate_kick_url("https://example.test/workflow-execution/kicks").is_err());
        assert!(validate_kick_url(
            "http://127.0.0.1:8080/workflow-execution/owner-assistance-wakes"
        )
        .is_err());
        assert!(validate_kick_url("http://127.0.0.1:8080/workflow-execution/kicks?x=1").is_err());
    }

    #[test]
    fn nothing_configured_means_fully_dormant() {
        let _lock = CONFIG_ENV_LOCK.lock().unwrap();
        let _env = EnvGuard::new(CONFIG_VARS);

        let config = OutboxReconcilerConfig::from_env();
        assert!(!config.any_channel_enabled());
        assert!(config.enabled_channel_names().is_empty());
    }

    #[test]
    fn owner_wake_urls_are_constrained_to_loopback_and_exact_route() {
        assert!(validate_wake_url(
            "http://127.0.0.1:3000/workflow-execution/owner-assistance-wakes"
        )
        .is_ok());
        assert!(validate_wake_url(
            "https://127.0.0.1:3000/workflow-execution/owner-assistance-wakes"
        )
        .is_err());
        assert!(
            validate_wake_url("http://example.test/workflow-execution/owner-assistance-wakes")
                .is_err()
        );
        assert!(validate_wake_url(
            "http://127.0.0.1:3000/workflow-execution/owner-assistance-wakes?x=1"
        )
        .is_err());
        assert!(validate_auth_base_url("https://auth.example.test").is_ok());
        assert!(validate_auth_base_url("http://127.0.0.1:3001").is_ok());
        assert!(validate_auth_base_url("http://[::1]:3001").is_ok());
        assert!(validate_auth_base_url("http://localhost:3001").is_ok());
        assert!(validate_auth_base_url("http://auth.example.test").is_err());
        assert!(validate_auth_base_url("https://user:pass@auth.example.test").is_err());
    }

    #[test]
    fn owner_wake_configuration_is_absent_only_when_all_settings_are_absent() {
        assert!(
            OwnerAssistanceWakeConfig::from_values(std::array::from_fn(|_| None))
                .unwrap()
                .is_none()
        );

        let partial = [
            Some("http://127.0.0.1:3000/workflow-execution/owner-assistance-wakes".into()),
            None,
            None,
            None,
            None,
        ];
        assert!(OwnerAssistanceWakeConfig::from_values(partial).is_err());

        let blank = [
            Some(" ".into()),
            Some("http://127.0.0.1:3001".into()),
            Some("client".into()),
            Some("secret".into()),
            Some("aud".into()),
        ];
        assert!(OwnerAssistanceWakeConfig::from_values(blank).is_err());

        let complete = [
            Some("http://127.0.0.1:3000/workflow-execution/owner-assistance-wakes".into()),
            Some("http://127.0.0.1:3001".into()),
            Some("client".into()),
            Some("secret".into()),
            Some("aud".into()),
        ];
        assert!(OwnerAssistanceWakeConfig::from_values(complete)
            .unwrap()
            .is_some());
    }

    #[tokio::test]
    #[ignore = "requires task-owned TEST_DATABASE_URL on loopback PostgreSQL"]
    async fn owner_wake_outbox_stays_pending_then_recovers_on_later_pass() {
        use sqlx::postgres::PgPoolOptions;
        let database_url = std::env::var("OWNER_WAKE_TEST_DATABASE_URL")
            .expect("OWNER_WAKE_TEST_DATABASE_URL must name the unique task database");
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&database_url)
            .await
            .expect("connect task-owned isolated PostgreSQL database");
        sqlx::query(
            "CREATE TEMP TABLE workflow_forum_bindings (
                workflow_instance_id UUID PRIMARY KEY,
                binding_state TEXT NOT NULL,
                created_at TIMESTAMPTZ NOT NULL DEFAULT now()
            )",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TEMP TABLE workflow_outbox (
                outbox_id UUID PRIMARY KEY,
                workflow_instance_id UUID NOT NULL,
                outbox_kind TEXT NOT NULL,
                event_key TEXT NOT NULL,
                payload JSONB NOT NULL,
                attempt_count INT NOT NULL DEFAULT 0,
                next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
                delivered_at TIMESTAMPTZ,
                last_error TEXT,
                dead_lettered_at TIMESTAMPTZ,
                created_at TIMESTAMPTZ NOT NULL DEFAULT now()
            )",
        )
        .execute(&pool)
        .await
        .unwrap();

        let capture = Capture::default();
        let app = Router::new()
            .route(
                "/workflow-execution/owner-assistance-wakes",
                post(unavailable_then_ok),
            )
            .route("/oauth/token", post(short_token_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let instance_id = Uuid::new_v4();
        sqlx::query("CREATE TEMP TABLE workflow_instances (workflow_instance_id UUID PRIMARY KEY, execution_class TEXT NOT NULL)")
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO workflow_instances VALUES ($1,'BUSINESS')")
            .bind(instance_id).execute(&pool).await.unwrap();
        let row_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO workflow_outbox
                (outbox_id, workflow_instance_id, outbox_kind, event_key, payload)
             VALUES ($1, $2, 'OWNER_ASSISTANCE_WAKE', 'owner-assistance:isolated-test', $3)",
        )
        .bind(row_id)
        .bind(instance_id)
        .bind(serde_json::json!({"workflowInstanceId": instance_id}))
        .execute(&pool)
        .await
        .unwrap();
        let config = OutboxReconcilerConfig {
            forum: Some(ForumEventConfig {
                auth_base_url: format!("http://{addr}"),
                client_id: "unused-for-forum-auth".to_string(),
                client_secret: "unused-for-forum-auth".to_string(),
                forum_origin: "http://127.0.0.1:9".to_string(),
                audience: "svc-forum".to_string(),
            }),
            poll_interval_ms: 5_000,
            kick: Some(ExecutionKickConfig {
                url: format!("http://{addr}/workflow-execution/kicks"),
                token_source: KickTokenSource::Static("must-not-be-used".to_string()),
            }),
            owner_assistance_wake: Ok(Some(OwnerAssistanceWakeConfig {
                url: format!("http://{addr}/workflow-execution/owner-assistance-wakes"),
                auth_base_url: format!("http://{addr}"),
                client_id: "task-owner-wake-client".to_string(),
                client_secret: "task-owner-wake-secret".to_string(),
                audience: "svc-workflow".to_string(),
            })),
            hr_escalation_wake: Ok(None),
        };
        let forum = ForumClient::new(config);

        assert_eq!(run_once(&pool, &forum).await, 0);
        let failed = sqlx::query(
            "SELECT attempt_count, delivered_at IS NULL AS pending, last_error FROM workflow_outbox WHERE outbox_id = $1",
        )
        .bind(row_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        use sqlx::Row;
        assert_eq!(failed.try_get::<i32, _>("attempt_count").unwrap(), 1);
        assert!(failed.try_get::<bool, _>("pending").unwrap());
        let failure = failed.try_get::<String, _>("last_error").unwrap();
        assert!(failure.contains("503"));
        assert!(!failure.contains("task-owner-wake-secret"));
        assert_eq!(
            capture.auth_calls.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(
            capture.wake_calls.load(std::sync::atomic::Ordering::SeqCst),
            1
        );

        // Existing backoff is two seconds after the first attempt. At that
        // point the one-second synthetic token has crossed its renewal point.
        tokio::time::sleep(Duration::from_millis(2_100)).await;
        assert_eq!(run_once(&pool, &forum).await, 1);
        let delivered = sqlx::query(
            "SELECT attempt_count, delivered_at IS NOT NULL AS delivered, last_error FROM workflow_outbox WHERE outbox_id = $1",
        )
        .bind(row_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(delivered.try_get::<i32, _>("attempt_count").unwrap(), 1);
        assert!(delivered.try_get::<bool, _>("delivered").unwrap());
        assert!(delivered
            .try_get::<Option<String>, _>("last_error")
            .unwrap()
            .is_none());
        assert_eq!(
            capture.auth_calls.load(std::sync::atomic::Ordering::SeqCst),
            2
        );
        assert_eq!(
            capture.wake_calls.load(std::sync::atomic::Ordering::SeqCst),
            2
        );
        server.abort();
        pool.close().await;
    }
    #[test]
    fn owner_attention_forum_projection_preserves_old_and_new_semantics() {
        let workflow = Uuid::new_v4();
        let new_return = forum_text(&serde_json::json!({
            "eventType": "return_policy_reached",
            "workflowInstanceId": workflow,
            "assistanceStatus": "OWNER_PENDING",
        }));
        assert!(new_return.contains("OWNER_PENDING"));
        assert!(new_return.contains("Domain Owner"));

        let historical = forum_text(&serde_json::json!({
            "eventType": "return_policy_reached",
            "workflowInstanceId": workflow,
        }));
        assert!(historical.contains("HUMAN_REQUIRED"));

        let attempts = forum_text(&serde_json::json!({
            "eventType": "owner_attention_requested",
            "workflowInstanceId": workflow,
            "attemptCount": 3,
        }));
        assert!(attempts.contains("OWNER_PENDING"));
    }

    // ── WPBC-L3A T4：KICK JWT（client-credentials）──────────────────────────

    #[test]
    fn kick_credentials_source_prefers_dedicated_then_wake_over_static_token() {
        let admission = [
            Some("http://127.0.0.1:4001".to_string()),
            Some("svc-workflow".to_string()),
            Some("secret".to_string()),
        ];
        let config = OutboxReconcilerConfig::kick_from_parts(
            Some("http://127.0.0.1:8788/workflow-execution/kicks".to_string()),
            Some("legacy-static".to_string()),
            admission,
            [None, None, None],
        )
        .expect("config");
        match config.token_source {
            KickTokenSource::ClientCredentials {
                ref resource,
                ref scope,
                ..
            } => {
                assert_eq!(resource, "scheduler", "kick verifier audience is scheduler");
                assert_eq!(scope, "workflow.execute");
            }
            KickTokenSource::Static(_) => panic!("machine client must take precedence"),
        }

        // 机读凭据不完整 → 回退静态 token（测试/回滚路径）
        let fallback = OutboxReconcilerConfig::kick_from_parts(
            Some("http://127.0.0.1:8788/workflow-execution/kicks".to_string()),
            Some("legacy-static".to_string()),
            [None, None, None],
            [Some("http://127.0.0.1:4001".to_string()), None, None],
        )
        .expect("fallback config");
        match fallback.token_source {
            KickTokenSource::Static(token) => assert_eq!(token, "legacy-static"),
            KickTokenSource::ClientCredentials { .. } => panic!("partial credentials must fall back"),
        }

        // 两者都没有 → 关闭通道
        assert!(OutboxReconcilerConfig::kick_from_parts(
            Some("http://127.0.0.1:8788/workflow-execution/kicks".to_string()),
            None,
            [None, None, None],
            [None, None, None],
        )
        .is_none());
    }

    #[tokio::test]
    async fn kick_jwt_is_minted_cached_and_attribute_provenance() {
        let capture = Capture::default();
        let app = Router::new()
            .route("/oauth/token", post(token_handler))
            .route("/workflow-execution/kicks", post(capture_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let forum = ForumClient::new(OutboxReconcilerConfig {
            forum: None,
            poll_interval_ms: 5_000,
            kick: Some(ExecutionKickConfig {
                url: format!("http://{addr}/workflow-execution/kicks"),
                token_source: KickTokenSource::ClientCredentials {
                    auth_base_url: format!("http://{addr}"),
                    client_id: "svc-workflow".to_string(),
                    client_secret: "machine-secret".to_string(),
                    resource: "svc-workflow".to_string(),
                    scope: "workflow.execute".to_string(),
                },
            }),
            owner_assistance_wake: Ok(None),
            hr_escalation_wake: Ok(None),
        });

        deliver_kick(&forum, &kick_row(serde_json::json!({"n": 1})))
            .await
            .expect("first kick");
        deliver_kick(&forum, &kick_row(serde_json::json!({"n": 2})))
            .await
            .expect("second kick");

        // 两次交付都用铸造出的 JWT，且只向 Auth 铸造一次（缓存生效）
        let authorization = capture.authorization.lock().unwrap().clone();
        assert_eq!(authorization.as_deref(), Some("Bearer fresh-token"));
        let auth_calls = capture
            .auth_calls
            .load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!(auth_calls, 1, "JWT 必须在过期前复用（单次铸造）");
        let auth_body = capture.auth_body.lock().unwrap().clone().unwrap_or_default();
        assert!(
            auth_body.contains("resource=svc-workflow") && auth_body.contains("scope=workflow.execute"),
            "token 请求必须点明 resource=svc-workflow 与 workflow.execute scope: {auth_body}"
        );
        let auth_authorization = capture.auth_authorization.lock().unwrap().clone();
        assert!(
            auth_authorization
                .as_deref()
                .is_some_and(|v| v.starts_with("Basic ")),
            "机读凭据必须以 HTTP Basic 发送"
        );
        server.abort();
    }

    // ── CTR-WTE-003/006: HR_ESCALATION_WAKE delivery ────────────────────────

    fn hr_row(reason: &str) -> outbox::OutboxRow {
        let instance = Uuid::new_v4();
        let visit = Uuid::new_v4();
        let request_id = outbox::hr_escalation_request_id(instance, visit, reason, 1);
        let payload = outbox::build_hr_escalation_wake_payload(
            instance,
            visit,
            None,
            Some("agent-7"),
            reason,
            1,
            chrono::Utc::now(),
        )
        .expect("closed HR payload");
        outbox::OutboxRow {
            outbox_id: Uuid::new_v4(),
            workflow_instance_id: instance,
            outbox_kind: "HR_ESCALATION_WAKE".to_string(),
            event_key: request_id,
            payload,
            attempt_count: 0,
        }
    }

    fn hr_client(addr: &str) -> ForumClient {
        ForumClient::new(OutboxReconcilerConfig {
            forum: None,
            poll_interval_ms: 5_000,
            kick: None,
            owner_assistance_wake: Ok(None),
            hr_escalation_wake: Ok(Some(HrEscalationWakeConfig {
                url: format!("http://{addr}/workflow-execution/hr-escalation-wakes"),
                auth_base_url: format!("http://{addr}"),
                client_id: "hr-wake-client".to_string(),
                client_secret: "hr-wake-secret".to_string(),
                audience: "svc-workflow".to_string(),
            })),
        })
    }

    // Transport tests below supply an already-authorized, active visit.
    async fn deliver_hr_escalation_wake(
        forum: &ForumClient,
        row: &outbox::OutboxRow,
    ) -> Result<(), ChannelFailure> {
        assert!(send_hr_wake_if_current(forum, row, async |_| Ok(true)).await?);
        Ok(())
    }

    #[tokio::test]
    async fn timer_hr_wake_rollback_pauses_pending_rows_and_stale_visit_never_posts() {
        let forum = hr_client("invalid address");
        assert!(!forum.config.hr_wake_enabled_for(false));
        assert!(forum.config.hr_wake_enabled_for(true));
        assert!(hr_dispatch_allowed(true, true).unwrap());
        // Simulate an already-acquired token so this exercises the final
        // pre-POST check in the actual send path without opening a socket.
        forum.owner_wake_tokens.lock().await.insert(
            OwnerWakeTokenKey {
                client_id: "hr-wake-client".into(),
                audience: "svc-workflow".into(),
                scope: "workflow.execute".into(),
            },
            CachedToken {
                token: "synthetic-token".into(),
                expires_at: Instant::now() + Duration::from_secs(60),
            },
        );
        let row = hr_row("AGENT_DISABLED");
        for current in [true, false] {
            let sent = send_hr_wake_if_current(&forum, &row, async |visit| {
                assert_eq!(Some(visit), row.validated_hr_visit());
                hr_dispatch_allowed(false, current)
            })
            .await
            .unwrap();
            assert!(!sent);
        }
        let stale =
            send_hr_wake_if_current(&forum, &row, async |_| hr_dispatch_allowed(true, false))
                .await
                .unwrap_err();
        assert_eq!(hr_failure_code(&stale), "HR_WAKE_STALE_VISIT");
        assert!(!forum.config.hr_wake_enabled_for(false));
    }

    #[test]
    fn timer_hr_wake_requires_exact_coordinates_and_redacts_delivery_failures() {
        for reason in outbox::HR_ESCALATION_REASONS {
            assert!(hr_row(reason).validated_hr_visit().is_some());
        }
        for (field, value) in [
            ("phase", serde_json::json!("NORMAL")),
            ("workflowInstanceId", serde_json::json!(Uuid::new_v4())),
            ("nodeVisitId", serde_json::json!(Uuid::new_v4())),
            ("reason", serde_json::json!("PERIODIC_POLL")),
            ("generation", serde_json::json!(0)),
            ("extra", serde_json::json!("synthetic-secret")),
        ] {
            let mut row = hr_row("SLA_EXHAUSTED");
            row.payload[field] = value;
            assert_eq!(row.validated_hr_visit(), None, "{field}");
        }
        let mut row = hr_row("SLA_EXHAUSTED");
        row.payload["targetAgentId"] = serde_json::json!("Bearer synthetic-token");
        let audit = crate::timer_reconciler::capture_audit(|| {
            audit_hr_wake(&row, "DISPATCHING", None, None)
        });
        assert!(audit.contains(&row.event_key));
        assert!(!audit.contains("synthetic-token"));
        row.event_key = "synthetic-secret".into();
        row.payload["requestId"] = serde_json::json!(row.event_key);
        assert_eq!(row.validated_hr_visit(), None);
        let audit = crate::timer_reconciler::capture_audit(|| {
            audit_hr_wake(
                &row,
                "DEAD_LETTERED",
                Some("HR_WAKE_INVALID_PAYLOAD"),
                Some(1),
            )
        });
        assert!(audit.contains("HR_WAKE_INVALID_PAYLOAD"));
        assert!(audit.contains(&row.outbox_id.to_string()));
        assert!(!audit.contains("synthetic"));
        for failure in [
            ChannelFailure::Permanent("synthetic-secret".into()),
            ChannelFailure::Retryable("Bearer synthetic-token".into()),
        ] {
            assert!(matches!(
                hr_failure_code(&failure),
                "HR_WAKE_REJECTED" | "HR_WAKE_RETRY"
            ));
        }
    }

    async fn hr_ack_capture_handler(
        State(capture): State<Capture>,
        headers: HeaderMap,
        Json(body): Json<serde_json::Value>,
    ) -> Json<serde_json::Value> {
        capture
            .wake_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *capture.authorization.lock().unwrap() = headers
            .get(reqwest::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(ToOwned::to_owned);
        let request_id = body["requestId"].as_str().unwrap_or_default().to_string();
        *capture.body.lock().unwrap() = Some(body);
        Json(serde_json::json!({"ok": true, "requestId": request_id}))
    }

    async fn hr_unauthorized_then_ack_handler(
        State(capture): State<Capture>,
        Json(body): Json<serde_json::Value>,
    ) -> (StatusCode, Json<serde_json::Value>) {
        let attempt = capture
            .wake_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if attempt == 0 {
            (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({"ok": false})),
            )
        } else {
            let request_id = body["requestId"].as_str().unwrap_or_default().to_string();
            (
                StatusCode::OK,
                Json(serde_json::json!({"ok": true, "requestId": request_id})),
            )
        }
    }

    async fn spawn_hr_status_stub(
        status: StatusCode,
        response: serde_json::Value,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new()
            .route(
                "/workflow-execution/hr-escalation-wakes",
                post(move |Json(_): Json<serde_json::Value>| {
                    let response = response.clone();
                    async move { (status, Json(response)) }
                }),
            )
            .route(
                "/oauth/token",
                post(|| async {
                    Json(serde_json::json!({
                        "access_token": "fresh-token",
                        "token_type": "Bearer",
                        "expires_in": 600,
                        "scope": "workflow.execute"
                    }))
                }),
            );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (addr.to_string(), server)
    }

    #[test]
    fn hr_wake_ack_is_exact_and_config_validation_is_closed() {
        let expected = "wfhr-11111111-1111-1111-1111-111111111111-22222222-2222-2222-2222-222222222222-AGENT_NOT_FOUND-1";
        assert!(hr_escalation_ack_matches(
            format!(r#"{{"ok":true,"requestId":"{expected}"}}"#).as_bytes(),
            expected
        ));
        assert!(!hr_escalation_ack_matches(
            format!(r#"{{"ok":true,"requestId":"{expected}","extra":1}}"#).as_bytes(),
            expected
        ));
        assert!(!hr_escalation_ack_matches(
            br#"{"ok":true,"requestId":"wfhr-other"}"#,
            expected
        ));
        assert!(!hr_escalation_ack_matches(
            format!(r#"{{"ok":false,"requestId":"{expected}"}}"#).as_bytes(),
            expected
        ));
        assert!(!hr_escalation_ack_matches(
            br#"{"ok":true}"#,
            expected
        ));
        assert!(!hr_escalation_ack_matches(b"not-json", expected));

        assert!(HrEscalationWakeConfig::from_values(std::array::from_fn(|_| None))
            .unwrap()
            .is_none());
        let complete = [
            Some("http://127.0.0.1:8080/workflow-execution/hr-escalation-wakes".into()),
            Some("http://127.0.0.1:4001".into()),
            Some("hr-client".into()),
            Some("hr-secret".into()),
            Some("svc-workflow".into()),
        ];
        assert!(HrEscalationWakeConfig::from_values(complete)
            .unwrap()
            .is_some());
        // Wrong path, non-loopback host, and partial config fail closed.
        for bad_url in [
            "http://127.0.0.1:8080/workflow-execution/owner-assistance-wakes",
            "http://127.0.0.1:8080/workflow-execution/hr-escalation-wakes?x=1",
            "http://10.0.0.5:8080/workflow-execution/hr-escalation-wakes",
        ] {
            let values = [
                Some(bad_url.into()),
                Some("http://127.0.0.1:4001".into()),
                Some("hr-client".into()),
                Some("hr-secret".into()),
                Some("svc-workflow".into()),
            ];
            assert!(HrEscalationWakeConfig::from_values(values).is_err());
        }
        let partial = [
            Some("http://127.0.0.1:8080/workflow-execution/hr-escalation-wakes".into()),
            None,
            None,
            None,
            None,
        ];
        assert!(HrEscalationWakeConfig::from_values(partial).is_err());
    }

    #[tokio::test]
    async fn hr_wake_uses_dedicated_credentials_and_forwards_closed_payload() {
        let capture = Capture::default();
        let app = Router::new()
            .route(
                "/workflow-execution/hr-escalation-wakes",
                post(hr_ack_capture_handler),
            )
            .route("/oauth/token", post(token_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let row = hr_row("AGENT_NOT_FOUND");
        let payload = row.payload.clone();
        deliver_hr_escalation_wake(&hr_client(&addr.to_string()), &row)
            .await
            .expect("exact ack accepted");
        assert_eq!(
            capture.authorization.lock().unwrap().as_deref(),
            Some("Bearer fresh-token")
        );
        assert_eq!(capture.body.lock().unwrap().as_ref(), Some(&payload));
        assert_eq!(
            capture.auth_authorization.lock().unwrap().as_deref(),
            Some("Basic aHItd2FrZS1jbGllbnQ6aHItd2FrZS1zZWNyZXQ=")
        );
        assert_eq!(
            capture.auth_body.lock().unwrap().as_deref(),
            Some("grant_type=client_credentials&resource=svc-workflow&scope=workflow.execute")
        );
        server.abort();
    }

    #[tokio::test]
    async fn hr_wake_401_invalidates_cached_token_and_retries() {
        let capture = Capture::default();
        let app = Router::new()
            .route(
                "/workflow-execution/hr-escalation-wakes",
                post(hr_unauthorized_then_ack_handler),
            )
            .route("/oauth/token", post(token_handler))
            .with_state(capture.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let forum = hr_client(&addr.to_string());
        let row = hr_row("AGENT_DISABLED");
        let error = deliver_hr_escalation_wake(&forum, &row).await.unwrap_err();
        assert!(matches!(error, ChannelFailure::Retryable(_)));
        assert!(error.message().contains("401"));
        deliver_hr_escalation_wake(&forum, &row)
            .await
            .expect("second attempt with fresh token succeeds");
        assert_eq!(
            capture
                .auth_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            2,
            "401 must invalidate the cached token before the next attempt"
        );
        server.abort();
    }

    #[tokio::test]
    async fn hr_wake_status_classification_is_closed() {
        // Deterministic 4xx other than 401/408/429 stops retry.
        for status in [
            StatusCode::BAD_REQUEST,
            StatusCode::FORBIDDEN,
            StatusCode::NOT_FOUND,
            StatusCode::CONFLICT,
        ] {
            let (addr, server) = spawn_hr_status_stub(status, serde_json::json!({})).await;
            let error = deliver_hr_escalation_wake(&hr_client(&addr), &hr_row("AGENT_NOT_FOUND"))
                .await
                .unwrap_err();
            assert!(
                matches!(error, ChannelFailure::Permanent(_)),
                "status {status} must be permanent: {error:?}"
            );
            server.abort();
        }
        // 401/408/429/5xx and non-exact 200 are retryable.
        for status in [
            StatusCode::UNAUTHORIZED,
            StatusCode::REQUEST_TIMEOUT,
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::SERVICE_UNAVAILABLE,
        ] {
            let (addr, server) = spawn_hr_status_stub(status, serde_json::json!({})).await;
            let error = deliver_hr_escalation_wake(&hr_client(&addr), &hr_row("AGENT_NOT_FOUND"))
                .await
                .unwrap_err();
            assert!(
                matches!(error, ChannelFailure::Retryable(_)),
                "status {status} must be retryable: {error:?}"
            );
            server.abort();
        }
        for response in [
            serde_json::json!({"ok": false, "requestId": "wfhr-other"}),
            serde_json::json!({"ok": true, "requestId": "wfhr-other"}),
            serde_json::json!({"ok": true, "requestId": "wfhr-other", "extra": true}),
        ] {
            let (addr, server) = spawn_hr_status_stub(StatusCode::OK, response).await;
            let error = deliver_hr_escalation_wake(&hr_client(&addr), &hr_row("AGENT_NOT_FOUND"))
                .await
                .unwrap_err();
            assert!(
                matches!(error, ChannelFailure::Retryable(_)),
                "non-exact 200 must be retryable: {error:?}"
            );
            server.abort();
        }
    }
}

#[cfg(test)]
mod owner_followup_tests {
    use super::*;
    use crate::domain::workflow_instance::owner_followup::{
        FollowupCoordinates, FollowupReason, OwnerFollowupRequest,
    };
    use axum::{
        extract::State,
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::post,
        Json, Router,
    };
    use std::net::SocketAddr;
    use std::sync::{Arc, Mutex as StdMutex};

    fn coordinates() -> FollowupCoordinates {
        FollowupCoordinates {
            domain_id: Uuid::new_v4(),
            workflow_instance_id: Uuid::new_v4(),
            node_visit_id: Uuid::new_v4(),
            assistance_case_id: Uuid::new_v4(),
        }
    }

    fn request(reason: FollowupReason) -> OwnerFollowupRequest {
        OwnerFollowupRequest::new(coordinates(), Uuid::new_v4(), 1, reason).unwrap()
    }

    fn followup_config(addr: SocketAddr) -> OutboxReconcilerConfig {
        OutboxReconcilerConfig {
            forum: None,
            kick: Some(ExecutionKickConfig {
                url: format!("http://{addr}/workflow-execution/kicks"),
                token_source: KickTokenSource::Static("legacy-static-token".to_string()),
            }),
            owner_assistance_wake: Ok(Some(OwnerAssistanceWakeConfig {
                url: format!("http://{addr}{OWNER_WAKE_PATH}"),
                auth_base_url: format!("http://{addr}"),
                client_id: "owner-wake-client".to_string(),
                client_secret: "owner-wake-secret".to_string(),
                audience: "svc-workflow".to_string(),
            })),
            hr_escalation_wake: Ok(None),
            poll_interval_ms: 5_000,
        }
    }

    #[derive(Clone, Default)]
    struct Capture {
        followup_calls: Arc<std::sync::atomic::AtomicUsize>,
        auth_calls: Arc<std::sync::atomic::AtomicUsize>,
        wake_calls: Arc<std::sync::atomic::AtomicUsize>,
        redirect_target_calls: Arc<std::sync::atomic::AtomicUsize>,
        bodies: Arc<StdMutex<Vec<Vec<u8>>>>,
        authorization: Arc<StdMutex<Option<String>>>,
        content_type: Arc<StdMutex<Option<String>>>,
        auth_authorization: Arc<StdMutex<Option<String>>>,
        auth_body: Arc<StdMutex<Option<String>>>,
    }

    async fn token_handler(State(capture): State<Capture>) -> Json<serde_json::Value> {
        capture
            .auth_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Json(serde_json::json!({
            "access_token": "fresh-token",
            "token_type": "Bearer",
            "expires_in": 600,
            "scope": "workflow.execute"
        }))
    }

    fn ack_key(body: &serde_json::Value) -> String {
        format!(
            "wfassist-followup-{}-{}-{}",
            body["assistanceCaseId"].as_str().unwrap(),
            body["ownerPrincipalId"].as_str().unwrap(),
            body["round"].as_u64().unwrap()
        )
    }

    async fn followup_ok_handler(
        State(capture): State<Capture>,
        headers: HeaderMap,
        body: axum::body::Bytes,
    ) -> (StatusCode, Json<serde_json::Value>) {
        capture
            .followup_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *capture.authorization.lock().unwrap() = headers
            .get(reqwest::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(ToOwned::to_owned);
        *capture.content_type.lock().unwrap() = headers
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(ToOwned::to_owned);
        capture.bodies.lock().unwrap().push(body.to_vec());
        let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let key = ack_key(&parsed);
        (
            StatusCode::OK,
            Json(serde_json::json!({"ok": true, "requestId": key})),
        )
    }

    async fn auth_capture_handler(
        State(capture): State<Capture>,
        headers: HeaderMap,
        body: String,
    ) -> Json<serde_json::Value> {
        capture
            .auth_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *capture.auth_authorization.lock().unwrap() = headers
            .get(reqwest::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(ToOwned::to_owned);
        *capture.auth_body.lock().unwrap() = Some(body);
        Json(serde_json::json!({
            "access_token": "fresh-token",
            "token_type": "Bearer",
            "expires_in": 600,
            "scope": "workflow.execute"
        }))
    }

    async fn wake_should_not_be_called(State(capture): State<Capture>) -> StatusCode {
        capture
            .wake_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        StatusCode::INTERNAL_SERVER_ERROR
    }

    async fn redirect_to_target() -> axum::response::Redirect {
        axum::response::Redirect::temporary("/redirect-target")
    }

    async fn redirect_target_handler(State(capture): State<Capture>) -> StatusCode {
        capture
            .redirect_target_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        StatusCode::OK
    }

    async fn serve(app: Router) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (addr, server)
    }

    async fn deliver_owner_followup_round(
        forum: &ForumClient,
        request: &OwnerFollowupRequest,
        request_key: &str,
    ) -> Result<(), FollowupAttemptFailure> {
        post_owner_followup_round(forum, request, request_key, None).await
    }

    #[test]
    fn owner_followup_url_derivation_and_default_off_toggle() {
        assert_eq!(
            derive_owner_followup_url(
                "http://127.0.0.1:3000/workflow-execution/owner-assistance-wakes"
            )
            .unwrap(),
            "http://127.0.0.1:3000/workflow-execution/owner-assistance-followups"
        );
        for bad in [
            "http://127.0.0.1:3000/workflow-execution/owner-assistance-followups",
            "http://example.test/workflow-execution/owner-assistance-wakes",
            "https://127.0.0.1:3000/workflow-execution/owner-assistance-wakes",
            "http://127.0.0.1:3000/workflow-execution/owner-assistance-wakes?x=1",
            "http://127.0.0.1:3000/workflow-execution/owner-assistance-wakes#frag",
            "http://user:pass@127.0.0.1:3000/workflow-execution/owner-assistance-wakes",
            "http://127.0.0.1:3000/workflow-execution/kicks",
        ] {
            assert!(derive_owner_followup_url(bad).is_err(), "must reject {bad}");
        }
        // Default-off: absent/false values never enable follow-up; the
        // original Owner wake master/config must also be active.
        assert!(!owner_followup_channel_enabled(None, true));
        assert!(!owner_followup_channel_enabled(Some("0"), true));
        assert!(!owner_followup_channel_enabled(Some("false"), true));
        assert!(!owner_followup_channel_enabled(Some("1"), false));
        assert!(!owner_followup_channel_enabled(Some("true"), false));
        assert!(owner_followup_channel_enabled(Some("1"), true));
        assert!(owner_followup_channel_enabled(Some("true"), true));
        assert!(owner_followup_channel_enabled(Some("TRUE"), true));
    }

    #[test]
    fn owner_followup_scope_rejects_incomplete_or_ambiguous_bindings() {
        let (domain, version, node, owner, scheduler) = (
            Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4(),
        );
        let prefix = format!("technical:{domain}:{version}:{node}:{owner}:{scheduler}");
        let raw = format!("{prefix}:11:1000:2000");
        assert!(!owner_followup_channel_enabled(Some(&raw), true));
        assert_eq!(owner_followup_scope(Some(&raw), false), None);
        let pin = owner_followup_scope(Some(&raw), true).unwrap();
        assert!(matches!(pin, FollowupScope::Technical(_)));
        let at = |ms| chrono::DateTime::from_timestamp_millis(ms).unwrap();
        assert!(!pin.live_for_send(owner, at(999)));
        assert!(pin.live_for_send(owner, at(1000)));
        assert!(!pin.live_for_send(scheduler, at(1001)));
        assert!(!pin.live_for_send(owner, at(2000)));
        for bad in [
            prefix.to_string(),
            raw.replace(&scheduler.to_string(), &owner.to_string()),
            raw.replace(&domain.to_string(), &Uuid::nil().to_string()),
            raw.replace(&version.to_string(), &version.simple().to_string()),
            raw.replace(&node.to_string(), ""),
            format!("{raw}:"),
            format!("{prefix}:11:2000:2000"),
            format!("{prefix}:0:1000:2000"),
            format!("{prefix}:11:-1:2000"),
            format!("{prefix}:9007199254740992:10:20"),
            format!("{prefix}:11:01000:2000"),
            format!("{prefix}:11:1000:253402300800000"),
            format!(" {raw}"),
            format!("{raw}\n"),
        ] {
            assert_eq!(owner_followup_scope(Some(&bad), true), None, "{bad}");
        }
    }

    #[test]
    fn scoped_install_matches_one_pair_or_stays_off() {
        let d = "aaaaaaaa-1111-4444-8555-eeeeeeeeeeee";
        let i = "bbbbbbbb-1111-4444-8555-eeeeeeeeeeee";
        let scoped = format!("instance:{d}:{i}");
        // Rolling back to the legacy flag parser must not expand scope.
        assert!(!owner_followup_channel_enabled(Some(&scoped), true));
        assert_eq!(
            owner_followup_scope(Some(&scoped), true),
            Some(FollowupScope::Instance {
                domain_id: d.parse().unwrap(),
                workflow_instance_id: i.parse().unwrap(),
            })
        );
        assert_eq!(
            owner_followup_scope(Some("true"), true),
            Some(FollowupScope::All)
        );
        assert_eq!(owner_followup_scope(Some(&scoped), false), None);
        assert_eq!(owner_followup_scope(None, true), None);
        for bad in [
            "".to_owned(),
            "false".to_owned(),
            "instance".to_owned(),
            "instance::".to_owned(),
            format!("instance:{d}"),
            format!("instance:{d}:"),
            format!("instance:{}:{i}", Uuid::nil()),
            format!("instance:{d}:{}", Uuid::nil()),
            format!("instance:{}:{i}", d.to_uppercase()),
            format!("instance:{d}:*"),
            format!("{scoped}:{i}"),
            format!("{scoped} "),
            format!("true:{d}:{i}"),
        ] {
            assert_eq!(owner_followup_scope(Some(&bad), true), None, "{bad}");
        }
    }

    #[tokio::test]
    async fn owner_followup_posts_closed_body_to_exact_route_with_owner_auth() {
        let capture = Capture::default();
        let app = Router::new()
            .route("/oauth/token", post(auth_capture_handler))
            .route("/workflow-execution/owner-assistance-followups", post(followup_ok_handler))
            .route(OWNER_WAKE_PATH, post(wake_should_not_be_called))
            .with_state(capture.clone());
        let (addr, server) = serve(app).await;
        let forum = ForumClient::new(followup_config(addr));
        let request = request(FollowupReason::Recheck);
        let key = request.request_key();
        let expected_bytes = request.to_json_bytes().unwrap();

        deliver_owner_followup_round(&forum, &request, &key)
            .await
            .expect("exact 200 closed ack");

        assert_eq!(
            capture
                .followup_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(
            capture.wake_calls.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "initial wake route must remain untouched"
        );
        assert_eq!(
            capture
                .auth_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(
            capture.authorization.lock().unwrap().as_deref(),
            Some("Bearer fresh-token")
        );
        assert_eq!(
            capture.auth_authorization.lock().unwrap().as_deref(),
            Some("Basic b3duZXItd2FrZS1jbGllbnQ6b3duZXItd2FrZS1zZWNyZXQ=")
        );
        assert_eq!(
            capture.auth_body.lock().unwrap().as_deref(),
            Some("grant_type=client_credentials&resource=svc-workflow&scope=workflow.execute")
        );
        assert_eq!(
            capture.bodies.lock().unwrap().as_slice(),
            &[expected_bytes.clone()]
        );
        assert!(
            capture
                .content_type
                .lock()
                .unwrap()
                .as_deref()
                .is_some_and(|value| value.starts_with("application/json"))
        );
        server.abort();
    }

    async fn unauthorized_then_ok(
        State(capture): State<Capture>,
        body: axum::body::Bytes,
    ) -> axum::response::Response {
        let attempt = capture
            .followup_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        capture.bodies.lock().unwrap().push(body.to_vec());
        if attempt == 0 {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let key = ack_key(&parsed);
        (
            StatusCode::OK,
            Json(serde_json::json!({"ok": true, "requestId": key})),
        )
            .into_response()
    }

    #[tokio::test]
    async fn owner_followup_401_invalidates_cache_and_replays_same_bytes() {
        let capture = Capture::default();
        let app = Router::new()
            .route("/oauth/token", post(token_handler))
            .route("/workflow-execution/owner-assistance-followups", post(unauthorized_then_ok))
            .with_state(capture.clone());
        let (addr, server) = serve(app).await;
        let forum = ForumClient::new(followup_config(addr));
        let request = request(FollowupReason::OwnerChanged);
        let key = request.request_key();

        let first = deliver_owner_followup_round(&forum, &request, &key)
            .await
            .unwrap_err();
        assert!(matches!(first, FollowupAttemptFailure::Retryable(message) if message.contains("401")));
        assert_eq!(
            capture
                .auth_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(
            capture
                .followup_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );

        deliver_owner_followup_round(&forum, &request, &key)
            .await
            .expect("second attempt after cache invalidation");
        assert_eq!(
            capture
                .auth_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            2,
            "401 must invalidate the cached Owner token"
        );
        let bodies = capture.bodies.lock().unwrap().clone();
        assert_eq!(bodies.len(), 2);
        assert_eq!(bodies[0], bodies[1], "retry must replay original bytes");
        assert_eq!(bodies[0], request.to_json_bytes().unwrap());
        server.abort();
    }

    #[tokio::test]
    async fn owner_followup_wrong_ack_and_mismatch_stop_or_retry_deterministically() {
        let capture = Capture::default();
        let app = Router::new()
            .route("/oauth/token", post(token_handler))
            .route(
                "/workflow-execution/owner-assistance-followups",
                post(|| async {
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({"ok": true, "requestId": "wrong-key"})),
                    )
                }),
            )
            .with_state(capture.clone());
        let (addr, server) = serve(app).await;
        let forum = ForumClient::new(followup_config(addr));
        let request = request(FollowupReason::Recheck);
        let failure = deliver_owner_followup_round(&forum, &request, &request.request_key())
            .await
            .unwrap_err();
        assert!(matches!(failure, FollowupAttemptFailure::DeterministicStop(_)));
        server.abort();

        // Redirect is never followed and counts as a deterministic mismatch.
        let capture = Capture::default();
        let app = Router::new()
            .route("/oauth/token", post(token_handler))
            .route("/workflow-execution/owner-assistance-followups", post(redirect_to_target))
            .route("/redirect-target", post(redirect_target_handler))
            .with_state(capture.clone());
        let (addr, server) = serve(app).await;
        let forum = ForumClient::new(followup_config(addr));
        let failure = deliver_owner_followup_round(&forum, &request, &request.request_key())
            .await
            .unwrap_err();
        assert!(matches!(failure, FollowupAttemptFailure::DeterministicStop(_)));
        assert_eq!(
            capture
                .redirect_target_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        server.abort();

        for status in [StatusCode::BAD_REQUEST, StatusCode::NOT_FOUND, StatusCode::FORBIDDEN, StatusCode::CONFLICT, StatusCode::UNPROCESSABLE_ENTITY] {
            let capture = Capture::default();
            let app = Router::new()
                .route("/oauth/token", post(token_handler))
                .route(
                    "/workflow-execution/owner-assistance-followups",
                    post(move || async move { status }),
                )
                .with_state(capture.clone());
            let (addr, server) = serve(app).await;
            let forum = ForumClient::new(followup_config(addr));
            let failure = deliver_owner_followup_round(&forum, &request, &request.request_key())
                .await
                .unwrap_err();
            assert!(
                matches!(failure, FollowupAttemptFailure::DeterministicStop(_)),
                "status {status}"
            );
            server.abort();
        }
        for status in [StatusCode::REQUEST_TIMEOUT, StatusCode::TOO_MANY_REQUESTS, StatusCode::SERVICE_UNAVAILABLE] {
            let capture = Capture::default();
            let app = Router::new()
                .route("/oauth/token", post(token_handler))
                .route(
                    "/workflow-execution/owner-assistance-followups",
                    post(move || async move { status }),
                )
                .with_state(capture.clone());
            let (addr, server) = serve(app).await;
            let forum = ForumClient::new(followup_config(addr));
            let failure = deliver_owner_followup_round(&forum, &request, &request.request_key())
                .await
                .unwrap_err();
            assert!(
                matches!(failure, FollowupAttemptFailure::Retryable(_)),
                "status {status}"
            );
            server.abort();
        }
    }

    #[tokio::test]
    async fn owner_followup_missing_config_has_no_credential_fallback() {
        let mut forum = ForumClient::new(followup_config("127.0.0.1:9".parse().unwrap()));
        forum.config.owner_assistance_wake = Ok(None);
        let request = request(FollowupReason::Deadline);
        let failure = deliver_owner_followup_round(&forum, &request, &request.request_key())
            .await
            .unwrap_err();
        assert!(matches!(failure, FollowupAttemptFailure::DeterministicStop(_)));
        assert!(!failure.message().contains("legacy-static-token"));
        assert!(!failure.message().contains("owner-wake-secret"));
    }
}
