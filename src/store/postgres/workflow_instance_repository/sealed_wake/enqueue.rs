//! The calling seal already owns the instance. No post-commit scanner.
use super::*;
use crate::store::postgres::publication;

pub(crate) async fn enqueue(tx: &mut Tx<'_>, seal: Uuid, source: Uuid, event: Uuid) -> Result<()> {
    let (domain, version, business): (Uuid, Uuid, bool) = sqlx::query_as(
        "SELECT i.domain_id,i.definition_version_id,i.execution_class='BUSINESS'
         FROM workflow_acceptances a JOIN workflow_instances i USING(workflow_instance_id)
         WHERE a.acceptance_id=$1 AND a.workflow_instance_id=$2 AND a.terminal_event_id=$3",
    )
    .bind(seal)
    .bind(source)
    .bind(event)
    .fetch_one(&mut **tx)
    .await?;
    if !business {
        return Ok(());
    }
    publication::domain(tx, domain).await?;
    let subscriptions:Vec<(Uuid,i64,String)>=sqlx::query_as(
        "SELECT s.subscription_id,s.generation,s.mode
         FROM workflow_subscriptions s
         JOIN workflow_definition_versions v ON v.definition_version_id=s.source_definition_version_id
         JOIN workflow_definitions d ON d.workflow_definition_id=v.workflow_definition_id
         WHERE s.domain_id=$1 AND s.enabled AND s.source_definition_version_id=$2
           AND d.domain_id=s.domain_id AND d.workflow_definition_id=s.source_definition_id
           AND v.definition_digest=s.source_digest AND v.version_status='PUBLISHED' AND NOT d.archived
         ORDER BY s.subscription_id FOR SHARE OF s,v,d")
        .bind(domain).bind(version).fetch_all(&mut **tx).await?;
    for (subscription, generation, mode) in subscriptions {
        // No ON CONFLICT suppression. Replays exit at the original receipt
        // before the seal; any collision here is an invariant failure.
        let id = Uuid::new_v4();
        let output = Uuid::new_v4();
        let saved:Uuid=sqlx::query_scalar(
            "WITH queued AS (
                INSERT INTO workflow_outbox(outbox_id,workflow_instance_id,outbox_kind,event_key,payload)
                VALUES ($1,$2,'CROSS_WORKFLOW_WAKE','wake:'||$3::uuid::text,jsonb_build_object('wakeId',$3::uuid))
                RETURNING outbox_id)
             INSERT INTO workflow_wake_ledger(wake_id,upstream_instance_id,upstream_terminal_event_id,
                acceptance_id,subscription_id,subscription_generation,mode,outbox_id)
             SELECT $3,$2,$4,$5,$6,$7,$8,outbox_id FROM queued RETURNING wake_id")
            .bind(output).bind(source).bind(id).bind(event).bind(seal).bind(subscription)
            .bind(generation).bind(mode).fetch_one(&mut **tx).await?;
        if saved != id {
            return Err(Problem::Unavailable);
        }
    }
    Ok(())
}
