use super::{workflow::End::*, Case};
use serde_json::json;
use uuid::Uuid;

async fn invalid(c: Case) {
    let reply = c.call("closure", 422).await;
    assert_eq!(reply["reason"], "INVALID_DELIVERY_BINDING");
    assert_eq!(c.host.stats("A"), (0, 0));
    assert_eq!(c.host.stats("B"), (0, 0));
    assert!(c.receipt().await.is_none() && !c.pending().await);
}

#[tokio::test]
async fn active_repair() {
    invalid(Case::variant(Active, Completed, Case::urls()).await).await;
}
#[tokio::test]
async fn active_delivery() {
    invalid(Case::variant(Completed, Active, Case::urls()).await).await;
}
#[tokio::test]
async fn cancelled_repair() {
    invalid(Case::variant(Cancelled, Completed, Case::urls()).await).await;
}
#[tokio::test]
async fn cancelled_delivery() {
    invalid(Case::variant(Completed, Cancelled, Case::urls()).await).await;
}
#[tokio::test]
async fn wrong_repair_visit() {
    invalid(Case::variant(WrongVisit, Completed, Case::urls()).await).await;
}
#[tokio::test]
async fn wrong_delivery_visit() {
    invalid(Case::variant(Completed, WrongVisit, Case::urls()).await).await;
}
#[tokio::test]
async fn missing_pr() {
    let mut payload = Case::urls();
    payload["urls"].as_array_mut().unwrap().pop();
    invalid(Case::with_payload(payload).await).await;
}

#[tokio::test]
async fn lost_confirmation_blocks_b() {
    let c = Case::new().await;
    c.host.control("A", "lost_ack");
    assert_eq!(c.call("closure", 202).await["decision"], "UNKNOWN");
    assert_eq!(c.host.stats("A"), (1, 1));
    assert_eq!(c.host.stats("B"), (0, 0));
    for mode in ["missing_oid", "wrong_intent", "unreachable"] {
        c.host.control("A", mode);
        assert_eq!(c.call("closure", 202).await["decision"], "UNKNOWN");
        assert_eq!(c.host.stats("B"), (0, 0));
        assert!(!c.recorded("A").await);
    }
    c.host.control("A", "confirmed");
    assert_eq!(c.call("result", 202).await["decision"], "PARTIAL");
    assert!(c.recorded("A").await);
    assert_eq!(c.host.stats("B"), (0, 0));
    // Only the authorized closure can obtain B's first commitment.
    assert_eq!(c.call("closure", 200).await["decision"], "GIT_MERGED");
    assert_eq!(c.host.stats("A"), (1, 1));
    assert_eq!(c.host.stats("B"), (1, 1));
}

async fn archive(c: &Case) {
    use svc_workflow::{
        application::workflow_instance::archive::archive_workflow_instance,
        domain::{
            ids::{PrincipalId, WorkflowInstanceId},
            workflow_instance::commands::ArchiveWorkflowInstanceCommand,
        },
    };
    let id: Uuid = serde_json::from_value(c.closure["workflow_id"].clone()).unwrap();
    let state: i32 = serde_json::from_value(c.closure["state_version"].clone()).unwrap();
    archive_workflow_instance(
        &c.s.pool,
        ArchiveWorkflowInstanceCommand {
            principal_id: PrincipalId::from_uuid(c.s.f.owner),
            idempotency_key: Uuid::new_v4().to_string(),
            command_schema_version: "v1".to_owned(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(id),
            expected_workflow_state_version: state,
            reason: "fixture_archive".to_owned(),
        },
        &jcs_canonicalize::sha256_jcs_hex(&json!([id, c.s.f.owner, state, "fixture_archive"]))
            .unwrap(),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn archive_before_b() {
    let c = Case::new().await;
    c.host.control("A", "late_unproven");
    assert_eq!(c.call("closure", 202).await["decision"], "UNKNOWN");
    assert!(c.host.complete("A"));
    c.host.control("A", "confirmed");
    archive(&c).await;
    assert_eq!(c.call("closure", 202).await["decision"], "PARTIAL");
    assert!(c.recorded("A").await);
    assert_eq!(c.host.stats("A"), (1, 1));
    assert_eq!(c.host.stats("B"), (0, 0));
    assert!(c.pending().await);
}

#[tokio::test]
async fn archived_after_queue() {
    let c = Case::new().await;
    for slot in ["A", "B"] {
        c.host.control(slot, "late");
    }
    assert_eq!(c.call("closure", 202).await["decision"], "UNKNOWN");
    for slot in ["A", "B"] {
        assert_eq!(c.host.stats(slot), (1, 0));
    }
    // Neither host is told about this change via the fixture control plane.
    // A genuine native command invalidates a previously eligible pair.
    archive(&c).await;
    for slot in ["A", "B"] {
        assert!(!c.host.complete(slot));
        assert_eq!(c.host.stats(slot), (1, 0));
    }
    assert!(c.pending().await);
    assert_eq!(c.call("reconcile", 422).await["decision"], "FENCED_ABSENT");
    assert!(!c.pending().await);
}

#[tokio::test]
async fn unavailable_is_audited() {
    let c = Case::new().await;
    c.host.control("A", "unsupported");
    let blocked = c.call("closure", 503).await;
    assert_eq!(blocked["reason"], "CONDITIONAL_HOST_UNSUPPORTED");
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM m5r_audits WHERE request_id=$1 AND decision=$2)"
    )
    .bind(serde_json::from_value::<Uuid>(blocked["request_id"].clone()).unwrap())
    .bind(blocked["reason"].as_str().unwrap())
    .fetch_one(&c.s.pool)
    .await
    .unwrap());
    assert_eq!(c.host.stats("A"), (0, 0));
    assert_eq!(c.host.stats("B"), (0, 0));
    assert!(!c.pending().await);
}

