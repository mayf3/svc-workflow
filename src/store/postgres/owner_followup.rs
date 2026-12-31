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

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::domain::workflow_instance::owner_followup::{
    acknowledge_delivery, claim_delivery, delivery_eligibility, fail_delivery, followup_request_key,
    freeze_delivery, initial_plan, is_unresolved_delivery, obligation_after_ack, plan_progress,
    project_owner_followup_at, release_expired_lease, stop_delivery, FollowupCoordinates,
    FollowupError, FollowupGapFacts, FollowupObligation, FollowupReason, FollowupRound,
    FollowupSendEligibility, FollowupState, OwnerFollowupProjection, OwnerFollowupRequest,
    ProgressInput, ProgressPlan, RoundDeliveryState, MAX_FOLLOWUP_ROUNDS,
};

/// Rows handled per independent pass before yielding to other work.
pub const REDISCOVERY_BATCH_LIMIT: i64 = 32;
/// Bounded look-ahead across contended rows within one batch pass.
pub const REDISCOVERY_SCAN_LIMIT: i64 = REDISCOVERY_BATCH_LIMIT * 4;
/// CTR-OF-007 follow-up rounds claimed per delivery pass.
pub const FOLLOWUP_DELIVERY_BATCH_LIMIT: i64 = 20;
/// CTR-OF-007 delivery lease upper bound (never longer than 30 seconds).
pub const FOLLOWUP_DELIVERY_LEASE_SECONDS: i64 = 30;

mod technical;
pub use technical::TechnicalBinding;

/// Installation boundary, never a grant. Restrict candidate selection before
/// pagination and recheck the locked original before any worker mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowupScope {
    All,
    Technical(TechnicalBinding),
    Instance {
        domain_id: Uuid,
        workflow_instance_id: Uuid,
    },
}

impl FollowupScope {
    fn filters(self) -> (Option<Uuid>, Option<Uuid>) {
        match self {
            Self::All | Self::Technical(_) => (None, None),
            Self::Instance {
                domain_id,
                workflow_instance_id,
            } => (Some(domain_id), Some(workflow_instance_id)),
        }
    }

    fn includes(self, domain: Uuid, instance: Uuid) -> bool {
        match self {
            Self::All => true,
            Self::Technical(s) => domain == s.domain,
            Self::Instance {
                domain_id,
                workflow_instance_id,
            } => domain_id == domain && workflow_instance_id == instance,
        }
    }
}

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

/// Compose CTR-OF-006 projection from R-scoped facts. This is the pure seam
/// used by the read projection so visibility, owner-change isolation and gap
/// priority are unit-testable without a database.
fn compose_projection(
    coordinates: FollowupCoordinates,
    obligation: Option<FollowupObligation>,
    rounds: &[FollowupRound],
    fence: OwnerFence,
    actor: Uuid,
    now: DateTime<Utc>,
    source_unverified: bool,
    no_disposition: bool,
) -> OwnerFollowupProjection {
    // Only the primary-DB current enabled Owner may receive either new field.
    if fence.owner_principal_id != Some(actor) {
        return OwnerFollowupProjection::default();
    }
    let delivery_unknown = rounds
        .iter()
        .filter(|row| row.coordinates == coordinates)
        .any(is_unresolved_delivery);
    project_owner_followup_at(
        obligation.as_ref(),
        coordinates,
        Some(actor),
        fence.eligibility_epoch,
        now,
        FollowupGapFacts {
            delivery_unknown,
            source_unverified,
            no_disposition,
        },
    )
}

