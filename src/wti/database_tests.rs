//! Independent temporary PG16 tests. No test administration path is linked
//! into the executable. Every altered domain is discarded on return.
use super::*;

async fn grant(pool: &PgPool, clock: i64, settling: Option<Uuid>) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS(SELECT FROM wti.authorized($1,$2))")
            .bind(clock)
            .bind(settling)
            .fetch_one(pool)
            .await?,
    )
}

#[tokio::test]
async fn field_acl_current_time_and_unsettled_receipts() -> Result<()> {
    let cfg = fixture();
    let expiry = now() + 120_000;
    let db = Db::new(&cfg, expiry).await?;
    let owner = db._cluster.pool("wti_setup").await?;
    assert!(grant(&db.reader, now(), None).await?);
    assert!(!grant(&db.reader, expiry, None).await?);
    assert!(!grant(&db.reader, 0, None).await?);
    assert!(grant(&db.verify, now(), None).await.is_err());
    for assignment in [
        "permissions=ARRAY['projection']",
        "permissions=ARRAY['raw']",
        "field_classes=ARRAY[]::text[]",
        "verifier_permissions=ARRAY['raw']",
        "revoked_at=1",
        "policy_version=2",
        "stopped=true",
    ] {
        let mut tx = owner.begin().await?;
        sqlx::query(&format!("UPDATE wti.policy SET {assignment}"))
            .execute(&mut *tx)
            .await?;
        sqlx::query("SET LOCAL ROLE wti_reader")
            .execute(&mut *tx)
            .await?;
        let denied: bool =
            sqlx::query_scalar("SELECT NOT EXISTS(SELECT FROM wti.authorized($1,NULL))")
                .bind(now())
                .fetch_one(&mut *tx)
                .await?;
        assert!(denied);
        tx.rollback().await?;
    }
    let barrier = Uuid::new_v4();
    let hold = Uuid::new_v4();
    sqlx::query("INSERT INTO wti.snapshot VALUES($1,gen_random_uuid(),'scope',$2,'manifest',null,''::bytea)")
   .bind(barrier).bind(expiry).execute(&db.verify).await?;
    sqlx::query(
        "INSERT INTO wti.seal(barrier,vector,digest,closure,data) VALUES($1,'v','d','c',''::bytea)",
    )
    .bind(barrier)
    .execute(&db.reader)
    .await?;
    sqlx::query("INSERT INTO wti.hold VALUES($1,$2,'s','scope','page',$3)")
        .bind(hold)
        .bind(barrier)
        .bind(expiry)
        .execute(&db.reader)
        .await?;
    assert!(!grant(&db.reader, now(), None).await?);
    assert!(!grant(&db.reader, now(), Some(Uuid::new_v4())).await?);
    assert!(grant(&db.reader, now(), Some(hold)).await?);
    sqlx::query("INSERT INTO wti.release VALUES($1,'UNKNOWN')")
        .bind(hold)
        .execute(&db.reader)
        .await?;
    assert!(!grant(&db.reader, now(), None).await?);
    assert!(db.revoke().await.is_err());
    let stopped_only: bool =
        sqlx::query_scalar("SELECT stopped AND revoked_at IS NULL FROM wti.policy")
            .fetch_one(&db.custody)
            .await?;
    assert!(stopped_only);
    Ok(())
}

