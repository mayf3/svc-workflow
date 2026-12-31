//! CTR-OF-005/007. A scoped installation is a restriction on discovery,
//! progression and delivery. It is never an Owner credential. No rule here
//! classifies, accepts, resolves or establishes absence of external effects.
use super::{storage, FollowupError, FollowupScope, OwnerFence, OPEN_CASE_FILTER};
use crate::application::workflow_instance::{
    execution_escalation::compute_escalation_request_hash,
    execution_receipt::{Lookup, REASON},
};
use crate::store::postgres::{publication, workflow_instance_repository::execution_receipt};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TechnicalBinding {
    pub(super) domain: Uuid,
    version: Uuid,
    node: Uuid,
    owner: Uuid,
    scheduler: Uuid,
    epoch: i64,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
}

fn uuid(s: &str) -> Option<Uuid> {
    let id = Uuid::parse_str(s).ok()?;
    (!id.is_nil() && id.to_string() == s).then_some(id)
}
fn positive(s: &str) -> Option<i64> {
    let n = s.parse::<i64>().ok()?;
    (n > 0 && n.to_string() == s).then_some(n)
}

impl FollowupScope {
    /// A single atomic setting. Older parsers and incomplete settings stay off.
    /// The two times are UTC epoch milliseconds, with an exclusive upper bound.
    pub fn technical(flag: &str) -> Option<Self> {
        let mut parts = flag.strip_prefix("technical:")?.split(':');
        let s = TechnicalBinding {
            domain: uuid(parts.next()?)?,
            version: uuid(parts.next()?)?,
            node: uuid(parts.next()?)?,
            owner: uuid(parts.next()?)?,
            scheduler: uuid(parts.next()?)?,
            epoch: positive(parts.next()?)?,
            since: DateTime::from_timestamp_millis(positive(parts.next()?)?)?,
            until: DateTime::from_timestamp_millis(positive(parts.next()?)?)?,
        };
        (parts.next().is_none()
            && s.owner != s.scheduler
            && s.epoch <= 9_007_199_254_740_991
            && s.since < s.until
            && s.until.timestamp_millis() <= 253_402_300_799_999)
            .then_some(Self::Technical(s))
    }

    pub(crate) fn live_for_send(self, owner: Uuid, now: DateTime<Utc>) -> bool {
        match self {
            Self::Technical(s) => owner == s.owner && s.since <= now && now < s.until,
            _ => true,
        }
    }
    pub(super) fn technical_pin(self) -> Option<Value> {
        match self {
            Self::Technical(s) => Some(json!({
               "domain_id":s.domain,"version_id":s.version,"node_id":s.node,"owner_id":s.owner,
               "actor_id":s.scheduler,"epoch":s.epoch,"starts_at":s.since,"ends_at":s.until
            })),
            Self::All | Self::Instance { .. } => None,
        }
    }

    // Use the existing identity -> domain -> instance -> case lock order.
    // Never wait on a publisher while holding a queue row.
    pub(super) async fn pin_authority(
        self,
        tx: &mut Transaction<'_, Postgres>,
    ) -> Result<bool, FollowupError> {
        let Self::Technical(s) = self else {
            return Ok(true);
        };
        sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
            .execute(&mut **tx)
            .await
            .map_err(storage)?;
        publication::identity_snapshot(tx).await.map_err(storage)?;
        sqlx::query_scalar(
            "SELECT pg_try_advisory_xact_lock_shared(51304,hashtext($1::uuid::text))",
        )
        .bind(s.domain)
        .fetch_one(&mut **tx)
        .await
        .map_err(storage)
    }

    pub(super) fn allows_owner(self, owner: Option<Uuid>, epoch: i64, now: DateTime<Utc>) -> bool {
        match self {
            Self::Technical(s) => {
                owner == Some(s.owner) && epoch == s.epoch && s.since <= now && now < s.until
            }
            _ => true,
        }
    }

