//! Publication controls for isolated, migrated databases only.
use super::*;
use std::time::Duration;

async fn audits(x: &Fixture) -> Vec<(Uuid, String, String)> {
    sqlx::query_as("SELECT actor,operation,decision FROM m5r_audits ORDER BY created_at")
        .fetch_all(&x.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn malformed_or_repeated_coordinates_have_no_effect() {
    let x = Fixture::open().await;
    let before = x.state().await;
    let path = x.path();
    let mut repeated = x.request();
    repeated
        .headers_mut()
        .append("idempotency-key", KEY.parse().unwrap());
    let mut missing = x.request();
    missing.headers_mut().remove("idempotency-key");
    let mut with_body = x.request();
    *with_body.body_mut() = Body::from("{}");
    let mut cases = vec![
        missing,
        repeated,
        with_body,
        get(&path, &x.token, "short"),
        get(&path, &x.token, &KEY.to_uppercase()),
    ];
    for value in [
        "0",
        "03",
        "+3",
        "3.0",
        "9007199254740992",
        "3&attemptCount=3",
        "3&secret=fixture",
    ] {
        cases.push(get(
            &path.replace("attemptCount=3", &format!("attemptCount={value}")),
            &x.token,
            KEY,
        ));
    }
    for value in [
        &path.replace(&x.last, "wfeat-1234"),
        &path.replace("&attemptCount=3", ""),
        &path.replace(&x.visit.to_string(), &x.visit.simple().to_string()),
        &path.replace(&x.instance.to_string(), &x.instance.simple().to_string()),
    ] {
        cases.push(get(value, &x.token, KEY));
    }
    let count = cases.len();
    for req in cases {
        send(x.app.clone(), req, 400).await;
    }
    let log = audits(&x).await;
    assert_eq!(log.len(), count);
    assert!(log.iter().all(|(actor, op, r)| *actor == x.actor
        && op == "execution_escalation_receipt.read"
        && r == "INVALID_QUERY"));
    assert_eq!(before, x.state().await);
    x.close().await;
}

#[tokio::test]
async fn only_current_direct_enabled_scheduler_can_read() {
    let x = Fixture::open().await;
    let before = x.state().await;
    let mut anonymous = x.request();
    anonymous.headers_mut().remove("authorization");
    send(x.app.clone(), anonymous, 401).await;
    assert!(audits(&x).await.is_empty());
    let foreign = seed_agent(&x.pool).await;
    let unregistered = Uuid::new_v4();
    let delegated = common::v1_obo_token(
        x.actor,
        foreign,
        "workflow.execute",
        Some("test-client"),
        600,
        &x.signer.key_pair,
    );
    let token = |id| direct_token(id, "workflow.execute", &x.signer.key_pair);
    for (actor, bearer, reason) in [
        (
            x.actor,
            direct_token(x.actor, "workflow.read", &x.signer.key_pair),
            "SCOPE_REQUIRED",
        ),
        (x.actor, delegated, "DIRECT_REQUIRED"),
        (foreign, token(foreign), "SCHEDULER_BINDING_REQUIRED"),
        (unregistered, token(unregistered), "ENABLED_AGENT_REQUIRED"),
    ] {
        send(x.app.clone(), get(&x.path(), &bearer, KEY), 403).await;
        let log = audits(&x).await;
        let entry = log.last().unwrap();
        assert_eq!((entry.0, entry.2.as_str()), (actor, reason));
        assert!(entry.1.starts_with(&format!(
            "execution_escalation_receipt.read/{}/{}/",
            x.instance, x.visit
        )));
        assert!(!entry.1.contains(KEY) && !entry.1.contains(&x.last));
    }
    sqlx::query("UPDATE principals SET enabled=FALSE WHERE principal_id=$1")
        .bind(x.actor)
        .execute(&x.pool)
        .await
        .unwrap();
    send(x.app.clone(), x.request(), 403).await;
    assert_eq!(audits(&x).await.len(), 5);
    assert_eq!(before, x.state().await);
    x.close().await;
}

async fn blocked_lock(pool: &PgPool, namespace: i64, mode: &str) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM pg_locks WHERE locktype='advisory'
              AND database=(SELECT oid FROM pg_database WHERE datname=current_database())
              AND classid::bigint=$1 AND objid=1 AND mode=$2 AND NOT granted)",
            )
            .bind(namespace)
            .bind(mode)
            .fetch_one(pool)
            .await
            .unwrap();
            if blocked {
                break;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .expect("did not observe the intended publication cut");
}

