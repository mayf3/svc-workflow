//! CTR-M504B-002..007. Each test runs with the isolated runner's own
//! disposable primary, mTLS listeners and directory stub.
use super::{common, json, register, setup, FixtureState, Uuid, Value};
#[path = "fixtures.rs"]
mod fixtures;
use fixtures::*;
#[path = "versions.rs"]
mod versions;
use versions::*;
#[path = "guard.rs"]
mod guard;
#[path = "oracle.rs"]
mod oracle;
#[path = "races.rs"]
mod races;

#[tokio::test]
async fn coordinates_authority_stale_alias_and_channel() {
    let s = &setup().await;
    provision(s).await;
    let j = job(s, 1).await;
    enable(s).await;
    let c = coordinates(s, j).await;
    assert_eq!(c["generation_high_water"], 0);
    assert_eq!(c["root_revision"], 0);
    let missing = envelope(s, j, "lookup");
    send(s, &missing, 400, "REJECTED").await;
    let query = envelope(s, j, "coordinates");
    for (actor, other) in [(s.f.owner, true), (s.f.agent, false)] {
        let token = s.http.token(actor, "workflow.execute workflow.read");
        let request = if other {
            s.http.request_other_peer("POST", PATH, &token)
        } else {
            s.http.request("POST", PATH, &token)
        };
        let r = request.json(&query).send().await.unwrap();
        assert_eq!(r.status(), 403);
        assert!(r
            .json::<Value>()
            .await
            .unwrap()
            .get("root_revision")
            .is_none());
    }

    let old = order(s, j, None, None).await;
    sqlx::query(
        "UPDATE m5r_sources SET source_revision=2,proof=encode(sha256(uuid_send(root_id)),'hex')
                WHERE source_id=$1",
    )
    .bind(j.source)
    .execute(&s.pool)
    .await
    .unwrap();
    send(s, &old, 403, "REJECTED").await;
    assert_eq!(coordinates(s, j).await["source_revision"], 2);

    let mut q = order(s, j, None, None).await;
    q["expected_revision"] = json!(99);
    send(s, &q, 409, "REJECTED").await;
    let mut q = order(s, j, None, None).await;
    q["domain_id"] = json!(Uuid::new_v4());
    send(s, &q, 403, "REJECTED").await;
    let mut q = order(s, j, None, None).await;
    q["source_id"] = json!(Uuid::new_v4());
    send(s, &q, 403, "REJECTED").await;

    // Two genuine findings have identical authorized bodies but distinct
    // trigger keys. Both must match the current job, source and actor.
    let original = order(s, j, None, None).await;
    let alternate = order(s, j, None, None).await;
    let read_original = |id: Uuid| async move {
        let (key, body, digest): (String, Value, String) = sqlx::query_as(
            "SELECT o.trigger_key,o.approved_body,f.body_digest::text
             FROM m5r_orders o JOIN m5r_grants g USING(grant_id)
             JOIN m5r_findings f ON f.actor=g.actor AND f.trigger_key=o.trigger_key
                AND f.source_id=g.source_id AND f.domain_id=g.domain_id
             JOIN m5r_sources s ON s.domain_id=f.domain_id AND s.source_id=f.source_id
                AND s.source_revision=f.source_revision AND s.proof=f.source_proof
             WHERE o.order_id=$1 AND g.actor=$2 AND g.source_id=$3
                AND o.source_revision=s.source_revision AND NOT g.revoked",
        )
        .bind(id)
        .bind(s.f.owner)
        .bind(j.source)
        .fetch_one(&s.pool)
        .await
        .unwrap();
        assert_eq!(
            uuid(&body["contextPayload"]["persistentCursor"]["jobId"]),
            j.original
        );
        assert_eq!(jcs_canonicalize::sha256_jcs_hex(&body).unwrap(), digest);
        (key, body, digest)
    };
    let id = uuid(&original["order_id"]);
    let other_id = uuid(&alternate["order_id"]);
    let first = read_original(id).await;
    let second = read_original(other_id).await;
    assert_ne!(first.0, second.0);
    assert_eq!(first.1, second.1);
    assert_eq!(first.2, second.2);
    assert_eq!(original["idempotency_key"], first.0);
    assert_eq!(alternate["idempotency_key"], second.0);

    // The wire key alone changes. It has a real matching finding but is
    // authorized for the other order.
    let mut wrong_key = original.clone();
    wrong_key["idempotency_key"] = alternate["idempotency_key"].clone();

    // Preserve the original finding, approved coordinates and key. Only
    // the valid nonempty scope in the new immutable order is different.
    let mut different = first.1.clone();
    different["contextPayload"]["scope"] = json!("different isolated scope");
    assert_ne!(
        jcs_canonicalize::sha256_jcs_hex(&different).unwrap(),
        first.2
    );
    let changed_id:Uuid=sqlx::query_scalar(
        "INSERT INTO m5r_orders(order_id,grant_id,source_revision,expected_generation,
              approved_body,trigger_key,approved_by)
         SELECT gen_random_uuid(),grant_id,source_revision,expected_generation,$2,trigger_key,approved_by
         FROM m5r_orders WHERE order_id=$1 RETURNING order_id")
        .bind(id).bind(&different).fetch_one(&s.pool).await.unwrap();
    let mut wrong_body = original;
    wrong_body["order_id"] = json!(changed_id);
    wrong_body["request_id"] = json!(Uuid::new_v4());
    for attempt in [wrong_key, wrong_body] {
        let rejected = send(s, &attempt, 422, "REJECTED").await;
        assert_eq!(rejected["reason"], "NOT_ADMITTED");
        assert!(rejected.get("ticket").is_none());
        assert_eq!(balance(s, j).await, (0, 0, 1, 0));
        assert_eq!(coordinates(s, j).await["root_revision"], 0);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM m5r_tickets")
                .fetch_one(&s.pool)
                .await
                .unwrap(),
            0
        );
        assert_eq!(read_original(id).await, first);
        assert_eq!(read_original(other_id).await, second);
    }

    // Independent approval of a body pointing to another job does not
    // change the source identity. No ticket may be reserved.
    let mut bad = order(s, j, None, None).await;
    let (id,trigger,body):(Uuid,String,Value)=sqlx::query_as("INSERT INTO m5r_orders(order_id,grant_id,source_revision,expected_generation,
            approved_body,trigger_key,approved_by) SELECT gen_random_uuid(),grant_id,source_revision,
            expected_generation,jsonb_set(approved_body,'{contextPayload,persistentCursor,jobId}',to_jsonb(gen_random_uuid())),
            gen_random_uuid()::text,approved_by FROM m5r_orders WHERE order_id=$1 RETURNING order_id,trigger_key,approved_body")
        .bind(uuid(&bad["order_id"])).fetch_one(&s.pool).await.unwrap();
    bad["order_id"] = json!(id);
    let inserted = sqlx::query(
        "INSERT INTO m5r_findings
        SELECT domain_id,source_id,source_revision,proof,$1,$2,$3 FROM m5r_sources
         WHERE domain_id=$4 AND source_id=$5",
    )
    .bind(s.f.owner)
    .bind(&trigger)
    .bind(jcs_canonicalize::sha256_jcs_hex(&body).unwrap())
    .bind(s.f.domain)
    .bind(j.source)
    .execute(&s.pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(inserted, 1);
    bad["request_id"] = json!(Uuid::new_v4());
    bad["idempotency_key"] = json!(trigger);
    send(s, &bad, 422, "REJECTED").await;
    assert_eq!(balance(s, j).await, (0, 0, 1, 0));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM m5r_tickets")
            .fetch_one(&s.pool)
            .await
            .unwrap(),
        0
    );
    sqlx::query("UPDATE m5r_versions SET active=false WHERE version_id=$1")
        .bind(s.f.version)
        .execute(&s.pool)
        .await
        .unwrap();
    send(s, &envelope(s, j, "coordinates"), 422, "REJECTED").await;
}