    /// Repeat the selection after locking. The internal predicate from the
    /// original escalation validates command hashes and all four digests.
    /// No principal is impersonated and no receipt is issued or disclosed.
    pub(super) async fn eligible_locked(
        self,
        tx: &mut Transaction<'_, Postgres>,
        case_id: Uuid,
        fence: OwnerFence,
    ) -> Result<Option<ClaimBinding>, FollowupError> {
        let Self::Technical(s) = self else {
            return Ok(Some(ClaimBinding::Existing));
        };
        if fence.owner_principal_id != Some(s.owner) || fence.eligibility_epoch != s.epoch {
            return Ok(None);
        }
        let query = format!(
            "SELECT idempotency_key,workflow_instance_id,node_visit_id,activation_id,support,decision_revision FROM ({}) matched",
            technical_source("$1"," AND c.assistance_case_id=$2")
        );
        let row: Option<(String, Uuid, Uuid, Uuid, Value, i32)> = sqlx::query_as(&query)
            .bind(self.technical_pin())
            .bind(case_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(storage)?;
        let Some((
            idempotency_key,
            workflow_instance_id,
            node_visit_id,
            dispatch_intent_id,
            support,
            revision,
        )) = row
        else {
            return Ok(None);
        };
        let (Some(n), Some(last)) = (
            support["attemptCount"].as_i64(),
            support["lastAttemptId"].as_str(),
        ) else {
            return Ok(None);
        };
        if !(1..=9_007_199_254_740_991).contains(&n)
            || !lower_hex(&idempotency_key, 64)
            || !last
                .strip_prefix("wfeat-")
                .is_some_and(|v| lower_hex(v, 24))
        {
            return Ok(None);
        }
        let q = Lookup {
            idempotency_key,
            workflow_instance_id,
            node_visit_id,
            dispatch_intent_id,
            attempt_count: n,
            last_attempt_id: last.to_string(),
        };
        let hash = compute_escalation_request_hash(
            &workflow_instance_id,
            &node_visit_id,
            REASON,
            Some(n),
            Some(last),
            Some(dispatch_intent_id),
        )
        .map_err(|_| unavailable())?;
        let issued = execution_receipt::matching(tx, s.scheduler, &q, &hash)
            .await
            .map_err(|_| unavailable())?;
        Ok(issued
            .is_some_and(|e| {
                e.assistance_case_id == case_id
                    && e.owner_principal_id == s.owner
                    && e.requested_by_principal_id == s.scheduler
            })
            .then_some(ClaimBinding::Technical(s, revision)))
    }
}

fn lower_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn unavailable() -> FollowupError {
    FollowupError::StorageError("unable to verify original escalation".into())
}

// Only fixed SQL identifiers and parameter indices supplied by this module.
// The installation is bound as data, never interpolated into the statement.
pub(super) fn discovery_guard(scope: FollowupScope) -> String {
    guard(scope, "$6", "TRUE", "c")
}
pub(super) fn progress_guard(scope: FollowupScope) -> String {
    due_guard(scope, "$6")
}
pub(super) fn claim_guard(scope: FollowupScope) -> String {
    due_guard(scope, "$4")
}
fn due_guard(scope: FollowupScope, param: &str) -> String {
    guard(
        scope,
        param,
        &format!(
            "f.owner_principal_id=({param}::jsonb->>'owner_id')::uuid
        AND f.eligibility_epoch=({param}::jsonb->>'epoch')::bigint"
        ),
        "f",
    )
}
fn guard(scope: FollowupScope, param: &str, bound: &str, alias: &str) -> String {
    // Existing installations must neither plan these joins nor depend on their rows.
    if !matches!(scope, FollowupScope::Technical(_)) {
        return format!("{param}::jsonb IS NULL");
    }
    format!(
        "({bound} AND {alias}.assistance_case_id IN (SELECT assistance_case_id FROM ({}) matched))",
        technical_source(param, "")
    )
}

// A managed birth alone is insufficient. Join the original scheduler,
// admission, linked request, dispatch, current named route and its custody.
// The outer predicates only narrow the existing open-case rules.
fn technical_source(param: &str, by_case: &str) -> String {
    // Keep each stage small. Do not let the planner merge the authorization,
    // open-case, receipt and outer queue joins into a single search space.
    format!(
        r#"
 WITH authority AS MATERIALIZED (
    SELECT cfg.*
      FROM jsonb_to_record({param}::jsonb) AS cfg(domain_id uuid,version_id uuid,node_id uuid,
           owner_id uuid,actor_id uuid,epoch bigint,starts_at timestamptz,ends_at timestamptz)
      JOIN domains d ON d.domain_id=cfg.domain_id AND d.enabled
      JOIN workflow_m5_epochs ep ON ep.domain_id=cfg.domain_id AND ep.eligibility_epoch=cfg.epoch
      JOIN domain_role_bindings own ON own.domain_id=cfg.domain_id AND own.role_key='DOMAIN_OWNER'
           AND own.principal_id=cfg.owner_id AND own.enabled
      JOIN principals holder ON holder.principal_id=cfg.owner_id AND holder.enabled AND holder.principal_type='AGENT'
      JOIN principals sys ON sys.principal_id=cfg.actor_id AND sys.enabled AND sys.principal_type='AGENT'
      JOIN global_role_bindings gr ON gr.principal_id=sys.principal_id AND gr.enabled AND gr.role_key='GLOBAL_SCHEDULER_READ'
      JOIN workflow_node_definitions n ON n.node_id=cfg.node_id AND n.definition_version_id=cfg.version_id
           AND n.node_type<>'TERMINAL'
     WHERE clock_timestamp() >= cfg.starts_at AND clock_timestamp() < cfg.ends_at
 ), original AS MATERIALIZED (
    SELECT cfg.domain_id,cfg.actor_id,cfg.owner_id,c.assistance_case_id,c.request_command_id,
           c.node_visit_id,v.assignee_principal_id,c.workflow_instance_id,wi.workflow_state_version,
           c.request_payload->'supportingPayload' AS support
      FROM authority cfg
      JOIN workflow_instances wi ON wi.domain_id=cfg.domain_id AND wi.definition_version_id=cfg.version_id
           AND wi.created_at>=cfg.starts_at
      JOIN workflow_assistance_cases c ON c.workflow_instance_id=wi.workflow_instance_id
           AND c.requested_by_principal_id=cfg.actor_id AND c.created_at>=wi.created_at
      JOIN workflow_m5_case_births b ON b.assistance_case_id=c.assistance_case_id AND b.managed
           AND b.rule_version=1 AND b.source='SYSTEM_EXECUTION_ESCALATION' AND b.initial_owner_id=cfg.owner_id
           AND b.workflow_instance_id=wi.workflow_instance_id AND b.domain_id=cfg.domain_id
           AND b.request_command_id=c.request_command_id AND b.node_visit_id=c.node_visit_id
      JOIN workflow_node_visits v ON v.workflow_instance_id=wi.workflow_instance_id AND v.node_visit_id=c.node_visit_id
           AND v.node_id=cfg.node_id AND v.assignee_principal_id NOT IN (cfg.owner_id,cfg.actor_id)
      JOIN principals worker ON worker.principal_id=v.assignee_principal_id AND worker.enabled AND worker.principal_type='AGENT'
     WHERE {OPEN_CASE_FILTER} {by_case}
       AND c.request_payload#>>'{{supportingPayload,source}}'='execution_policy'
       AND c.request_payload#>>'{{supportingPayload,reason}}'='ATTEMPTS_EXHAUSTED'
       AND c.created_at<=clock_timestamp()
 )
 SELECT c.assistance_case_id,outer_cmd.idempotency_key,c.workflow_instance_id,
        c.node_visit_id,a.activation_id,c.support,r.decision_revision
 FROM original c
 JOIN workflow_activations a ON a.workflow_instance_id=c.workflow_instance_id AND a.node_visit_id=c.node_visit_id
      AND a.owner_principal_id=c.assignee_principal_id AND a.activation_kind='DISPATCH_INTENT'
      AND a.activation_id::text=c.support->>'dispatchIntentId'
 JOIN workflow_command_receipts req ON req.command_id=c.request_command_id
      AND req.principal_id=c.actor_id AND req.command_type='REQUEST_WORKFLOW_ASSISTANCE'
      AND req.receipt_status='COMPLETED' AND req.response_status=200
      AND req.response_body=jsonb_build_object('source','execution_policy')
 JOIN workflow_command_receipts outer_cmd ON outer_cmd.principal_id=c.actor_id
      AND outer_cmd.command_type='SYSTEM_EXECUTION_ESCALATION'
      AND req.idempotency_key='policy-req:'||outer_cmd.command_id::text
      AND outer_cmd.receipt_status='COMPLETED' AND outer_cmd.response_status=200
      AND outer_cmd.response_body->>'assistanceCaseId'=c.assistance_case_id::text
      AND outer_cmd.response_body->>'ownerPrincipalId'=c.owner_id::text
 JOIN workflow_events e ON e.workflow_instance_id=c.workflow_instance_id AND e.command_id=req.command_id
      AND e.event_type='ASSISTANCE_REQUESTED' AND e.actor_principal_id=c.actor_id
      AND e.source_node_visit_id=c.node_visit_id AND e.target_node_visit_id=c.node_visit_id
      AND e.event_sequence=c.workflow_state_version AND e.new_workflow_state_version=e.event_sequence
      AND e.event_data->>'assistanceCaseId'=c.assistance_case_id::text
      AND e.event_data->>'newStatus'='OWNER_PENDING'
 JOIN workflow_decision_routings r ON r.assistance_case_id=c.assistance_case_id
      AND r.domain_id=c.domain_id AND r.workflow_instance_id=c.workflow_instance_id AND r.node_visit_id=c.node_visit_id
      AND r.decision_revision=(SELECT max(x.decision_revision) FROM workflow_decision_routings x
                               WHERE x.assistance_case_id=c.assistance_case_id)
      AND r.created_by_principal_id=c.owner_id AND r.classification='TECHNICAL'
      AND r.disposition->>'kind' IN ('TECHNICAL','REPAIR')
      AND r.disposition->>'sourceAuthorityRef'='case:'||c.assistance_case_id::text
      AND r.disposition->>'originalOperationRef'=c.request_command_id::text
      AND r.disposition->>'responsiblePrincipalId'=c.owner_id::text
      AND (NOT (r.disposition ? 'assistanceCaseId') OR r.disposition->>'assistanceCaseId'=c.assistance_case_id::text)
      AND (NOT (r.disposition ? 'requestCommandId') OR r.disposition->>'requestCommandId'=c.request_command_id::text)
      AND r.question_draft IS NULL AND r.question_draft_digest IS NULL
      AND jsonb_typeof(r.evidence_refs)='array' AND r.evidence_refs<>'[]'::jsonb
      AND NOT EXISTS (SELECT FROM jsonb_array_elements(
          CASE WHEN jsonb_typeof(r.evidence_refs)='array' THEN r.evidence_refs ELSE '[]'::jsonb END
      ) ref WHERE jsonb_typeof(ref)<>'object' OR ref='{{}}'::jsonb)
 WHERE NOT EXISTS (SELECT FROM workflow_activation_closures ac WHERE ac.activation_id=a.activation_id)
   AND ((r.custody_state='PENDING_HANDOFF' AND r.custody_responsible_principal_id IS NULL AND r.custody_receipt_ref IS NULL)
        OR (r.custody_state='ACCEPTED' AND r.custody_responsible_principal_id=c.owner_id
            AND EXISTS (SELECT FROM workflow_decision_custody_commits cc
                WHERE cc.assistance_case_id=c.assistance_case_id AND cc.decision_revision=r.decision_revision
                  AND cc.state='ACCEPTED' AND cc.responsible_principal_id=c.owner_id AND cc.receipt_ref=r.custody_receipt_ref)))
 "#
    )
}

// Process-local snapshot. Nothing is added to the request, durable key or
// business payload. An ACCEPTED change within a revision is legitimate,
// but even a new offer to the same recipient cannot reuse this claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClaimBinding {
    Existing,
    Technical(TechnicalBinding, i32),
}

