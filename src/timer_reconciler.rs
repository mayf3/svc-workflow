//! CTR-WTE-002: bounded durable workflow timer reconciler.
//!
//! The PostgreSQL primary clock (`clock_timestamp()`) is the only due-time
//! authority. Due timers are claimed per `timer_kind` using
//! `FOR UPDATE SKIP LOCKED`, a stable `(next_fire_at, id)` keyset cursor, a
//! per-kind batch quota, and a bounded lease (`1..=30` seconds).
//!
//! Processing a claimed timer is DB-only (short transactions that enqueue a
//! durable `HR_ESCALATION_WAKE` outbox row and settle the timer). No database
//! lock or long transaction is ever held across HTTP I/O; HTTP delivery is
//! owned exclusively by the outbox reconciler in `forum_sync`.
//!
//! External `HR_ESCALATION_WAKE` emission is gated behind
//! `WORKFLOW_TIMER_ESCALATION_ENABLED` (default `false`). When disabled the
//! reconciler is read-only shadow observation and performs zero mutations.

use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::store::postgres::outbox;
use crate::store::postgres::timers::{
    self, TimerKind, TimerRow, TimerState, MAX_TIMER_LEASE_SECONDS,
};

pub const TIMER_ESCALATION_ENABLED_ENV: &str = "WORKFLOW_TIMER_ESCALATION_ENABLED";
pub use crate::store::postgres::timers::MAX_TIMER_LEASE_SECONDS as MAX_LEASE_SECONDS;

/// Parse `WORKFLOW_TIMER_ESCALATION_ENABLED`: default `false`; only explicit
/// truthy values (`1`, `true`, `TRUE`) enable external HR escalation wakes.
pub fn timer_escalation_enabled() -> bool {
    parse_escalation_flag(std::env::var(TIMER_ESCALATION_ENABLED_ENV).ok().as_deref())
}

fn parse_escalation_flag(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true" | "TRUE"))
}

pub fn clamp_lease_seconds(requested: i32) -> i32 {
    requested.clamp(1, MAX_TIMER_LEASE_SECONDS)
}

/// Pure mirror of the lease/attempt claim predicate (CTR-WTE-002).
#[allow(clippy::too_many_arguments)]
pub fn timer_can_claim(
    state: &str,
    attempt_count: i32,
    max_attempts: i32,
    now_epoch_seconds: i64,
    lease_until_epoch_seconds: Option<i64>,
    lease_seconds: i32,
) -> bool {
    state == TimerState::Armed.as_str()
        && attempt_count < max_attempts
        && lease_until_epoch_seconds.map_or(true, |until| until <= now_epoch_seconds)
        && (1..=MAX_TIMER_LEASE_SECONDS).contains(&lease_seconds)
}

/// Pure terminal-state monotonicity check (CTR-WTE-001): FIRED, CANCELLED
/// and EXHAUSTED never return to ARMED (nor move to another state).
pub fn timer_transition_allowed(from: &str, to: &str) -> bool {
    let terminal = matches!(from, "FIRED" | "CANCELLED" | "EXHAUSTED");
    !terminal || from == to
}

#[derive(Debug, Clone)]
pub struct TimerReconcilerConfig {
    pub enabled: bool,
    pub poll_interval_ms: u64,
    /// Maximum rows claimed per batch for each `timer_kind`.
    pub batch_quota_per_kind: i64,
    /// Bound on how many keyset batches are drained per kind per pass.
    pub max_batches_per_kind: usize,
    /// Requested lease seconds; always clamped to `1..=30` before use.
    pub lease_seconds: i32,
    pub worker_id: String,
}

