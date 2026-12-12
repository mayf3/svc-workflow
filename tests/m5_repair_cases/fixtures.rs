//! Isolated control-plane setup. No instance or success receipt is fabricated.
use super::*;

pub(super) const PATH: &str = "/internal/v1/m5/repair";
pub(super) const KIND: &str = "stall";

#[derive(Clone, Copy, Debug)]
pub(super) struct Job {
    pub root: Uuid,
    pub original: Uuid,
    pub source: Uuid,
    pub version: Uuid,
    pub kind: &'static str,
}

pub(super) async fn provision(s: &FixtureState) {
    sqlx::query(
        "INSERT INTO m5r_environment(environment,policy_revision) VALUES(gen_random_uuid(),1)",
    )
    .execute(&s.pool)
    .await
    .unwrap();
    enrol(s, KIND, s.f.version, 4).await;
}

pub(super) async fn enrol(s: &FixtureState, kind: &str, version: Uuid, major: i64) {
    sqlx::query("INSERT INTO m5r_families
                 SELECT $1,workflow_definition_id,$2 FROM workflow_definition_versions WHERE definition_version_id=$3
                 ON CONFLICT DO NOTHING")
        .bind(s.f.domain).bind(kind).bind(version).execute(&s.pool).await.unwrap();
    let n=sqlx::query("INSERT INTO m5r_versions(domain_id,family,version_id,graph_digest,schema_digest,contract_major)
         SELECT $1,v.workflow_definition_id,v.definition_version_id,v.definition_digest,
         encode(sha256(convert_to(jsonb_build_array(v.context_schema,v.submission_schema)::text,'UTF8')),'hex'),$3
         FROM workflow_definition_versions v WHERE v.definition_version_id=$2 AND v.version_status='PUBLISHED'")
        .bind(s.f.domain).bind(version).bind(major).execute(&s.pool).await.unwrap().rows_affected();
    assert_eq!(n, 1);
}

pub(super) async fn clearance(s: &FixtureState, action: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO m5r_clearance SELECT gen_random_uuid(),environment,mode_epoch,$1,
        m5r_inventory(),$2,$3,true,true,true,true,true,now()+interval '1 hour' FROM m5r_environment RETURNING clearance")
        .bind(action).bind(s.f.coordinator).bind(s.f.owner).fetch_one(&s.pool).await.unwrap()
}

pub(super) async fn switch(s: &FixtureState, action: &str) -> i64 {
    let id = clearance(s, action).await;
    sqlx::query_scalar("SELECT m5r_switch($1)")
        .bind(id)
        .fetch_one(&s.pool)
        .await
        .unwrap()
}

pub(super) async fn enable(s: &FixtureState) {
    switch(s, "cut").await;
    switch(s, "resumeNew").await;
}

pub(super) async fn job(s: &FixtureState, budget: i64) -> Job {
    let job = Job {
        root: Uuid::new_v4(),
        original: Uuid::new_v4(),
        source: Uuid::new_v4(),
        version: s.f.version,
        kind: KIND,
    };
    sqlx::query(
        "INSERT INTO m5r_roots(domain_id,root_id,budget,baseline,inventory,spent)
        VALUES($1,$2,$3,0,encode(sha256(uuid_send($2)),'hex'),0)",
    )
    .bind(s.f.domain)
    .bind(job.root)
    .bind(budget)
    .execute(&s.pool)
    .await
    .unwrap();
    origin(s, job).await;
    job
}

pub(super) async fn origin(s: &FixtureState, j: Job) {
    sqlx::query("INSERT INTO m5r_origins VALUES($1,$2,$3,'job',$4)")
        .bind(s.f.domain)
        .bind(j.root)
        .bind(s.f.outsider)
        .bind(j.original)
        .execute(&s.pool)
        .await
        .unwrap();
    source(s, j).await;
}

pub(super) async fn source(s: &FixtureState, j: Job) {
    sqlx::query(
        "INSERT INTO m5r_sources(domain_id,source_id,root_id,source_revision,proof,expires_at)
        VALUES($1,$2,$3,1,encode(sha256(uuid_send($2)),'hex'),now()+interval '1 hour')",
    )
    .bind(s.f.domain)
    .bind(j.source)
    .bind(j.root)
    .execute(&s.pool)
    .await
    .unwrap();
    authorize(s, j).await;
}

pub(super) async fn authorize(s: &FixtureState, j: Job) {
    for op in [
        "coordinates",
        "lookup",
        "admit",
        "succeed",
        "result",
        "reconcile",
    ] {
        register(s, j.root, j.source, j.kind, j.version, s.f.owner, op).await;
    }
}

pub(super) fn envelope(s: &FixtureState, j: Job, op: &str) -> Value {
    let mut q = json!({"protocol":"M5RepairV1","request_id":Uuid::new_v4(),
        "operation":op,"domain_id":s.f.domain,"source_id":j.source});
    if !matches!(op, "result" | "reconcile") {
        q["kind"] = json!(j.kind);
        q["target_version"] = json!(j.version);
    }
    q
}

pub(super) fn request(s: &FixtureState, q: &Value, replica: bool) -> reqwest::RequestBuilder {
    let token = s.http.token(s.f.owner, "workflow.execute workflow.read");
    let req = if replica {
        s.http.replica_request("POST", PATH, &token)
    } else {
        s.http.request("POST", PATH, &token)
    };
    req.json(q)
}

pub(super) async fn call(s: &FixtureState, q: &Value, replica: bool) -> (u16, Value) {
    let response = request(s, q, replica).send().await.unwrap();
    let status = response.status().as_u16();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(
        body["request_id"], q["request_id"],
        "{status} {body} for {q}"
    );
    assert!(
        body["decision"].is_string() && body["reason"].is_string(),
        "{status} {body}"
    );
    (status, body)
}

pub(super) async fn send(s: &FixtureState, q: &Value, status: u16, decision: &str) -> Value {
    let (code, body) = call(s, q, false).await;
    assert_eq!(
        (code, body["decision"].as_str()),
        (status, Some(decision)),
        "{q} -> {body}"
    );
    body
}

pub(super) fn uuid(v: &Value) -> Uuid {
    v.as_str().unwrap().parse().unwrap()
}

pub(super) async fn coordinates(s: &FixtureState, j: Job) -> Value {
    let b = send(s, &envelope(s, j, "coordinates"), 200, "COORDINATES").await;
    for field in [
        "root_revision",
        "generation_high_water",
        "source_revision",
        "mode_epoch",
    ] {
        assert!(b[field].is_u64(), "{field} missing in {b}");
    }
    assert!(b.get("instance_id").is_none());
    b
}

pub(super) async fn order(
    s: &FixtureState,
    j: Job,
    reference: Option<&str>,
    predecessor: Option<Uuid>,
) -> Value {
    let c = coordinates(s, j).await;
    let gen = c["generation_high_water"].as_i64().unwrap();
    let op = if predecessor.is_some() {
        "succeed"
    } else {
        "admit"
    };
    let mut q = envelope(s, j, op);
    let id = Uuid::new_v4();
    q["order_id"] = json!(id);
    q["expected_generation"] = json!(gen);
    q["expected_revision"] = c["root_revision"].clone();
    q["expected_mode_epoch"] = c["mode_epoch"].clone();
    q["idempotency_key"] = json!(Uuid::new_v4());
    let approved = json!({"domainId":s.f.domain,"definitionVersionId":j.version,
        "executionClass":"BUSINESS","externalReference":reference,"metadata":{},
        "contextPayload":{"scope":"isolated workflow repair","persistentCursor":{"jobId":j.original},
        "acceptanceCriteria":["verify committed fixture"]}});
    let mut old = None;
    if let Some(i) = predecessor {
        let (visit,state,version,proof):(Uuid,i32,Uuid,String)=sqlx::query_as(
           "SELECT l.visit_id,l.state_version,l.version_id,a.proof::text FROM m5r_liveness l
            JOIN m5r_settlements a USING(instance_id,visit_id,state_version) WHERE l.instance_id=$1 AND l.active AND NOT a.revoked"
        ).bind(i).fetch_one(&s.pool).await.unwrap();
        let decision = Uuid::new_v4();
        old = Some((visit, state, version, decision, proof));
        q["predecessor"] = json!(i);
        q["visit_id"] = json!(visit);
        q["state_version"] = json!(state);
        q["decision_id"] = json!(decision);
    }
    let grant: Uuid = sqlx::query_scalar(
        "SELECT grant_id FROM m5r_grants WHERE source_id=$1 AND kind=$2
          AND version_id=$3 AND actor=$4 AND operation=$5 AND NOT revoked",
    )
    .bind(j.source)
    .bind(j.kind)
    .bind(j.version)
    .bind(s.f.owner)
    .bind(op)
    .fetch_one(&s.pool)
    .await
    .unwrap();
    let trigger = q["idempotency_key"].as_str().unwrap();
    sqlx::query(
        "INSERT INTO m5r_findings SELECT domain_id,source_id,source_revision,proof,$1,$2,$3
      FROM m5r_sources WHERE domain_id=$4 AND source_id=$5",
    )
    .bind(s.f.owner)
    .bind(trigger)
    .bind(jcs_canonicalize::sha256_jcs_hex(&approved).unwrap())
    .bind(s.f.domain)
    .bind(j.source)
    .execute(&s.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO m5r_orders VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)")
        .bind(id)
        .bind(grant)
        .bind(c["source_revision"].as_i64().unwrap())
        .bind(gen)
        .bind(approved)
        .bind(trigger)
        .bind(predecessor)
        .bind(old.as_ref().map(|p| p.0))
        .bind(old.as_ref().map(|p| p.1))
        .bind(old.as_ref().map(|p| p.2))
        .bind(old.as_ref().map(|p| p.3))
        .bind(old.as_ref().map(|_| "independent succession decision"))
        .bind(old.as_ref().map(|p| &p.4))
        .bind(s.f.owner)
        .execute(&s.pool)
        .await
        .unwrap();
    q
}

pub(super) async fn create(s: &FixtureState, j: Job, old: Option<Uuid>) -> Uuid {
    let q = order(s, j, None, old).await;
    let b = send(s, &q, 200, "CREATED").await;
    assert_eq!(b["created_delta"], 1);
    assert_eq!(
        b["generation"],
        q["expected_generation"].as_i64().unwrap() + 1
    );
    let i = uuid(&b["instance_id"]);
    let ticket = uuid(&b["ticket"]);
    let (created,cancelled):(i64,i64)=sqlx::query_as(
        "SELECT count(*) FILTER(WHERE e.event_type='INSTANCE_CREATED' AND e.workflow_instance_id=$1
              AND c.command_id=g.create_command AND c.request_hash=t.create_hash),
            count(*) FILTER(WHERE e.event_type='WORKFLOW_INSTANCE_CANCELLED' AND e.workflow_instance_id=$3
              AND c.command_id=g.cancel_command AND c.request_hash=t.cancel_hash)
         FROM m5r_tickets t JOIN m5r_generations g USING(ticket)
         JOIN workflow_command_receipts c ON c.principal_id=t.actor AND c.idempotency_key IN(t.create_key,t.cancel_key)
         JOIN workflow_events e ON e.command_id=c.command_id
         WHERE ticket=$2 AND t.state='confirmed' AND c.receipt_status='COMPLETED' AND c.response_status=200")
        .bind(i).bind(ticket).bind(old).fetch_one(&s.pool).await.unwrap();
    assert_eq!((created, cancelled), (1, i64::from(old.is_some())));
    i
}

pub(super) async fn drain(s: &FixtureState, i: Uuid) {
    sqlx::query(
        "UPDATE workflow_outbox SET delivered_at=clock_timestamp()
                WHERE workflow_instance_id=$1 AND delivered_at IS NULL",
    )
    .bind(i)
    .execute(&s.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE workflow_forum_bindings SET binding_state='BOUND',forum_thread_id=$1::uuid::text
                 WHERE workflow_instance_id=$1 AND binding_state='PENDING'",
    )
    .bind(i)
    .execute(&s.pool)
    .await
    .unwrap();
}

pub(super) async fn attest(s: &FixtureState, i: Uuid) {
    let r=sqlx::query("INSERT INTO m5r_settlements SELECT instance_id,visit_id,state_version,
        encode(sha256(uuid_send(instance_id)||uuid_send(visit_id)||int4send(state_version)),'hex'),$2,
        true,true,true,now()+interval '1 hour',false FROM m5r_liveness WHERE instance_id=$1")
        .bind(i).bind(s.f.coordinator).execute(&s.pool).await.unwrap();
    assert_eq!(r.rows_affected(), 1);
}

pub(super) async fn settle(s: &FixtureState, i: Uuid) {
    drain(s, i).await;
    attest(s, i).await;
}

pub(super) async fn balance(s: &FixtureState, j: Job) -> (i64, i64, i64, i64) {
    let r:(i64,i64,i64,i64,i64,i64)=sqlx::query_as(
        "SELECT baseline,spent,budget,
           (SELECT count(*) FROM m5r_tickets t WHERE t.root_id=r.root_id AND t.state='held'),
           (SELECT count(*) FROM m5r_generations g WHERE g.root_id=r.root_id AND g.ticket IS NOT NULL),
           (SELECT count(*) FROM m5r_generations g JOIN m5r_liveness l USING(instance_id)
            WHERE g.root_id=r.root_id AND g.active AND l.active)
         FROM m5r_roots r WHERE root_id=$1")
        .bind(j.root).fetch_one(&s.pool).await.unwrap();
    let (b, spent, budget, held, e, active) = r;
    assert!(
        held <= 1 && b + e <= spent + held && spent + held <= budget,
        "{r:?}"
    );
    assert_eq!(b + e, spent);
    (spent, held, budget, active)
}