#[derive(Debug, sqlx::FromRow)]
struct LatestRouting {
    decision_revision: i32,
    classification: String,
    evidence_refs: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EvidenceReference {
    source_type: String,
    id: String,
}

/// A Case is source-unverified when strict CTR-OF-001 attribution has no
/// matching birth (UNKNOWN), or a latest PERSONAL_DECISION routing has no
/// currently valid independent source edition for each referenced source.
async fn source_unverified(
    tx: &mut Transaction<'_, Postgres>,
    coordinates: FollowupCoordinates,
    now: DateTime<Utc>,
) -> Result<bool, FollowupError> {
    let managed: Option<Option<bool>> = sqlx::query_scalar(
        "SELECT b.managed
           FROM workflow_assistance_cases c
           JOIN workflow_instances wi ON wi.workflow_instance_id = c.workflow_instance_id
           LEFT JOIN workflow_m5_case_births b
             ON b.assistance_case_id = c.assistance_case_id
            AND b.domain_id = wi.domain_id
            AND b.workflow_instance_id = c.workflow_instance_id
            AND b.node_visit_id = c.node_visit_id
            AND b.request_command_id = c.request_command_id
            AND b.rule_version = 1
          WHERE c.assistance_case_id = $1
            AND c.workflow_instance_id = $2
            AND c.node_visit_id = $3
            AND wi.domain_id = $4",
    )
    .bind(coordinates.assistance_case_id)
    .bind(coordinates.workflow_instance_id)
    .bind(coordinates.node_visit_id)
    .bind(coordinates.domain_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let Some(managed) = managed else {
        return Ok(true);
    };
    let Some(managed) = managed else {
        return Ok(true);
    };
    if !managed {
        return Ok(false);
    }

    let routing: Option<LatestRouting> = sqlx::query_as(
        "SELECT decision_revision, classification, evidence_refs
           FROM workflow_decision_routings
          WHERE assistance_case_id = $1
            AND domain_id = $2
            AND workflow_instance_id = $3
            AND node_visit_id = $4
          ORDER BY decision_revision DESC
          LIMIT 1",
    )
    .bind(coordinates.assistance_case_id)
    .bind(coordinates.domain_id)
    .bind(coordinates.workflow_instance_id)
    .bind(coordinates.node_visit_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let Some(routing) = routing else {
        return Ok(false);
    };
    if routing.classification != "PERSONAL_DECISION" {
        return Ok(false);
    }
    let refs: Vec<EvidenceReference> =
        match serde_json::from_value(routing.evidence_refs.clone()) {
            Ok(refs) => refs,
            Err(_) => return Ok(true),
        };
    if refs.is_empty() {
        return Ok(true);
    }
    let mut seen = HashSet::new();
    for reference in refs {
        if reference.source_type.trim().is_empty()
            || reference.id.trim().is_empty()
            || !seen.insert((reference.source_type.clone(), reference.id.clone()))
        {
            return Ok(true);
        }
        let valid: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                SELECT 1
                  FROM workflow_m5_escalation_sources s
                  JOIN workflow_m5_escalation_authorities a
                    ON a.authority_ref = s.authority_ref
                   AND a.domain_id = s.domain_id
                   AND a.assistance_case_id = s.assistance_case_id
                   AND a.workflow_instance_id = s.workflow_instance_id
                   AND a.node_visit_id = s.node_visit_id
                   AND a.decision_revision = s.decision_revision
                   AND a.verifier_id = s.verified_by
                   AND a.owner_id = s.owner_id
                   AND a.source_type = s.source_type
                   AND a.source_id = s.source_id
                   AND a.source_version = s.source_version
                   AND a.human_principal_id = s.human_principal_id
                   AND a.designation_epoch = s.designation_epoch
                   AND a.workflow_state_version = s.workflow_state_version
                   AND a.question_draft_digest = s.question_draft_digest
                  JOIN workflow_decision_routings r
                    ON r.assistance_case_id = a.assistance_case_id
                   AND r.decision_revision = a.decision_revision
                   AND r.domain_id = a.domain_id
                   AND r.workflow_instance_id = a.workflow_instance_id
                   AND r.node_visit_id = a.node_visit_id
                   AND r.question_draft_digest = a.question_draft_digest
                  JOIN workflow_m5_epochs g
                    ON g.domain_id = a.domain_id
                   AND g.eligibility_epoch = a.eligibility_epoch
                  JOIN principals p
                    ON p.principal_id = a.verifier_id
                   AND p.enabled
                  JOIN domain_role_bindings b
                    ON b.principal_id = p.principal_id
                   AND b.domain_id = a.domain_id
                   AND b.enabled
                   AND b.role_key = 'DOMAIN_MEMBER'
                  JOIN workflow_assistance_cases c
                    ON c.assistance_case_id = a.assistance_case_id
                   AND c.workflow_instance_id = a.workflow_instance_id
                   AND c.node_visit_id = a.node_visit_id
                  JOIN workflow_instances w
                    ON w.workflow_instance_id = a.workflow_instance_id
                   AND w.domain_id = a.domain_id
                   AND w.current_context_revision_id = a.context_revision_id
                   AND w.workflow_state_version = a.workflow_state_version
                  JOIN workflow_context_revisions ctx
                    ON ctx.workflow_instance_id = w.workflow_instance_id
                   AND ctx.context_revision_id = a.context_revision_id
                  JOIN LATERAL (
                      SELECT count(*) AS matched
                        FROM (VALUES
                          (s.acceptance_ref, 'ACCEPTANCE', c.request_payload_digest,
                           'VERIFY_ORIGINAL_GOAL', 'GOAL_CONFIRMED'),
                          (s.attempt_result_ref, 'ATTEMPT_RESULT', a.question_draft_digest,
                           'EVALUATE_OPTIONS', 'NO_DELEGABLE_OPTION'),
                          (s.non_coverage_ref, 'NON_COVERAGE', ctx.payload_digest,
                           'CHECK_PRIOR_DECISIONS', 'NO_APPLICABLE_DECISION'),
                          (s.necessity_ref, 'NECESSITY', a.question_draft_digest,
                           'CHECK_HUMAN_REQUIREMENT', s.need)
                        ) AS required(id, kind, subject_digest, operation, outcome)
                        JOIN workflow_m5_escalation_facts f
                          ON f.proof_ref = required.id
                         AND f.kind = required.kind
                         AND f.authority_ref = a.authority_ref
                         AND f.domain_id = a.domain_id
                         AND f.subject_digest = required.subject_digest
                         AND f.operation = required.operation
                         AND f.outcome = required.outcome
                         AND NOT f.revoked
                         AND f.valid_from <= $6
                         AND (f.expires_at IS NULL OR f.expires_at > $6)
                  ) proof ON proof.matched = 4
                 WHERE s.assistance_case_id = $1
                   AND s.decision_revision = $2
                   AND s.source_type = $3
                   AND s.source_id = $4
                   AND s.domain_id = $5
                   AND NOT s.revoked
                   AND s.valid_from <= $6
                   AND (s.expires_at IS NULL OR s.expires_at > $6)
                   AND NOT a.revoked
                   AND a.valid_from <= $6
                   AND a.expires_at > $6
                   AND NOT EXISTS (
                     SELECT 1 FROM workflow_m5_escalation_authorities newer
                      WHERE newer.assistance_case_id = a.assistance_case_id
                        AND newer.decision_revision = a.decision_revision
                        AND newer.source_type = a.source_type
                        AND newer.source_id = a.source_id
                        AND newer.source_version > a.source_version)
            )",
        )
        .bind(coordinates.assistance_case_id)
        .bind(routing.decision_revision)
        .bind(&reference.source_type)
        .bind(&reference.id)
        .bind(coordinates.domain_id)
        .bind(now)
        .fetch_one(&mut **tx)
        .await
        .map_err(storage)?;
        if !valid {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Still open with no governance child binding, owner obligation intent or
/// managed responsibility: there is no effective disposition yet.
async fn no_disposition(
    tx: &mut Transaction<'_, Postgres>,
    coordinates: FollowupCoordinates,
) -> Result<bool, FollowupError> {
    let value: Option<bool> = sqlx::query_scalar(
        "SELECT c.status = 'OWNER_PENDING'
            AND NOT EXISTS (
                SELECT 1 FROM workflow_governance_child_bindings b
                 WHERE b.assistance_case_id = c.assistance_case_id)
            AND NOT EXISTS (
                SELECT 1 FROM workflow_owner_obligation_intents i
                 WHERE i.case_id = c.assistance_case_id)
            AND NOT EXISTS (
                SELECT 1 FROM workflow_owner_managed_instances m
                 WHERE m.case_id = c.assistance_case_id)
           FROM workflow_assistance_cases c
           JOIN workflow_instances wi
             ON wi.workflow_instance_id = c.workflow_instance_id
          WHERE c.assistance_case_id = $1
            AND c.workflow_instance_id = $2
            AND c.node_visit_id = $3
            AND wi.domain_id = $4",
    )
    .bind(coordinates.assistance_case_id)
    .bind(coordinates.workflow_instance_id)
    .bind(coordinates.node_visit_id)
    .bind(coordinates.domain_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(value.unwrap_or(false))
}

/// CTR-OF-006 read projection for one original Case R inside the caller's
/// existing snapshot transaction.
///
/// Reuses the CTR-OF-005 primary-DB Owner/epoch fence, database clock,
/// obligation and round hooks. It never writes, sends, allocates a round,
/// changes `ownerObligation`, or exposes either new field to an unauthorized
/// caller.
pub async fn project_owner_followup(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    coordinates: FollowupCoordinates,
) -> Result<OwnerFollowupProjection, FollowupError> {
    let obligation = load_obligation(tx, coordinates.assistance_case_id).await?;
    let rounds = list_rounds(tx, coordinates.assistance_case_id).await?;
    let fence = current_owner_fence(tx, coordinates.domain_id).await?;
    let now = database_now(tx).await?;
    let source_unverified = source_unverified(tx, coordinates, now).await?;
    let no_disposition = no_disposition(tx, coordinates).await?;
    Ok(compose_projection(
        coordinates,
        obligation,
        &rounds,
        fence,
        actor,
        now,
        source_unverified,
        no_disposition,
    ))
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

// CTR-OF-005/007: the immutable first-wake key pins the Case. A pending
// delivery includes backoff, a queued first send and an in-flight claim.
// MVCC sees pending until delivery commits. Do not wait for or claim the
// outbox lock, which its own worker holds across HTTP. Governance review
// wakes have a different key. Alias r supplies the target Case and Owner.
const FIRST_WAKE_PENDING: &str = r#"EXISTS (
    SELECT 1 FROM workflow_outbox o
     WHERE o.outbox_kind = 'OWNER_ASSISTANCE_WAKE'
       AND o.event_key = 'owner-assistance:' || r.assistance_case_id::text
       AND o.payload->>'ownerPrincipalId' = r.owner_principal_id::text
       AND o.delivered_at IS NULL AND o.dead_lettered_at IS NULL
)"#;

// Batch hint only. After A -> B -> A the stored obligation may still name
// B, or name A with an old epoch. Match the first wake to today's recipient.
// Actual allocation and delivery still take the locked Owner/epoch fence.
const CURRENT_RECIPIENT: &str = r#"
    SELECT f.assistance_case_id, b.principal_id AS owner_principal_id, e.eligibility_epoch
    FROM domain_role_bindings b
    JOIN workflow_m5_epochs e ON e.domain_id = b.domain_id
    JOIN domains d ON d.domain_id = b.domain_id AND d.enabled
    JOIN principals p ON p.principal_id = b.principal_id AND p.enabled
    WHERE b.domain_id = f.domain_id AND b.role_key = 'DOMAIN_OWNER' AND b.enabled
"#;

async fn first_wake_pending(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
    owner: Uuid,
) -> Result<bool, FollowupError> {
    sqlx::query_scalar(&format!(
        "SELECT {FIRST_WAKE_PENDING}
           FROM (VALUES ($1::uuid, $2::uuid)) r(assistance_case_id, owner_principal_id)"
    ))
    .bind(case_id)
    .bind(owner)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)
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
    scope: FollowupScope,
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
    Ok(row.filter(|row| scope.includes(row.domain_id, row.workflow_instance_id)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiscoverOutcome {
    Inserted,
    Skipped,
    Ineligible,
}

async fn discover_one_case(
    pool: &PgPool,
    case_id: Uuid,
    scope: FollowupScope,
) -> Result<DiscoverOutcome, FollowupError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    if !scope.pin_authority(&mut tx).await? {
        return Ok(DiscoverOutcome::Ineligible);
    }
    let Some(facts) = lock_open_case(&mut tx, case_id, scope).await? else {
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
    if scope
        .eligible_locked(&mut tx, case_id, fence)
        .await?
        .is_none()
    {
        return Ok(DiscoverOutcome::Ineligible);
    }
    let now = database_now(&mut tx).await?;
    if !scope.allows_owner(fence.owner_principal_id, fence.eligibility_epoch, now) {
        return Ok(DiscoverOutcome::Ineligible);
    }
    let mut plan = initial_plan(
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
    // First discovery after the deadline still hands off immediately.
    // Do not allocate a second delivery key to the same pending recipient.
    if let Some(allocation) = &plan.initial_round {
        if first_wake_pending(&mut tx, case_id, allocation.owner_principal_id).await? {
            plan.initial_round = None;
            plan.obligation.round = 0;
        }
    }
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

async fn progress_one_case(
    pool: &PgPool,
    case_id: Uuid,
    scope: FollowupScope,
) -> Result<ProgressOutcome, FollowupError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    if !scope.pin_authority(&mut tx).await? {
        return Ok(ProgressOutcome::Ineligible);
    }
    let Some(facts) = lock_open_case(&mut tx, case_id, scope).await? else {
        return Ok(ProgressOutcome::Ineligible);
    };
    let Some(obligation) = lock_obligation(&mut tx, case_id).await? else {
        return Ok(ProgressOutcome::Skipped);
    };
    if !scope.includes(
        obligation.coordinates.domain_id,
        obligation.coordinates.workflow_instance_id,
    ) {
        return Ok(ProgressOutcome::Ineligible);
    }
    let fence = current_owner_fence(&mut tx, facts.domain_id).await?;
    let unresolved = match fence.owner_principal_id {
        Some(owner) => {
            unresolved_for_owner(&mut tx, case_id, owner).await?
                || first_wake_pending(&mut tx, case_id, owner).await?
        }
        None => false,
    };
    if scope
        .eligible_locked(&mut tx, case_id, fence)
        .await?
        .is_none()
    {
        return Ok(ProgressOutcome::Ineligible);
    }
    let now = database_now(&mut tx).await?;
    if !scope.allows_owner(
        obligation.owner_principal_id,
        obligation.eligibility_epoch,
        now,
    ) {
        return Ok(ProgressOutcome::Ineligible);
    }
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
    scope: FollowupScope,
) -> Result<(), FollowupError> {
    let (domain, instance) = scope.filters();
    let selected = technical::discovery_guard(scope);
    let query = format!(
        "SELECT c.assistance_case_id, c.created_at
           FROM workflow_assistance_cases c
           JOIN workflow_instances wi ON wi.workflow_instance_id = c.workflow_instance_id
          WHERE {OPEN_CASE_FILTER}
            AND ($4::uuid IS NULL OR (wi.domain_id = $4 AND wi.workflow_instance_id = $5))
            AND {selected}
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
            .bind(domain)
            .bind(instance)
            .bind(scope.technical_pin())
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
            match discover_one_case(pool, row.assistance_case_id, scope).await {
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
    scope: FollowupScope,
) -> Result<(), FollowupError> {
    let (domain, instance) = scope.filters();
    let selected = technical::progress_guard(scope);
    // Exclude a held first wake before LIMIT only when plan_progress
    // has no work. A stale fence can still require a first freeze or the
    // third-round handoff. The hard deadline always bypasses this hint.
    let query = format!(
        "SELECT f.assistance_case_id, f.deadline_at
           FROM workflow_owner_followups f
           JOIN workflow_assistance_cases c
             ON c.assistance_case_id = f.assistance_case_id
           JOIN workflow_instances wi
             ON wi.workflow_instance_id = f.workflow_instance_id
          WHERE f.state IN ('WAITING', 'PENDING')
            AND ($4::uuid IS NULL OR (wi.domain_id = $4 AND wi.workflow_instance_id = $5))
            AND {selected}
            AND (f.deadline_at <= clock_timestamp()
                 OR (f.state = 'WAITING' AND f.next_check_at <= clock_timestamp()
                     AND NOT EXISTS (
                         SELECT 1 FROM ({CURRENT_RECIPIENT}) r
                          WHERE {FIRST_WAKE_PENDING}
                            AND ((r.owner_principal_id = f.owner_principal_id
                                  AND r.eligibility_epoch = f.eligibility_epoch)
                                 OR (f.round + 1 < {MAX_FOLLOWUP_ROUNDS}
                                     AND (f.round = 0 OR EXISTS (
                                         SELECT 1 FROM workflow_owner_followup_rounds old
                                          WHERE old.assistance_case_id = f.assistance_case_id
                                            AND old.round = f.round AND old.frozen_at IS NOT NULL)))))))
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
            .bind(domain)
            .bind(instance)
            .bind(scope.technical_pin())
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
            match progress_one_case(pool, row.assistance_case_id, scope).await {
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
    rediscover_batch_in(pool, FollowupScope::All).await
}

pub async fn rediscover_batch_in(
    pool: &PgPool,
    scope: FollowupScope,
) -> Result<RediscoveryStats, FollowupError> {
    let mut stats = RediscoveryStats::default();
    discover_new_cases(pool, REDISCOVERY_BATCH_LIMIT, &mut stats, scope).await?;
    progress_due_obligations(pool, REDISCOVERY_BATCH_LIMIT, &mut stats, scope).await?;
    Ok(stats)
}

// ---------------------------------------------------------------------------
// CTR-OF-007: independent follow-up delivery claim / ACK / failure hooks.
//
// Claiming commits the IN_FLIGHT intent before any HTTP I/O, so the peer can
// read back the target, round, reason, obligation state and next check. The
// claim transaction and the post-I/O ACK/failure transaction are both short:
// no database lock or connection is held while a token or POST request is in
// flight.
// ---------------------------------------------------------------------------

#[derive(Debug, sqlx::FromRow)]
struct DeliveryCandidate {
    assistance_case_id: Uuid,
    round: i16,
}

#[derive(Debug, sqlx::FromRow)]
struct DeliveryCaseRow {
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
}

#[derive(Debug, sqlx::FromRow)]
struct DeliveryInstanceRow {
    domain_id: Uuid,
}

/// One claimed round ready for exactly one HTTP attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowupDeliveryClaim {
    pub case_id: Uuid,
    pub round_no: u8,
    pub attempt_count: u8,
    pub request: OwnerFollowupRequest,
    pub request_key: String,
    binding: technical::ClaimBinding,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FollowupClaimBatch {
    pub claims: Vec<FollowupDeliveryClaim>,
    pub invalidated: u64,
    pub failed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowupAckOutcome {
    Recorded { obligation_updated: bool },
    AlreadyAcked,
    Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowupDeliveryFailureKind {
    Retryable,
    DeterministicStop,
}

enum ClaimOutcome {
    Claimed(FollowupDeliveryClaim),
    Invalidated,
    Skipped,
}

async fn lock_obligation_wait(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
) -> Result<Option<FollowupObligation>, FollowupError> {
    let row: Option<ObligationRow> = sqlx::query_as(&format!(
        "SELECT {OBLIGATION_COLUMNS} FROM workflow_owner_followups
          WHERE assistance_case_id = $1
          FOR UPDATE"
    ))
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    row.map(ObligationRow::try_into_domain).transpose()
}

async fn lock_round_wait(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
    round: u8,
) -> Result<Option<FollowupRound>, FollowupError> {
    let row: Option<RoundRow> = sqlx::query_as(&format!(
        "SELECT {ROUND_COLUMNS} FROM workflow_owner_followup_rounds
          WHERE assistance_case_id = $1 AND round = $2
          FOR UPDATE"
    ))
    .bind(case_id)
    .bind(i16::from(round))
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    row.map(RoundRow::try_into_domain).transpose()
}

async fn lock_delivery_case_and_instance(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
) -> Result<Option<(DeliveryCaseRow, DeliveryInstanceRow)>, FollowupError> {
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
    let instance: Option<DeliveryInstanceRow> = sqlx::query_as(
        "SELECT domain_id FROM workflow_instances
          WHERE workflow_instance_id = $1
          FOR SHARE SKIP LOCKED",
    )
    .bind(instance_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let Some(instance) = instance else {
        return Ok(None);
    };
    let case_row: Option<DeliveryCaseRow> = sqlx::query_as(
        "SELECT workflow_instance_id, node_visit_id
           FROM workflow_assistance_cases
          WHERE assistance_case_id = $1
          FOR UPDATE SKIP LOCKED",
    )
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(case_row.map(|case_row| (case_row, instance)))
}

async fn lock_delivery_case_and_instance_wait(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
) -> Result<Option<(DeliveryCaseRow, DeliveryInstanceRow)>, FollowupError> {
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
    let instance: Option<DeliveryInstanceRow> = sqlx::query_as(
        "SELECT domain_id FROM workflow_instances
          WHERE workflow_instance_id = $1
          FOR SHARE",
    )
    .bind(instance_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let Some(instance) = instance else {
        return Ok(None);
    };
    let case_row: Option<DeliveryCaseRow> = sqlx::query_as(
        "SELECT workflow_instance_id, node_visit_id
           FROM workflow_assistance_cases
          WHERE assistance_case_id = $1
          FOR SHARE",
    )
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(case_row.map(|case_row| (case_row, instance)))
}

async fn claim_one_followup_round(
    pool: &PgPool,
    case_id: Uuid,
    round_no: u8,
    scope: FollowupScope,
) -> Result<ClaimOutcome, FollowupError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    if !scope.pin_authority(&mut tx).await? {
        return Ok(ClaimOutcome::Skipped);
    }
    let Some((case_row, instance)) = lock_delivery_case_and_instance(&mut tx, case_id).await?
    else {
        return Ok(ClaimOutcome::Skipped);
    };
    if !scope.includes(instance.domain_id, case_row.workflow_instance_id) {
        return Ok(ClaimOutcome::Skipped);
    }
    let Some(obligation) = lock_obligation(&mut tx, case_id).await? else {
        return Ok(ClaimOutcome::Skipped);
    };
    let fence = current_owner_fence(&mut tx, instance.domain_id).await?;
    let Some(mut round) = lock_round(&mut tx, case_id, round_no).await? else {
        return Ok(ClaimOutcome::Skipped);
    };
    let Some(binding) = scope.eligible_locked(&mut tx, case_id, fence).await? else {
        return Ok(ClaimOutcome::Skipped);
    };
    let now = database_now(&mut tx).await?;
    if !scope.allows_owner(Some(round.owner_principal_id), round.eligibility_epoch, now)
        || !scope.allows_owner(
            obligation.owner_principal_id,
            obligation.eligibility_epoch,
            now,
        )
    {
        return Ok(ClaimOutcome::Skipped);
    }

    let coordinates = obligation.coordinates;
    if !scope.includes(coordinates.domain_id, coordinates.workflow_instance_id)
        || !scope.includes(
            round.coordinates.domain_id,
            round.coordinates.workflow_instance_id,
        )
    {
        return Ok(ClaimOutcome::Skipped);
    }
    let r_matches_case = coordinates.assistance_case_id == case_id
        && coordinates.workflow_instance_id == case_row.workflow_instance_id
        && coordinates.node_visit_id == case_row.node_visit_id
        && coordinates.domain_id == instance.domain_id
        && round.coordinates == coordinates;
    let open_and_ordinary: bool = if r_matches_case {
        sqlx::query_scalar(&format!(
            "SELECT EXISTS (
                SELECT 1
                  FROM workflow_assistance_cases c
                  JOIN workflow_instances wi
                    ON wi.workflow_instance_id = c.workflow_instance_id
                 WHERE c.assistance_case_id = $1
                   AND {OPEN_CASE_FILTER}
            )"
        ))
        .bind(case_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?
    } else {
        false
    };

    if !open_and_ordinary {
        if freeze_delivery(&mut round, now).map_err(domain)? {
            update_round(&mut tx, &round).await?;
        }
        tx.commit().await.map_err(storage)?;
        return Ok(ClaimOutcome::Invalidated);
    }

    // A crashed worker's IN_FLIGHT lease is released as a failed attempt
    // before eligibility is re-evaluated; the attempt count stays bounded.
    if round.delivery_state == RoundDeliveryState::InFlight {
        if release_expired_lease(&mut round, now).map_err(domain)? {
            update_round(&mut tx, &round).await?;
        }
    }

    match delivery_eligibility(
        &obligation,
        &round,
        fence.owner_principal_id,
        fence.eligibility_epoch,
        now,
    ) {
        FollowupSendEligibility::Stale => {
            if freeze_delivery(&mut round, now).map_err(domain)? {
                update_round(&mut tx, &round).await?;
            }
            tx.commit().await.map_err(storage)?;
            Ok(ClaimOutcome::Invalidated)
        }
        FollowupSendEligibility::NotDue => {
            tx.commit().await.map_err(storage)?;
            Ok(ClaimOutcome::Skipped)
        }
        FollowupSendEligibility::Sendable => {
            // Recheck the current locked recipient, including old UNSENT rows
            // created before this fence. Never charge an attempt for a hold.
            if first_wake_pending(&mut tx, case_id, round.owner_principal_id).await? {
                tx.commit().await.map_err(storage)?;
                return Ok(ClaimOutcome::Skipped);
            }
            let request = OwnerFollowupRequest::from_round(&round).map_err(domain)?;
            let request_key = request.request_key();
            claim_delivery(&mut round, now, FOLLOWUP_DELIVERY_LEASE_SECONDS).map_err(domain)?;
            update_round(&mut tx, &round).await?;
            let attempt_count = round.attempt_count;
            tx.commit().await.map_err(storage)?;
            Ok(ClaimOutcome::Claimed(FollowupDeliveryClaim {
                binding,
                case_id,
                round_no,
                attempt_count,
                request,
                request_key,
            }))
        }
    }
}

/// Claim due follow-up rounds, each in its own short transaction. A stale row
/// is invalidated (frozen) immediately; contended or failing rows never block
/// later candidates in the batch.
pub async fn claim_due_followup_rounds(
    pool: &PgPool,
    limit: i64,
) -> Result<FollowupClaimBatch, FollowupError> {
    claim_due_followup_rounds_in(pool, limit, FollowupScope::All).await
}

pub async fn claim_due_followup_rounds_in(
    pool: &PgPool,
    limit: i64,
    scope: FollowupScope,
) -> Result<FollowupClaimBatch, FollowupError> {
    let (domain, instance) = scope.filters();
    let selected = technical::claim_guard(scope);
    // Filter held sends before LIMIT so they cannot starve a later Case.
    // Expired leases, superseded rounds and closed Cases must still reach
    // the normal release/invalidation path even if their first wake is held.
    let candidates: Vec<DeliveryCandidate> = sqlx::query_as(&format!(
        "SELECT assistance_case_id, round
           FROM workflow_owner_followup_rounds f
          WHERE frozen_at IS NULL
            AND ($2::uuid IS NULL OR (f.domain_id = $2 AND f.workflow_instance_id = $3))
            AND {selected}
            AND ((delivery_state = 'UNSENT' AND next_delivery_at <= clock_timestamp()
                  AND NOT (EXISTS (
                       SELECT 1 FROM ({CURRENT_RECIPIENT}) r
                        WHERE r.owner_principal_id = f.owner_principal_id
                          AND r.eligibility_epoch = f.eligibility_epoch
                          AND {FIRST_WAKE_PENDING})
                       AND EXISTS (
                          SELECT 1 FROM workflow_owner_followups h
                          JOIN workflow_assistance_cases c
                            ON c.assistance_case_id = h.assistance_case_id
                          JOIN workflow_instances wi
                            ON wi.workflow_instance_id = h.workflow_instance_id
                         WHERE h.assistance_case_id = f.assistance_case_id
                           AND h.round = f.round AND h.reason = f.reason
                           AND (f.reason = 'DEADLINE' OR h.deadline_at > clock_timestamp())
                           AND {OPEN_CASE_FILTER})))
              OR (delivery_state = 'IN_FLIGHT' AND lease_expires_at <= clock_timestamp()))
          ORDER BY COALESCE(next_delivery_at, lease_expires_at),
                   assistance_case_id, round
          LIMIT $1"
    ))
    .bind(limit)
    .bind(domain)
    .bind(instance)
    .bind(scope.technical_pin())
    .fetch_all(pool)
    .await
    .map_err(storage)?;
    let mut batch = FollowupClaimBatch::default();
    for candidate in candidates {
        let round_no = match u8::try_from(candidate.round) {
            Ok(round_no) if (1..=3).contains(&round_no) => round_no,
            _ => {
                batch.failed += 1;
                continue;
            }
        };
        match claim_one_followup_round(pool, candidate.assistance_case_id, round_no, scope).await {
            Ok(ClaimOutcome::Claimed(claim)) => batch.claims.push(claim),
            Ok(ClaimOutcome::Invalidated) => batch.invalidated += 1,
            Ok(ClaimOutcome::Skipped) => {}
            Err(error) => {
                batch.failed += 1;
                tracing::warn!(
                    case_id = %candidate.assistance_case_id,
                    round = round_no,
                    error = %error,
                    "owner followup delivery claim failed"
                );
            }
        }
    }
    Ok(batch)
}

/// Record a durable HTTP 200 acknowledgement. The original Case/instance/
/// visit and exact supplementary key are re-verified under short locks before
/// the ACK is committed; the obligation is updated only while the round is
/// current and not already solidified `GOV_REQUIRED`. A late ACK for an old
/// round reconciles only that round.
pub async fn record_followup_ack(
    pool: &PgPool,
    case_id: Uuid,
    round_no: u8,
    request_key: &str,
) -> Result<FollowupAckOutcome, FollowupError> {
    record_ack(pool, case_id, round_no, request_key, None).await
}

async fn record_ack(
    pool: &PgPool,
    case_id: Uuid,
    round_no: u8,
    request_key: &str,
    claim: Option<&FollowupDeliveryClaim>,
) -> Result<FollowupAckOutcome, FollowupError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    // A receipt still reconciles the old delivery if authority is no longer
    // available. It must not advance the obligation under a new route.
    let pinned = if let Some(scope) = claim.and_then(|sent| sent.binding.technical()) {
        scope.pin_authority(&mut tx).await?
    } else {
        true
    };
    let Some((case_row, instance)) = lock_delivery_case_and_instance_wait(&mut tx, case_id).await?
    else {
        return Ok(FollowupAckOutcome::Skipped);
    };
    let Some(obligation) = lock_obligation_wait(&mut tx, case_id).await? else {
        return Ok(FollowupAckOutcome::Skipped);
    };
    let Some(mut round) = lock_round_wait(&mut tx, case_id, round_no).await? else {
        return Ok(FollowupAckOutcome::Skipped);
    };
    if round.coordinates.assistance_case_id != case_id
        || round.coordinates.workflow_instance_id != case_row.workflow_instance_id
        || round.coordinates.node_visit_id != case_row.node_visit_id
        || round.coordinates.domain_id != instance.domain_id
        || round.round != round_no
    {
        return Err(FollowupError::Conflict(
            "followup acknowledgement coordinates mismatch".into(),
        ));
    }
    let expected_key =
        followup_request_key(case_id, round.owner_principal_id, round.round).map_err(domain)?;
    if request_key != expected_key {
        return Err(FollowupError::Conflict(
            "followup acknowledgement key mismatch".into(),
        ));
    }
    let fence = current_owner_fence(&mut tx, instance.domain_id).await?;
    let current = match claim {
        Some(sent) if pinned => sent.still_current(&mut tx, &obligation, &round, fence).await?,
        _ => pinned,
    };
    let now = database_now(&mut tx).await?;
    let acknowledged = acknowledge_delivery(&mut round, now).map_err(domain)?;
    if !acknowledged {
        tx.commit().await.map_err(storage)?;
        return Ok(FollowupAckOutcome::AlreadyAcked);
    }
    update_round(&mut tx, &round).await?;
    if !current {
        tx.commit().await.map_err(storage)?;
        return Ok(FollowupAckOutcome::Recorded { obligation_updated: false });
    }
    let mut obligation_updated = false;
    if let Some(next) = obligation_after_ack(
        &obligation,
        &round,
        fence.owner_principal_id,
        fence.eligibility_epoch,
        now,
    ) {
        if !update_obligation(&mut tx, &next).await? {
            return Err(FollowupError::Conflict(
                "followup obligation changed before acknowledgement".into(),
            ));
        }
        obligation_updated = true;
    }
    tx.commit().await.map_err(storage)?;
    Ok(FollowupAckOutcome::Recorded { obligation_updated })
}

/// Release one failed delivery attempt. The delivery state alone drives the
/// 15s/60s backoff or immediate `EXHAUSTED` stop; the obligation row is never
/// touched, so a solidified `GOV_REQUIRED` handoff can never revert.
pub async fn record_followup_failure(
    pool: &PgPool,
    case_id: Uuid,
    round_no: u8,
    attempt_count: u8,
    kind: FollowupDeliveryFailureKind,
) -> Result<bool, FollowupError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    let Some(mut round) = lock_round_wait(&mut tx, case_id, round_no).await? else {
        return Ok(false);
    };
    // A stale result from an older attempt must never settle a newer claim.
    if round.delivery_state != RoundDeliveryState::InFlight
        || round.attempt_count != attempt_count
    {
        return Ok(false);
    }
    let now = database_now(&mut tx).await?;
    match kind {
        FollowupDeliveryFailureKind::Retryable => fail_delivery(&mut round, now).map_err(domain)?,
        FollowupDeliveryFailureKind::DeterministicStop => {
            stop_delivery(&mut round, now).map_err(domain)?
        }
    }
    update_round(&mut tx, &round).await?;
    tx.commit().await.map_err(storage)?;
    Ok(true)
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

    fn projection_coords() -> FollowupCoordinates {
        FollowupCoordinates {
            domain_id: Uuid::new_v4(),
            workflow_instance_id: Uuid::new_v4(),
            node_visit_id: Uuid::new_v4(),
            assistance_case_id: Uuid::new_v4(),
        }
    }

    fn projection_fence(owner: Option<Uuid>, epoch: i64) -> OwnerFence {
        OwnerFence {
            owner_principal_id: owner,
            eligibility_epoch: epoch,
        }
    }

    fn projection_obligation(
        coords: FollowupCoordinates,
        owner: Uuid,
        epoch: i64,
        state: FollowupState,
        round: u8,
    ) -> FollowupObligation {
        FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: epoch,
            round,
            state,
            reason: if state == FollowupState::GovRequired {
                FollowupReason::Deadline
            } else {
                FollowupReason::Recheck
            },
            deadline_at: t(60),
            next_check_at: if state == FollowupState::GovRequired {
                None
            } else {
                Some(t(30))
            },
            created_at: t(0),
            updated_at: t(15),
        }
    }

    #[test]
    fn ctr_of_006_store_projection_visibility_and_owner_change_isolation() {
        use crate::domain::workflow_instance::owner_followup::OwnerFollowupGapKind;

        let coords = projection_coords();
        let old_owner = Uuid::new_v4();
        let new_owner = Uuid::new_v4();
        let obligation = projection_obligation(
            coords,
            old_owner,
            2,
            FollowupState::Pending,
            1,
        );

        let own = compose_projection(
            coords,
            Some(obligation.clone()),
            &[],
            projection_fence(Some(old_owner), 2),
            old_owner,
            t(20),
            false,
            false,
        );
        assert_eq!(own.owner_followup.as_ref().unwrap().round, 1);
        assert!(own.owner_followup_gap.is_none());

        // An actor who is not the current enabled Owner receives nothing.
        let unauthorized = compose_projection(
            coords,
            Some(obligation.clone()),
            &[],
            projection_fence(Some(old_owner), 2),
            new_owner,
            t(20),
            true,
            true,
        );
        assert_eq!(unauthorized, OwnerFollowupProjection::default());

        // The replacement Owner sees only the takeover gap, never the old round.
        let takeover = compose_projection(
            coords,
            Some(obligation.clone()),
            &[],
            projection_fence(Some(new_owner), 3),
            new_owner,
            t(20),
            true,
            true,
        );
        assert!(takeover.owner_followup.is_none());
        let gap = takeover.owner_followup_gap.expect("takeover gap");
        assert_eq!(gap.kind, OwnerFollowupGapKind::AuthorityMissing);

        // A -> B -> A with a newer epoch still hides the old round.
        let restored = compose_projection(
            coords,
            Some(obligation),
            &[],
            projection_fence(Some(old_owner), 4),
            old_owner,
            t(20),
            false,
            false,
        );
        assert!(restored.owner_followup.is_none());
        assert_eq!(
            restored.owner_followup_gap.unwrap().kind,
            OwnerFollowupGapKind::AuthorityMissing
        );
    }

    #[test]
    fn ctr_of_006_store_projection_prioritizes_unresolved_delivery_over_source() {
        use crate::domain::workflow_instance::owner_followup::OwnerFollowupGapKind;

        let coords = projection_coords();
        let owner = Uuid::new_v4();
        let obligation = projection_obligation(
            coords,
            owner,
            1,
            FollowupState::Pending,
            1,
        );

        let mut in_flight = FollowupRound::unsent(
            coords,
            1,
            owner,
            1,
            FollowupReason::Recheck,
            t(15),
        )
        .unwrap();
        in_flight.attempt_count = 1;
        in_flight.delivery_state = RoundDeliveryState::InFlight;
        let with_unresolved = compose_projection(
            coords,
            Some(obligation.clone()),
            &[in_flight],
            projection_fence(Some(owner), 1),
            owner,
            t(20),
            true,
            true,
        );
        assert_eq!(
            with_unresolved.owner_followup_gap.unwrap().kind,
            OwnerFollowupGapKind::DeliveryUnknown
        );

        let mut acked = FollowupRound::unsent(
            coords,
            1,
            owner,
            1,
            FollowupReason::Recheck,
            t(15),
        )
        .unwrap();
        acked.attempt_count = 1;
        acked.delivery_state = RoundDeliveryState::Acked;
        acked.acked_at = Some(t(16));
        let resolved_delivery = compose_projection(
            coords,
            Some(obligation.clone()),
            &[acked],
            projection_fence(Some(owner), 1),
            owner,
            t(20),
            true,
            true,
        );
        assert_eq!(
            resolved_delivery.owner_followup_gap.unwrap().kind,
            OwnerFollowupGapKind::SourceUnverified
        );

        let unattempted = FollowupRound::unsent(
            coords,
            1,
            owner,
            1,
            FollowupReason::Recheck,
            t(15),
        )
        .unwrap();
        let no_gap = compose_projection(
            coords,
            Some(obligation),
            &[unattempted],
            projection_fence(Some(owner), 1),
            owner,
            t(20),
            false,
            true,
        );
        assert!(no_gap.owner_followup.is_some());
        assert!(
            no_gap.owner_followup_gap.is_none(),
            "a healthy waiting obligation stays quiet until reconcile or handoff"
        );
    }
}