impl TimerReconcilerConfig {
    pub fn from_env() -> Self {
        let poll_interval_ms = std::env::var("WORKFLOW_TIMER_RECONCILER_INTERVAL_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|v| *v >= 250)
            .unwrap_or(5_000);
        let batch_quota_per_kind = std::env::var("WORKFLOW_TIMER_BATCH_QUOTA")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .map(|v| v.clamp(1, 100))
            .unwrap_or(20);
        let max_batches_per_kind = std::env::var("WORKFLOW_TIMER_MAX_BATCHES_PER_KIND")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .map(|v| v.clamp(1, 1_000))
            .unwrap_or(100);
        let lease_seconds = std::env::var("WORKFLOW_TIMER_LEASE_SECONDS")
            .ok()
            .and_then(|v| v.parse::<i32>().ok())
            .map(clamp_lease_seconds)
            .unwrap_or(MAX_TIMER_LEASE_SECONDS);
        Self {
            enabled: timer_escalation_enabled(),
            poll_interval_ms,
            batch_quota_per_kind,
            max_batches_per_kind,
            lease_seconds,
            worker_id: format!("timer-reconciler-{}", Uuid::new_v4()),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ReconcileStats {
    pub claimed: usize,
    pub fired: usize,
    pub cancelled: usize,
    pub exhausted: usize,
    pub failures: usize,
    pub shadow_due: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerContextDecision {
    Emit,
    Cancel,
}

/// Pure CTR-WTE-002 / CTR-WTE-003 context gate: only an active BUSINESS
/// instance whose current non-terminal visit matches the timer may emit.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_timer_context(
    timer_execution_class: &str,
    instance_execution_class: &str,
    cancelled: bool,
    archived: bool,
    current_node_visit_id: Option<Uuid>,
    timer_node_visit_id: Uuid,
    visit_exists: bool,
    node_type: Option<&str>,
    visit_has_assignee: bool,
) -> TimerContextDecision {
    if cancelled
        || archived
        || current_node_visit_id != Some(timer_node_visit_id)
        || !visit_exists
        || !matches!(node_type, Some("TASK" | "NORMAL" | "DRAFT"))
        || !visit_has_assignee
        || timer_execution_class != "BUSINESS"
        || instance_execution_class != "BUSINESS"
    {
        return TimerContextDecision::Cancel;
    }
    TimerContextDecision::Emit
}

#[derive(Debug, sqlx::FromRow)]
struct InstanceContext {
    current_node_visit_id: Option<Uuid>,
    cancelled: bool,
    archived_at: Option<DateTime<Utc>>,
    execution_class: String,
    visit_exists: bool,
    node_type: Option<String>,
    assignee_principal_id: Option<Uuid>,
}

/// Visit eligibility and the need for an HR wake are separate decisions.
/// A normal due timer can fire locally without creating outbox work.
fn timer_settlement<'a>(
    row: &'a TimerRow,
    instance: Option<&InstanceContext>,
) -> Result<(TimerState, Option<&'a str>), sqlx::Error> {
    let Some(context) = instance else {
        return Ok((TimerState::Cancelled, None));
    };
    let decision = evaluate_timer_context(
        &row.execution_class,
        &context.execution_class,
        context.cancelled,
        context.archived_at.is_some(),
        context.current_node_visit_id,
        row.node_visit_id,
        context.visit_exists,
        context.node_type.as_deref(),
        context.assignee_principal_id.is_some(),
    );
    if decision == TimerContextDecision::Cancel {
        return Ok((TimerState::Cancelled, None));
    }
    let kind = TimerKind::parse(&row.timer_kind)
        .ok_or_else(|| sqlx::Error::Protocol("unknown timer kind".into()))?;
    Ok((
        TimerState::Fired,
        kind.escalation_reason(row.escalation_reason.as_deref()),
    ))
}

/// One reconciler pass. Returns bounded per-kind work statistics. Public so
/// integration tests can drive exactly one pass.
pub async fn run_once(pool: &PgPool, config: &TimerReconcilerConfig) -> ReconcileStats {
    let mut stats = ReconcileStats::default();
    if !config.enabled {
        // Shadow observation only: zero mutations, zero external wakes.
        for kind in TimerKind::ALL {
            match sqlx::query_scalar::<_, i64>(
                "SELECT count(*)::bigint
                   FROM workflow_timers
                  WHERE timer_kind = $1
                    AND state = 'ARMED'
                    AND next_fire_at <= clock_timestamp()
                    AND (lease_until IS NULL OR lease_until <= clock_timestamp())",
            )
            .bind(kind.as_str())
            .fetch_one(pool)
            .await
            {
                Ok(count) => {
                    stats.shadow_due += count.max(0) as usize;
                    if count > 0 {
                        tracing::info!(
                            timer_kind = kind.as_str(),
                            due = count,
                            "timer reconciler shadow observation (WORKFLOW_TIMER_ESCALATION_ENABLED=false; no wake emitted)"
                        );
                    }
                }
                Err(_) => {
                    stats.failures += 1;
                    tracing::warn!(
                        timer_kind = kind.as_str(),
                        "timer shadow due-count query failed"
                    );
                }
            }
        }
        return stats;
    }

    for kind in TimerKind::ALL {
        drain_kind(pool, kind, config, &mut stats).await;
    }
    stats
}

async fn drain_kind(
    pool: &PgPool,
    kind: TimerKind,
    config: &TimerReconcilerConfig,
    stats: &mut ReconcileStats,
) {
    let lease_seconds = clamp_lease_seconds(config.lease_seconds);
    let quota = config.batch_quota_per_kind.clamp(1, 100);
    let mut cursor: Option<(DateTime<Utc>, Uuid)> = None;
    for _ in 0..config.max_batches_per_kind {
        let rows = match timers::claim_due_timers(
            pool,
            kind,
            quota,
            lease_seconds,
            &config.worker_id,
            cursor,
        )
        .await
        {
            Ok(rows) => rows,
            Err(_) => {
                // One kind's claim failure never blocks the other kinds.
                stats.failures += 1;
                tracing::warn!(timer_kind = kind.as_str(), "timer claim batch failed");
                return;
            }
        };
        if rows.is_empty() {
            return;
        }
        let full_batch = rows.len() as i64 >= quota;
        if let Some(last) = rows.last() {
            cursor = Some((last.next_fire_at, last.id));
        }
        for row in rows {
            stats.claimed += 1;
            process_claimed_row(pool, &row, config, stats).await;
        }
        if !full_batch {
            return;
        }
    }
}

async fn process_claimed_row(
    pool: &PgPool,
    row: &TimerRow,
    config: &TimerReconcilerConfig,
    stats: &mut ReconcileStats,
) {
    if row.state == TimerState::Exhausted.as_str() {
        stats.exhausted += 1;
        return;
    }
    match process_claimed_transaction(pool, row, config, stats).await {
        Ok(()) => {}
        Err(_) => {
            stats.failures += 1;
            tracing::warn!(timer_id = %row.id, "timer processing failed; recording bounded failure");
            match timers::fail_claimed_timer(pool, row.id, &config.worker_id, "PROCESSING_ERROR")
                .await
            {
                Ok(true) if row.attempt_count >= row.max_attempts => stats.exhausted += 1,
                Ok(_) => {}
                Err(_) => {
                    tracing::warn!(timer_id = %row.id, "timer failure settlement failed; lease expiry recovers")
                }
            }
        }
    }
}

async fn process_claimed_transaction(
    pool: &PgPool,
    row: &TimerRow,
    config: &TimerReconcilerConfig,
    stats: &mut ReconcileStats,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;

    // Lock order matches the business write paths: instance row first, then
    // the timer row. This avoids deadlock with transition/cancel/unrunnable.
    let instance: Option<InstanceContext> = sqlx::query_as(
        "SELECT wi.current_node_visit_id, wi.cancelled, wi.archived_at,
                wi.execution_class::text AS execution_class,
                COALESCE(nv.node_visit_id IS NOT NULL, FALSE) AS visit_exists,
                nd.node_type::text AS node_type,
                nv.assignee_principal_id
           FROM workflow_instances wi
           LEFT JOIN workflow_node_visits nv
                  ON nv.node_visit_id = wi.current_node_visit_id
                 AND nv.workflow_instance_id = wi.workflow_instance_id
           LEFT JOIN workflow_node_definitions nd ON nd.node_id = nv.node_id
                 AND nd.definition_version_id = wi.definition_version_id
          WHERE wi.workflow_instance_id = $1
          FOR UPDATE OF wi",
    )
    .bind(row.workflow_instance_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(locked) = timers::lock_claimed_timer(&mut tx, row.id, &config.worker_id).await? else {
        tx.rollback().await?;
        return Ok(());
    };
    if locked.row.state != TimerState::Armed.as_str() || !locked.lease_valid {
        tx.commit().await?;
        return Ok(());
    }
    let locked_row = locked.row;

    let (state, reason) = timer_settlement(&locked_row, instance.as_ref())?;
    if state == TimerState::Fired
        && matches!(
            TimerKind::parse(&locked_row.timer_kind),
            Some(TimerKind::StepSla | TimerKind::HrEscalationSla)
        )
    {
        let sla_reason = reason.unwrap_or("SLA_EXHAUSTED");
        let _ = crate::store::postgres::human_inbox::escalate_expired_visit_in_place_on_tx(
            &mut tx,
            &locked_row,
            sla_reason,
        )
        .await?;
    }
    let inserted = if let Some(reason) = reason {
        outbox::queue_hr_escalation_wake(
            &mut tx,
            locked_row.workflow_instance_id,
            locked_row.node_visit_id,
            locked_row.owner_principal_id,
            locked_row.target_agent_id.as_deref(),
            reason,
            locked_row.generation,
            locked_row
                .hard_deadline_at
                .unwrap_or(locked_row.next_fire_at),
            config.enabled,
        )
        .await?
    } else {
        false
    };
    let completed =
        timers::complete_claimed_timer(&mut tx, locked_row.id, &config.worker_id, state).await?;
    if !completed {
        tx.rollback().await?;
        return Ok(());
    }
    tx.commit().await?;
    if state == TimerState::Cancelled {
        stats.cancelled += 1;
    } else {
        stats.fired += 1;
    }
    locked_row.audit(state, inserted);
    Ok(())
}

/// Always observe timers. Enablement loads the paired outbox configuration
/// on service startup. A rollback also takes effect before the next pass.
pub async fn run_loop(pool: PgPool, config: TimerReconcilerConfig) {
    tracing::info!(
        escalation_enabled = config.enabled,
        interval_ms = config.poll_interval_ms,
        batch_quota_per_kind = config.batch_quota_per_kind,
        max_batches_per_kind = config.max_batches_per_kind,
        lease_seconds = clamp_lease_seconds(config.lease_seconds),
        "timer reconciler loop started"
    );
    let interval = Duration::from_millis(config.poll_interval_ms.max(250));
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        let pass_pool = pool.clone();
        let mut pass_config = config.clone();
        pass_config.enabled &= timer_escalation_enabled();
        match tokio::task::spawn(async move { run_once(&pass_pool, &pass_config).await }).await {
            Ok(stats) => {
                if stats.claimed > 0 || stats.shadow_due > 0 {
                    tracing::info!(?stats, "timer reconciler pass completed");
                }
            }
            Err(_) => {
                tracing::error!("timer reconciler pass panicked — contained; the loop continues");
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn capture_audit(emit: impl FnOnce()) -> String {
    use std::sync::{Arc, Mutex};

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

    let buffer = Buffer::default();
    let writer = buffer.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_max_level(tracing::Level::DEBUG)
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, emit);
    let bytes = buffer.0.lock().unwrap().clone();
    String::from_utf8(bytes).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_timer_states_never_return_to_armed() {
        for terminal in ["FIRED", "CANCELLED", "EXHAUSTED"] {
            assert!(!timer_transition_allowed(terminal, "ARMED"));
            for other in ["FIRED", "CANCELLED", "EXHAUSTED"] {
                if other == terminal {
                    assert!(timer_transition_allowed(terminal, other));
                } else {
                    assert!(!timer_transition_allowed(terminal, other));
                }
            }
            assert!(timer_transition_allowed(terminal, terminal));
        }
        assert!(timer_transition_allowed("ARMED", "FIRED"));
        assert!(timer_transition_allowed("ARMED", "CANCELLED"));
        assert!(timer_transition_allowed("ARMED", "EXHAUSTED"));
        assert!(timer_transition_allowed("ARMED", "ARMED"));
    }

    #[test]
    fn claim_requires_armed_unleased_attempt_budget_and_bounded_lease() {
        assert!(timer_can_claim("ARMED", 0, 3, 100, None, 30));
        assert!(timer_can_claim("ARMED", 2, 3, 100, Some(100), 1));
        // Active lease is exclusive.
        assert!(!timer_can_claim("ARMED", 0, 3, 100, Some(101), 30));
        // Attempt budget exhausted.
        assert!(!timer_can_claim("ARMED", 3, 3, 100, None, 30));
        // Terminal states are never claimable.
        for terminal in ["FIRED", "CANCELLED", "EXHAUSTED"] {
            assert!(!timer_can_claim(terminal, 0, 3, 100, None, 30));
        }
        // Lease must be in 1..=30 seconds.
        assert!(!timer_can_claim("ARMED", 0, 3, 100, None, 0));
        assert!(!timer_can_claim("ARMED", 0, 3, 100, None, 31));
        assert_eq!(clamp_lease_seconds(0), 1);
        assert_eq!(clamp_lease_seconds(30), 30);
        assert_eq!(clamp_lease_seconds(31), 30);
        assert_eq!(clamp_lease_seconds(600), MAX_LEASE_SECONDS);
    }

    #[test]
    fn context_gate_requires_business_active_current_visit() {
        let visit = Uuid::new_v4();
        assert_eq!(
            evaluate_timer_context(
                "BUSINESS",
                "BUSINESS",
                false,
                false,
                Some(visit),
                visit,
                true,
                Some("TASK"),
                true,
            ),
            TimerContextDecision::Emit
        );
        // Non-business timer or instance never emits.
        assert_eq!(
            evaluate_timer_context(
                "NON_BUSINESS_TEST",
                "BUSINESS",
                false,
                false,
                Some(visit),
                visit,
                true,
                Some("TASK"),
                true,
            ),
            TimerContextDecision::Cancel
        );
        assert_eq!(
            evaluate_timer_context(
                "BUSINESS",
                "NON_BUSINESS_TEST",
                false,
                false,
                Some(visit),
                visit,
                true,
                Some("TASK"),
                true,
            ),
            TimerContextDecision::Cancel
        );
        // Cancelled/archived/terminal/stale visit never emits.
        for (cancelled, archived, current, exists, node_type, assigned) in [
            (true, false, Some(visit), true, Some("TASK"), true),
            (false, true, Some(visit), true, Some("TASK"), true),
            (false, false, None, true, Some("TASK"), true),
            (false, false, Some(Uuid::new_v4()), true, Some("TASK"), true),
            (false, false, Some(visit), false, None, false),
            (false, false, Some(visit), true, Some("TERMINAL"), false),
            (false, false, Some(visit), true, Some("TASK"), false),
        ] {
            assert_eq!(
                evaluate_timer_context(
                    "BUSINESS", "BUSINESS", cancelled, archived, current, visit, exists, node_type,
                    assigned,
                ),
                TimerContextDecision::Cancel
            );
        }
    }

    fn active_timer() -> (TimerRow, InstanceContext) {
        let visit = Uuid::new_v4();
        let now = Utc::now();
        let timer = TimerRow {
            id: Uuid::new_v4(),
            timer_kind: TimerKind::PeriodicCheck.as_str().into(),
            target_key: "secret-target-key".into(),
            workflow_instance_id: Uuid::new_v4(),
            node_visit_id: visit,
            owner_principal_id: None,
            target_agent_id: Some("Bearer secret-token".into()),
            execution_class: "BUSINESS".into(),
            state: "ARMED".into(),
            next_fire_at: now,
            hard_deadline_at: None,
            lease_until: None,
            lease_owner: Some("secret-lease".into()),
            attempt_count: 1,
            max_attempts: 3,
            last_error_code: Some("secret-error".into()),
            escalation_reason: None,
            generation: 1,
            created_at: now,
            updated_at: now,
        };
        let instance = InstanceContext {
            current_node_visit_id: Some(visit),
            cancelled: false,
            archived_at: None,
            execution_class: "BUSINESS".into(),
            visit_exists: true,
            node_type: Some("TASK".into()),
            assignee_principal_id: Some(Uuid::new_v4()),
        };
        (timer, instance)
    }

    #[test]
    fn active_normal_execution_fires_local_timers_with_zero_hr_wakes() {
        let (mut timer, mut instance) = active_timer();
        for kind in [
            TimerKind::PeriodicCheck,
            TimerKind::WaitingResume,
            TimerKind::OwnerFollowupDeadline,
        ] {
            timer.timer_kind = kind.as_str().into();
            assert_eq!(
                timer_settlement(&timer, Some(&instance)).unwrap(),
                (TimerState::Fired, None)
            );
        }
        for kind in [TimerKind::StepSla, TimerKind::HrEscalationSla] {
            timer.timer_kind = kind.as_str().into();
            assert_eq!(
                timer_settlement(&timer, Some(&instance)).unwrap(),
                (TimerState::Fired, Some("SLA_EXHAUSTED"))
            );
        }
        timer.escalation_reason = Some("AGENT_DISABLED".into());
        assert_eq!(
            timer_settlement(&timer, Some(&instance)).unwrap(),
            (TimerState::Fired, Some("AGENT_DISABLED"))
        );
        instance.node_type = Some("TERMINAL".into());
        assert_eq!(
            timer_settlement(&timer, Some(&instance)).unwrap(),
            (TimerState::Cancelled, None)
        );
        instance.node_type = Some("TASK".into());
        instance.current_node_visit_id = Some(Uuid::new_v4());
        assert_eq!(
            timer_settlement(&timer, Some(&instance)).unwrap(),
            (TimerState::Cancelled, None)
        );
    }

    #[test]
    fn timer_audit_never_formats_private_row_fields() {
        let (mut row, _) = active_timer();
        row.escalation_reason = Some("secret-reason".into());
        let audit = capture_audit(|| {
            for state in [
                TimerState::Fired,
                TimerState::Cancelled,
                TimerState::Exhausted,
            ] {
                row.audit(state, false);
            }
        });
        for expected in [
            "timer_fired",
            "timer_cancelled",
            "timer_exhausted",
            "attempt_count=1",
            "wake_enqueued=false",
            &row.id.to_string(),
            &row.workflow_instance_id.to_string(),
            &row.node_visit_id.to_string(),
        ] {
            assert!(audit.contains(expected), "missing {expected}");
        }
        assert!(!audit.contains("secret"));
    }

    #[test]
    fn timer_rollout_selects_shadow_then_claim_then_shadow_again() {
        // Exercise the real pass on a closed pool. Each attempted operation
        // fails immediately, so no PG connection or process env race is needed.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let pool = runtime.block_on(async {
            let pool = sqlx::postgres::PgPoolOptions::new()
                .connect_lazy_with(sqlx::postgres::PgConnectOptions::new());
            pool.close().await;
            pool
        });
        let mut config = TimerReconcilerConfig::from_env();
        for (flag, active) in [(None, false), (Some("true"), true), (Some("false"), false)] {
            config.enabled = parse_escalation_flag(flag);
            let audit = capture_audit(|| {
                let stats = runtime.block_on(run_once(&pool, &config));
                assert_eq!(stats.failures, TimerKind::ALL.len());
                assert_eq!(stats.claimed, 0);
            });
            assert_eq!(audit.contains("timer claim batch failed"), active);
            assert_eq!(
                audit.contains("timer shadow due-count query failed"),
                !active
            );
        }
    }

    #[test]
    fn timer_flag_is_default_off_and_only_explicit_values_enable_dispatch() {
        for value in [
            None,
            Some(""),
            Some("0"),
            Some("FALSE"),
            Some(" true"),
            Some("yes"),
        ] {
            assert!(!parse_escalation_flag(value));
        }
        for value in ["true", "TRUE", "1"] {
            assert!(parse_escalation_flag(Some(value)));
        }
    }
}
