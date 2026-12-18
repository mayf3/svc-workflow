//! CTR-WTE-001/002: durable workflow timer store primitives.
//!
//! Registration is idempotent on `UNIQUE (timer_kind, target_key)`; duplicate
//! registrations never touch the existing row (so a restart or repeated
//! request can never extend `hard_deadline_at` or re-arm a terminal timer).
//! Claims use the PostgreSQL primary clock `clock_timestamp()`, stable
//! `(next_fire_at, id)` keyset pagination, `FOR UPDATE SKIP LOCKED`, and a
//! bounded lease (clamped to 1..=30 seconds).

use chrono::{DateTime, Utc};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub const MAX_TIMER_LEASE_SECONDS: i32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerKind {
    StepSla,
    WaitingResume,
    OwnerFollowupDeadline,
    HrEscalationSla,
    PeriodicCheck,
}

impl TimerKind {
    pub const ALL: [TimerKind; 5] = [
        TimerKind::StepSla,
        TimerKind::WaitingResume,
        TimerKind::OwnerFollowupDeadline,
        TimerKind::HrEscalationSla,
        TimerKind::PeriodicCheck,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::StepSla => "STEP_SLA",
            Self::WaitingResume => "WAITING_RESUME",
            Self::OwnerFollowupDeadline => "OWNER_FOLLOWUP_DEADLINE",
            Self::HrEscalationSla => "HR_ESCALATION_SLA",
            Self::PeriodicCheck => "PERIODIC_CHECK",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "STEP_SLA" => Some(Self::StepSla),
            "WAITING_RESUME" => Some(Self::WaitingResume),
            "OWNER_FOLLOWUP_DEADLINE" => Some(Self::OwnerFollowupDeadline),
            "HR_ESCALATION_SLA" => Some(Self::HrEscalationSla),
            "PERIODIC_CHECK" => Some(Self::PeriodicCheck),
            _ => None,
        }
    }

    /// Only an SLA timer reaching its deadline is itself evidence of an
    /// exception. A routine check, resume or Owner follow-up must never
    /// manufacture a governance escalation or a missing Owner.
    pub fn escalation_reason(self, explicit: Option<&str>) -> Option<&str> {
        match explicit {
            Some(reason) => super::outbox::is_valid_hr_escalation_reason(reason).then_some(reason),
            None if matches!(self, Self::StepSla | Self::HrEscalationSla) => Some("SLA_EXHAUSTED"),
            None => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerState {
    Armed,
    Fired,
    Cancelled,
    Exhausted,
}

impl TimerState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Armed => "ARMED",
            Self::Fired => "FIRED",
            Self::Cancelled => "CANCELLED",
            Self::Exhausted => "EXHAUSTED",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ARMED" => Some(Self::Armed),
            "FIRED" => Some(Self::Fired),
            "CANCELLED" => Some(Self::Cancelled),
            "EXHAUSTED" => Some(Self::Exhausted),
            _ => None,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Fired | Self::Cancelled | Self::Exhausted)
    }
}

/// One `workflow_timers` row.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TimerRow {
    pub id: Uuid,
    pub timer_kind: String,
    pub target_key: String,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub owner_principal_id: Option<Uuid>,
    pub target_agent_id: Option<String>,
    pub execution_class: String,
    pub state: String,
    pub next_fire_at: DateTime<Utc>,
    pub hard_deadline_at: Option<DateTime<Utc>>,
    pub lease_until: Option<DateTime<Utc>>,
    pub lease_owner: Option<String>,
    pub attempt_count: i32,
    pub max_attempts: i32,
    pub last_error_code: Option<String>,
    pub escalation_reason: Option<String>,
    pub generation: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Deliberately excludes target keys, agents, lease owners, payloads and
/// free-form storage errors. Registration and direct cancellation run in
/// caller-owned transactions, so identify those writes as pending commit.
#[derive(sqlx::FromRow)]
struct TimerAudit {
    id: Uuid,
    timer_kind: String,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    attempt_count: i32,
    generation: i32,
}

impl TimerAudit {
    fn emit(
        &self,
        state: TimerState,
        wake_enqueued: bool,
        stage: &'static str,
        reason: Option<&str>,
    ) {
        let event = match state {
            TimerState::Armed => "timer_registered",
            TimerState::Cancelled => "timer_cancelled",
            TimerState::Fired => "timer_fired",
            TimerState::Exhausted => "timer_exhausted",
        };
        let request_id = reason.map(|reason| {
            super::outbox::hr_escalation_request_id(
                self.workflow_instance_id,
                self.node_visit_id,
                reason,
                self.generation,
            )
        });
        tracing::info!(
            event,
            reason,
            hr_escalation_request_id = request_id.as_deref(),
            timer_id = %self.id,
            timer_kind = TimerKind::parse(&self.timer_kind).map_or("UNKNOWN", TimerKind::as_str),
            workflow_instance_id = %self.workflow_instance_id,
            node_visit_id = %self.node_visit_id,
            state = state.as_str(),
            generation = self.generation,
            attempt_count = self.attempt_count,
            wake_enqueued,
            stage,
            "workflow timer audit"
        );
    }
}

