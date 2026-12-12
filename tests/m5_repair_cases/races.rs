//! Controlled interruption points on a disposable primary. A sequence mark
//! survives rollback and proves the intended stage was actually reached.
use super::*;
use std::time::Duration;

async fn facts(s: &FixtureState) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_array(
          (SELECT count(*) FROM workflow_instances),
          (SELECT count(*) FROM workflow_node_visits),
          (SELECT count(*) FROM workflow_context_revisions),
          (SELECT count(*) FROM workflow_activations),
          (SELECT count(*) FROM workflow_activation_closures),
          (SELECT count(*) FROM workflow_events),
          (SELECT count(*) FROM workflow_command_receipts),
          (SELECT count(*) FROM workflow_outbox),
          (SELECT count(*) FROM m5r_permits),
          (SELECT count(*) FROM m5r_generations),
          (SELECT sum(spent) FROM m5r_roots))",
    )
    .fetch_one(&s.pool)
    .await
    .unwrap()
}

pub(super) async fn rollback_at(s: &FixtureState, old: Uuid, q: &Value, point: &str) -> Value {
    let (table, condition) = match point {
        "cancelled" => (
            "workflow_events",
            "WHEN (NEW.event_type='WORKFLOW_INSTANCE_CANCELLED')",
        ),
        "activated" => ("workflow_activations", ""),
        "before_settlement" => ("m5r_generations", ""),
        _ => panic!("unexpected fault point"),
    };
    let before = facts(s).await;
    let install = format!(
        "CREATE SEQUENCE hit_{point};
        CREATE FUNCTION fail_{point}() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
          IF EXISTS(SELECT FROM workflow_instances WHERE workflow_instance_id='{old}' AND cancelled)
          THEN PERFORM nextval('hit_{point}'); END IF;
          RAISE EXCEPTION 'isolated injected interruption';
        END $$;
        CREATE TRIGGER fail_{point} AFTER INSERT ON {table} FOR EACH ROW {condition}
           EXECUTE FUNCTION fail_{point}();"
    );
    sqlx::raw_sql(&install).execute(&s.pool).await.unwrap();
    let reply = send(s, q, 202, "OUTCOME_UNKNOWN").await;
    sqlx::query(&format!("DROP TRIGGER fail_{point} ON {table}"))
        .execute(&s.pool)
        .await
        .unwrap();
    assert!(
        sqlx::query_scalar::<_, bool>(&format!("SELECT is_called FROM hit_{point}"))
            .fetch_one(&s.pool)
            .await
            .unwrap(),
        "did not reach {point}"
    );
    assert_eq!(before, facts(s).await);
    let (active, visit, version): (bool, Uuid, i32) = sqlx::query_as(
        "SELECT active,visit_id,state_version
         FROM m5r_liveness WHERE instance_id=$1",
    )
    .bind(old)
    .fetch_one(&s.pool)
    .await
    .unwrap();
    assert!(active);
    assert_eq!(visit, uuid(&q["visit_id"]));
    assert_eq!(q["state_version"], version);
    let held: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM m5r_tickets t WHERE ticket=$1 AND state='held'
      AND NOT EXISTS(SELECT FROM workflow_command_receipts c WHERE c.principal_id=t.actor
            AND c.idempotency_key IN(t.cancel_key,t.create_key)))",
    )
    .bind(uuid(&reply["ticket"]))
    .fetch_one(&s.pool)
    .await
    .unwrap();
    assert!(held);
    reply
}

