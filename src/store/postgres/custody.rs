//! CTR-CD-001/002. An indexed failure is one input to custody, never permission
//! to dispatch. In particular an elapsed deadline cannot prove non-execution.
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Recovery {
    Rewind { activation: Uuid },
    Wake { case: Uuid, owner: Uuid },
}

impl Recovery {
    fn coordinates(self) -> (Option<Uuid>, Option<Uuid>, Option<Uuid>) {
        match self {
            Self::Rewind { activation } => (Some(activation), None, None),
            Self::Wake { case, owner } => (None, Some(case), Some(owner)),
        }
    }
}

// Caller owns the publication, instance and responsibility locks and has
// checked the original operation, evidence, epoch and any existing receipt.
// One UPDATE at the same commit as the effect, including manual FRC rewinds.
// Explicit replay exits before this point. The original bounded owner follow-up
// uses its own round/deadline, never these credits.
pub(super) async fn spend(
    tx: &mut Transaction<'_, Postgres>,
    instance: Uuid,
    visit: Uuid,
    action: Recovery,
) -> Result<bool, sqlx::Error> {
    let (activation, case, owner) = action.coordinates();
    let result = sqlx::query(
        "UPDATE workflow_custody_credit b SET remaining=b.remaining-1,
            resumed_visit_id=CASE WHEN $3::uuid IS NULL THEN b.resumed_visit_id ELSE $2 END,
            resumed_at=CASE WHEN $3 IS NULL THEN b.resumed_at ELSE clock_timestamp() END
         FROM workflow_custody c
         JOIN workflow_instances i USING (workflow_instance_id)
         JOIN domains d ON d.domain_id=i.domain_id
         WHERE d.enabled AND i.execution_class='BUSINESS'
           AND b.workflow_instance_id=$1 AND b.remaining>0
           AND c.workflow_instance_id=b.workflow_instance_id AND c.node_visit_id=$2
           AND ((c.activation_id=$3 AND c.assistance_case_id IS NULL
                 AND (c.role='AG' OR (c.role='SY' AND c.reason='LEASE_RECOVERY')))
             OR (c.assistance_case_id=$4 AND c.role='OW' AND c.holder_id=$5
                 AND c.reason='OWNER_PENDING'))",
    )
    .bind(instance)
    .bind(visit)
    .bind(activation)
    .bind(case)
    .bind(owner)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// In the existing recovery tick, cover anomalous instances even when no
/// activation or failure was registered. Do not read payloads or produce work.
pub(super) async fn overdue(pool: &PgPool) -> Result<(i64, i64, i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT count(*) FILTER (WHERE role='AG'),
                count(*) FILTER (WHERE role='OW'),
                count(*) FILTER (WHERE role='SY'),
                count(*) FILTER (WHERE recovery_remaining=0)
           FROM workflow_custody WHERE next_trigger_at <= statement_timestamp()",
    )
    .fetch_one(pool)
    .await
}