impl TimerRow {
    pub(crate) fn audit(&self, state: TimerState, wake_enqueued: bool) {
        let reason = TimerKind::parse(&self.timer_kind)
            .filter(|_| state == TimerState::Fired)
            .and_then(|kind| kind.escalation_reason(self.escalation_reason.as_deref()));
        TimerAudit {
            id: self.id,
            timer_kind: self.timer_kind.clone(),
            workflow_instance_id: self.workflow_instance_id,
            node_visit_id: self.node_visit_id,
            attempt_count: self.attempt_count,
            generation: self.generation,
        }
        .emit(state, wake_enqueued, "committed", reason);
    }
}

/// Registration input for `register_timer`.
#[derive(Debug, Clone)]
pub struct TimerRegistration {
    pub timer_kind: TimerKind,
    pub target_key: String,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub owner_principal_id: Option<Uuid>,
    pub target_agent_id: Option<String>,
    pub execution_class: String,
    pub next_fire_at: DateTime<Utc>,
    pub hard_deadline_at: Option<DateTime<Utc>>,
    pub max_attempts: i32,
    pub escalation_reason: Option<String>,
    pub generation: i32,
}

/// Register one timer in the caller's business transaction. Duplicate
/// `(timer_kind, target_key)` is a no-op that preserves the existing row
/// (including `hard_deadline_at` and any terminal state). Returns true only
/// when a new ARMED timer was created.
pub async fn register_timer(
    tx: &mut Transaction<'_, Postgres>,
    registration: &TimerRegistration,
) -> Result<bool, sqlx::Error> {
    if registration.target_key.is_empty() || registration.target_key.len() > 512 {
        return Err(sqlx::Error::Protocol(
            "timer target_key must be 1-512 bytes".to_string(),
        ));
    }
    if registration.max_attempts < 1 || registration.generation < 1 {
        return Err(sqlx::Error::Protocol(
            "timer max_attempts and generation must be >= 1".to_string(),
        ));
    }
    if registration.execution_class != "BUSINESS"
        && registration.execution_class != "NON_BUSINESS_TEST"
    {
        return Err(sqlx::Error::Protocol(
            "timer execution_class is not a closed value".to_string(),
        ));
    }
    if let Some(reason) = registration.escalation_reason.as_deref() {
        if !super::outbox::is_valid_hr_escalation_reason(reason) {
            return Err(sqlx::Error::Protocol(
                "timer escalation_reason is outside the closed reason set".to_string(),
            ));
        }
    }
    let audit = sqlx::query_as::<_, TimerAudit>(
        "INSERT INTO workflow_timers
             (id, timer_kind, target_key, workflow_instance_id, node_visit_id,
              owner_principal_id, target_agent_id, execution_class, state,
              next_fire_at, hard_deadline_at, max_attempts, escalation_reason,
              generation)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'ARMED', $9, $10, $11, $12, $13)
         ON CONFLICT (timer_kind, target_key) DO NOTHING
         RETURNING id, timer_kind, workflow_instance_id, node_visit_id, attempt_count, generation",
    )
    .bind(Uuid::new_v4())
    .bind(registration.timer_kind.as_str())
    .bind(&registration.target_key)
    .bind(registration.workflow_instance_id)
    .bind(registration.node_visit_id)
    .bind(registration.owner_principal_id)
    .bind(registration.target_agent_id.as_deref())
    .bind(&registration.execution_class)
    .bind(registration.next_fire_at)
    .bind(registration.hard_deadline_at)
    .bind(registration.max_attempts)
    .bind(registration.escalation_reason.as_deref())
    .bind(registration.generation)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(row) = &audit {
        row.emit(TimerState::Armed, false, "pending_commit", None);
    }
    Ok(audit.is_some())
}