#[tokio::test]
async fn revoke_and_fence() {
    let c = Case::new().await;
    c.host.control("A", "late_unproven");
    assert_eq!(c.call("closure", 202).await["decision"], "UNKNOWN");
    let revoked = sqlx::query("UPDATE m5r_grants SET revoked=true WHERE operation='closure'")
        .execute(&c.s.pool)
        .await
        .unwrap();
    assert_eq!(revoked.rows_affected(), 1);
    assert!(!c.host.complete("A"));
    c.call("closure", 403).await;
    c.call("result", 403).await;
    assert!(c.pending().await);
    c.host.control("A", "fence_conflict");
    let disputed = c.call("reconcile", 202).await;
    assert_eq!(disputed["reason"], "DELIVERY_ANCHOR_MISMATCH");
    assert!(c.pending().await);
    c.host.control("A", "confirmed");
    assert_eq!(c.call("reconcile", 422).await["decision"], "FENCED_ABSENT");
    assert!(!c.host.complete("A"));
    assert!(!c.pending().await);
    assert_eq!(c.host.stats("A"), (1, 0));
    assert_eq!(c.host.stats("B"), (0, 0));
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m5r_delivery_intents
       WHERE plan_id=$1 AND phase='FENCED_ABSENT' AND released AND proof IS NOT NULL",
    )
    .bind(c.plan)
    .fetch_one(&c.s.pool)
    .await
    .unwrap();
    assert_eq!(count, 2);
}

#[tokio::test]
async fn concurrent_keys() {
    let c = Case::new().await;
    let token =
        c.s.http
            .token(c.s.f.owner, "workflow.execute workflow.read");
    let mut other = c.closure.clone();
    other["request_id"] = json!(Uuid::new_v4());
    other["idempotency_key"] = json!(Uuid::new_v4());
    let path = "/internal/v1/m5/repair";
    let (first, second) = tokio::join!(
        c.s.http
            .request("POST", path, &token)
            .json(&c.closure)
            .send(),
        c.s.http
            .replica_request("POST", path, &token)
            .json(&other)
            .send(),
    );
    let mut statuses = [
        first.unwrap().status().as_u16(),
        second.unwrap().status().as_u16(),
    ];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    assert_eq!(c.host.stats("A"), (1, 1));
    assert_eq!(c.host.stats("B"), (1, 1));
    assert!(c.receipt().await.is_some());
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT count(DISTINCT claim),count(DISTINCT intent_id)
         FROM m5r_delivery_intents WHERE phase='CONFIRMED' AND plan_id=$1",
    )
    .bind(c.plan)
    .fetch_one(&c.s.pool)
    .await
    .unwrap();
    assert_eq!(counts, (2, 2));
}