impl ClaimBinding {
    pub(super) fn technical(self) -> Option<FollowupScope> {
        match self {
            Self::Existing => None,
            Self::Technical(s, _) => Some(FollowupScope::Technical(s)),
        }
    }
}

impl super::FollowupDeliveryClaim {
    /// A short read fence after token acquisition. The caller must release
    /// this transaction before HTTP. The peer still checks its own grant.
    pub async fn ready_to_send(
        &self,
        pool: &sqlx::PgPool,
        scope: FollowupScope,
    ) -> Result<bool, FollowupError> {
        let Some(pin) = self.binding.technical() else {
            return Ok(!matches!(scope, FollowupScope::Technical(_)));
        };
        if pin != scope {
            return Ok(false);
        }
        let mut tx = pool.begin().await.map_err(storage)?;
        if !pin.pin_authority(&mut tx).await? {
            return Ok(false);
        }
        let Some((case, instance)) =
            super::lock_delivery_case_and_instance(&mut tx, self.case_id).await?
        else {
            return Ok(false);
        };
        if case.workflow_instance_id != self.request.workflow_instance_id
            || case.node_visit_id != self.request.node_visit_id
            || !scope.includes(instance.domain_id, case.workflow_instance_id)
        {
            return Ok(false);
        }
        let Some(obligation) = super::lock_obligation(&mut tx, self.case_id).await? else {
            return Ok(false);
        };
        let fence = super::current_owner_fence(&mut tx, instance.domain_id).await?;
        let Some(round) = super::lock_round(&mut tx, self.case_id, self.round_no).await? else {
            return Ok(false);
        };
        let valid = self
            .still_current(&mut tx, &obligation, &round, fence)
            .await?;
        tx.commit().await.map_err(storage)?;
        Ok(valid)
    }