/// Cancel one still-ARMED timer by unique identity. Returns whether a row
/// transitioned to CANCELLED.
pub async fn cancel_timer_by_key(
    tx: &mut Transaction<'_, Postgres>,
    timer_kind: TimerKind,
    target_key: &str,
) -> Result<bool, sqlx::Error> {
    let audit = sqlx::query_as::<_, TimerAudit>(
        "UPDATE workflow_timers
            SET state = 'CANCELLED', lease_owner = NULL, lease_until = NULL,
                updated_at = clock_timestamp()
          WHERE timer_kind = $1 AND target_key = $2 AND state = 'ARMED'
         RETURNING id, timer_kind, workflow_instance_id, node_visit_id, attempt_count, generation",
    )
    .bind(timer_kind.as_str())
    .bind(target_key)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(row) = &audit {
        row.emit(TimerState::Cancelled, false, "pending_commit", None);
    }
    Ok(audit.is_some())
}

/// Cancel every still-ARMED timer bound to one visit in the caller's
/// transaction (CTR-WTE-001 / CTR-WTE-004). Terminal states are preserved.
pub async fn cancel_visit_timers(
    tx: &mut Transaction<'_, Postgres>,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let audit = sqlx::query_as::<_, TimerAudit>(
        "UPDATE workflow_timers
            SET state = 'CANCELLED', lease_owner = NULL, lease_until = NULL,
                updated_at = clock_timestamp()
          WHERE workflow_instance_id = $1 AND node_visit_id = $2
            AND state = 'ARMED'
         RETURNING id, timer_kind, workflow_instance_id, node_visit_id, attempt_count, generation",
    )
    .bind(workflow_instance_id)
    .bind(node_visit_id)
    .fetch_all(&mut **tx)
    .await?;
    for row in &audit {
        row.emit(TimerState::Cancelled, false, "pending_commit", None);
    }
    Ok(audit.len() as u64)
}

/// Cancel every still-ARMED timer on an instance (instance terminal / cancel /
/// archive).
pub async fn cancel_instance_timers(
    tx: &mut Transaction<'_, Postgres>,
    workflow_instance_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let audit = sqlx::query_as::<_, TimerAudit>(
        "UPDATE workflow_timers
            SET state = 'CANCELLED', lease_owner = NULL, lease_until = NULL,
                updated_at = clock_timestamp()
          WHERE workflow_instance_id = $1 AND state = 'ARMED'
         RETURNING id, timer_kind, workflow_instance_id, node_visit_id, attempt_count, generation",
    )
    .bind(workflow_instance_id)
    .fetch_all(&mut **tx)
    .await?;
    for row in &audit {
        row.emit(TimerState::Cancelled, false, "pending_commit", None);
    }
    Ok(audit.len() as u64)
}

/// Claim up to `limit` due timers of ONE kind using the database primary
/// clock and `FOR UPDATE SKIP LOCKED`. The cursor is the stable keyset
/// `(next_fire_at, id)` of the last row from the previous batch. Lease
/// seconds are clamped to `1..=30`. A row that exhausted its attempts while
/// an earlier worker crashed after claiming is transitioned to EXHAUSTED.
#[allow(clippy::too_many_arguments)]
pub async fn claim_due_timers(
    pool: &sqlx::PgPool,
    timer_kind: TimerKind,
    limit: i64,
    lease_seconds: i32,
    worker_id: &str,
    after: Option<(DateTime<Utc>, Uuid)>,
) -> Result<Vec<TimerRow>, sqlx::Error> {
    let limit = limit.clamp(1, 100);
    let lease_seconds = lease_seconds.clamp(1, MAX_TIMER_LEASE_SECONDS);
    let (after_fire_at, after_id) = match after {
        Some((at, id)) => (Some(at), Some(id)),
        None => (None, None),
    };
    let mut tx = pool.begin().await?;
    let mut rows = sqlx::query_as::<_, TimerRow>(
        "WITH due AS (
             SELECT id
               FROM workflow_timers
              WHERE timer_kind = $1
                AND state = 'ARMED'
                AND next_fire_at <= clock_timestamp()
                AND (lease_until IS NULL OR lease_until <= clock_timestamp())
                AND ($5::timestamptz IS NULL
                     OR (next_fire_at, id) > ($5::timestamptz, $6::uuid))
              ORDER BY next_fire_at, id
              LIMIT $2
              FOR UPDATE SKIP LOCKED
         )
         UPDATE workflow_timers t
            SET lease_owner = CASE
                    WHEN t.attempt_count >= t.max_attempts THEN NULL
                    ELSE $3
                END,
                lease_until = CASE
                    WHEN t.attempt_count >= t.max_attempts THEN NULL
                    ELSE clock_timestamp() + make_interval(secs => $4)
                END,
                attempt_count = CASE
                    WHEN t.attempt_count < t.max_attempts THEN t.attempt_count + 1
                    ELSE t.attempt_count
                END,
                state = CASE
                    WHEN t.attempt_count >= t.max_attempts THEN 'EXHAUSTED'
                    ELSE t.state
                END,
                last_error_code = CASE
                    WHEN t.attempt_count >= t.max_attempts
                        THEN COALESCE(t.last_error_code, 'MAX_ATTEMPTS')
                    ELSE t.last_error_code
                END,
                updated_at = clock_timestamp()
           FROM due
          WHERE t.id = due.id
         RETURNING t.*",
    )
    .bind(timer_kind.as_str())
    .bind(limit)
    .bind(worker_id)
    .bind(lease_seconds)
    .bind(after_fire_at)
    .bind(after_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    for row in &rows {
        if row.state == TimerState::Exhausted.as_str() {
            row.audit(TimerState::Exhausted, false);
        }
    }
    rows.sort_by(|a, b| (a.next_fire_at, a.id).cmp(&(b.next_fire_at, b.id)));
    Ok(rows)
}

