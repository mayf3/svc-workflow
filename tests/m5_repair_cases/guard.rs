//! Independent authority and restart controls. Only the disposable database
//! created for this test and the authenticated loopback services are used.
use super::*;

fn undisclosed(reply: &Value) {
    for field in [
        "generation_high_water",
        "generation",
        "root_revision",
        "mode_epoch",
        "source_revision",
        "instance_id",
        "ticket",
        "visit_id",
    ] {
        assert!(
            reply.get(field).is_none(),
            "{field} disclosed on denial: {reply}"
        );
    }
}

#[tokio::test]
async fn restored_membership_requires_new_grant_and_new_order() {
    let s = &setup().await;
    provision(s).await;
    let j = job(s, 1).await;
    enable(s).await;
    let mut old = order(s, j, None, None).await;
    let original = uuid(&old["order_id"]);
    let initial: i64 =
        sqlx::query_scalar("SELECT eligibility_epoch FROM workflow_m5_epochs WHERE domain_id=$1")
            .bind(s.f.domain)
            .fetch_one(&s.pool)
            .await
            .unwrap();
    for enabled in [false, true] {
        let n = sqlx::query(
            "UPDATE domain_role_bindings SET enabled=$3
               WHERE domain_id=$1 AND principal_id=$2 AND role_key='DOMAIN_MEMBER'",
        )
        .bind(s.f.domain)
        .bind(s.f.coordinator)
        .bind(enabled)
        .execute(&s.pool)
        .await
        .unwrap()
        .rows_affected();
        assert_eq!(n, 1);
        undisclosed(&send(s, &envelope(s, j, "coordinates"), 403, "REJECTED").await);
        old["request_id"] = json!(Uuid::new_v4());
        undisclosed(&send(s, &old, 403, "REJECTED").await);
    }
    let current: i64 =
        sqlx::query_scalar("SELECT eligibility_epoch FROM workflow_m5_epochs WHERE domain_id=$1")
            .bind(s.f.domain)
            .fetch_one(&s.pool)
            .await
            .unwrap();
    assert!(current > initial);
    sqlx::query("UPDATE m5r_grants SET revoked=true WHERE source_id=$1")
        .bind(j.source)
        .execute(&s.pool)
        .await
        .unwrap();
    authorize(s, j).await;
    assert_eq!(coordinates(s, j).await["generation_high_water"], 0);
    old["request_id"] = json!(Uuid::new_v4());
    undisclosed(&send(s, &old, 403, "REJECTED").await);
    assert_eq!(balance(s, j).await, (0, 0, 1, 0));
    let fresh = order(s, j, None, None).await;
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT a.grant_id<>b.grant_id FROM m5r_orders a
        CROSS JOIN m5r_orders b WHERE a.order_id=$1 AND b.order_id=$2"
    )
    .bind(original)
    .bind(uuid(&fresh["order_id"]))
    .fetch_one(&s.pool)
    .await
    .unwrap());
    send(s, &fresh, 200, "CREATED").await;
    assert_eq!(balance(s, j).await, (1, 0, 1, 1));
    sqlx::query("UPDATE m5r_grants SET revoked=true WHERE source_id=$1 AND NOT revoked")
        .bind(j.source)
        .execute(&s.pool)
        .await
        .unwrap();
    let mut recovery = envelope(s, j, "result");
    recovery["idempotency_key"] = fresh["idempotency_key"].clone();
    undisclosed(&send(s, &recovery, 403, "REJECTED").await);
}