    pub(super) async fn still_current(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        obligation: &super::FollowupObligation,
        round: &super::FollowupRound,
        fence: OwnerFence,
    ) -> Result<bool, FollowupError> {
        use crate::domain::workflow_instance::owner_followup::round_fence_matches;
        let Some(scope) = self.binding.technical() else {
            return Ok(true);
        };
        if round.coordinates != obligation.coordinates
            || round.reason != obligation.reason
            || round.delivery_state != super::RoundDeliveryState::InFlight
            || round.attempt_count != self.attempt_count
            || self.round_no != round.round
            || !round_fence_matches(
                round,
                obligation,
                fence.owner_principal_id,
                fence.eligibility_epoch,
            )
            || super::OwnerFollowupRequest::from_round(round).map_err(super::domain)?
                != self.request
            || self.request.request_key() != self.request_key
            || self.request.assistance_case_id != self.case_id
            || scope.eligible_locked(tx, self.case_id, fence).await? != Some(self.binding)
            || super::first_wake_pending(tx, self.case_id, round.owner_principal_id).await?
        {
            return Ok(false);
        }
        let now = super::database_now(tx).await?;
        Ok(
            scope.allows_owner(fence.owner_principal_id, fence.eligibility_epoch, now)
                && round.lease_expires_at.is_some_and(|until| now < until)
                && (round.reason == super::FollowupReason::Deadline
                    || now < obligation.deadline_at),
        )
    }

    /// Keep the exact round and attempt from the request across the POST.
    pub async fn acknowledge(
        &self,
        pool: &sqlx::PgPool,
    ) -> Result<super::FollowupAckOutcome, FollowupError> {
        super::record_ack(
            pool,
            self.case_id,
            self.round_no,
            &self.request_key,
            Some(self),
        )
        .await
    }
}