async fn hold_audit(x: &Fixture) -> sqlx::Transaction<'static, sqlx::Postgres> {
    // Stop inside the real audit write. Queue a real identity writer behind
    // the publication fence, so it wins before the post-commit observation.
    sqlx::raw_sql(
        "CREATE FUNCTION hold_release() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN PERFORM pg_advisory_xact_lock(71429,1); RETURN NEW; END $$;
         CREATE TRIGGER hold_release BEFORE INSERT ON m5r_audits FOR EACH ROW
           WHEN (NEW.decision='AUTHORIZED_EVIDENCE') EXECUTE FUNCTION hold_release();",
    )
    .execute(&x.pool)
    .await
    .unwrap();
    let mut barrier = x.pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(71429,1)")
        .execute(&mut *barrier)
        .await
        .unwrap();
    barrier
}

#[path = "receipt_denials.rs"]
mod denials;

async fn revoke_during_audit(x: &Fixture, expected: u16) -> Value {
    let barrier = hold_audit(x).await;
    let reading = tokio::spawn(send(x.app.clone(), x.request(), expected));
    blocked_lock(&x.pool, 71429, "ExclusiveLock").await;
    assert!(audits(x).await.is_empty() && !reading.is_finished());
    let pool = x.pool.clone();
    let actor = x.actor;
    let disabling = tokio::spawn(async move {
        sqlx::query("UPDATE global_role_bindings SET enabled=FALSE WHERE principal_id=$1 AND role_key='GLOBAL_SCHEDULER_READ'")
            .bind(actor).execute(&pool).await.unwrap().rows_affected()
    });
    blocked_lock(&x.pool, 51303, "ExclusiveLock").await;
    assert!(!reading.is_finished());
    barrier.commit().await.unwrap();
    assert_eq!(disabling.await.unwrap(), 1);
    reading.await.unwrap()
}

#[tokio::test]
async fn revocation_queued_during_audit_prevents_authorized_release() {
    let x = Fixture::open().await;
    let before = x.state().await;
    let refusal = revoke_during_audit(&x, 403).await;
    assert_eq!(refusal["error"]["code"], "scheduler_read_role_required");
    assert_eq!(
        audits(&x)
            .await
            .into_iter()
            .map(|e| e.2)
            .collect::<Vec<_>>(),
        ["AUTHORIZED_EVIDENCE", "SCHEDULER_BINDING_REQUIRED"]
    );
    assert_eq!(x.state().await, before);
    x.close().await;
}