#[tokio::test]
async fn audit_required_before_disclosure_and_pruned_at_365_days() {
    let s = &setup().await;
    provision(s).await;
    let j = job(s, 1).await;
    enable(s).await;
    let q = order(s, j, None, None).await;
    sqlx::raw_sql(
        "CREATE FUNCTION stop_audit() RETURNS trigger LANGUAGE plpgsql AS $$
           BEGIN RAISE EXCEPTION 'isolated unavailable audit'; END $$;
         CREATE TRIGGER stop_audit BEFORE INSERT ON m5r_audits FOR EACH ROW
           WHEN (NEW.decision IN ('RESERVED','COORDINATES','ABSENT')) EXECUTE FUNCTION stop_audit();"
    ).execute(&s.pool).await.unwrap();
    let mut lookup = envelope(s, j, "lookup");
    lookup["expected_generation"] = json!(0);
    for attempt in [envelope(s, j, "coordinates"), lookup, q.clone()] {
        let failure = send(s, &attempt, 503, "REJECTED").await;
        undisclosed(&failure);
        assert_eq!(failure["reason"], "UNAVAILABLE");
        let decisions: Vec<String> =
            sqlx::query_scalar("SELECT decision FROM m5r_audits WHERE request_id=$1")
                .bind(uuid(&attempt["request_id"]))
                .fetch_all(&s.pool)
                .await
                .unwrap();
        assert_eq!(decisions, ["UNAVAILABLE"]);
    }
    assert_eq!(balance(s, j).await, (0, 0, 1, 0));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM m5r_requests")
            .fetch_one(&s.pool)
            .await
            .unwrap(),
        0
    );
    sqlx::query("DROP TRIGGER stop_audit ON m5r_audits")
        .execute(&s.pool)
        .await
        .unwrap();
    let current = envelope(s, j, "coordinates");
    send(s, &current, 200, "COORDINATES").await;
    let id = uuid(&current["request_id"]);
    // Use copies of the real emitted fact at either side of the retention
    // boundary. The original audit and current business facts must survive.
    let mut probes = vec![];
    for hours in [8759_i32, 8760, 8761] {
        let copy:Uuid=sqlx::query_scalar("INSERT INTO m5r_audits(created_at,request_id,actor,domain_id,operation,decision)
           SELECT clock_timestamp()-make_interval(hours=>$1),request_id,actor,domain_id,operation,decision
           FROM m5r_audits WHERE request_id=$2 AND decision='COORDINATES' ORDER BY created_at DESC LIMIT 1
           RETURNING audit_id").bind(hours).bind(id).fetch_one(&s.pool).await.unwrap();
        probes.push(copy);
    }
    sqlx::query("SELECT workflow_m5_purge_expired()")
        .execute(&s.pool)
        .await
        .unwrap();
    let remaining: Vec<Uuid> =
        sqlx::query_scalar("SELECT audit_id FROM m5r_audits WHERE audit_id=ANY($1)")
            .bind(&probes)
            .fetch_all(&s.pool)
            .await
            .unwrap();
    assert_eq!(remaining, [probes[0]]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM m5r_audits WHERE request_id=$1")
            .bind(id)
            .fetch_one(&s.pool)
            .await
            .unwrap(),
        2
    );
    assert_eq!(coordinates(s, j).await["generation_high_water"], 0);
    // Replace the live approval with a correctly shaped, already expired
    // one at the identical eligibility epoch. Wall-clock validity is
    // independently required even when all other identities still match.
    let retired: Uuid = sqlx::query_scalar(
        "UPDATE m5r_grants SET revoked=true
        WHERE source_id=$1 AND operation='coordinates' AND NOT revoked RETURNING grant_id",
    )
    .bind(j.source)
    .fetch_one(&s.pool)
    .await
    .unwrap();
    let inserted = sqlx::query(
        "INSERT INTO m5r_grants
        SELECT gen_random_uuid(),domain_id,source_id,kind,version_id,actor,channel,service_id,
          cohort,writer,operation,approved_by,eligibility_epoch,policy_revision,
          now()-interval '1 hour',now()-interval '1 second',false
        FROM m5r_grants WHERE grant_id=$1",
    )
    .bind(retired)
    .execute(&s.pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(inserted, 1);
    undisclosed(&send(s, &envelope(s, j, "coordinates"), 403, "REJECTED").await);
}

#[tokio::test]
async fn replacement_proof_cannot_revive_revoked_succession_decision() {
    let s = &setup().await;
    provision(s).await;
    let j = job(s, 2).await;
    enable(s).await;
    let i = create(s, j, None).await;
    settle(s, i).await;
    let stale = order(s, j, None, Some(i)).await;
    let proof:String=sqlx::query_scalar("UPDATE m5r_settlements SET revoked=true WHERE instance_id=$1
        AND proof=(SELECT settlement FROM m5r_orders WHERE order_id=$2) AND NOT revoked RETURNING proof::text")
        .bind(i).bind(uuid(&stale["order_id"])).fetch_one(&s.pool).await.unwrap();
    let replacement:String=sqlx::query_scalar("INSERT INTO m5r_settlements
        SELECT instance_id,visit_id,state_version,encode(sha256(uuid_send(gen_random_uuid())),'hex'),issuer,
           effects_settled,stopped,late_fenced,expires_at,false
        FROM m5r_settlements WHERE instance_id=$1 AND proof=$2 AND revoked RETURNING proof::text")
        .bind(i).bind(&proof).fetch_one(&s.pool).await.unwrap();
    assert_ne!(proof, replacement);
    let rejected = send(s, &stale, 409, "REJECTED").await;
    assert!(rejected.get("ticket").is_none());
    assert_eq!(balance(s, j).await, (1, 0, 2, 1));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM m5r_tickets WHERE order_id=$1")
            .bind(uuid(&stale["order_id"]))
            .fetch_one(&s.pool)
            .await
            .unwrap(),
        0
    );
    let fresh = order(s, j, None, Some(i)).await;
    for k in [
        "predecessor",
        "visit_id",
        "state_version",
        "expected_generation",
        "expected_revision",
    ] {
        assert_eq!(stale[k], fresh[k]);
    }
    assert_ne!(stale["decision_id"], fresh["decision_id"]);
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT settlement::text FROM m5r_orders WHERE order_id=$1"
        )
        .bind(uuid(&fresh["order_id"]))
        .fetch_one(&s.pool)
        .await
        .unwrap(),
        replacement
    );
    let next = send(s, &fresh, 200, "CREATED").await;
    assert_ne!(uuid(&next["instance_id"]), i);
    assert_eq!(balance(s, j).await, (2, 0, 2, 1));
}