#[tokio::test]
async fn sealed_budget_and_original_key_survive_restarts() {
    let s = &setup().await;
    provision(s).await;
    let zero = job(s, 0).await;
    let one = job(s, 1).await;
    assert_eq!(switch(s, "resumeOld").await, 2);
    let stop = clearance(s, "stop").await;
    sqlx::query("SELECT m5r_switch($1)")
        .bind(stop)
        .execute(&s.pool)
        .await
        .unwrap();
    assert!(sqlx::query("SELECT m5r_switch($1)")
        .bind(stop)
        .execute(&s.pool)
        .await
        .is_err());
    enable(s).await;

    let q = order(s, zero, None, None).await;
    send(s, &q, 422, "REJECTED").await;
    assert_eq!(balance(s, zero).await, (0, 0, 0, 0));
    let stale = order(s, one, None, None).await;
    switch(s, "stop").await;
    let back = clearance(s, "resumeOld").await;
    assert!(sqlx::query("SELECT m5r_switch($1)")
        .bind(back)
        .execute(&s.pool)
        .await
        .is_err());
    switch(s, "resumeNew").await;
    send(s, &stale, 409, "REJECTED").await;

    let q = order(s, one, None, None).await;
    let response = request(s, &q, false).send().await.unwrap();
    assert_eq!(response.status(), 200);
    drop(response); // Simulate losing the response body after commitment.
    let mut original = envelope(s, one, "result");
    original["idempotency_key"] = q["idempotency_key"].clone();
    let (status, answer) = call(s, &original, true).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["decision"], "CREATED");
    let id = uuid(&answer["instance_id"]);
    let mut retry = q.clone();
    retry["request_id"] = json!(Uuid::new_v4());
    let replay = send(s, &retry, 200, "CREATED").await;
    assert_eq!(replay["ticket"], answer["ticket"]);
    assert_eq!(replay["instance_id"], answer["instance_id"]);
    retry["expected_generation"] = json!(888);
    retry["request_id"] = json!(Uuid::new_v4());
    send(s, &retry, 409, "REJECTED").await;
    let mut reconcile = envelope(s, one, "reconcile");
    reconcile["ticket"] = answer["ticket"].clone();
    for _ in 0..2 {
        reconcile["request_id"] = json!(Uuid::new_v4());
        let b = send(s, &reconcile, 200, "CONFIRMED").await;
        assert_eq!(b["ticket"], answer["ticket"]);
        assert_eq!(b["created_delta"], 0);
    }
    reconcile["ticket"] = json!(Uuid::new_v4());
    reconcile["request_id"] = json!(Uuid::new_v4());
    send(s, &reconcile, 404, "REJECTED").await;

    // Reuse is free even with no budget. Cancellation never refunds it.
    let free = order(s, one, None, None).await;
    let reused = send(s, &free, 200, "REUSED").await;
    assert_eq!(uuid(&reused["instance_id"]), id);
    assert_eq!(reused["created_delta"], 0);
    assert_eq!(balance(s, one).await, (1, 0, 1, 1));
    assert!(
        !native_cancel(s, id, "ordinary-cancel", "isolated cancellation")
            .await
            .unwrap()
    );
    assert!(
        native_cancel(s, id, "ordinary-cancel", "isolated cancellation")
            .await
            .unwrap()
    );
    settle(s, id).await;
    let extra = order(s, one, None, None).await;
    send(s, &extra, 422, "REJECTED").await;
    assert_eq!(balance(s, one).await, (1, 0, 1, 0));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM workflow_instances")
            .fetch_one(&s.pool)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn closed_history_seven_to_eight_requires_independent_settlement() {
    let s = &setup().await;
    // Historical effects precede enrolment. Import exactly their actual
    // native receipts, under the initial paused/unsealed mode.
    let mut history = vec![];
    for n in 1..=7 {
        let i = native_create(s, s.f.version, &format!("original-{n}"), None, json!({}))
            .await
            .unwrap();
        assert!(
            !native_cancel(s, i, &format!("original-close-{n}"), "closed history")
                .await
                .unwrap()
        );
        history.push(i);
    }
    provision(s).await;
    let j = Job {
        root: Uuid::new_v4(),
        original: Uuid::new_v4(),
        source: Uuid::new_v4(),
        version: s.f.version,
        kind: KIND,
    };
    let cut = clearance(s, "cut").await;
    assert!(sqlx::query("SELECT m5r_switch($1)")
        .bind(cut)
        .execute(&s.pool)
        .await
        .is_err());
    let mut tx = s.pool.begin().await.unwrap();
    sqlx::query("SELECT workflow_m5_writer(NULL)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO m5r_roots(domain_id,root_id,budget,baseline,inventory,spent)
        VALUES($1,$2,8,7,encode(sha256(uuid_send($2)),'hex'),7)",
    )
    .bind(s.f.domain)
    .bind(j.root)
    .execute(&mut *tx)
    .await
    .unwrap();
    for (idx, i) in history.iter().enumerate() {
        let count=sqlx::query("INSERT INTO m5r_generations(domain_id,root_id,kind,generation,instance_id,
            version_id,active,import_proof,create_command)
            SELECT $1,$2,$3,$4,e.workflow_instance_id,$5,false,encode(sha256(uuid_send($2)),'hex'),e.command_id
            FROM workflow_events e WHERE e.workflow_instance_id=$6 AND e.event_type='INSTANCE_CREATED'")
            .bind(s.f.domain).bind(j.root).bind(j.kind).bind((idx+1) as i64).bind(j.version).bind(i)
            .execute(&mut *tx).await.unwrap().rows_affected();
        assert_eq!(count, 1);
    }
    tx.commit().await.unwrap();
    origin(s, j).await;
    enable(s).await;
    let c = coordinates(s, j).await;
    assert_eq!(c["generation_high_water"], 7);
    assert_eq!(balance(s, j).await, (7, 0, 8, 0));

    let q = order(s, j, None, None).await;
    send(s, &q, 409, "REJECTED").await;
    for &i in &history {
        settle(s, i).await;
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO workflow_responsibility_records(
        workflow_instance_id,recovery_owner_role,wait_reason,effect_evidence,original_op_key)
        VALUES($1,'owner','reconcile','effect_unknown','delayed') RETURNING responsibility_id",
    )
    .bind(history[0])
    .fetch_one(&s.pool)
    .await
    .unwrap();
    let blocked = order(s, j, None, None).await;
    send(s, &blocked, 409, "REJECTED").await;
    assert_eq!(balance(s, j).await, (7, 0, 8, 0));
    sqlx::query(
        "UPDATE workflow_responsibility_records SET status='resolved',
        effect_evidence='trusted_not_executed' WHERE responsibility_id=$1",
    )
    .bind(id)
    .execute(&s.pool)
    .await
    .unwrap();
    let next = create(s, j, None).await;
    assert!(!history.contains(&next));
    assert_eq!(coordinates(s, j).await["generation_high_water"], 8);
    assert_eq!(balance(s, j).await, (8, 0, 8, 1));
}