#[tokio::test]
async fn durable_audit_is_mandatory_for_match_miss_and_denial() {
    let x = Fixture::open().await;
    let before = x.state().await;
    let miss = || get(&x.path(), &x.token, &"d".repeat(64));
    assert_eq!(send(x.app.clone(), x.request(), 200).await, x.expected());
    assert_eq!(
        send(x.app.clone(), miss(), 200).await,
        json!({"evidence":null})
    );
    let log = audits(&x).await;
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].2, "AUTHORIZED_EVIDENCE");
    assert_eq!(log[1].2, "AUTHORIZED_EMPTY");
    let valid = sqlx::query_scalar::<_, i64>("SELECT count(DISTINCT request_id) FROM m5r_audits")
        .fetch_one(&x.pool)
        .await
        .unwrap();
    assert_eq!(valid, 2);
    // Exercise existing retention at both sides of the 8760-hour cut.
    sqlx::query("UPDATE m5r_audits SET created_at=clock_timestamp()-
        CASE WHEN decision='AUTHORIZED_EMPTY' THEN interval '8760 hours' ELSE interval '8759 hours' END")
        .execute(&x.pool).await.unwrap();
    sqlx::query("SELECT workflow_m5_purge_expired()")
        .execute(&x.pool)
        .await
        .unwrap();
    assert_eq!(audits(&x).await, log[..1]);

    // A trigger suppressing a write without a database error is still a failed audit.
    sqlx::raw_sql(
        "CREATE FUNCTION suppress_audit() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN RETURN NULL; END $$; CREATE TRIGGER suppress_audit BEFORE INSERT ON m5r_audits
        FOR EACH ROW EXECUTE FUNCTION suppress_audit();",
    )
    .execute(&x.pool)
    .await
    .unwrap();
    let denied = direct_token(x.actor, "workflow.read", &x.signer.key_pair);
    for req in [x.request(), miss(), get(&x.path(), &denied, KEY)] {
        send(x.app.clone(), req, 503).await;
    }
    assert_eq!(audits(&x).await, log[..1]);
    assert_eq!(x.state().await, before);
    x.pool.close().await;
    send(x.app.clone(), x.request(), 503).await;
    x.close().await;
}