#[tokio::test]
async fn same_actor_and_key_in_two_authorized_domains_have_one_effect() {
    let mut s = setup().await;
    let a = s.f;
    let mut b =
        super::super::fixture::setup_with_gate(&s.pool, 3, false, common::admitting_gate()).await;
    assert_ne!(a.domain, b.domain);
    // Run two independently approved requests with one real principal. A
    // fabricated foreign domain and a 403 would not test global key identity.
    sqlx::query(
        "UPDATE domain_role_bindings SET enabled=false
        WHERE domain_id=$1 AND principal_id=$2 AND role_key='DOMAIN_OWNER'",
    )
    .bind(b.domain)
    .bind(b.owner)
    .execute(&s.pool)
    .await
    .unwrap();
    b.owner = a.owner;
    sqlx::query(
        "INSERT INTO domain_role_bindings(binding_id,domain_id,principal_id,role_key)
        VALUES(gen_random_uuid(),$1,$2,'DOMAIN_OWNER')",
    )
    .bind(b.domain)
    .bind(b.owner)
    .execute(&s.pool)
    .await
    .unwrap();
    provision(&s).await;
    let left = job(&s, 1).await;
    s.f = b;
    enrol(&s, KIND, b.version, 4).await;
    let right = job(&s, 1).await;
    enable(&s).await;
    let independent = order(&s, right, None, None).await;
    s.f = a;
    let p = order(&s, left, None, None).await;
    let first = send(&s, &p, 200, "CREATED").await;
    // The independent finding key is also principal-global. It is
    // impossible to authorize two findings for one such key; prove it
    // mechanically, then check the actual conflict and original result.
    let duplicate = sqlx::query(
        "INSERT INTO m5r_findings
        SELECT domain_id,source_id,source_revision,source_proof,actor,$2,body_digest
        FROM m5r_findings WHERE actor=$1 AND trigger_key=$3",
    )
    .bind(a.owner)
    .bind(p["idempotency_key"].as_str().unwrap())
    .bind(independent["idempotency_key"].as_str().unwrap())
    .execute(&s.pool)
    .await
    .unwrap_err();
    assert_eq!(
        duplicate.as_database_error().unwrap().code().as_deref(),
        Some("23505")
    );
    let mut collision = independent.clone();
    collision["request_id"] = json!(Uuid::new_v4());
    collision["idempotency_key"] = p["idempotency_key"].clone();
    let mut retry = p.clone();
    retry["request_id"] = json!(Uuid::new_v4());
    let (x, y) = tokio::join!(call(&s, &retry, false), call(&s, &collision, true));
    assert_eq!(x.0, 200);
    assert_eq!(x.1["ticket"], first["ticket"]);
    assert_eq!(x.1["created_delta"], 0);
    assert_eq!(y.0, 409, "{y:?}");
    assert_eq!(y.1["decision"], "REJECTED");
    undisclosed(&y.1);
    assert_eq!(balance(&s, left).await, (1, 0, 1, 1));
    assert_eq!(balance(&s, right).await, (0, 0, 1, 0));
    let stored: (Uuid, i64) = sqlx::query_as(
        "SELECT source_id,count(*) OVER () FROM m5r_requests
        WHERE actor=$1 AND key=$2",
    )
    .bind(a.owner)
    .bind(p["idempotency_key"].as_str().unwrap())
    .fetch_one(&s.pool)
    .await
    .unwrap();
    assert_eq!(stored, (left.source, 1));
    // Positive control: the losing domain can create using its own authorized key.
    send(&s, &independent, 200, "CREATED").await;
    assert_eq!(balance(&s, right).await, (1, 0, 1, 1));
}

