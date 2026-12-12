//! ACC-M5B-002: two independent service stacks in one test process.
//! Synchronize on real PostgreSQL waiters, never elapsed sleep.
use super::*;
use std::time::Duration;

fn fresh(q: &Value) -> Value {
    let mut q = q.clone();
    q["correlation_id"] = json!(Uuid::new_v4());
    q
}

async fn consume(request: RequestBuilder, q: &Value) -> (u16, Value) {
    read(request.json(q).send().await.unwrap()).await
}

// The publisher guard and audit transaction use separate backends. Observe
// both application labels blocked by the audit gate, then both domain
// ShareLock backends blocking the real disclosure revocation.
async fn wait_pair(s: &FixtureState, pid: i32, writer: bool) {
    tokio::time::timeout(Duration::from_secs(4),async {
        loop {
            let ready:bool=sqlx::query_scalar(
                "SELECT count(DISTINCT a.application_name)=2
                 FROM pg_locks l JOIN pg_stat_activity a USING(pid)
                 WHERE a.datname=current_database() AND a.application_name IN ('m5-svc-a','m5-svc-b')
                   AND CASE WHEN $1 THEN
                     l.locktype='advisory' AND l.mode='ShareLock' AND l.granted
                     AND l.objsubid=2 AND l.classid=51304 AND l.objid=hashtext($3::uuid::text)::oid
                     AND l.pid=ANY(pg_blocking_pids($2))
                   ELSE
                     l.locktype='relation' AND l.relation='workflow_m5_audits'::regclass
                     AND l.mode='RowExclusiveLock' AND NOT l.granted
                     AND $2=ANY(pg_blocking_pids(l.pid))
                   END"
            ).bind(writer).bind(pid).bind(s.f.domain).fetch_one(&s.pool).await.unwrap();
            if ready {break}
            tokio::task::yield_now().await;
        }
    }).await.expect("both service pools must overlap at the observed barrier");
}

async fn allowed(s: &FixtureState, q: &Value, (status, body): (u16, Value)) {
    assert_eq!(status, 200, "{body}");
    let decision: Uuid = serde_json::from_value(body["decision_id"].clone()).unwrap();
    assert_eq!(
        body,
        json!({
            "decision_id":decision,"correlation_id":q["correlation_id"],"request_id":q["request_id"],
            "verdict":"allowed","binding_valid":true,"disclosure_granted":true,
            "authority_epoch":q["binding"]["authority_epoch"],
            "workflow_state_version":q["binding"]["workflow_state_version"]
        })
    );
    let original: Uuid = serde_json::from_value(q["request_id"].clone()).unwrap();
    let correlation: Uuid = serde_json::from_value(q["correlation_id"].clone()).unwrap();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_m5_audits a
          JOIN workflow_m5_issuances i ON i.decision_id=a.original_decision_id
          JOIN workflow_m5_audits issued ON issued.decision_id=i.decision_id
         WHERE a.decision_id=$1 AND a.correlation_id=$2 AND a.channel_id=$3
           AND a.domain_id=$4 AND a.actor_principal_id=$5 AND i.request_id=$6
           AND a.operation='consume' AND a.verdict='allowed' AND a.binding_id=i.binding_id
           AND issued.operation='snapshot' AND issued.verdict='issued'
           AND a.authority_epoch=i.authority_epoch AND issued.authority_epoch=i.authority_epoch",
    )
    .bind(decision)
    .bind(correlation)
    .bind(s.http.channel_id())
    .bind(s.f.domain)
    .bind(s.f.outsider)
    .bind(original)
    .fetch_one(&s.pool)
    .await
    .unwrap();
    assert_eq!(
        count, 1,
        "cross-replica consume must reference the original durable issuance"
    );
}