#[tokio::test]
async fn rejected_closure_stays_bound_to_original_grant() {
    let c = Case::variant(Active, Completed, Case::urls()).await;
    assert_eq!(
        c.call("closure", 422).await["reason"],
        "INVALID_DELIVERY_BINDING"
    );
    assert_eq!(
        c.call("result", 422).await["reason"],
        "INVALID_DELIVERY_BINDING"
    );
    let previous: Uuid = sqlx::query_scalar(
        "UPDATE m5r_grants SET revoked=true WHERE operation='closure' RETURNING grant_id",
    )
    .fetch_one(&c.s.pool)
    .await
    .unwrap();
    for op in ["closure", "result"] {
        assert_eq!(c.call(op, 403).await["reason"], "FORBIDDEN");
    }
    let count=sqlx::query("INSERT INTO m5r_grants SELECT gen_random_uuid(),domain_id,source_id,kind,version_id,actor,
        channel,service_id,cohort,writer,operation,approved_by,eligibility_epoch,policy_revision,valid_from,expires_at,false
        FROM m5r_grants WHERE grant_id=$1").bind(previous).execute(&c.s.pool).await.unwrap().rows_affected();
    assert_eq!(count, 1);
    for op in ["closure", "result"] {
        assert_eq!(c.call(op, 403).await["reason"], "FORBIDDEN");
    }
    assert_eq!(c.host.stats("A"), (0, 0));
    assert_eq!(c.host.stats("B"), (0, 0));
    assert!(!c.pending().await);
}

#[tokio::test]
async fn stale_closure_consumes_only_the_request_identity() {
    let c = Case::new().await;
    for field in ["state_version", "expected_revision"] {
        let mut bad = c.closure.clone();
        let key = Uuid::new_v4();
        bad["idempotency_key"] = json!(key);
        bad[field] = json!(bad[field].as_i64().unwrap() + 1);
        assert_eq!(c.send(bad.clone(), 409).await["reason"], "CONFLICT");
        bad["request_id"] = json!(Uuid::new_v4());
        c.send(bad, 409).await;
        let query = json!({"protocol":"M5RepairV1","operation":"result","domain_id":c.s.f.domain,"source_id":c.closure["source_id"],
                        "request_id":Uuid::new_v4(),"idempotency_key":key});
        assert_eq!(c.send(query, 409).await["reason"], "CONFLICT");
        let mut changed = c.closure.clone();
        changed["idempotency_key"] = json!(key);
        changed["request_id"] = json!(Uuid::new_v4());
        c.send(changed, 409).await;
        assert!(!c.pending().await);
        assert_eq!(c.host.stats("A"), (0, 0));
        assert_eq!(c.host.stats("B"), (0, 0));
    }
    assert_eq!(c.call("closure", 200).await["decision"], "GIT_MERGED");
}

// A late conflict has to erase the tentative run and first leg, but
// preserve a refusal and the hash of the request which actually lost.
async fn interrupted_prepare(late: bool) {
    let c = Case::new().await;
    if late {
        c.host.control("A", "briefLease");
    }
    let point = if late {
        "PERFORM pg_sleep(4.1); RETURN NEW;"
    } else {
        "RETURN NULL;"
    };
    sqlx::raw_sql(&format!(
        "CREATE SEQUENCE reached_second;
         CREATE FUNCTION second_leg() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN PERFORM nextval('reached_second'); {point} END $$;
         CREATE TRIGGER lose_second BEFORE INSERT ON m5r_delivery_intents FOR EACH ROW
         WHEN (NEW.slot='B') EXECUTE FUNCTION second_leg();"
    ))
    .execute(&c.s.pool)
    .await
    .unwrap();
    let (status, reason) = if late {
        (422, "NOT_ADMITTED")
    } else {
        (409, "CONFLICT")
    };
    assert_eq!(c.call("closure", status).await["reason"], reason);
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT is_called FROM reached_second")
            .fetch_one(&c.s.pool)
            .await
            .unwrap()
    );
    sqlx::query("DROP TRIGGER lose_second ON m5r_delivery_intents")
        .execute(&c.s.pool)
        .await
        .unwrap();
    c.host.control("A", "confirmed");
    assert_eq!(c.call("result", status).await["reason"], reason);
    assert_eq!(c.call("closure", status).await["reason"], reason);
    let mut other = c.closure.clone();
    other["expected_revision"] = json!(42);
    other["request_id"] = json!(Uuid::new_v4());
    assert_eq!(c.send(other, 409).await["reason"], "CONFLICT");
    let facts:(i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM m5r_requests WHERE operation='closure' AND ticket IS NULL),
        (SELECT count(*) FROM m5r_delivery_runs), (SELECT count(*) FROM m5r_delivery_intents),
        (SELECT revision FROM m5r_roots WHERE root_id=(SELECT root_id FROM m5r_delivery_plans WHERE plan_id=$1))")
        .bind(c.plan).fetch_one(&c.s.pool).await.unwrap();
    assert_eq!(facts, (1, 0, 0, 0));
    for member in ["A", "B"] {
        assert_eq!(c.host.stats(member), (0, 0));
    }
}

#[tokio::test]
async fn lost_second_slot_preserves_409_without_orphaning_a() {
    interrupted_prepare(false).await
}
#[tokio::test]
async fn expired_during_prepare_preserves_422_under_original_authority() {
    interrupted_prepare(true).await
}