#[tokio::test]
async fn all_failure_points_preserve_original_exit_and_atomic_settlement() {
    let s = &setup().await;
    provision(s).await;
    let j = job(s, 2).await;
    enable(s).await;
    let old = create(s, j, None).await;
    attest(s, old).await;
    // The approved stop receipt cannot hide pending forum and kick work.
    let busy = order(s, j, None, Some(old)).await;
    send(s, &busy, 409, "REJECTED").await;
    drain(s, old).await;
    for stage in ["cancelled", "activated", "before_settlement"] {
        let q = order(s, j, None, Some(old)).await;
        let answer = rollback_at(s, old, &q, stage).await;
        assert_eq!(balance(s, j).await, (1, 1, 2, 1));
        let mut again = q.clone();
        again["request_id"] = json!(Uuid::new_v4());
        let unresolved = send(s, &again, 202, "OUTCOME_UNKNOWN").await;
        assert_eq!(unresolved["ticket"], answer["ticket"]);
        let duplicate = order(s, j, None, Some(old)).await;
        send(s, &duplicate, 409, "REJECTED").await;
        let mut r = envelope(s, j, "reconcile");
        r["ticket"] = answer["ticket"].clone();
        for _ in 0..2 {
            r["request_id"] = json!(Uuid::new_v4());
            send(s, &r, 200, "FENCED_ABSENT").await;
        }
        again["request_id"] = json!(Uuid::new_v4());
        send(s, &again, 422, "REJECTED").await;
        assert_eq!(balance(s, j).await, (1, 0, 2, 1));
    }
    let current = create(s, j, Some(old)).await;
    assert_eq!(balance(s, j).await, (2, 0, 2, 1));
    let exact:bool=sqlx::query_scalar("SELECT EXISTS (
          SELECT FROM workflow_instances prev
          JOIN workflow_activations prior ON prior.node_visit_id=prev.current_node_visit_id
          JOIN workflow_activation_closures cl ON cl.activation_id=prior.activation_id
          JOIN m5r_generations g ON g.cancel_command=cl.command_id
          JOIN workflow_activations next ON next.command_id=g.create_command
          WHERE prev.workflow_instance_id=$1 AND prev.cancelled AND prev.workflow_state_version=2
            AND cl.closure_reason='CANCELLED' AND next.workflow_instance_id=$2 AND g.instance_id=$2
            AND NOT EXISTS(SELECT FROM workflow_activation_closures WHERE activation_id=next.activation_id))")
        .bind(old).bind(current).fetch_one(&s.pool).await.unwrap();
    assert!(exact);
}

