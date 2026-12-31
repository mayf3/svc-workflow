//! Proven, pre-commit errors only. Neither a dispatch grant nor a stored
//! submission. Expiry rechecks custody; it never repeats a transition.
use super::*;
use crate::{
    auth::admission::AdmissionError,
    domain::workflow_instance::commands::ExecuteWorkflowTransitionCommand,
    store::postgres::publication,
};

pub(super) fn reason(error: &AdmissionError) -> Result<&'static str> {
    match error {
        AdmissionError::Timeout
        | AdmissionError::Unavailable
        | AdmissionError::Denied {
            status: 408 | 425 | 429 | 500 | 502 | 503 | 504,
            ..
        } => Ok("ADMISSION_TEMPORARY"),
        AdmissionError::CommitOutcomeUnknown { .. } => Err(Problem::Unavailable),
        _ => Ok("ADMISSION_REJECTED"),
    }
}

pub(crate) async fn allow_assistance(
    tx: &mut Tx<'_>,
    instance: Uuid,
) -> std::result::Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT FROM workflow_wake_ledger
                        WHERE created_instance_id=$1 AND state='CREATED')",
    )
    .bind(instance)
    .fetch_one(&mut **tx)
    .await
}

pub(crate) async fn observe_rejection(
    mut tx: Tx<'_>,
    command: Uuid,
    cmd: &ExecuteWorkflowTransitionCommand,
    error: &AdmissionError,
) -> Result<()> {
    let instance = cmd.workflow_instance_id.into_uuid();
    let actor = cmd.principal_id.into_uuid();
    let status = reason(error)?;
    let Some((visit,activation,hash))=sqlx::query_as::<_,(Uuid,Uuid,String)>(
        "SELECT a.node_visit_id,a.activation_id,r.request_hash
         FROM workflow_instances i JOIN workflow_wake_ledger w ON w.created_instance_id=i.workflow_instance_id
         JOIN workflow_activations a ON a.node_visit_id=i.current_node_visit_id AND a.workflow_instance_id=i.workflow_instance_id
         JOIN workflow_command_receipts r ON r.command_id=$2 AND r.principal_id=a.owner_principal_id
         WHERE w.state='CREATED' AND i.workflow_instance_id=$1 AND a.owner_principal_id=$3
           AND a.activation_kind='DISPATCH_INTENT' AND r.receipt_status='PROCESSING'
           AND r.command_type='EXECUTE_WORKFLOW_TRANSITION' AND i.workflow_state_version=$4")
        .bind(instance).bind(command).bind(actor).bind(cmd.expected_workflow_state_version)
        .fetch_optional(&mut *tx).await? else {return Ok(())};
    sqlx::query("ROLLBACK TO SAVEPOINT before_transition_receipt")
        .execute(&mut *tx)
        .await?;
    publication::instance(&mut tx, instance).await?;
    // Rolling back a savepoint releases row locks. Re-read after locking, and
    // never turn a changed Visit, open case, pending receipt or closure into a retry.
    sqlx::query("SELECT FROM workflow_instances WHERE workflow_instance_id=$1 FOR UPDATE")
        .bind(instance)
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO workflow_wake_admission_holds
            (activation_id,workflow_instance_id,node_visit_id,state_version,request_digest,reason,admission_code)
         SELECT a.activation_id,i.workflow_instance_id,i.current_node_visit_id,i.workflow_state_version,$6,$7,$8
           FROM workflow_instances i
           JOIN workflow_activations a ON a.workflow_instance_id=i.workflow_instance_id
             AND a.node_visit_id=i.current_node_visit_id
           JOIN principals p ON p.principal_id=a.owner_principal_id AND p.enabled AND p.principal_type='AGENT'
          WHERE i.workflow_instance_id=$1 AND NOT i.cancelled AND i.archived_at IS NULL
            AND a.node_visit_id=$2 AND a.activation_id=$3 AND a.activation_kind='DISPATCH_INTENT'
            AND a.owner_principal_id=$4 AND i.workflow_state_version=$5
            AND NOT EXISTS (SELECT FROM workflow_activation_closures WHERE activation_id=$3)
            AND NOT EXISTS (SELECT FROM workflow_assistance_cases WHERE node_visit_id=$2
                         AND status IN ('OWNER_PENDING','HUMAN_REQUIRED'))
            AND NOT EXISTS (SELECT FROM workflow_command_receipts WHERE principal_id=$4 AND idempotency_key=$9)
         ON CONFLICT(activation_id,state_version) DO NOTHING")
        .bind(instance).bind(visit).bind(activation).bind(actor).bind(cmd.expected_workflow_state_version)
        .bind(hash).bind(status).bind(error.sanitized_code()).bind(&cmd.idempotency_key)
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

/// Existing responsibility loop only. A moved case retains its native clock.
/// Any fresh authority to execute must come from the ordinary command path.
pub(crate) async fn reconcile(pool: &sqlx::PgPool) -> std::result::Result<(), sqlx::Error> {
    let rows: Vec<(Uuid, Uuid, i32)> = sqlx::query_as(
        "SELECT workflow_instance_id,activation_id,state_version FROM workflow_wake_admission_holds
         WHERE checked_at IS NULL AND observed_at+interval '300 seconds'<=statement_timestamp()
         ORDER BY observed_at,activation_id,state_version LIMIT 64",
    )
    .fetch_all(pool)
    .await?;
    for (instance, id, version) in rows {
        let mut tx = pool.begin().await?;
        publication::instance(&mut tx, instance).await?;
        let locked = sqlx::query(
            "SELECT FROM workflow_instances WHERE workflow_instance_id=$1 FOR UPDATE SKIP LOCKED",
        )
        .bind(instance)
        .fetch_optional(&mut *tx)
        .await?;
        if locked.is_none() {
            continue;
        }
        sqlx::query(
            "UPDATE workflow_wake_admission_holds h SET checked_at=clock_timestamp(),
                disposition=CASE WHEN EXISTS (
                   SELECT FROM workflow_custody c JOIN workflow_instances i USING(workflow_instance_id)
                    WHERE c.workflow_instance_id=$1 AND c.activation_id=$2 AND i.workflow_state_version=h.state_version
                     AND c.role='SY' AND c.trigger_kind='LEASE' AND c.assistance_case_id IS NULL
                     AND c.reason=h.reason AND c.node_visit_id=h.node_visit_id)
                   THEN 'BLOCKED' ELSE 'SUPERSEDED' END
              WHERE h.activation_id=$2 AND h.workflow_instance_id=$1 AND h.state_version=$3 AND checked_at IS NULL
                AND observed_at+interval '300 seconds'<=statement_timestamp()")
            .bind(instance).bind(id).bind(version).execute(&mut *tx).await?;
        tx.commit().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uncertain_commit_is_never_a_known_denial() {
        assert_eq!(
            reason(&AdmissionError::CommitOutcomeUnknown { budget_ms: 0 }),
            Err(Problem::Unavailable)
        );
        assert_eq!(reason(&AdmissionError::Timeout), Ok("ADMISSION_TEMPORARY"));
        assert_eq!(
            reason(&AdmissionError::Config(String::new())),
            Ok("ADMISSION_REJECTED")
        );
    }
}