pub(super) async fn verify(s: &FixtureState) {
    let before = business(s).await;
    let binding = s.disclosure(SUMMARY, 300).await;
    let detail_b = || {
        s.http
            .replica_request(
                "GET",
                &format!("/internal/v1/workflow-instances/{}", s.instance),
                &s.issuer,
            )
            .header("workflow-m5-mode", "snapshot-v1")
            .header("workflow-m5-domain", s.f.domain.to_string())
            .header("workflow-m5-binding", binding.to_string())
    };
    let a = || s.http.request("POST", DECISIONS, &s.recipient);
    let b = || s.http.replica_request("POST", DECISIONS, &s.recipient);
    let (from_a, _) = s.projection(binding).await;
    let (from_b, _) = s.read_projection(detail_b()).await;
    assert_ne!(from_a["request_id"], from_b["request_id"]);
    let epoch = from_a["binding"]["authority_epoch"].as_i64().unwrap();
    assert_eq!(from_b["binding"]["authority_epoch"], epoch);

    let mut gate = s.pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE workflow_m5_audits IN SHARE MODE")
        .execute(&mut *gate)
        .await
        .unwrap();
    let gate_pid = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *gate)
        .await
        .unwrap();
    let mut writer = s.pool.begin().await.unwrap();
    let writer_pid = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *writer)
        .await
        .unwrap();
    let (at_a, at_b) = {
        let at_a = consume(a(), &from_b);
        let at_b = consume(b(), &from_a);
        tokio::pin!(at_a, at_b);
        tokio::select! {
            _=&mut at_a => panic!("A replied before audit"),
            _=&mut at_b => panic!("B replied before audit"),
            ()=wait_pair(s,gate_pid,false)=>{}
        }
        let revoke = sqlx::query(
            "UPDATE workflow_m5_disclosures
                SET revoked_at=clock_timestamp(),version=version+1 WHERE binding_id=$1",
        )
        .bind(binding)
        .execute(&mut *writer);
        tokio::pin!(revoke);
        tokio::select! {
            _=&mut at_a => panic!("A escaped the audit gate"),
            _=&mut at_b => panic!("B escaped the audit gate"),
            result=&mut revoke => panic!("revocation escaped the publishers: {result:?}"),
            ()=wait_pair(s,writer_pid,true)=>{}
        }
        gate.commit().await.unwrap();
        let (at_a, at_b, updated) = tokio::join!(at_a, at_b, revoke);
        assert_eq!(updated.unwrap().rows_affected(), 1);
        (at_a, at_b)
    };
    allowed(s, &from_b, at_a).await;
    allowed(s, &from_a, at_b).await;

    // Now the writer owns the fence. Neither listener can publish against
    // the still-visible old PG snapshot, even with a fresh correlation ID.
    let q = fresh(&from_a);
    let (check, detail) = tokio::join!(consume(a(), &q), detail_b().send());
    let detail = detail.unwrap();
    assert!(!detail.headers().contains_key("workflow-m5-snapshot"));
    let unavailable = (503, json!({"error":{"code":"unavailable"}}));
    assert_eq!(check, unavailable);
    assert_eq!(read(detail).await, unavailable);
    writer.commit().await.unwrap();
    let advanced: i64 =
        sqlx::query_scalar("SELECT authority_epoch FROM workflow_m5_epochs WHERE domain_id=$1")
            .bind(s.f.domain)
            .fetch_one(&s.pool)
            .await
            .unwrap();
    assert!(advanced > epoch);

    let (qa, qb) = (fresh(&from_b), fresh(&from_a));
    let (ra, rb) = tokio::join!(consume(a(), &qa), consume(b(), &qb));
    for ((status, reply), q) in [(ra, qa), (rb, qb)] {
        assert_eq!(status, 200);
        let decision: Uuid = serde_json::from_value(reply["decision_id"].clone()).unwrap();
        assert_eq!(
            reply,
            json!({"decision_id":decision,"correlation_id":q["correlation_id"],"verdict":"denied"})
        );
    }
    // Same channel and correlation at distinct endpoints: one durable
    // authorization only, despite a new, valid permission and snapshot.
    let restored = s.disclosure(SUMMARY, 300).await;
    let (new, _) = s.projection(restored).await;
    assert!(new["binding"]["authority_epoch"].as_i64().unwrap() > advanced);
    let (left, right) = tokio::join!(consume(a(), &new), consume(b(), &new));
    let mut results = [left, right];
    results.sort_by_key(|r| r.0);
    let [ok, reject] = results;
    allowed(s, &new, ok).await;
    assert_eq!(reject.0, 403);
    assert!(reject.1.get("verdict").is_none());
    assert_eq!(business(s).await, before);
    println!("ACC-M5B-002 two pools, two mTLS listeners, cross-consume, audit gate, writer fence, revocation and duplicate PASS");
}