/// Outcome of locking a claimed timer row inside the processing transaction.
pub struct LockedClaimedTimer {
    pub row: TimerRow,
    pub lease_valid: bool,
}

/// Lock one claimed timer row and verify the lease against the database
/// clock (`clock_timestamp()`), never a client clock.
pub async fn lock_claimed_timer(
    tx: &mut Transaction<'_, Postgres>,
    timer_id: Uuid,
    worker_id: &str,
) -> Result<Option<LockedClaimedTimer>, sqlx::Error> {
    use sqlx::Row;
    let row = sqlx::query(
        "SELECT id, timer_kind, target_key, workflow_instance_id, node_visit_id,
                owner_principal_id, target_agent_id, execution_class, state,
                next_fire_at, hard_deadline_at, lease_until, lease_owner,
                attempt_count, max_attempts, last_error_code, escalation_reason,
                generation, created_at, updated_at,
                (COALESCE(lease_owner = $2, FALSE) AND lease_until IS NOT NULL
                 AND lease_until > clock_timestamp()) AS lease_valid
           FROM workflow_timers
          WHERE id = $1
          FOR UPDATE",
    )
    .bind(timer_id)
    .bind(worker_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(r) = row else {
        return Ok(None);
    };
    Ok(Some(LockedClaimedTimer {
        row: TimerRow {
            id: r.try_get("id")?,
            timer_kind: r.try_get("timer_kind")?,
            target_key: r.try_get("target_key")?,
            workflow_instance_id: r.try_get("workflow_instance_id")?,
            node_visit_id: r.try_get("node_visit_id")?,
            owner_principal_id: r.try_get("owner_principal_id")?,
            target_agent_id: r.try_get("target_agent_id")?,
            execution_class: r.try_get("execution_class")?,
            state: r.try_get("state")?,
            next_fire_at: r.try_get("next_fire_at")?,
            hard_deadline_at: r.try_get("hard_deadline_at")?,
            lease_until: r.try_get("lease_until")?,
            lease_owner: r.try_get("lease_owner")?,
            attempt_count: r.try_get("attempt_count")?,
            max_attempts: r.try_get("max_attempts")?,
            last_error_code: r.try_get("last_error_code")?,
            escalation_reason: r.try_get("escalation_reason")?,
            generation: r.try_get("generation")?,
            created_at: r.try_get("created_at")?,
            updated_at: r.try_get("updated_at")?,
        },
        lease_valid: r.try_get("lease_valid")?,
    }))
}

/// Mark a claimed ARMED timer FIRED or CANCELLED in the caller's transaction,
/// requiring a still-valid lease owned by this worker.
pub async fn complete_claimed_timer(
    tx: &mut Transaction<'_, Postgres>,
    timer_id: Uuid,
    worker_id: &str,
    state: TimerState,
) -> Result<bool, sqlx::Error> {
    if state != TimerState::Fired && state != TimerState::Cancelled {
        return Err(sqlx::Error::Protocol(
            "complete_claimed_timer accepts only FIRED or CANCELLED".to_string(),
        ));
    }
    let affected = sqlx::query(
        "UPDATE workflow_timers
            SET state = $3, lease_owner = NULL, lease_until = NULL,
                updated_at = clock_timestamp()
          WHERE id = $1 AND state = 'ARMED' AND lease_owner = $2
            AND lease_until IS NOT NULL AND lease_until > clock_timestamp()",
    )
    .bind(timer_id)
    .bind(worker_id)
    .bind(state.as_str())
    .execute(&mut **tx)
    .await?
    .rows_affected();
    Ok(affected == 1)
}

/// Bounded retry backoff for a failed timer attempt (15s / 60s / 300s, capped
/// at 600s). Kept identical to the HR wake schedule so both layers stay
/// bounded and observable.
pub fn timer_retry_backoff_seconds(attempt_count: i32) -> i64 {
    match attempt_count.max(0) {
        0 => 15,
        1 => 60,
        2 => 300,
        _ => 600,
    }
}

/// Record a failed processing attempt for a claimed timer. Below
/// `max_attempts` the timer returns to ARMED with bounded backoff; at the
/// cap it becomes EXHAUSTED and retains `last_error_code` (CTR-WTE-006).
pub async fn fail_claimed_timer(
    pool: &sqlx::PgPool,
    timer_id: Uuid,
    worker_id: &str,
    error_code: &str,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let Some(locked) = lock_claimed_timer(&mut tx, timer_id, worker_id).await? else {
        tx.commit().await?;
        return Ok(false);
    };
    let row = locked.row;
    if row.state != TimerState::Armed.as_str() || !locked.lease_valid {
        tx.commit().await?;
        return Ok(false);
    }
    let error_code: String = error_code
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(128)
        .collect();
    if row.attempt_count >= row.max_attempts {
        sqlx::query(
            "UPDATE workflow_timers
                SET state = 'EXHAUSTED', lease_owner = NULL, lease_until = NULL,
                    last_error_code = $2, updated_at = clock_timestamp()
              WHERE id = $1",
        )
        .bind(timer_id)
        .bind(&error_code)
        .execute(&mut *tx)
        .await?;
    } else {
        let delay = timer_retry_backoff_seconds(row.attempt_count);
        sqlx::query(
            "UPDATE workflow_timers
                SET state = 'ARMED',
                    next_fire_at = clock_timestamp() + make_interval(secs => $3),
                    lease_owner = NULL, lease_until = NULL,
                    last_error_code = $2, updated_at = clock_timestamp()
              WHERE id = $1",
        )
        .bind(timer_id)
        .bind(&error_code)
        .bind(delay)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    if row.attempt_count >= row.max_attempts {
        row.audit(TimerState::Exhausted, false);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_registration_and_direct_cancellation_audits_identify_pending_writes() {
        let row = TimerAudit {
            id: Uuid::new_v4(),
            timer_kind: "STEP_SLA".into(),
            workflow_instance_id: Uuid::new_v4(),
            node_visit_id: Uuid::new_v4(),
            attempt_count: 0,
            generation: 1,
        };
        let audit = crate::timer_reconciler::capture_audit(|| {
            row.emit(TimerState::Armed, false, "pending_commit", None);
            row.emit(TimerState::Cancelled, false, "pending_commit", None);
        });
        for expected in [
            "timer_registered",
            "timer_cancelled",
            "STEP_SLA",
            "pending_commit",
            &row.id.to_string(),
        ] {
            assert!(audit.contains(expected), "missing {expected}");
        }
        assert!(!audit.contains("hr_escalation_request_id"));
    }

    #[test]
    fn timer_kinds_are_closed_and_round_trip() {
        for kind in TimerKind::ALL {
            assert_eq!(TimerKind::parse(kind.as_str()), Some(kind));
            for reason in super::super::outbox::HR_ESCALATION_REASONS {
                assert_eq!(kind.escalation_reason(Some(reason)), Some(reason));
            }
            assert_eq!(kind.escalation_reason(Some("unknown")), None);
        }
        assert_eq!(TimerKind::parse("UNKNOWN"), None);
    }

    #[test]
    fn timer_states_are_closed_and_terminal_set_is_exact() {
        for state in [
            TimerState::Armed,
            TimerState::Fired,
            TimerState::Cancelled,
            TimerState::Exhausted,
        ] {
            assert_eq!(TimerState::parse(state.as_str()), Some(state));
        }
        assert_eq!(TimerState::parse("UNKNOWN"), None);
        assert!(!TimerState::Armed.is_terminal());
        assert!(TimerState::Fired.is_terminal());
        assert!(TimerState::Cancelled.is_terminal());
        assert!(TimerState::Exhausted.is_terminal());
    }

    #[test]
    fn timer_backoff_is_bounded_to_600_seconds() {
        assert_eq!(timer_retry_backoff_seconds(0), 15);
        assert_eq!(timer_retry_backoff_seconds(1), 60);
        assert_eq!(timer_retry_backoff_seconds(2), 300);
        assert_eq!(timer_retry_backoff_seconds(3), 600);
        assert_eq!(timer_retry_backoff_seconds(999_999), 600);
        for attempt in -5..50 {
            assert!(timer_retry_backoff_seconds(attempt) <= 600);
        }
    }
}
