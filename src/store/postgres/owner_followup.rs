//! CTR-OF-005 PostgreSQL persistence: bounded rediscovery of open original
//! Cases and the 15/60 minute Owner follow-up clock.
//!
//! The pure state machine lives in
//! [`crate::domain::workflow_instance::owner_followup`]. This module supplies
//! locked primary-database facts (`DOMAIN_OWNER`, `eligibility_epoch`, Case
//! creation time and database time) and persists the resulting obligation and
//! non-reusable rounds. It never uses process time and never re-implements the
//! clock or transition rules.
//!
//! Batch scans are ordered by due time and Case ID, skip contended rows with
//! `FOR UPDATE SKIP LOCKED`, and bounds rescans so a locked or failing leading
//! row cannot starve later Cases. Initialization and due progression each use
//! an independent batch quota. Every row is written in its own transaction so
//! a failure releases its locks for the next pass.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::domain::workflow_instance::owner_followup::{
    freeze_delivery, initial_plan, plan_progress, FollowupCoordinates, FollowupError,
    FollowupObligation, FollowupReason, FollowupRound, FollowupState, ProgressInput, ProgressPlan,
    RoundDeliveryState,
};

/// Rows handled per independent pass before yielding to other work.
pub const REDISCOVERY_BATCH_LIMIT: i64 = 32;
/// Bounded look-ahead across contended rows within one batch pass.
pub const REDISCOVERY_SCAN_LIMIT: i64 = REDISCOVERY_BATCH_LIMIT * 4;

const OBLIGATION_COLUMNS: &str = "assistance_case_id, domain_id, workflow_instance_id, \
    node_visit_id, owner_principal_id, eligibility_epoch, round, state, reason, \
    deadline_at, next_check_at, created_at, updated_at";

const ROUND_COLUMNS: &str = "assistance_case_id, domain_id, workflow_instance_id, \
    node_visit_id, round, owner_principal_id, eligibility_epoch, reason, delivery_state, \
    attempt_count, last_attempt_at, next_delivery_at, lease_expires_at, acked_at, \
    exhausted_at, frozen_at, created_at, updated_at";

/// Only ordinary open BUSINESS Cases participate in follow-up rediscovery.
/// Managed Owner responsibility, governance bindings, STOP/REVIEW and
/// prerequisite paths stay on their original entry and are never downgraded
/// through ordinary recheck. A managed M5 case birth alone is not an exclusion.
const OPEN_CASE_FILTER: &str = r#"
    c.status = 'OWNER_PENDING'
    AND wi.current_node_visit_id = c.node_visit_id
    AND NOT wi.cancelled
    AND wi.archived_at IS NULL
    AND wi.execution_class = 'BUSINESS'
    AND NOT EXISTS (
        SELECT 1 FROM workflow_governance_child_bindings b
         WHERE b.assistance_case_id = c.assistance_case_id)
    AND NOT EXISTS (
        SELECT 1 FROM workflow_owner_managed_instances m
         WHERE m.case_id = c.assistance_case_id)
    AND NOT EXISTS (
        SELECT 1 FROM workflow_owner_obligation_intents i
         WHERE i.case_id = c.assistance_case_id)
    AND NOT EXISTS (
        SELECT 1 FROM workflow_definition_versions dv
         WHERE dv.definition_version_id = wi.definition_version_id
           AND dv.context_schema IS NOT NULL
           AND dv.context_schema ? 'x-workflow-prerequisite-v1')
"#;

fn storage(error: sqlx::Error) -> FollowupError {
    FollowupError::StorageError(error.to_string())
}

fn domain(error: FollowupError) -> FollowupError {
    FollowupError::StorageError(error.to_string())
}

/// Current enabled Owner and primary-database eligibility epoch for a Domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnerFence {
    pub owner_principal_id: Option<Uuid>,
    pub eligibility_epoch: i64,
}

/// Counters for one rediscovery pass. `failed` rows were rolled back and
/// release their locks for the next batch.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RediscoveryStats {
    pub discovered: u64,
    pub progressed: u64,
    pub frozen: u64,
    pub skipped: u64,
    pub failed: u64,
}

