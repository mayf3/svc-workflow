//! WPBC-T7：Lean 4 `T7_escalation_permit_iff_oracle` 的服务端权威裁判兜底。
//!
//! 双端硬锁的服务端半边：任何绕过 broker 直调
//! `POST /internal/v1/assistance-cases/{id}/escalate-to-human` 的无证升级，
//! 在写 `workflow_assistance_cases` / 发 `OWNER_ASSISTANCE_WAKE` 之前，
//! 都必须通过原生二进制 `certified_preflight check-escalate`
//! （`T7_ORACLE_BIN` 环境注入；禁止硬编码易漂移临时路径）的裁决：
//!   - exit 0  → Allow（轮次耗尽或不可逆外部节点，放行）；
//!   - exit 2  → Locked（t3_escalation_locked，确定性 422 拒绝，零写入）；
//!   - 其他/超时 → Unavailable（结构化告警 + fail-safe 放行，绝不吞掉
//!     真实外发节点的安全门；由审计日志留痕）。
//!
//! 节点上下文来源（只读）：assistance case 的 node_visit → node_key，
//! rounds = 该节点上的 visit_number（内部轮次）。

use std::time::Duration;

use serde::Deserialize;
use sqlx::PgPool;

const ENV_BIN: &str = "T7_ORACLE_BIN";
const ENV_K_MAX: &str = "T7_K_MAX";
const ENV_TIMEOUT_MS: &str = "T7_ORACLE_TIMEOUT_MS";
const DEFAULT_K_MAX: i32 = 5;
const DEFAULT_TIMEOUT_MS: u64 = 500;

/// 运行期裁判配置（进程级静态；env 在部署 .env / plist 注入）。
#[derive(Debug, Clone)]
pub struct T7OracleConfig {
    pub bin: String,
    pub k_max: i32,
    pub timeout_ms: u64,
}

impl T7OracleConfig {
    /// 未配置 → None（服务端兜底关闭，仅告警；部署必须注入）。
    pub fn from_env() -> Option<Self> {
        let bin = std::env::var(ENV_BIN).ok()?;
        if bin.trim().is_empty() {
            return None;
        }
        Some(Self {
            bin,
            k_max: std::env::var(ENV_K_MAX)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(DEFAULT_K_MAX),
            timeout_ms: std::env::var(ENV_TIMEOUT_MS)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(DEFAULT_TIMEOUT_MS),
        })
    }
}

/// 裁判结论：Locked = T7 拒绝（确定性 422）；Allow = 放行；Unavailable = 裁判异常。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum T7Verdict {
    Allow { effect: String },
    Locked { effect: String, rounds: i32, k_max: i32 },
    Unavailable(String),
}

#[derive(Debug, Deserialize)]
struct OracleOutput {
    allowed: bool,
    #[serde(default)]
    effect: String,
    #[serde(default)]
    rounds: Option<String>,
    #[serde(default)]
    k_max: Option<String>,
    #[serde(default)]
    code: Option<String>,
}

/// 调用原生裁判（真实进程，带确定性超时；零规则手抄——规则全在
/// Lean 4 `classifyNodeEffect` + `checkEscalationPermit` 证明体内）。
pub async fn check_escalate(cfg: &T7OracleConfig, node_key: &str, rounds: i32) -> T7Verdict {
    use tokio::process::Command;
    let started = std::time::Instant::now();
    let output = tokio::time::timeout(
        Duration::from_millis(cfg.timeout_ms),
        Command::new(&cfg.bin)
            .args([
                "check-escalate",
                "--node-key",
                node_key,
                "--rounds",
                &rounds.to_string(),
                "--kmax",
                &cfg.k_max.to_string(),
            ])
            .output(),
    )
    .await;
    match output {
        Err(_) => T7Verdict::Unavailable(format!(
            "oracle timed out after {}ms",
            cfg.timeout_ms
        )),
        Ok(Err(e)) => T7Verdict::Unavailable(format!("oracle spawn failed: {e}")),
        Ok(Ok(out)) => {
            let parsed: Option<OracleOutput> = serde_json::from_slice(&out.stdout).ok();
            match (out.status.code(), parsed) {
                (Some(0), Some(p)) if p.allowed => T7Verdict::Allow { effect: p.effect },
                (Some(2), Some(p)) => T7Verdict::Locked {
                    effect: p.effect,
                    rounds: p.rounds.and_then(|s| s.parse().ok()).unwrap_or(rounds),
                    k_max: p.k_max.and_then(|s| s.parse().ok()).unwrap_or(cfg.k_max),
                },
                (code, _) => T7Verdict::Unavailable(format!(
                    "oracle exited {code:?} after {}ms with unexpected output",
                    started.elapsed().as_millis()
                )),
            }
        }
    }
}

/// 案例 → (node_key, rounds) 只读上下文（rounds = 该节点上的 visit_number）。
/// 查询失败/缺失由调用方按 fail-safe（放行 + 告警）处理。
pub async fn node_context_for_case(
    pool: &sqlx::PgPool,
    case_id: uuid::Uuid,
) -> Result<Option<(String, i32)>, sqlx::Error> {
    sqlx::query_as(
        r#"SELECT n.node_key::text, v.visit_number
           FROM workflow_assistance_cases c
           JOIN workflow_node_visits v ON v.node_visit_id = c.node_visit_id
           JOIN workflow_node_definitions n ON n.node_id = v.node_id
           WHERE c.assistance_case_id = $1"#,
    )
    .bind(case_id)
    .fetch_optional(pool)
    .await
}

/// 启动自检：T7_ORACLE_BIN 必须存在且可执行（存在性/可执行位），
/// 否则记录告警（部署漂移探测；不改变运行行为）。
pub fn startup_self_check() {
    match std::env::var(ENV_BIN) {
        Ok(bin) if !bin.trim().is_empty() => {
            #[cfg(unix)]
            let ok = std::fs::metadata(&bin)
                .map(|m| {
                    use std::os::unix::fs::PermissionsExt;
                    !m.is_dir() && m.permissions().mode() & 0o111 != 0
                })
                .unwrap_or(false);
            #[cfg(not(unix))]
            let ok = std::fs::metadata(&bin).map(|m| !m.is_dir()).unwrap_or(false);
            if ok {
                tracing::info!(bin = %bin, "T7 oracle binary self-check passed");
            } else {
                tracing::warn!(bin = %bin, "T7 oracle binary missing or not executable — server-side T7 guard will run in degraded fail-safe mode");
            }
        }
        _ => tracing::warn!("T7_ORACLE_BIN not configured — server-side T7 oracle guard disabled (escalations will not be T7-checked)"),
    }
}

