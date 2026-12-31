//! FRC-002/003 recovery. A timeout alone is not evidence of completion.
//! Discover actionable work, re-read its fences under lock and commit exactly
//! one recovery action together with its ownership transfer and audits.

pub use super::human_inbox::recovery::ExhaustionRoutes;
use super::{outbox, responsibility_chain as chain};
use sqlx::PgPool;
use uuid::Uuid;

const ACTOR: &str = "wpb-responsibility-worker";
const PAGE: i64 = 256;

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct WorkerStats {
    pub taken_over: u64,
    pub rewound: u64,
    pub wakes_emitted: u64,
    /// End-of-pass gaps. None means that the scan failed, never a zero.
    pub custody_overdue: Option<(i64, i64, i64, i64)>,
    /// Idempotent pointers to existing creator gates. Never serialize the index.
    #[serde(skip)]
    pub exhaustion_routes: Option<ExhaustionRoutes>,
    // Retain the old metric keys. This worker never certifies a closure.
    pub stale_closed: u64,
    pub bounded_exit: u64,
    pub errors: u64,
}

// Duplicate suppression survives lease expiry, process restart and concurrent
// workers. Existing WPB keys also count as prior attempts. An Owner-managed
// intake, nested dependency or STOP must not bypass its own routing protocol.
const TARGET: &str = "
    SELECT c.assistance_case_id, b.principal_id,
           CASE WHEN birth.source='SYSTEM_EXECUTION_ESCALATION'
                THEN COALESCE(c.request_payload #>> '{supportingPayload,reason}','OWNER_ATTENTION_REQUIRED')
                ELSE 'ASSISTANCE_REQUESTED' END AS reason
      FROM workflow_assistance_cases c
      JOIN domain_role_bindings b ON b.domain_id=i.domain_id
          AND b.role_key='DOMAIN_OWNER' AND b.enabled
      JOIN principals p ON p.principal_id=b.principal_id AND p.enabled
      LEFT JOIN workflow_m5_case_births birth ON birth.assistance_case_id=c.assistance_case_id
     WHERE i.execution_class='BUSINESS' AND r.effect_evidence<>'trusted_not_executed'
       AND c.workflow_instance_id=i.workflow_instance_id AND c.node_visit_id=r.node_visit_id
       AND c.status='OWNER_PENDING'
       AND NOT EXISTS (SELECT FROM workflow_owner_obligation_intents x WHERE x.case_id=c.assistance_case_id)
       AND NOT EXISTS (SELECT FROM workflow_owner_managed_instances x WHERE x.workflow_instance_id=i.workflow_instance_id)
       AND NOT EXISTS (SELECT FROM workflow_owner_dependency_origins x WHERE x.created_instance_id=i.workflow_instance_id)
       AND NOT EXISTS (SELECT FROM workflow_outbox o WHERE o.outbox_kind='OWNER_ASSISTANCE_WAKE'
             AND o.event_key='owner-assistance:'||c.assistance_case_id::text)
       AND NOT EXISTS (SELECT FROM workflow_outbox o WHERE o.outbox_kind='OWNER_ASSISTANCE_WAKE'
             AND o.workflow_instance_id=i.workflow_instance_id AND o.event_key LIKE 'wpb-responsibility:%'
             AND o.payload->>'assistanceCaseId'=c.assistance_case_id::text)
     ORDER BY c.created_at,c.assistance_case_id,b.created_at,b.principal_id LIMIT 1";

const DUE: &str = "
    FROM workflow_responsibility_records r
    JOIN workflow_instances i ON i.workflow_instance_id=r.workflow_instance_id
        AND i.current_node_visit_id=r.node_visit_id AND NOT i.cancelled AND i.archived_at IS NULL
    JOIN workflow_custody_credit credit ON credit.workflow_instance_id=i.workflow_instance_id AND credit.remaining>0
    JOIN workflow_node_visits v ON v.node_visit_id=i.current_node_visit_id
        AND v.workflow_instance_id=i.workflow_instance_id
    JOIN workflow_node_definitions n ON n.node_id=v.node_id AND n.node_type<>'TERMINAL'
   WHERE r.status='open' AND r.lease_expires_at < now()
     AND i.execution_class='BUSINESS'
     AND (r.next_eligible_at IS NULL OR r.next_eligible_at <= now())
     AND EXISTS (SELECT FROM domains d WHERE d.domain_id=i.domain_id AND d.enabled)
     AND (r.effect_evidence<>'trusted_not_executed' OR EXISTS (
          SELECT FROM workflow_custody c WHERE c.workflow_instance_id=r.workflow_instance_id
            AND c.node_visit_id=r.node_visit_id AND c.role='SY'
            AND c.reason='LEASE_RECOVERY' AND c.dispatch_eligible_at<=now()
            AND c.next_trigger_at<=now()))
     AND ((r.effect_evidence<>'trusted_not_executed' AND r.dispatch_intent_id IS NULL)
       OR EXISTS (SELECT FROM workflow_activations a
                   WHERE a.workflow_instance_id=i.workflow_instance_id AND a.node_visit_id=r.node_visit_id
                     AND a.activation_kind='DISPATCH_INTENT'
                     AND (r.dispatch_intent_id IS NULL OR r.dispatch_intent_id=a.activation_id)
                     AND NOT EXISTS (SELECT FROM workflow_activation_closures ac WHERE ac.activation_id=a.activation_id)))
     AND (r.effect_evidence<>'trusted_not_executed' OR NOT EXISTS (
          SELECT FROM workflow_responsibility_claim_audit au
          WHERE au.responsibility_id=r.responsibility_id AND au.event='eligibility_rewind'))";

/// Service entry point. Read-only installations still report overdue holders.
/// Check before discovery and before any claim, lease, audit or outbox write.
pub async fn tick_with_gate(pool: &PgPool, write_enabled: bool) -> WorkerStats {
    if write_enabled {
        tick(pool).await
    } else {
        observe(pool, WorkerStats::default()).await
    }
}

/// Existing recovery primitive for pre-authorized callers.
pub async fn tick(pool: &PgPool) -> WorkerStats {
    let mut stats = WorkerStats::default();
    if let Err(error) = super::workflow_instance_repository::sealed_wake::reconcile(pool).await {
        stats.errors += 1;
        tracing::warn!(code=?error.as_database_error().and_then(|e| e.code()), "admission custody unavailable");
    }
    let mut after: Option<Uuid> = None;
    let discovery = format!(
        "SELECT r.responsibility_id,r.workflow_instance_id {DUE}
          AND ($1::uuid IS NULL OR r.responsibility_id>$1)
          AND (r.effect_evidence='trusted_not_executed' OR EXISTS ({TARGET}))
          ORDER BY r.responsibility_id LIMIT $2"
    );
    let locked = format!(
        "SELECT r.effect_evidence='trusted_not_executed' {DUE}
        AND r.responsibility_id=$1 AND i.workflow_instance_id=$2 AND r.node_visit_id=$3
        FOR UPDATE OF r SKIP LOCKED"
    );
    let target = format!(
        "SELECT candidate.* FROM workflow_responsibility_records r
        JOIN workflow_instances i USING (workflow_instance_id)
        CROSS JOIN LATERAL ({TARGET} FOR SHARE OF c,b,p SKIP LOCKED) candidate
        WHERE r.responsibility_id=$1"
    );
    loop {
        let rows: Vec<(Uuid, Uuid)> = match sqlx::query_as(&discovery)
            .bind(after)
            .bind(PAGE)
            .fetch_all(pool)
            .await
        {
            Ok(rows) => rows,
            Err(error) => {
                stats.errors += 1;
                tracing::warn!(%error,"responsibility discovery failed");
                break;
            }
        };
        let count = rows.len();
        for (id, instance) in rows {
            after = Some(id);
            match recover(pool, id, instance, &locked, &target).await {
                Ok(Some(Recovery::Rewind)) => stats.rewound += 1,
                Ok(Some(Recovery::Wake)) => stats.wakes_emitted += 1,
                Ok(None) => (),
                Err(error) => {
                    stats.errors += 1;
                    tracing::warn!(%id,%error,"responsibility recovery not confirmed");
                }
            }
        }
        if count < PAGE as usize {
            break;
        }
    }
    stats.taken_over = stats.rewound + stats.wakes_emitted;
    observe(pool, stats).await
}

async fn observe(pool: &PgPool, mut stats: WorkerStats) -> WorkerStats {
    match super::human_inbox::recovery::overdue(pool).await {
        Ok((counts, routes)) => {
            stats.exhaustion_routes = Some(routes);
            stats.custody_overdue = Some(counts);
        }
        Err(_) => {
            stats.errors += 1;
            tracing::warn!("custody deadline scan unavailable");
        }
    }
    stats
}

enum Recovery {
    Rewind,
    Wake,
}

async fn recover(
    pool: &PgPool,
    id: Uuid,
    instance: Uuid,
    locked: &str,
    target: &str,
) -> Result<Option<Recovery>, sqlx::Error> {
    let mut tx = chain::begin_work(pool).await?;
    let Some(visit) = chain::lock_live_instance(&mut tx, instance).await? else {
        tx.rollback().await?;
        return Ok(None);
    };
    let trusted: Option<bool> = sqlx::query_scalar(locked)
        .bind(id)
        .bind(instance)
        .bind(visit)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(trusted) = trusted else {
        tx.rollback().await?;
        return Ok(None);
    };
    let destination = if trusted {
        None
    } else {
        let row: Option<(Uuid, Uuid, String)> = sqlx::query_as(target)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
        if row.is_none() {
            tx.rollback().await?;
            return Ok(None);
        }
        row
    };
    if chain::takeover_in(&mut tx, (instance, visit), id, ACTOR, 30)
        .await?
        .is_none()
    {
        tx.rollback().await?;
        return Ok(None);
    }
    let action = match destination {
        Some((case, owner, reason)) => {
            if !super::custody::spend(
                &mut tx,
                instance,
                visit,
                super::custody::Recovery::Wake { case, owner },
            )
            .await?
            {
                tx.rollback().await?;
                return Ok(None);
            }
            if !outbox::queue_owner_assistance_wake(&mut tx, instance, visit, case, owner, &reason)
                .await?
            {
                tx.rollback().await?;
                return Ok(None);
            }
            Recovery::Wake
        }
        None => {
            if !matches!(
                chain::rewind_locked(&mut tx, instance, visit, id, ACTOR, None).await?,
                chain::Rewind::Applied
            ) {
                tx.rollback().await?;
                return Ok(None);
            }
            Recovery::Rewind
        }
    };
    tx.commit().await?;
    Ok(Some(action))
}