#[tokio::test]
async fn native_commit_order_and_bidirectional_witness() -> Result<()> {
    let cfg = fixture();
    let db = Db::new(&cfg, now() + 120_000).await?;
    let principal = cfg.clients["creator"].principal_id;
    let launch = Uuid::new_v4();
    sqlx::query("INSERT INTO wti.entry(launch,invocation,actor,route,handoff_hash,sender_hash,binding_hash,input_hash,ordinal)
              VALUES($1,gen_random_uuid(),$2,'request','h','s','b','i',1)")
   .bind(launch).bind(principal).execute(&db.append).await?;
    let write = "INSERT INTO workflow_security_audits(audit_id,principal_id,action)
            VALUES(gen_random_uuid(),$1,'fixture')";
    // The native statement itself succeeds before the deferred validation, but
    // an unclassified entry cannot commit. The verifier observes no residue.
    let mut tx = db.business.begin().await?;
    sqlx::query(write).bind(principal).execute(&mut *tx).await?;
    assert!(tx.commit().await.is_err());
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_security_audits")
        .fetch_one(&db.verify)
        .await?;
    assert_eq!(count, 0);
    sqlx::query("INSERT INTO wti.payload VALUES($1,''::bytea)")
        .bind(launch)
        .execute(&db.append)
        .await?;
    let mut tx = db.business.begin().await?;
    sqlx::query(write).bind(principal).execute(&mut *tx).await?;
    let n: i64 = sqlx::query_scalar("SELECT n FROM wti.tip")
        .fetch_one(&db.verify)
        .await?;
    assert_eq!(n, 0);
    tx.commit().await?;
    let command = include_str!("ledger.sql");
    let digest: String = sqlx::query_scalar(command).fetch_one(&db.verify).await?;
    assert_eq!(digest.len(), 64);
    let owner = db._cluster.pool("wti_setup").await?;
    for statement in [
        "DELETE FROM wti.delta",
        "UPDATE wti.delta SET row_hash=repeat('0',64)",
        "UPDATE wti.delta SET native_key=gen_random_uuid()",
        "UPDATE wti.delta SET tx='99'::xid8",
        "DELETE FROM workflow_security_audits",
        "UPDATE workflow_security_audits SET action='another'",
    ] {
        let mut tx = owner.begin().await?;
        sqlx::query(statement).execute(&mut *tx).await?;
        let missing: Option<String> = sqlx::query_scalar(command).fetch_optional(&mut *tx).await?;
        assert!(missing.is_none());
        tx.rollback().await?;
    }
    assert_eq!(
        sqlx::query_scalar::<_, String>(command)
            .fetch_one(&db.verify)
            .await?,
        digest
    );
    Ok(())
}

#[tokio::test]
async fn unclassified_and_conflicting_inputs_stop_the_domain() -> Result<()> {
    let cfg = fixture();
    let db = Db::new(&cfg, now() + 120_000).await?;
    for incident in ["UNCLASSIFIED", "CONFLICT_QUARANTINE"] {
        let mut tx = db.append.begin().await?;
        sqlx::query(
            "INSERT INTO wti.access(id,action,decision) VALUES(gen_random_uuid(),'gap',$1)",
        )
        .bind(incident)
        .execute(&mut *tx)
        .await?;
        let closed: bool =
            sqlx::query_scalar("SELECT stopped AND revoked_at IS NULL FROM wti.policy")
                .fetch_one(&mut *tx)
                .await?;
        assert!(closed);
        tx.rollback().await?;
    }
    Ok(())
}

#[tokio::test]
async fn successful_revocation_occurs_after_publication_guard_is_clear() -> Result<()> {
    let db = Db::new(&fixture(), now() + 120_000).await?;
    let mut guard = db.reader.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock_shared(471149)")
        .execute(&mut *guard)
        .await?;
    let inspect = async {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let (stopped, revoked): (bool, bool) =
                    sqlx::query_as("SELECT stopped,revoked_at IS NOT NULL FROM wti.policy")
                        .fetch_one(&db.verify)
                        .await?;
                assert!(!revoked);
                if stopped {
                    break;
                }
                tokio::task::yield_now().await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await??;
        guard.commit().await?;
        Ok::<_, anyhow::Error>(())
    };
    let (answer, _) = tokio::try_join!(db.revoke(), inspect)?;
    assert_eq!(answer["inFlight"], 0);
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT stopped AND revoked_at IS NOT NULL FROM wti.policy")
            .fetch_one(&db.verify)
            .await?
    );
    Ok(())
}

#[tokio::test]
async fn applied_catalog_guards_are_observed_independently() -> Result<()> {
    let db = Db::new(&fixture(), now() + 120_000).await?;
    assert_eq!(db.catalog["sourceVersion"], "2");
    let mut read = db.verify.begin().await?;
    storage::applied(&mut read).await?;
    assert_eq!(storage::inspect(&mut read).await?, db.trigger_digest);
    read.rollback().await?;
    let owner = db._cluster.pool("wti_setup").await?;
    for sql in [
        "CREATE TABLE unexpected_writer(id uuid)",
        "ALTER TABLE workflow_instances DISABLE TRIGGER custody_on_birth",
        "ALTER TABLE workflow_custody_credit DISABLE TRIGGER wti_capture",
        "ALTER TABLE workflow_acceptances DISABLE TRIGGER wti_fence",
        "DROP TRIGGER require_birth ON wti.delta",
        "GRANT UPDATE ON workflow_custody_credit TO wti_business",
        "GRANT INSERT ON workflow_acceptances TO wti_business",
        "GRANT UPDATE ON workflow_human_work_item_commands TO wti_worker",
        "GRANT DELETE ON workflow_events TO wti_append",
    ] {
        let mut tx = owner.begin().await?;
        sqlx::query(sql).execute(&mut *tx).await?;
        assert!(storage::inspect(&mut tx).await.is_err(), "{sql}");
        tx.rollback().await?;
    }
    let mut tx = owner.begin().await?;
    sqlx::query("DROP TRIGGER custody_signed ON workflow_human_work_item_commands")
        .execute(&mut *tx)
        .await?;
    assert_ne!(storage::inspect(&mut tx).await?, db.trigger_digest);
    tx.rollback().await?;
    Ok(())
}
