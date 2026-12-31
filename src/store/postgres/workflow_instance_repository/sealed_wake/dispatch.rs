//! One local create transaction per settled obligation. No network send,
//! request-body cache or alternate execution identity.
use super::{super::create_transaction, *};
use crate::{
    application::workflow_instance::idempotency::compute_request_hash,
    auth::admission::AdmissionClient,
    domain::{
        enums::WorkflowExecutionClass,
        ids::{DefinitionVersionId, DomainId, PrincipalId},
        workflow_instance::{
            commands::CreateWorkflowInstanceCommand as Create,
            errors::CreateWorkflowInstanceError as Failure, events::COMMAND_TYPE_CREATE_INSTANCE,
        },
    },
    store::postgres::{
        admission_gate::AdmissionGate,
        provisioning_repository::{acquire_receipt, AcquireReceipt},
        publication,
    },
};
use sqlx::{Acquire, PgPool};
use std::time::Duration;

#[derive(sqlx::FromRow, PartialEq, Debug)]
struct Hint {
    wake_id: Uuid,
    subscription_id: Uuid,
    subscription_generation: i64,
    outbox_id: Uuid,
    generation: i64,
    attempt_count: i32,
    domain_id: Uuid,
    created_by_principal_id: Uuid,
    target_definition_version_id: Uuid,
    payload_template: Value,
    pointers: Value,
}
const SOURCE:&str="
    SELECT w.wake_id,w.subscription_id,w.subscription_generation,w.outbox_id,w.generation,w.attempt_count,
       s.domain_id,s.created_by_principal_id,s.target_definition_version_id,s.payload_template,
       jsonb_build_object('upstreamInstanceId',w.upstream_instance_id,
          'upstreamTerminalEventId',w.upstream_terminal_event_id,
          'sourceDefinitionVersionId',i.definition_version_id,'acceptanceId',a.acceptance_id,
          'producerSubmissionId',a.producer_submission_id,'inputDigest',a.input_digest,
          'artifactSha256',a.artifact_sha256) AS pointers
    FROM workflow_outbox o JOIN workflow_wake_ledger w USING(outbox_id)
    JOIN workflow_subscriptions s USING(subscription_id)
    JOIN workflow_acceptances a ON a.acceptance_id=w.acceptance_id
       AND a.workflow_instance_id=w.upstream_instance_id AND a.terminal_event_id=w.upstream_terminal_event_id
    JOIN workflow_instances i ON i.workflow_instance_id=a.workflow_instance_id
       AND i.domain_id=s.domain_id AND i.definition_version_id=s.source_definition_version_id
    JOIN workflow_events e ON e.workflow_instance_id=i.workflow_instance_id
       AND e.event_id=a.terminal_event_id AND e.submission_id=a.reviewer_submission_id
       AND e.target_node_visit_id=i.current_node_visit_id AND e.transition_effect='ADVANCE'
    JOIN workflow_command_receipts r ON r.command_id=e.command_id AND r.receipt_status='COMPLETED'
       AND r.response_status BETWEEN 200 AND 299
    WHERE o.outbox_kind='CROSS_WORKFLOW_WAKE' AND o.delivered_at IS NULL AND o.dead_lettered_at IS NULL
       AND o.next_attempt_at<=statement_timestamp() AND o.workflow_instance_id=w.upstream_instance_id
       AND o.event_key='wake:'||w.wake_id::text AND o.payload=jsonb_build_object('wakeId',w.wake_id)
       AND w.mode='ACTIVE' AND w.state='ARMED' AND w.attempt_count=o.attempt_count
       AND w.created_instance_id IS NULL AND w.creation_command_id IS NULL AND w.attempt_count<3";

impl Hint {
    fn command(&self) -> Result<(Create, String)> {
        let key = format!("wake:{}:g{}", self.wake_id, self.generation);
        let cmd = Create {
            principal_id: PrincipalId::from_uuid(self.created_by_principal_id),
            domain_id: DomainId::from_uuid(self.domain_id),
            definition_version_id: DefinitionVersionId::from_uuid(
                self.target_definition_version_id,
            ),
            command_schema_version: "v1".to_owned(),
            idempotency_key: key,
            execution_class: WorkflowExecutionClass::Business,
            external_reference: None,
            external_url: None,
            metadata: json!({}),
            context_payload: graph::project(&self.payload_template, &self.pointers)?,
        };
        let hash = compute_request_hash(
            &cmd.command_schema_version,
            &cmd.idempotency_key,
            &cmd.principal_id,
            &cmd.domain_id,
            &cmd.execution_class,
            &cmd.definition_version_id,
            &cmd.context_payload,
            &cmd.metadata,
            &cmd.external_reference,
            &cmd.external_url,
        )
        .map_err(|_| Problem::Unavailable)?;
        Ok((cmd, hash))
    }