/// A fresh service and pool with read-only default transactions exercise a
/// standby *condition*. This is not evidence of physical PG replication.
#[tokio::test]
async fn restart_preserves_held_ticket_and_read_only_replica_cannot_write() {
    let mut s = setup().await;
    provision(&s).await;
    let j = job(&s, 2).await;
    enable(&s).await;
    let original = order(&s, j, None, None).await;
    let (code, first) = call(&s, &original, true).await;
    assert_eq!(code, 200, "{first}");
    let old = uuid(&first["instance_id"]);
    settle(&s, old).await;
    let q = order(&s, j, None, Some(old)).await;
    let unresolved = races::rollback_at(&s, old, &q, "before_settlement").await;
    let ticket = uuid(&unresolved["ticket"]);
    let mut r = envelope(&s, j, "reconcile");
    r["ticket"] = json!(ticket);
    let mut lookup = envelope(&s, j, "result");
    lookup["idempotency_key"] = q["idempotency_key"].clone();
    // The restarted endpoint cannot disclose or settle a protected outcome
    // when its independent pool cannot lock/write and audit on the primary.
    s.http.restart_replica(true).await;
    for query in [&r, &lookup, &q] {
        let response = request(&s, query, true).send().await.unwrap();
        assert_eq!(response.status(), 503);
        undisclosed(&response.json::<Value>().await.unwrap());
    }
    assert_eq!(balance(&s, j).await, (1, 1, 2, 1));
    let mut p = original.clone();
    p["request_id"] = json!(Uuid::new_v4());
    let stable = send(&s, &p, 200, "CREATED").await;
    assert_eq!(uuid(&stable["instance_id"]), old);
    assert_eq!(stable["created_delta"], 0);
    s.http.restart_replica(false).await;
    lookup["request_id"] = json!(Uuid::new_v4());
    let (code, pending) = call(&s, &lookup, true).await;
    assert_eq!(code, 202, "{pending}");
    assert_eq!(uuid(&pending["ticket"]), ticket);
    assert_eq!(pending["decision"], "OUTCOME_UNKNOWN");
    r["request_id"] = json!(Uuid::new_v4());
    let (code, closed) = call(&s, &r, true).await;
    assert_eq!(code, 200, "{closed}");
    assert_eq!(closed["decision"], "FENCED_ABSENT");
    s.http.restart_replica(false).await;
    let mut late = q.clone();
    late["request_id"] = json!(Uuid::new_v4());
    let (code, rejected) = call(&s, &late, true).await;
    assert_eq!(code, 422, "{rejected}");
    assert_eq!(rejected["decision"], "REJECTED");
    assert_eq!(uuid(&rejected["ticket"]), ticket);
    assert_eq!(balance(&s, j).await, (1, 0, 2, 1));
    let mode: (String, bool) = sqlx::query_as("SELECT mode,sealed FROM m5r_environment")
        .fetch_one(&s.pool)
        .await
        .unwrap();
    assert_eq!(mode, ("modern".into(), true));
    let replacement = create(&s, j, Some(old)).await;
    assert_ne!(replacement, old);
    assert_eq!(balance(&s, j).await, (2, 0, 2, 1));
}

#[tokio::test]
async fn sealed_adoption_requires_empty_family() {
    let s = &setup().await;
    let id = native_create(s, s.f.version, "before-enrollment", None, json!({}))
        .await
        .unwrap();
    native_cancel(s, id, "terminal-before-enrollment", "history")
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO m5r_environment(environment,policy_revision) VALUES(gen_random_uuid(),1)",
    )
    .execute(&s.pool)
    .await
    .unwrap();
    enable(s).await;
    let error=sqlx::query("INSERT INTO m5r_families SELECT $1,workflow_definition_id,'retired' FROM workflow_definition_versions WHERE definition_version_id=$2")
        .bind(s.f.domain).bind(s.f.version).execute(&s.pool).await.unwrap_err();
    assert!(
        error
            .to_string()
            .contains("sealed family has unaccounted native history"),
        "{error}"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM m5r_families")
            .fetch_one(&s.pool)
            .await
            .unwrap(),
        0
    );
    let (first, next) = publish_pair(s, "brand-new", true).await;
    assert_ne!(first, next);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM m5r_families")
            .fetch_one(&s.pool)
            .await
            .unwrap(),
        1
    );
}