// Instrument only this test database. Observe a *real* waiter rather than
// relying on sleeps or the order in which futures were spawned.
async fn wait_at_gate(s: &FixtureState) -> i32 {
    tokio::time::timeout(Duration::from_secs(8),async {
        loop {
            let pid:Option<i32>=sqlx::query_scalar(
               "SELECT pid FROM pg_locks WHERE locktype='advisory' AND classid=51999
               AND objid=909 AND NOT granted AND database=(SELECT oid FROM pg_database WHERE datname=current_database())")
                .fetch_optional(&s.pool).await.unwrap();
            if let Some(id)=pid {return id;}
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("native pair reached isolated receipt barrier")
}

async fn receipt_barrier(
    s: &FixtureState,
    phase: &str,
    op: &str,
) -> sqlx::Transaction<'static, sqlx::Postgres> {
    assert!(matches!(
        (phase, op),
        ("AFTER", "create") | ("BEFORE", "cancel")
    ));
    let ddl=format!("CREATE FUNCTION gate_{op}() RETURNS trigger LANGUAGE plpgsql AS $$
          BEGIN PERFORM pg_advisory_xact_lock(51999,909); RETURN NEW; END $$;
          CREATE TRIGGER gate_{op} {phase} INSERT ON workflow_command_receipts
            FOR EACH ROW WHEN (NEW.idempotency_key LIKE 'm5r:{op}:%') EXECUTE FUNCTION gate_{op}();");
    sqlx::raw_sql(&ddl).execute(&s.pool).await.unwrap();
    let mut tx = s.pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(51999,909)")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

#[tokio::test]
async fn native_dual_receipt_order_before_domain_and_processing_is_not_adopted() {
    let s = &setup().await;
    provision(s).await;
    let j = job(s, 3).await;
    let other = job(s, 2).await;
    enable(s).await;
    let old = create(s, j, None).await;
    settle(s, old).await;
    let q = order(s, j, None, Some(old)).await;
    let guard = receipt_barrier(s, "AFTER", "create").await;
    let action = call(s, &q, true);
    let competing = async {
        let pid = wait_at_gate(s).await;
        let (cancel, create, reference, context): (String, String, String, Value) = sqlx::query_as(
            "SELECT t.cancel_key,t.create_key,t.reference,o.approved_body->'contextPayload'
            FROM m5r_tickets t JOIN m5r_orders o USING(order_id) WHERE t.state='held'",
        )
        .fetch_one(&s.pool)
        .await
        .unwrap();
        assert!(cancel.as_bytes() < create.as_bytes());
        assert!(!sqlx::query_scalar::<_,bool>("SELECT EXISTS(
            SELECT FROM pg_locks WHERE pid=$1 AND locktype='advisory' AND classid IN (51304,51305))")
            .bind(pid).fetch_one(&s.pool).await.unwrap());
        let cancel_command = native_cancel(s, old, &cancel, "independent succession decision");
        let create_command = native_create(s, j.version, &create, Some(reference), context);
        let unblock = async {
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    let n: i64 = sqlx::query_scalar(
                        "SELECT count(*) FROM pg_stat_activity WHERE datname=current_database()
                        AND $1=ANY(pg_blocking_pids(pid))",
                    )
                    .bind(pid)
                    .fetch_one(&s.pool)
                    .await
                    .unwrap();
                    if n >= 2 {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("both ordinary commands must wait on the native pair");
            guard.rollback().await.unwrap();
        };
        let (a, b, ()) = tokio::join!(cancel_command, create_command, unblock);
        assert!(
            a.unwrap(),
            "ordinary cancel must replay the same native receipt"
        );
        b.unwrap()
    };
    let ((code, body), new) = tokio::join!(action, competing);
    assert_eq!(code, 200, "{body}");
    assert_eq!(uuid(&body["instance_id"]), new);
    assert_eq!(balance(s, j).await, (2, 0, 3, 1));
    sqlx::query("DROP TRIGGER gate_create ON workflow_command_receipts")
        .execute(&s.pool)
        .await
        .unwrap();
    let old = create(s, other, None).await;
    settle(s, old).await;
    let q = order(s, other, None, Some(old)).await;
    let guard = receipt_barrier(s, "BEFORE", "cancel").await;
    let insert = async {
        wait_at_gate(s).await;
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO workflow_command_receipts(command_id,principal_id,idempotency_key,
            command_type,request_hash,receipt_status) SELECT gen_random_uuid(),actor,create_key,
            'CREATE_WORKFLOW_INSTANCE',create_hash,'PROCESSING' FROM m5r_tickets WHERE state='held'
            RETURNING command_id",
        )
        .fetch_one(&s.pool)
        .await
        .unwrap();
        guard.rollback().await.unwrap();
        id
    };
    let ((code, body), original) = tokio::join!(call(s, &q, true), insert);
    assert_eq!(code, 202, "{body}");
    assert_eq!(body["decision"], "OUTCOME_UNKNOWN");
    let mut r = envelope(s, other, "reconcile");
    r["ticket"] = body["ticket"].clone();
    send(s, &r, 202, "OUTCOME_UNKNOWN").await;
    assert_eq!(balance(s, other).await, (1, 1, 2, 1));
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
        SELECT FROM workflow_command_receipts WHERE command_id=$1 AND receipt_status='PROCESSING')"
    )
    .bind(original)
    .fetch_one(&s.pool)
    .await
    .unwrap());
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM workflow_events WHERE workflow_instance_id=$1"
        )
        .bind(old)
        .fetch_one(&s.pool)
        .await
        .unwrap(),
        1
    );
}