#[derive(Debug, sqlx::FromRow)]
struct ObligationRow {
    assistance_case_id: Uuid,
    domain_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    owner_principal_id: Option<Uuid>,
    eligibility_epoch: i64,
    round: i16,
    state: String,
    reason: String,
    deadline_at: DateTime<Utc>,
    next_check_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl ObligationRow {
    fn try_into_domain(self) -> Result<FollowupObligation, FollowupError> {
        let round = u8::try_from(self.round)
            .map_err(|_| FollowupError::StorageError("followup round is out of range".into()))?;
        if round > 3 {
            return Err(FollowupError::StorageError(
                "followup round is out of range".into(),
            ));
        }
        let state = FollowupState::parse(&self.state).ok_or_else(|| {
            FollowupError::StorageError(format!("unknown followup state {}", self.state))
        })?;
        let reason = FollowupReason::parse(&self.reason).ok_or_else(|| {
            FollowupError::StorageError(format!("unknown followup reason {}", self.reason))
        })?;
        Ok(FollowupObligation {
            coordinates: FollowupCoordinates {
                domain_id: self.domain_id,
                workflow_instance_id: self.workflow_instance_id,
                node_visit_id: self.node_visit_id,
                assistance_case_id: self.assistance_case_id,
            },
            owner_principal_id: self.owner_principal_id,
            eligibility_epoch: self.eligibility_epoch,
            round,
            state,
            reason,
            deadline_at: self.deadline_at,
            next_check_at: self.next_check_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

#[derive(Debug, sqlx::FromRow)]
struct RoundRow {
    assistance_case_id: Uuid,
    domain_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    round: i16,
    owner_principal_id: Uuid,
    eligibility_epoch: i64,
    reason: String,
    delivery_state: String,
    attempt_count: i16,
    last_attempt_at: Option<DateTime<Utc>>,
    next_delivery_at: Option<DateTime<Utc>>,
    lease_expires_at: Option<DateTime<Utc>>,
    acked_at: Option<DateTime<Utc>>,
    exhausted_at: Option<DateTime<Utc>>,
    frozen_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl RoundRow {
    fn try_into_domain(self) -> Result<FollowupRound, FollowupError> {
        let round = u8::try_from(self.round)
            .map_err(|_| FollowupError::StorageError("followup round is out of range".into()))?;
        if round == 0 || round > 3 {
            return Err(FollowupError::StorageError(
                "followup round is out of range".into(),
            ));
        }
        let attempt_count = u8::try_from(self.attempt_count)
            .map_err(|_| FollowupError::StorageError("attempt count is out of range".into()))?;
        if attempt_count > 3 {
            return Err(FollowupError::StorageError(
                "attempt count is out of range".into(),
            ));
        }
        let reason = FollowupReason::parse(&self.reason).ok_or_else(|| {
            FollowupError::StorageError(format!("unknown followup reason {}", self.reason))
        })?;
        let delivery_state = RoundDeliveryState::parse(&self.delivery_state).ok_or_else(|| {
            FollowupError::StorageError(format!(
                "unknown followup delivery state {}",
                self.delivery_state
            ))
        })?;
        Ok(FollowupRound {
            coordinates: FollowupCoordinates {
                domain_id: self.domain_id,
                workflow_instance_id: self.workflow_instance_id,
                node_visit_id: self.node_visit_id,
                assistance_case_id: self.assistance_case_id,
            },
            round,
            owner_principal_id: self.owner_principal_id,
            eligibility_epoch: self.eligibility_epoch,
            reason,
            delivery_state,
            attempt_count,
            last_attempt_at: self.last_attempt_at,
            next_delivery_at: self.next_delivery_at,
            lease_expires_at: self.lease_expires_at,
            acked_at: self.acked_at,
            exhausted_at: self.exhausted_at,
            frozen_at: self.frozen_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

#[derive(Debug, sqlx::FromRow)]
struct OpenCaseFacts {
    assistance_case_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    domain_id: Uuid,
    created_at: DateTime<Utc>,
}

#[derive(Debug, sqlx::FromRow)]
struct DiscoveryCandidate {
    assistance_case_id: Uuid,
    created_at: DateTime<Utc>,
}

#[derive(Debug, sqlx::FromRow)]
struct DueCandidate {
    assistance_case_id: Uuid,
    deadline_at: DateTime<Utc>,
}

/// Primary-database clock. All follow-up decisions use this timestamp.
pub async fn database_now(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<DateTime<Utc>, FollowupError> {
    sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut **tx)
        .await
        .map_err(storage)
}

/// Lock and read the current enabled Owner and `eligibility_epoch`.
///
/// The Domain row serializes Owner replacement, the binding/principal rows
/// keep the Owner fixed through commit, and the epoch row keeps A->B->A from
/// reviving an old round.
pub async fn current_owner_fence(
    tx: &mut Transaction<'_, Postgres>,
    domain_id: Uuid,
) -> Result<OwnerFence, FollowupError> {
    let domain_enabled: Option<bool> =
        sqlx::query_scalar("SELECT enabled FROM domains WHERE domain_id = $1 FOR SHARE")
            .bind(domain_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(storage)?;
    let Some(domain_enabled) = domain_enabled else {
        return Err(FollowupError::StorageError(
            "owner followup domain is missing".into(),
        ));
    };

    let owner_principal_id = if domain_enabled {
        sqlx::query_scalar(
            "SELECT b.principal_id
               FROM domain_role_bindings b
               JOIN principals p ON p.principal_id = b.principal_id AND p.enabled
              WHERE b.domain_id = $1 AND b.role_key = 'DOMAIN_OWNER' AND b.enabled
              FOR SHARE OF b, p",
        )
        .bind(domain_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
    } else {
        None
    };

    let eligibility_epoch: Option<i64> = sqlx::query_scalar(
        "SELECT eligibility_epoch FROM workflow_m5_epochs
          WHERE domain_id = $1 FOR SHARE",
    )
    .bind(domain_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let eligibility_epoch = eligibility_epoch.ok_or_else(|| {
        FollowupError::StorageError("owner followup eligibility epoch is missing".into())
    })?;
    Ok(OwnerFence {
        owner_principal_id,
        eligibility_epoch,
    })
}

/// Read the stored obligation without locking it.
pub async fn load_obligation(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
) -> Result<Option<FollowupObligation>, FollowupError> {
    let row: Option<ObligationRow> = sqlx::query_as(&format!(
        "SELECT {OBLIGATION_COLUMNS} FROM workflow_owner_followups
          WHERE assistance_case_id = $1"
    ))
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    row.map(ObligationRow::try_into_domain).transpose()
}

async fn lock_obligation(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
) -> Result<Option<FollowupObligation>, FollowupError> {
    let row: Option<ObligationRow> = sqlx::query_as(&format!(
        "SELECT {OBLIGATION_COLUMNS} FROM workflow_owner_followups
          WHERE assistance_case_id = $1
          FOR UPDATE SKIP LOCKED"
    ))
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    row.map(ObligationRow::try_into_domain).transpose()
}

/// Read one stored round without locking it.
pub async fn load_round(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
    round: u8,
) -> Result<Option<FollowupRound>, FollowupError> {
    let row: Option<RoundRow> = sqlx::query_as(&format!(
        "SELECT {ROUND_COLUMNS} FROM workflow_owner_followup_rounds
          WHERE assistance_case_id = $1 AND round = $2"
    ))
    .bind(case_id)
    .bind(i16::from(round))
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    row.map(RoundRow::try_into_domain).transpose()
}

async fn lock_round(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
    round: u8,
) -> Result<Option<FollowupRound>, FollowupError> {
    let row: Option<RoundRow> = sqlx::query_as(&format!(
        "SELECT {ROUND_COLUMNS} FROM workflow_owner_followup_rounds
          WHERE assistance_case_id = $1 AND round = $2
          FOR UPDATE SKIP LOCKED"
    ))
    .bind(case_id)
    .bind(i16::from(round))
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    row.map(RoundRow::try_into_domain).transpose()
}

/// Read every stored round (history retained even after freezing).
pub async fn list_rounds(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
) -> Result<Vec<FollowupRound>, FollowupError> {
    let rows: Vec<RoundRow> = sqlx::query_as(&format!(
        "SELECT {ROUND_COLUMNS} FROM workflow_owner_followup_rounds
          WHERE assistance_case_id = $1 ORDER BY round"
    ))
    .bind(case_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(storage)?;
    rows.into_iter().map(RoundRow::try_into_domain).collect()
}

async fn insert_obligation(
    tx: &mut Transaction<'_, Postgres>,
    obligation: &FollowupObligation,
) -> Result<(), FollowupError> {
    sqlx::query(
        "INSERT INTO workflow_owner_followups
            (assistance_case_id, domain_id, workflow_instance_id, node_visit_id,
             owner_principal_id, eligibility_epoch, round, state, reason,
             deadline_at, next_check_at, created_at, updated_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    )
    .bind(obligation.coordinates.assistance_case_id)
    .bind(obligation.coordinates.domain_id)
    .bind(obligation.coordinates.workflow_instance_id)
    .bind(obligation.coordinates.node_visit_id)
    .bind(obligation.owner_principal_id)
    .bind(obligation.eligibility_epoch)
    .bind(i16::from(obligation.round))
    .bind(obligation.state.as_str())
    .bind(obligation.reason.as_str())
    .bind(obligation.deadline_at)
    .bind(obligation.next_check_at)
    .bind(obligation.created_at)
    .bind(obligation.updated_at)
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(())
}

async fn update_obligation(
    tx: &mut Transaction<'_, Postgres>,
    obligation: &FollowupObligation,
) -> Result<bool, FollowupError> {
    // The guard also exists in the database trigger; keeping the predicate
    // here makes the store incapable of reopening a solidified handoff.
    let result = sqlx::query(
        "UPDATE workflow_owner_followups
            SET owner_principal_id = $2,
                eligibility_epoch = $3,
                round = $4,
                state = $5,
                reason = $6,
                next_check_at = $7,
                updated_at = $8
          WHERE assistance_case_id = $1 AND state <> 'GOV_REQUIRED'",
    )
    .bind(obligation.coordinates.assistance_case_id)
    .bind(obligation.owner_principal_id)
    .bind(obligation.eligibility_epoch)
    .bind(i16::from(obligation.round))
    .bind(obligation.state.as_str())
    .bind(obligation.reason.as_str())
    .bind(obligation.next_check_at)
    .bind(obligation.updated_at)
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(result.rows_affected() == 1)
}

async fn insert_round(
    tx: &mut Transaction<'_, Postgres>,
    round: &FollowupRound,
) -> Result<(), FollowupError> {
    sqlx::query(
        "INSERT INTO workflow_owner_followup_rounds
            (assistance_case_id, round, domain_id, workflow_instance_id, node_visit_id,
             owner_principal_id, eligibility_epoch, reason, delivery_state, attempt_count,
             last_attempt_at, next_delivery_at, lease_expires_at, acked_at, exhausted_at,
             frozen_at, created_at, updated_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
    )
    .bind(round.coordinates.assistance_case_id)
    .bind(i16::from(round.round))
    .bind(round.coordinates.domain_id)
    .bind(round.coordinates.workflow_instance_id)
    .bind(round.coordinates.node_visit_id)
    .bind(round.owner_principal_id)
    .bind(round.eligibility_epoch)
    .bind(round.reason.as_str())
    .bind(round.delivery_state.as_str())
    .bind(i16::from(round.attempt_count))
    .bind(round.last_attempt_at)
    .bind(round.next_delivery_at)
    .bind(round.lease_expires_at)
    .bind(round.acked_at)
    .bind(round.exhausted_at)
    .bind(round.frozen_at)
    .bind(round.created_at)
    .bind(round.updated_at)
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(())
}

async fn update_round(
    tx: &mut Transaction<'_, Postgres>,
    round: &FollowupRound,
) -> Result<(), FollowupError> {
    let result = sqlx::query(
        "UPDATE workflow_owner_followup_rounds
            SET delivery_state = $3,
                attempt_count = $4,
                last_attempt_at = $5,
                next_delivery_at = $6,
                lease_expires_at = $7,
                acked_at = $8,
                exhausted_at = $9,
                frozen_at = $10,
                updated_at = $11
          WHERE assistance_case_id = $1 AND round = $2",
    )
    .bind(round.coordinates.assistance_case_id)
    .bind(i16::from(round.round))
    .bind(round.delivery_state.as_str())
    .bind(i16::from(round.attempt_count))
    .bind(round.last_attempt_at)
    .bind(round.next_delivery_at)
    .bind(round.lease_expires_at)
    .bind(round.acked_at)
    .bind(round.exhausted_at)
    .bind(round.frozen_at)
    .bind(round.updated_at)
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    if result.rows_affected() != 1 {
        return Err(FollowupError::StorageError(
            "followup round disappeared during update".into(),
        ));
    }
    Ok(())
}

/// An unresolved delivery for the current Owner keeps the old key only.
async fn unresolved_for_owner(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
    owner_principal_id: Uuid,
) -> Result<bool, FollowupError> {
    sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM workflow_owner_followup_rounds
             WHERE assistance_case_id = $1
               AND owner_principal_id = $2
               AND acked_at IS NULL
               AND (attempt_count > 0 OR delivery_state = 'IN_FLIGHT'))",
    )
    .bind(case_id)
    .bind(owner_principal_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)
}

/// Lock an ordinary open original Case. Locks the Instance first (matching the
/// assistance write path), then the Case with `SKIP LOCKED`; contended or
/// ineligible Cases return `None` without waiting.
async fn lock_open_case(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
) -> Result<Option<OpenCaseFacts>, FollowupError> {
    let instance_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT workflow_instance_id FROM workflow_assistance_cases WHERE assistance_case_id = $1",
    )
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let Some(instance_id) = instance_id else {
        return Ok(None);
    };
    let instance_available: Option<Uuid> = sqlx::query_scalar(
        "SELECT wi.workflow_instance_id
           FROM workflow_instances wi
          WHERE wi.workflow_instance_id = $1
            AND NOT wi.cancelled
            AND wi.archived_at IS NULL
            AND wi.execution_class = 'BUSINESS'
          FOR SHARE SKIP LOCKED",
    )
    .bind(instance_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    if instance_available.is_none() {
        return Ok(None);
    }
    let row: Option<OpenCaseFacts> = sqlx::query_as(&format!(
        "SELECT c.assistance_case_id, c.workflow_instance_id, c.node_visit_id,
                wi.domain_id, c.created_at
           FROM workflow_assistance_cases c
           JOIN workflow_instances wi ON wi.workflow_instance_id = c.workflow_instance_id
          WHERE c.assistance_case_id = $1
            AND {OPEN_CASE_FILTER}
          FOR UPDATE OF c SKIP LOCKED"
    ))
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(row)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiscoverOutcome {
    Inserted,
    Skipped,
    Ineligible,
}

async fn discover_one_case(pool: &PgPool, case_id: Uuid) -> Result<DiscoverOutcome, FollowupError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    let Some(facts) = lock_open_case(&mut tx, case_id).await? else {
        return Ok(DiscoverOutcome::Ineligible);
    };
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM workflow_owner_followups
                        WHERE assistance_case_id = $1)",
    )
    .bind(case_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(storage)?;
    if exists {
        return Ok(DiscoverOutcome::Skipped);
    }
    let fence = current_owner_fence(&mut tx, facts.domain_id).await?;
    let now = database_now(&mut tx).await?;
    let plan = initial_plan(
        FollowupCoordinates {
            domain_id: facts.domain_id,
            workflow_instance_id: facts.workflow_instance_id,
            node_visit_id: facts.node_visit_id,
            assistance_case_id: facts.assistance_case_id,
        },
        fence.owner_principal_id,
        fence.eligibility_epoch,
        facts.created_at,
        now,
    );
    insert_obligation(&mut tx, &plan.obligation).await?;
    if let Some(allocation) = plan.initial_round {
        let round = FollowupRound::unsent(
            plan.obligation.coordinates,
            allocation.round,
            allocation.owner_principal_id,
            allocation.eligibility_epoch,
            allocation.reason,
            now,
        )
        .map_err(domain)?;
        insert_round(&mut tx, &round).await?;
    }
    tx.commit().await.map_err(storage)?;
    Ok(DiscoverOutcome::Inserted)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct AppliedPlan {
    froze_round: bool,
    updated_obligation: bool,
    allocated_round: bool,
}

async fn apply_progress_plan(
    tx: &mut Transaction<'_, Postgres>,
    obligation: &FollowupObligation,
    plan: &ProgressPlan,
    now: DateTime<Utc>,
) -> Result<Option<AppliedPlan>, FollowupError> {
    let mut applied = AppliedPlan::default();
    if let Some(round_no) = plan.freeze_round {
        let Some(mut round) =
            lock_round(tx, obligation.coordinates.assistance_case_id, round_no).await?
        else {
            // A concurrent delivery transition holds the round; release the
            // whole plan and let the next batch re-read it.
            return Ok(None);
        };
        if freeze_delivery(&mut round, now).map_err(domain)? {
            update_round(tx, &round).await?;
            applied.froze_round = true;
        }
    }
    if let Some(next) = &plan.next_obligation {
        if !update_obligation(tx, next).await? {
            return Err(FollowupError::Conflict(
                "followup obligation is already solidified".into(),
            ));
        }
        applied.updated_obligation = true;
    }
    if let Some(allocation) = &plan.allocation {
        let coordinates = plan
            .next_obligation
            .as_ref()
            .map(|next| next.coordinates)
            .unwrap_or(obligation.coordinates);
        let round = FollowupRound::unsent(
            coordinates,
            allocation.round,
            allocation.owner_principal_id,
            allocation.eligibility_epoch,
            allocation.reason,
            now,
        )
        .map_err(domain)?;
        insert_round(tx, &round).await?;
        applied.allocated_round = true;
    }
    Ok(Some(applied))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProgressOutcome {
    Applied(AppliedPlan),
    Unchanged,
    Skipped,
    Ineligible,
}

async fn progress_one_case(pool: &PgPool, case_id: Uuid) -> Result<ProgressOutcome, FollowupError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    let Some(facts) = lock_open_case(&mut tx, case_id).await? else {
        return Ok(ProgressOutcome::Ineligible);
    };
    let Some(obligation) = lock_obligation(&mut tx, case_id).await? else {
        return Ok(ProgressOutcome::Skipped);
    };
    let fence = current_owner_fence(&mut tx, facts.domain_id).await?;
    let unresolved = match fence.owner_principal_id {
        Some(owner) => unresolved_for_owner(&mut tx, case_id, owner).await?,
        None => false,
    };
    let now = database_now(&mut tx).await?;
    let plan = plan_progress(
        &obligation,
        &ProgressInput {
            current_owner: fence.owner_principal_id,
            current_epoch: fence.eligibility_epoch,
            unresolved_for_current_owner: unresolved,
            now,
        },
    );
    if plan == ProgressPlan::default() {
        return Ok(ProgressOutcome::Unchanged);
    }
    let Some(applied) = apply_progress_plan(&mut tx, &obligation, &plan, now).await? else {
        return Ok(ProgressOutcome::Skipped);
    };
    tx.commit().await.map_err(storage)?;
    Ok(ProgressOutcome::Applied(applied))
}

async fn discover_new_cases(
    pool: &PgPool,
    limit: i64,
    stats: &mut RediscoveryStats,
) -> Result<(), FollowupError> {
    let query = format!(
        "SELECT c.assistance_case_id, c.created_at
           FROM workflow_assistance_cases c
           JOIN workflow_instances wi ON wi.workflow_instance_id = c.workflow_instance_id
          WHERE {OPEN_CASE_FILTER}
            AND NOT EXISTS (
                SELECT 1 FROM workflow_owner_followups f
                 WHERE f.assistance_case_id = c.assistance_case_id)
            AND ($1::timestamptz IS NULL
                 OR (c.created_at, c.assistance_case_id) > ($1::timestamptz, $2::uuid))
          ORDER BY c.created_at, c.assistance_case_id
          LIMIT $3"
    );
    let mut cursor: Option<(DateTime<Utc>, Uuid)> = None;
    let mut scanned = 0i64;
    let mut handled = 0i64;
    while handled < limit && scanned < REDISCOVERY_SCAN_LIMIT {
        let rows: Vec<DiscoveryCandidate> = sqlx::query_as(&query)
            .bind(cursor.map(|(created_at, _)| created_at))
            .bind(cursor.map(|(_, case_id)| case_id))
            .bind(limit)
            .fetch_all(pool)
            .await
            .map_err(storage)?;
        if rows.is_empty() {
            break;
        }
        let page_len = rows.len() as i64;
        for row in rows {
            if handled >= limit || scanned >= REDISCOVERY_SCAN_LIMIT {
                break;
            }
            scanned += 1;
            cursor = Some((row.created_at, row.assistance_case_id));
            match discover_one_case(pool, row.assistance_case_id).await {
                Ok(DiscoverOutcome::Inserted) => {
                    handled += 1;
                    stats.discovered += 1;
                }
                Ok(DiscoverOutcome::Skipped) => stats.skipped += 1,
                Ok(DiscoverOutcome::Ineligible) => {}
                Err(error) => {
                    stats.failed += 1;
                    tracing::warn!(
                        case_id = %row.assistance_case_id,
                        error = %error,
                        "owner followup discovery failed"
                    );
                }
            }
        }
        if page_len < limit {
            break;
        }
    }
    Ok(())
}

async fn progress_due_obligations(
    pool: &PgPool,
    limit: i64,
    stats: &mut RediscoveryStats,
) -> Result<(), FollowupError> {
    let query = format!(
        "SELECT f.assistance_case_id, f.deadline_at
           FROM workflow_owner_followups f
           JOIN workflow_assistance_cases c
             ON c.assistance_case_id = f.assistance_case_id
           JOIN workflow_instances wi
             ON wi.workflow_instance_id = f.workflow_instance_id
          WHERE f.state IN ('WAITING', 'PENDING')
            AND (f.deadline_at <= clock_timestamp()
                 OR (f.state = 'WAITING' AND f.next_check_at <= clock_timestamp()))
            AND {OPEN_CASE_FILTER}
            AND ($1::timestamptz IS NULL
                 OR (f.deadline_at, f.assistance_case_id) > ($1::timestamptz, $2::uuid))
          ORDER BY f.deadline_at, f.assistance_case_id
          LIMIT $3"
    );
    let mut cursor: Option<(DateTime<Utc>, Uuid)> = None;
    let mut scanned = 0i64;
    let mut handled = 0i64;
    while handled < limit && scanned < REDISCOVERY_SCAN_LIMIT {
        let rows: Vec<DueCandidate> = sqlx::query_as(&query)
            .bind(cursor.map(|(deadline_at, _)| deadline_at))
            .bind(cursor.map(|(_, case_id)| case_id))
            .bind(limit)
            .fetch_all(pool)
            .await
            .map_err(storage)?;
        if rows.is_empty() {
            break;
        }
        let page_len = rows.len() as i64;
        for row in rows {
            if handled >= limit || scanned >= REDISCOVERY_SCAN_LIMIT {
                break;
            }
            scanned += 1;
            cursor = Some((row.deadline_at, row.assistance_case_id));
            match progress_one_case(pool, row.assistance_case_id).await {
                Ok(ProgressOutcome::Applied(applied)) => {
                    handled += 1;
                    if applied.updated_obligation || applied.allocated_round {
                        stats.progressed += 1;
                    }
                    if applied.froze_round {
                        stats.frozen += 1;
                    }
                }
                Ok(ProgressOutcome::Unchanged) => {}
                Ok(ProgressOutcome::Skipped) | Ok(ProgressOutcome::Ineligible) => {
                    stats.skipped += 1;
                }
                Err(error) => {
                    stats.failed += 1;
                    tracing::warn!(
                        case_id = %row.assistance_case_id,
                        error = %error,
                        "owner followup progression failed"
                    );
                }
            }
        }
        if page_len < limit {
            break;
        }
    }
    Ok(())
}

/// Run one bounded CTR-OF-005 rediscovery pass.
///
/// New Case initialization and due obligation progression have independent
/// quotas. Contended rows are skipped and rescanned only within the bounded
/// look-ahead; failures roll back their own transaction and never block later
/// Cases.
pub async fn rediscover_batch(pool: &PgPool) -> Result<RediscoveryStats, FollowupError> {
    let mut stats = RediscoveryStats::default();
    discover_new_cases(pool, REDISCOVERY_BATCH_LIMIT, &mut stats).await?;
    progress_due_obligations(pool, REDISCOVERY_BATCH_LIMIT, &mut stats).await?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t(minutes: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 17, 10, 0, 0).unwrap() + chrono::Duration::minutes(minutes)
    }

    #[test]
    fn obligation_row_maps_coordinates_and_epoch() {
        let case_id = Uuid::new_v4();
        let domain_id = Uuid::new_v4();
        let instance_id = Uuid::new_v4();
        let visit_id = Uuid::new_v4();
        let owner = Uuid::new_v4();
        let row = ObligationRow {
            assistance_case_id: case_id,
            domain_id,
            workflow_instance_id: instance_id,
            node_visit_id: visit_id,
            owner_principal_id: Some(owner),
            eligibility_epoch: 7,
            round: 2,
            state: "PENDING".into(),
            reason: "OWNER_CHANGED".into(),
            deadline_at: t(60),
            next_check_at: Some(t(30)),
            created_at: t(0),
            updated_at: t(15),
        }
        .try_into_domain()
        .unwrap();
        assert_eq!(row.coordinates.assistance_case_id, case_id);
        assert_eq!(row.coordinates.domain_id, domain_id);
        assert_eq!(row.coordinates.workflow_instance_id, instance_id);
        assert_eq!(row.coordinates.node_visit_id, visit_id);
        assert_eq!(row.owner_principal_id, Some(owner));
        assert_eq!(row.eligibility_epoch, 7);
        assert_eq!(row.round, 2);
        assert_eq!(row.state, FollowupState::Pending);
        assert_eq!(row.reason, FollowupReason::OwnerChanged);
        assert_eq!(row.next_check_at, Some(t(30)));
    }

    #[test]
    fn round_row_maps_delivery_state_and_attempts() {
        let coords = FollowupCoordinates {
            domain_id: Uuid::new_v4(),
            workflow_instance_id: Uuid::new_v4(),
            node_visit_id: Uuid::new_v4(),
            assistance_case_id: Uuid::new_v4(),
        };
        let owner = Uuid::new_v4();
        let row = RoundRow {
            assistance_case_id: coords.assistance_case_id,
            domain_id: coords.domain_id,
            workflow_instance_id: coords.workflow_instance_id,
            node_visit_id: coords.node_visit_id,
            round: 3,
            owner_principal_id: owner,
            eligibility_epoch: 2,
            reason: "DEADLINE".into(),
            delivery_state: "IN_FLIGHT".into(),
            attempt_count: 2,
            last_attempt_at: Some(t(50)),
            next_delivery_at: None,
            lease_expires_at: Some(t(50) + chrono::Duration::seconds(30)),
            acked_at: None,
            exhausted_at: None,
            frozen_at: None,
            created_at: t(45),
            updated_at: t(50),
        }
        .try_into_domain()
        .unwrap();
        assert_eq!(row.round, 3);
        assert_eq!(row.reason, FollowupReason::Deadline);
        assert_eq!(row.delivery_state, RoundDeliveryState::InFlight);
        assert_eq!(row.attempt_count, 2);
        assert_eq!(row.coordinates, coords);
        assert_eq!(row.owner_principal_id, owner);
    }
}