    async fn lock(&self, tx: &mut Tx<'_>) -> Result<Subscription> {
        publication::domain(tx, self.domain_id).await?;
        let read: Option<Hint> = sqlx::query_as(&format!(
            "{SOURCE} AND w.wake_id=$1
                FOR UPDATE OF o,w SKIP LOCKED FOR SHARE OF s,a,i,e,r"
        ))
        .bind(self.wake_id)
        .fetch_optional(&mut **tx)
        .await?;
        if read.as_ref() != Some(self) {
            return Err(Problem::Conflict);
        }
        Subscription::lock(tx, self.subscription_id).await
    }

    async fn verify(&self, tx: &mut Tx<'_>, s: &Subscription) -> Result<()> {
        if !s.enabled || s.generation != self.subscription_generation || s.mode != "ACTIVE" {
            return Err(Problem::Invisible);
        }
        if !subscriptions::original(access::owner(tx, s.domain_id).await?, s) {
            return Err(Problem::Invisible);
        }
        graph::recheck(tx, s).await
    }

    async fn settle(&self, tx: &mut Tx<'_>, outcome: Outcome) -> Result<()> {
        // The same audit sink as the direct commands retains the cause of each
        // charged attempt, even across exhaustion, retirement or manual rearm.
        let decision = match outcome {
            Outcome::Created(..) => "CREATED",
            Outcome::Retired => "INELIGIBLE",
            Outcome::Denied(_, code) => code,
        };
        let (state, reason, charge, child, receipt, delay) = match outcome {
            Outcome::Created(id, r) => ("CREATED", None, 1, Some(id), Some(r), 0),
            Outcome::Retired => ("RETIRED", Some("INELIGIBLE"), 0, None, None, 0),
            Outcome::Denied(reason, _) => {
                let (state, why, delay) = failure(self.attempt_count, reason);
                (state, Some(why), 1, None, None, delay)
            }
        };
        let count = self.attempt_count + charge;
        let updated=sqlx::query(
            "UPDATE workflow_wake_ledger SET state=$2,reason=$3,created_instance_id=$4,creation_command_id=$5,
                   attempt_count=$6,updated_at=clock_timestamp()
             WHERE wake_id=$1 AND generation=$7 AND attempt_count=$8 AND state='ARMED'
               AND created_instance_id IS NULL AND mode='ACTIVE'")
            .bind(self.wake_id).bind(state).bind(reason).bind(child).bind(receipt).bind(count)
            .bind(self.generation).bind(self.attempt_count).execute(&mut **tx).await?;
        if updated.rows_affected() != 1 {
            return Err(Problem::Unavailable);
        }
        let settled = sqlx::query(
            "UPDATE workflow_outbox SET attempt_count=$2,last_error=$3,
               next_attempt_at=clock_timestamp()+make_interval(secs=>$4),
               dead_lettered_at=CASE WHEN $5='ESCALATED' THEN clock_timestamp() END,
               delivered_at=CASE WHEN $5 IN ('CREATED','RETIRED') THEN clock_timestamp() END
             WHERE outbox_id=$1 AND outbox_kind='CROSS_WORKFLOW_WAKE' AND attempt_count=$6
               AND delivered_at IS NULL AND dead_lettered_at IS NULL",
        )
        .bind(self.outbox_id)
        .bind(count)
        .bind(reason)
        .bind(f64::from(delay))
        .bind(state)
        .bind(self.attempt_count)
        .execute(&mut **tx)
        .await?;
        if settled.rows_affected() != 1 {
            return Err(Problem::Unavailable);
        }
        super::super::execution_receipt::record_read(
            tx,
            self.created_by_principal_id,
            format!(
                "DISPATCH_WORKFLOW_WAKE/{}/{}/{}",
                self.wake_id, self.generation, count
            ),
            decision,
        )
        .await
        .map_err(|_| Problem::Unavailable)?;
        Ok(())
    }
}

enum Outcome {
    Retired,
    Denied(&'static str, &'static str),
    Created(Uuid, Uuid),
}
fn failure(previous: i32, reason: &'static str) -> (&'static str, &'static str, i32) {
    match (previous, reason) {
        (0, "ADMISSION_TEMPORARY") => ("ARMED", reason, 15),
        (1, "ADMISSION_TEMPORARY") => ("ARMED", reason, 60),
        (_, "ADMISSION_TEMPORARY") => ("ESCALATED", "RETRIES_EXHAUSTED", 0),
        _ => ("ESCALATED", reason, 0),
    }
}

async fn create(
    tx: &mut Tx<'_>,
    h: &Hint,
    gate: AdmissionGate<'_>,
    cmd: &Create,
    hash: &str,
) -> Result<Outcome> {
    let receipt = acquire_receipt(
        tx,
        h.created_by_principal_id,
        &cmd.idempotency_key,
        COMMAND_TYPE_CREATE_INSTANCE,
        hash,
    )
    .await
    .map_err(|_| Problem::Unavailable)?;
    // A committed creation is absent from SOURCE. No receipt with this key
    // may otherwise be adopted, recycled or taken over.
    let AcquireReceipt::Owned(command) = receipt else {
        return Err(Problem::Conflict);
    };
    let s = h.lock(tx).await?;
    match h.verify(tx, &s).await {
        Ok(()) => {}
        Err(Problem::Invalid | Problem::Invisible) => return Ok(Outcome::Retired),
        Err(e) => return Err(e),
    }
    match create_transaction::create_on_tx(tx, gate, cmd, command).await {
        Ok(child) => {
            create_transaction::complete_created(tx, command, &child)
                .await
                .map_err(|_| Problem::Unavailable)?;
            Ok(Outcome::Created(child.workflow_instance_id, command))
        }
        Err(Failure::AdmissionFailed(e)) => {
            Ok(Outcome::Denied(admission::reason(&e)?, e.sanitized_code()))
        }
        Err(
            Failure::ContextValidationFailed(_)
            | Failure::AssigneeResolutionFailed(_)
            | Failure::SizeLimitExceeded(_),
        ) => Ok(Outcome::Denied("TARGET_INVALID", "TARGET_INVALID")),
        Err(
            Failure::DefinitionVersionNotFound
            | Failure::VersionNotPublished
            | Failure::DomainMembershipRequired,
        ) => Ok(Outcome::Retired),
        Err(_) => Err(Problem::Unavailable),
    }
}

async fn process(pool: &PgPool, client: Option<&AdmissionClient>, h: &Hint) -> Result<()> {
    let (cmd, hash) = h.command()?;
    let mut tx = begin(pool).await?;
    let gate = AdmissionGate::new(client).with_pool(Some(pool));
    sqlx::query("SET LOCAL lock_timeout='500ms'")
        .execute(&mut *tx)
        .await?;
    gate.bind_statement_deadline(&mut tx).await?;
    let mut creation = tx.begin().await?;
    let mut outcome = create(&mut creation, h, gate, &cmd, &hash).await?;
    let created = matches!(outcome, Outcome::Created(..));
    if created {
        creation.commit().await?;
    } else {
        // Discard the uncompleted receipt *and* any provisional business
        // writes. ROLLBACK TO releases its locks, so reacquire every fence.
        creation.rollback().await?;
        let s = h.lock(&mut tx).await?;
        let occupied: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM workflow_command_receipts
             WHERE principal_id=$1 AND idempotency_key=$2)",
        )
        .bind(h.created_by_principal_id)
        .bind(&cmd.idempotency_key)
        .fetch_one(&mut *tx)
        .await?;
        if occupied {
            return Err(Problem::Conflict);
        }
        match h.verify(&mut tx, &s).await {
            Ok(()) => {}
            Err(Problem::Invalid | Problem::Invisible) => outcome = Outcome::Retired,
            Err(e) => return Err(e),
        }
    }
    h.settle(&mut tx, outcome).await?;
    if created && gate.is_enabled() {
        gate.check_commit_budget()
            .map_err(|_| Problem::Unavailable)?;
        gate.bind_statement_deadline(&mut tx).await?;
        tokio::time::timeout(
            Duration::from_millis(gate.remaining_budget_ms()),
            tx.commit(),
        )
        .await
        .map_err(|_| Problem::Unavailable)??;
    } else {
        tx.commit().await?;
    }
    Ok(())
}

/// Bounded, stable batch on the existing channel clock. A failed row cannot
/// turn into another channel's work. Re-read only committed effects next pass.
pub(crate) async fn batch(pool: &PgPool, client: Option<&AdmissionClient>) -> Result<usize> {
    let rows: Vec<Hint> = sqlx::query_as(&format!(
        "{SOURCE} ORDER BY o.next_attempt_at,o.outbox_id LIMIT 16"
    ))
    .fetch_all(pool)
    .await?;
    let mut settled = 0;
    for h in rows {
        match process(pool, client, &h).await {
            Ok(()) => settled += 1,
            Err(Problem::Conflict) => {}
            Err(_) => {
                tracing::warn!(wake=%h.wake_id,"wake transaction unavailable; read back next pass")
            }
        }
    }
    Ok(settled)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_schedule() {
        assert_eq!(failure(0, "ADMISSION_TEMPORARY").2, 15);
        assert_eq!(failure(1, "ADMISSION_TEMPORARY").2, 60);
        assert_eq!(failure(2, "ADMISSION_TEMPORARY").0, "ESCALATED");
        for attempt in 0..3 {
            assert_eq!(failure(attempt, "ADMISSION_REJECTED").0, "ESCALATED");
        }
    }
}
