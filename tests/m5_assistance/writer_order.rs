//! CTR-M5B-006..008. A Case exit and escalation must enter the same
//! publication fence before either takes the Instance row lock.
use super::*;
use sqlx::{Postgres, Transaction};
use std::time::Duration;
#[path = "writer_order/members.rs"]
mod members;

// The observer holds exactly one two-key M5 domain writer lock. Match its
// full lock tag, not unrelated waits (including the shared global fence).
async fn queued(gate: &mut Transaction<'_, Postgres>, expected: usize) -> Vec<i32> {
    loop {
        let waiting: Vec<i32> = sqlx::query_scalar(
            "SELECT DISTINCT w.pid FROM pg_locks h JOIN pg_locks w
             USING (locktype,database,classid,objid,objsubid)
             WHERE h.pid=pg_backend_pid() AND h.locktype='advisory'
               AND h.classid=51304 AND h.objsubid=2 AND h.granted
               AND h.mode='ExclusiveLock' AND w.mode='ExclusiveLock'
               AND NOT w.granted AND h.pid=ANY(pg_blocking_pids(w.pid))",
        )
        .fetch_all(&mut **gate)
        .await
        .unwrap();
        assert!(waiting.len() <= expected, "unrelated domain writer");
        if waiting.len() == expected {
            return waiting;
        }
        tokio::task::yield_now().await;
    }
}

async fn race(p: &PgPool, m: &common::MockJwksServer, cancel: bool) {
    let c = Case::new(p, true, true, false).await;
    let (revision, digest) = c.route(p, "PERSONAL_DECISION", 1, true, true, None).await;
    let instance: Uuid = sqlx::query_scalar(
        "SELECT workflow_instance_id FROM workflow_assistance_cases WHERE assistance_case_id=$1",
    )
    .bind(c.id)
    .fetch_one(p)
    .await
    .unwrap();
    let (action, path, body, expected_case, event) = if cancel {
        (
            "cancel",
            format!("/internal/v1/workflow-instances/{instance}/cancel"),
            json!({"reason":"isolated cancellation"}),
            "VOIDED",
            "WORKFLOW_INSTANCE_CANCELLED",
        )
    } else {
        (
            "resolve",
            format!("/internal/v1/assistance-cases/{}/resolve", c.id),
            json!({"expectedWorkflowStateVersion":c.version,"resolution":{"message":"resolved by owner"}}),
            "RESOLVED",
            "ASSISTANCE_RESOLVED",
        )
    };
    let app = http_support::app(p, m, c.owner).await;
    let mut gate = p.begin().await.unwrap();
    sqlx::query("SELECT workflow_m5_writer($1)")
        .bind(c.domain)
        .execute(&mut *gate)
        .await
        .unwrap();

    let exit = http_support::http(app, c.owner, m, "POST", &path, Some(action), body);
    tokio::pin!(exit);
    let first = tokio::select! {
        result=&mut exit=>panic!("{action} skipped writer fence: {result:?}"),
        ids=queued(&mut gate,1)=>ids[0],
    };
    let escalate = c.execute(
        p,
        m,
        c.owner,
        "race-escalation",
        c.payload(revision, &digest),
    );
    tokio::pin!(escalate);
    let both = tokio::select! {
        result=&mut exit=>panic!("{action} escaped writer fence: {result:?}"),
        result=&mut escalate=>panic!("escalation skipped writer fence: {result:?}"),
        ids=queued(&mut gate,2)=>ids,
    };
    assert!(both.contains(&first));
    // A trigger-only fence is too late: the older writer already holds this
    // row and NOWAIT reports 55P03. Release the gate and drain both requests
    // even on that failure, before checking the probe.
    let unlocked = sqlx::query_scalar::<_, Uuid>(
        "SELECT workflow_instance_id FROM workflow_instances
         WHERE workflow_instance_id=$1 FOR UPDATE NOWAIT",
    )
    .bind(instance)
    .fetch_one(&mut *gate)
    .await;
    gate.rollback().await.unwrap();
    let ((exit_rc, exit_body), (rc, reply)) = tokio::join!(exit, escalate);
    assert_eq!(
        unlocked.unwrap_or_else(|e| panic!(
            "{action} vs escalation held Instance before domain fence: {e:?}"
        )),
        instance
    );
    assert_eq!(exit_rc, 200, "{action}: {exit_body}");
    assert_eq!(exit_body["workflowStateVersion"], c.version + 1);
    assert_eq!(rc, 409, "{action} vs escalation: {reply}");
    assert_eq!(reply["error"]["code"], "workflow_state_version_conflict");
    assert_eq!(
        reply["error"]["details"],
        json!({"expected":c.version,"actual":c.version+1})
    );
    let after = c.snapshot(p).await;
    assert_eq!(after["case_status"], expected_case);
    assert_eq!(after["version"], c.version + 1);
    for field in ["events", "questions", "linked_deadlines", "witnesses"] {
        assert_eq!(after[field], 0, "{action}.{field}");
    }
    let events:Vec<String>=sqlx::query_scalar(
        "SELECT event_type FROM workflow_events WHERE workflow_instance_id=$1 AND new_workflow_state_version>$2"
    ).bind(instance).bind(c.version).fetch_all(p).await.unwrap();
    assert_eq!(events, [event]);
    println!("M5 {action} vs escalation: both queued before Instance, HTTP {exit_rc}/{rc}");
}