#[tokio::test]
async fn historical_and_contradictory_facts_cannot_supply_a_receipt() {
    let x = Fixture::open().await;
    let before = x.state().await;
    // Historical projections on one test connection. Never alter, disable
    // triggers on, or rewrite the committed command and event tables.
    let url = format!("{}/{}", common::test_database_base(), x.database);
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .unwrap();
    sqlx::raw_sql("CREATE TEMP TABLE workflow_command_receipts AS TABLE public.workflow_command_receipts;
                   CREATE TEMP TABLE workflow_events AS TABLE public.workflow_events;
                   CREATE TEMP TABLE workflow_assistance_cases AS TABLE public.workflow_assistance_cases;")
        .execute(&pool).await.unwrap();
    let app = build_app_with_policy(pool.clone(), &x.signer.url, 3);
    assert_eq!(send(app.clone(), x.request(), 200).await, x.expected());
    let mut old: Value = sqlx::query_scalar(
        "SELECT response_body FROM pg_temp.workflow_command_receipts WHERE idempotency_key=$1",
    )
    .bind(KEY)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(old
        .as_object_mut()
        .unwrap()
        .remove("ownerPrincipalId")
        .is_some());
    sqlx::query("UPDATE pg_temp.workflow_command_receipts SET response_body=$1, response_digest=$2 WHERE idempotency_key=$3")
        .bind(&old).bind(jcs_canonicalize::sha256_jcs_hex(&old).unwrap()).bind(KEY).execute(&pool).await.unwrap();
    assert_eq!(
        send(app.clone(), x.request(), 200).await,
        json!({"evidence":null})
    );
    for (change,expected) in [
        ("INSERT INTO pg_temp.workflow_events SELECT * FROM public.workflow_events WHERE event_type='ASSISTANCE_REQUESTED'",503),
        ("UPDATE pg_temp.workflow_command_receipts SET idempotency_key='policy-req:wrong' WHERE command_type='REQUEST_WORKFLOW_ASSISTANCE'",200),
        ("UPDATE pg_temp.workflow_command_receipts SET receipt_status='PROCESSING' WHERE command_type='SYSTEM_EXECUTION_ESCALATION'",200),
        ("UPDATE pg_temp.workflow_command_receipts SET response_digest=repeat('0',64) WHERE command_type='SYSTEM_EXECUTION_ESCALATION'",503),
        ("UPDATE pg_temp.workflow_command_receipts SET response_digest=repeat('0',64) WHERE command_type='REQUEST_WORKFLOW_ASSISTANCE'",503),
        ("UPDATE pg_temp.workflow_assistance_cases SET request_payload_digest=repeat('0',64)",503),
        ("UPDATE pg_temp.workflow_events SET actor_principal_id=gen_random_uuid() WHERE event_type='ASSISTANCE_REQUESTED'",200),
        ("UPDATE pg_temp.workflow_events SET event_data_digest=repeat('0',64) WHERE event_type='ASSISTANCE_REQUESTED'",503),
    ] {
        sqlx::raw_sql("TRUNCATE pg_temp.workflow_command_receipts,pg_temp.workflow_events,pg_temp.workflow_assistance_cases;
                       INSERT INTO pg_temp.workflow_command_receipts TABLE public.workflow_command_receipts;
                       INSERT INTO pg_temp.workflow_events TABLE public.workflow_events;
                       INSERT INTO pg_temp.workflow_assistance_cases TABLE public.workflow_assistance_cases;")
            .execute(&pool).await.unwrap();
        assert_eq!(sqlx::query(change).execute(&pool).await.unwrap().rows_affected(),1);
        let result=send(app.clone(),x.request(),expected).await;
        if expected==200 { assert_eq!(result,json!({"evidence":null})); }
    }
    pool.close().await;
    assert_eq!(send(x.app.clone(), x.request(), 200).await, x.expected());
    assert_eq!(before, x.state().await);
    x.close().await;
}

// CTR-SWER-002, Issued.noRelease. An existing pooled connection may
// default to a snapshot taken before the identity fence is acquired.
#[tokio::test]
async fn publication_sees_revocation_while_waiting_under_repeatable_read_default() {
    let x = Fixture::open().await;
    let before = x.state().await;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET default_transaction_isolation='repeatable read'")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect(&format!("{}/{}", common::test_database_base(), x.database))
        .await
        .unwrap();
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(isolation, "repeatable read");

    let app = build_app_with_policy(pool.clone(), &x.signer.url, 3);
    let barrier = hold_audit(&x).await;
    let reading = tokio::spawn(send(app, x.request(), 403));
    blocked_lock(&x.pool, 71429, "ExclusiveLock").await;
    let writers = x.pool.clone();
    let actor = x.actor;
    let revoke = tokio::spawn(async move {
        let mut tx = writers.begin().await.unwrap();
        sqlx::query("SELECT workflow_m5_writer(NULL)")
            .execute(&mut *tx)
            .await
            .unwrap();
        // Delay the revoke until the second read is already queued.
        // A stale transaction snapshot would still see the enabled role.
        blocked_lock(&writers, 51303, "ShareLock").await;
        let changed = sqlx::query(
            "UPDATE global_role_bindings SET enabled=false
            WHERE principal_id=$1 AND role_key='GLOBAL_SCHEDULER_READ'",
        )
        .bind(actor)
        .execute(&mut *tx)
        .await
        .unwrap();
        assert_eq!(changed.rows_affected(), 1);
        tx.commit().await.unwrap();
    });
    blocked_lock(&x.pool, 51303, "ExclusiveLock").await;
    barrier.commit().await.unwrap();
    revoke.await.unwrap();
    let refusal = reading.await.unwrap();
    assert_eq!(refusal["error"]["code"], "scheduler_read_role_required");
    assert_eq!(
        audits(&x).await.last().unwrap().2,
        "SCHEDULER_BINDING_REQUIRED"
    );
    assert_eq!(before, x.state().await);
    pool.close().await;
    x.close().await;
}

// A pre-commit SELECT sees the insert. Only a post-commit check can
// establish durableAudit for either authorized result.
async fn lose_audit_at_commit(x: &Fixture) {
    sqlx::raw_sql(
        "CREATE FUNCTION lose_audit() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN DELETE FROM m5r_audits WHERE audit_id=NEW.audit_id; RETURN NULL; END $$;
         CREATE CONSTRAINT TRIGGER lose_audit AFTER INSERT ON m5r_audits
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION lose_audit();",
    )
    .execute(&x.pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn publication_refuses_match_and_miss_when_audit_disappears_at_commit() {
    let x = Fixture::open().await;
    let before = x.state().await;
    lose_audit_at_commit(&x).await;
    for request in [x.request(), get(&x.path(), &x.token, &"d".repeat(64))] {
        send(x.app.clone(), request, 503).await;
        assert!(audits(&x).await.is_empty());
    }
    assert_eq!(before, x.state().await);
    x.close().await;
}