pub(super) async fn run(p: &PgPool, m: &common::MockJwksServer) {
    for cancel in [false, true] {
        // Keep all futures local. Timeout drops the observer transaction
        // (SQLx rollback) and both pending handlers, leaving no spawned writer.
        tokio::time::timeout(Duration::from_secs(15), race(p, m, cancel))
            .await
            .unwrap_or_else(|_| panic!("M5 writer order timeout (cancel={cancel})"));
    }
    tokio::time::timeout(Duration::from_secs(15), provisioning_race(p, m))
        .await
        .expect("M5 provisioning writer order timeout");
    members::run(p).await;
    foreign_version(p).await;
}

// Even a well-formed but foreign definition cannot introduce an A -> B
// edge while the caller holds its source domain. Hold B until validation ends.
async fn foreign_version(p: &PgPool) {
    use svc_workflow::domain::workflow_instance::errors::CreateWorkflowInstanceError;
    let (owner, domain) = support::seed(p).await;
    let (foreign_owner, foreign) = support::seed(p).await;
    let (v, _) = support::version(p, foreign, foreign_owner, json!({"type":"object"})).await;
    let mut gate = p.begin().await.unwrap();
    sqlx::query("SELECT workflow_m5_writer($1)")
        .bind(foreign)
        .execute(&mut *gate)
        .await
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(10),
        support::create(p, owner, domain, v, json!({})),
    )
    .await;
    gate.rollback().await.unwrap();
    assert!(matches!(
        result.unwrap(),
        Err(CreateWorkflowInstanceError::CrossDomainViolation)
    ));
    println!("M5 foreign version refused without competing for foreign domain");
}

pub(super) async fn backoff(p: &PgPool, domain: Uuid, intent: Uuid) {
    use svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::{
        reconcile::notice_reconcile_failure, OwnerError,
    };
    tokio::time::timeout(Duration::from_secs(15), async {
        let mut gate = p.begin().await.unwrap();
        sqlx::query("SELECT workflow_m5_writer($1)")
            .bind(domain)
            .execute(&mut *gate)
            .await
            .unwrap();
        let failure = OwnerError::new(503, "service_unavailable");
        let notice = notice_reconcile_failure(p, intent, &failure);
        tokio::pin!(notice);
        tokio::select! {
            r=&mut notice=>panic!("notice skipped publication: {r:?}"),
            _=queued(&mut gate,1)=>{}
        }
        let before = sqlx::query_as::<_, (i32, String)>(
            "SELECT reconcile_attempt_count,state FROM workflow_owner_obligation_intents
             WHERE intent_id=$1 FOR UPDATE NOWAIT",
        )
        .bind(intent)
        .fetch_one(&mut *gate)
        .await;
        gate.rollback().await.unwrap();
        notice.await.unwrap();
        let (count, state) = before.expect("notice locked intent before its domain");
        let after = sqlx::query_as::<_, (i32, String, bool)>(
            "SELECT reconcile_attempt_count,state,reconcile_error_class IS NOT NULL
             FROM workflow_owner_obligation_intents WHERE intent_id=$1",
        )
        .bind(intent)
        .fetch_one(p)
        .await
        .unwrap();
        assert_eq!(after, (count + 1, state, true));
        println!("M5 backoff queued before intent, one update");
    })
    .await
    .expect("M5 backoff writer timeout");
}

// Hold the global exclusive writer in a third session. Follow the two
// incompatible lock requests by backend, including the actual advisory tag.
async fn global_waiter(gate: &mut Transaction<'_, Postgres>, previous: i32) -> (i32, String) {
    loop {
        let waiter = sqlx::query_as(
            "SELECT pid,mode FROM pg_locks
             WHERE locktype='advisory' AND classid=51303 AND objid=1 AND objsubid=2
               AND NOT granted AND pid<>$1 AND pg_backend_pid()=ANY(pg_blocking_pids(pid))",
        )
        .bind(previous)
        .fetch_optional(&mut **gate)
        .await
        .unwrap();
        if let Some(row) = waiter {
            return row;
        }
        tokio::task::yield_now().await;
    }
}

// Roll back each probe even on success so it cannot influence the next writer.
async fn principal_probe(
    gate: &mut Transaction<'_, Postgres>,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, sqlx::Error> {
    use sqlx::Acquire;
    let mut probe = gate.begin().await.unwrap();
    let rows = sqlx::query_scalar(
        "SELECT principal_id FROM principals WHERE principal_id=ANY($1) FOR UPDATE NOWAIT",
    )
    .bind(ids)
    .fetch_all(&mut *probe)
    .await;
    probe.rollback().await.unwrap();
    rows
}

async fn provisioning_race(p: &PgPool, m: &common::MockJwksServer) {
    use svc_workflow::{
        application::provisioning::provision_principal,
        domain::{ids::PrincipalId, provisioning::ProvisionPrincipalCommand},
    };
    let c = Case::new(p, true, true, false).await;
    let actor = support::actor(p).await;
    let (rev, digest) = c.route(p, "PERSONAL_DECISION", 1, true, true, None).await;
    let cmd = ProvisionPrincipalCommand {
        principal_id: PrincipalId::from_uuid(c.owner),
        principal_type: "agent".into(),
        enabled: true,
        source: "isolated-order".into(),
        source_revision: Some("v2".into()),
    };
    let generation = "SELECT eligibility_epoch FROM workflow_m5_epochs WHERE domain_id=$1";
    let before: i64 = sqlx::query_scalar(generation)
        .bind(c.domain)
        .fetch_one(p)
        .await
        .unwrap();
    let mut gate = p.begin().await.unwrap();
    sqlx::query("SELECT workflow_m5_writer(NULL::uuid)")
        .execute(&mut *gate)
        .await
        .unwrap();
    let request = c.execute(p, m, c.owner, "global-business", c.payload(rev, &digest));
    tokio::pin!(request);
    let (business_pid, business_mode) = tokio::select! {
        result=&mut request=>panic!("business command skipped global fence: {result:?}"),
        row=global_waiter(&mut gate,0)=>row,
    };
    // A late global lock would leave the request receipt's FK KEY SHARE
    // on the Principal while waiting, preventing the legitimate upsert.
    if let Err(err) = principal_probe(&mut gate, &[c.owner]).await {
        gate.rollback().await.unwrap();
        let result = request.await;
        panic!("business receipt took Principal before global fence: {err:?}, HTTP {result:?}");
    }
    let issuer = PrincipalId::from_uuid(actor);
    let provision = provision_principal(p, &cmd, "global-config", "isolated-order", &issuer);
    tokio::pin!(provision);
    let (config_pid, config_mode) = tokio::select! {
        result=&mut request=>panic!("business command escaped global fence: {result:?}"),
        result=&mut provision=>panic!("configuration skipped global fence: {result:?}"),
        row=global_waiter(&mut gate,business_pid)=>row,
    };
    let unlocked = principal_probe(&mut gate, &[actor, c.owner]).await;
    gate.rollback().await.unwrap();
    let ((status, body), config) = tokio::join!(request, provision);
    assert_eq!(
        unlocked
            .expect("early provisioning actor or target lock")
            .len(),
        2
    );
    assert_ne!(business_pid, config_pid);
    assert_eq!(business_mode, "ShareLock");
    assert_eq!(config_mode, "ExclusiveLock");
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["workflowStateVersion"], c.version + 1);
    assert_eq!(
        config.unwrap(),
        json!({"principalId":c.owner,"enabled":true})
    );
    let receipts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_command_receipts
         WHERE receipt_status='COMPLETED' AND response_status=200
           AND ((principal_id=$1 AND idempotency_key='global-business'
                 AND command_type='ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN')
             OR (principal_id=$2 AND idempotency_key='global-config'
                 AND command_type='PROVISION_PRINCIPAL'))",
    )
    .bind(c.owner)
    .bind(actor)
    .fetch_one(p)
    .await
    .unwrap();
    assert_eq!(receipts, 2);
    let applied: bool = sqlx::query_scalar(
        "SELECT enabled AND metadata->'provisioning'->>'sourceRevision'='v2'
         FROM principals WHERE principal_id=$1",
    )
    .bind(c.owner)
    .fetch_one(p)
    .await
    .unwrap();
    assert!(applied);
    let after: i64 = sqlx::query_scalar(generation)
        .bind(c.domain)
        .fetch_one(p)
        .await
        .unwrap();
    assert!(after > before);
    let state = c.snapshot(p).await;
    assert_eq!(state["case_status"], "HUMAN_REQUIRED");
    assert_eq!(state["version"], c.version + 1);
    for key in ["events", "questions", "linked_deadlines", "witnesses"] {
        assert_eq!(state[key], 1, "{key}");
    }
    println!("M5 receipt FK and provisioning: global S then X before both Principal locks, HTTP 200 and config committed");
}
