//! CTR-CD-003/4 on the same model, real commands, router and PostgreSQL.
use super::*;
use axum::body::{to_bytes, Body};
use axum::http::Request;
use svc_workflow::application::workflow_instance::execute_transition::{
    execute_workflow_transition as execute, ExecuteWorkflowTransitionResult as ResultRow,
};
use tower::ServiceExt;

#[path = "sealed_wake.rs"]
mod sealed_wake;
#[path = "transition_input.rs"]
mod transition_input;

fn schema() -> Value {
    json!({"type":"object","x-workflow-delivery":1})
}
struct Rig {
    pool: PgPool,
    owner: Uuid,
    reviewer: Uuid,
    domain: Uuid,
    fx: Model3Fixture,
}

impl Rig {
    async fn new(independent: bool, product: bool) -> Self {
        let pool = common::create_pool().await;
        let (_, domain) = common::seed_principal_and_domain(&pool).await;
        let owner = common::seed_second_principal(&pool).await;
        common::seed_domain_owner(&pool, domain, owner).await;
        let reviewer = if independent {
            common::seed_second_principal(&pool).await
        } else {
            owner
        };
        let fx = seed_model3_draft(&pool, domain, reviewer, Some(schema())).await;
        if product {
            sqlx::query("UPDATE workflow_transition_definitions SET submission_schema=$1 WHERE transition_id=$2")
                .bind(json!({"type":"object"})).bind(fx.advance_start_work).execute(&pool).await.unwrap();
        }
        publish_draft(&pool, owner, fx.version_id).await.unwrap();
        Self {
            pool,
            owner,
            reviewer,
            domain,
            fx,
        }
    }

    async fn start(&self) -> (Uuid, Uuid, i32) {
        create_instance(
            &self.pool,
            self.owner,
            self.domain,
            self.fx.version_id,
            &["a"],
        )
        .await
    }

    async fn submit(
        &self,
        cmd: ExecuteWorkflowTransitionCommand,
    ) -> Result<ResultRow, ExecuteWorkflowTransitionError> {
        execute(&self.pool, common::admitting_gate(), cmd).await
    }

    async fn produce(&self, id: Uuid, version: i32) -> ExecuteWorkflowTransitionCommand {
        let entry = self
            .submit(transition_command(
                self.owner,
                id,
                version,
                self.fx.advance_start_work,
                Some(json!({"result":"completed"})),
            ))
            .await
            .unwrap();
        let producer = entry.submission_id.unwrap();
        let (artifact, input): (String, String) = sqlx::query_as(
            "SELECT s.payload_digest,c.payload_digest FROM workflow_submissions s
             JOIN workflow_context_revisions c USING(context_revision_id) WHERE s.submission_id=$1",
        )
        .bind(producer)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        transition_command(
            self.reviewer,
            id,
            entry.workflow_state_version,
            self.fx.advance_work_done,
            Some(
                json!({"deliveryAttestation":{"producerSubmissionId":producer,
                "inputDigest":input,"artifactSha256":artifact,"verdict":"PASS"}}),
            ),
        )
    }

    async fn rows(&self, id: Uuid) -> Vec<Uuid> {
        sqlx::query_scalar(
            "SELECT acceptance_id FROM workflow_acceptances WHERE workflow_instance_id=$1",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }
    async fn invalid(&self, cmd: ExecuteWorkflowTransitionCommand) {
        let id = cmd.workflow_instance_id.into_uuid();
        let error = self.submit(cmd).await.unwrap_err();
        assert!(
            matches!(
                error,
                ExecuteWorkflowTransitionError::SubmissionValidationFailed(_)
            ),
            "{error:?}"
        );
        assert!(self.rows(id).await.is_empty());
    }
}

async fn get(app: &axum::Router, id: &str, token: &str) -> (u16, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/internal/v1/workflow-instances/{id}/delivery"))
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn independent_review_seals_exactly_once_and_reads_back() {
    let r = Rig::new(true, true).await;
    let (id, _, version) = r.start().await;
    let cmd = r.produce(id, version).await;
    let first = r.submit(cmd.clone()).await.expect("review");
    let replay = r.submit(cmd).await.expect("readback");
    assert_eq!(first.submission_id, replay.submission_id);
    let rows = r.rows(id).await;
    assert_eq!(rows.len(), 1);
    let jwks = common::MockJwksServer::start().await;
    let app = http_roundtrip::build_app(r.pool.clone(), &jwks.url);
    let token = common::v1_token(r.owner, "workflow.read", "test-client", 300, &jwks.key_pair);
    let expected =
        json!({"terminal":true,"delivered":true,"acceptanceId":rows[0],"businessMatterId":null});
    assert_eq!(
        get(&app, &id.to_string(), &token).await,
        (200, expected.clone())
    );
    use svc_workflow::application::workflow_instance::{
        archive::archive_workflow_instance, idempotency::compute_archive_request_hash,
    };
    use svc_workflow::domain::workflow_instance::commands::ArchiveWorkflowInstanceCommand;
    let archive = ArchiveWorkflowInstanceCommand {
        principal_id: PrincipalId::from_uuid(r.owner),
        workflow_instance_id: WorkflowInstanceId::from_uuid(id),
        idempotency_key: Uuid::new_v4().to_string(),
        command_schema_version: "v1".into(),
        expected_workflow_state_version: first.workflow_state_version,
        reason: "completed".into(),
    };
    let digest = compute_archive_request_hash(
        "v1",
        &archive.principal_id,
        &archive.workflow_instance_id,
        &archive.reason,
    )
    .unwrap();
    archive_workflow_instance(&r.pool, archive, &digest)
        .await
        .unwrap();
    assert_eq!(get(&app, &id.to_string(), &token).await, (200, expected));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM workflow_custody WHERE workflow_instance_id=$1"
        )
        .bind(id)
        .fetch_one(&r.pool)
        .await
        .unwrap(),
        0
    );
}

#[tokio::test]
async fn seal_requires_exact_current_input_review_and_author() {
    let r = Rig::new(true, true).await;
    let (id, _, version) = r.start().await;
    let valid = r.produce(id, version).await;
    for (key, value) in [
        ("inputDigest", json!("b".repeat(64))),
        ("artifactSha256", json!("c".repeat(64))),
        ("producerSubmissionId", json!(Uuid::new_v4())),
        ("verdict", json!("FAIL")),
        ("unexpected", json!(true)),
    ] {
        let mut cmd = valid.clone();
        cmd.idempotency_key = Uuid::new_v4().to_string();
        cmd.submission_payload.as_mut().unwrap()["deliveryAttestation"][key] = value;
        r.invalid(cmd).await;
    }
    let mut no_claim = valid.clone();
    no_claim.idempotency_key = Uuid::new_v4().to_string();
    no_claim.submission_payload = Some(json!({}));
    r.invalid(no_claim).await;
    let (other, _, version) = r.start().await;
    let mut cross = r.produce(other, version).await;
    cross.submission_payload = valid.submission_payload.clone();
    r.invalid(cross).await;

    // Same product bytes and same input after RETURN still cannot borrow a previous visit's proof.
    let returned = r
        .submit(transition_command(
            r.reviewer,
            id,
            valid.expected_workflow_state_version,
            r.fx.return_work_start,
            None,
        ))
        .await
        .unwrap();
    let current = r.produce(id, returned.workflow_state_version).await;
    let mut stale = valid;
    stale.expected_workflow_state_version = current.expected_workflow_state_version;
    r.invalid(stale).await;
    r.submit(current).await.unwrap();
    assert_eq!(r.rows(id).await.len(), 1);
}

#[tokio::test]
async fn no_self_review_or_missing_producer_even_with_a_valid_looking_claim() {
    let same = Rig::new(false, true).await;
    let (id, _, version) = same.start().await;
    let claim = same.produce(id, version).await;
    same.invalid(claim.clone()).await;
    let empty = Rig::new(true, false).await;
    let a = empty.start().await;
    let v = advance_to_work(&empty.pool, empty.owner, &a, empty.fx.advance_start_work).await;
    empty
        .invalid(transition_command(
            empty.reviewer,
            a.0,
            v,
            empty.fx.advance_work_done,
            claim.submission_payload,
        ))
        .await;
}

#[tokio::test]
async fn ordinary_command_on_a_human_activation_never_supplies_proof() {
    let pool = common::create_pool().await;
    let (owner, domain) = common::seed_principal_domain_with_owner(&pool).await;
    let reviewer = common::seed_second_principal(&pool).await;
    let fx = seed_model3_draft(&pool, domain, reviewer, Some(schema())).await;
    sqlx::query(
        "UPDATE workflow_transition_definitions SET submission_schema=$1 WHERE transition_id=$2",
    )
    .bind(json!({"type":"object"}))
    .bind(fx.advance_start_work)
    .execute(&pool)
    .await
    .unwrap();
    publish_draft(&pool, owner, fx.version_id).await.unwrap();
    let r = Rig {
        pool,
        owner,
        reviewer,
        domain,
        fx,
    };
    let (id, _, version) = r.start().await;
    let cmd = r.produce(id, version).await;
    r.invalid(cmd).await;
}

#[tokio::test]
async fn extra_or_misplaced_delivery_markers_never_publish() {
    let pool = common::create_pool().await;
    let (owner, domain) = common::seed_principal_domain_with_owner(&pool).await;
    let reviewer = common::seed_second_principal(&pool).await;
    for (marker, other) in [
        (json!({"type":"object","x-workflow-delivery":2}), None),
        (
            json!({"type":"object","properties":{"child":schema()}}),
            None,
        ),
        (schema(), Some(schema())),
        (
            schema(),
            Some(json!({"type":"object","x-workflow-delivery-stage-v1":1})),
        ),
        (
            schema(),
            Some(json!({"type":"object","x-workflow-delivery-binding-v1":1})),
        ),
    ] {
        let fx = seed_model3_draft(&pool, domain, reviewer, Some(marker)).await;
        if let Some(extra) = other {
            sqlx::query("UPDATE workflow_transition_definitions SET submission_schema=$1 WHERE transition_id=$2")
                .bind(extra).bind(fx.advance_start_work).execute(&pool).await.unwrap();
        }
        assert!(publish_draft(&pool, owner, fx.version_id).await.is_err());
    }
}

#[tokio::test]
async fn racing_reviews_seal_once_cannot_edit_or_backfill() {
    let r = Rig::new(true, true).await;
    let (id, _, version) = r.start().await;
    let cmd = r.produce(id, version).await;
    let mut competing = cmd.clone();
    competing.idempotency_key = Uuid::new_v4().to_string();
    let (a, b) = tokio::join!(r.submit(cmd), r.submit(competing));
    assert!(a.is_ok() ^ b.is_ok(), "{a:?} {b:?}");
    let ids = r.rows(id).await;
    assert_eq!(ids.len(), 1);
    for change in [
        "UPDATE workflow_acceptances SET sealed_at=clock_timestamp() WHERE workflow_instance_id=$1",
        "DELETE FROM workflow_acceptances WHERE workflow_instance_id=$1",
        "INSERT INTO workflow_acceptances SELECT * FROM workflow_acceptances WHERE workflow_instance_id=$1",
    ] {
        let err=sqlx::query(change).bind(id).execute(&r.pool).await.unwrap_err();
        assert_ne!(err.as_database_error().unwrap().code().unwrap().as_ref(),"23505");
    }
    // In a rollback-only test transaction, even a TRUNCATE statement is rejected.
    let mut tx = r.pool.begin().await.unwrap();
    assert!(sqlx::query("TRUNCATE workflow_acceptances")
        .execute(&mut *tx)
        .await
        .is_err());
    tx.rollback().await.unwrap();
    assert_eq!(r.rows(id).await, ids);
}

#[tokio::test]
async fn no_terminal_shortcut_and_audited_minimal_reads() {
    let r = Rig::new(true, true).await;
    let (id, _, version) = r.start().await;
    let jwks = common::MockJwksServer::start().await;
    let app = http_roundtrip::build_app(r.pool.clone(), &jwks.url);
    let issue = |actor, scope| common::v1_token(actor, scope, "test-client", 300, &jwks.key_pair);
    let token = issue(r.owner, "workflow.read");
    let path = id.to_string();
    let check = |terminal| {
        (
            200,
            json!({"terminal":terminal,"delivered":false,
        "acceptanceId":null,"businessMatterId":null}),
        )
    };
    assert_eq!(get(&app, &path, &token).await, check(false));
    let cmd = r.produce(id, version).await;
    r.submit(transition_command(
        r.reviewer,
        id,
        cmd.expected_workflow_state_version,
        r.fx.terminate_work_failed,
        None,
    ))
    .await
    .unwrap();
    assert_eq!(get(&app, &path, &token).await, check(true));
    assert_eq!(
        get(&app, &path, &issue(r.reviewer, "workflow.read")).await,
        check(true)
    );
    let stranger = common::seed_second_principal(&r.pool).await;
    let (_, other) = common::seed_principal_and_domain(&r.pool).await;
    common::seed_domain_owner(&r.pool, other, stranger).await;
    let denied = get(&app, &path, &issue(stranger, "workflow.read")).await;
    assert_eq!(denied.0, 404);
    assert_eq!(denied, get(&app, &Uuid::new_v4().to_string(), &token).await);
    assert_eq!(
        get(&app, &path, &issue(r.owner, "workflow.execute"))
            .await
            .0,
        403
    );
    assert_eq!(get(&app, "not-a-uuid", &token).await.0, 400);
    let decisions:Vec<String>=sqlx::query_scalar(
        "SELECT decision FROM m5r_audits WHERE actor=$1 AND operation LIKE 'delivery.read%' ORDER BY decision")
        .bind(r.owner).fetch_all(&r.pool).await.unwrap();
    assert_eq!(
        decisions,
        [
            "AUTHORIZED",
            "AUTHORIZED",
            "INVALID_QUERY",
            "NOT_VISIBLE",
            "SCOPE_REQUIRED"
        ]
    );
}

async fn waiting(pool: &PgPool, namespace: i64) {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let held:bool=sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM pg_locks WHERE locktype='advisory' AND classid::bigint=$1
                   AND database=(SELECT oid FROM pg_database WHERE datname=current_database())
                   AND objid=1 AND mode='ExclusiveLock' AND NOT granted)")
                .bind(namespace).fetch_one(pool).await.unwrap();
            if held {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("did not reach publication cut");
}

#[tokio::test]
async fn delivery_is_not_disclosed_when_audit_fails_or_permission_changes() {
    let r = Rig::new(true, true).await;
    let (id, _, version) = r.start().await;
    let cmd = r.produce(id, version).await;
    r.submit(cmd).await.unwrap();
    let jwks = common::MockJwksServer::start().await;
    let app = http_roundtrip::build_app(r.pool.clone(), &jwks.url);
    let issue =
        |actor| common::v1_token(actor, "workflow.read", "test-client", 300, &jwks.key_pair);
    let token = issue(r.owner);
    let key = format!("test_cd_{}", id.simple());
    let ddl = format!(
        "CREATE FUNCTION {key}() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
          IF NEW.actor='{}' THEN PERFORM pg_advisory_xact_lock(71438,1); RETURN NEW; END IF;
          RETURN NULL;
        END $$;
        CREATE TRIGGER {key} BEFORE INSERT ON m5r_audits FOR EACH ROW
        WHEN (NEW.operation='delivery.read/{id}') EXECUTE FUNCTION {key}()",
        r.owner
    );
    sqlx::raw_sql(&ddl).execute(&r.pool).await.unwrap();
    for caller in [r.reviewer, common::seed_second_principal(&r.pool).await] {
        let (code, value) = get(&app, &id.to_string(), &issue(caller)).await;
        assert_eq!(code, 503);
        assert!(value.get("delivered").is_none());
    }
    let mut barrier = r.pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(71438,1)")
        .execute(&mut *barrier)
        .await
        .unwrap();
    let reading = tokio::spawn(async move { get(&app, &id.to_string(), &token).await });
    waiting(&r.pool, 71438).await;
    let (pool, actor) = (r.pool.clone(), r.owner);
    let revoke =
        tokio::spawn(async move { common::set_principal_enabled(&pool, actor, false).await });
    waiting(&r.pool, 51303).await;
    assert!(!reading.is_finished());
    barrier.commit().await.unwrap();
    revoke.await.unwrap();
    let (code, body) = reading.await.unwrap();
    assert_eq!(code, 404);
    assert!(body.get("delivered").is_none());
    let records: Vec<String> = sqlx::query_scalar(
        "SELECT decision FROM m5r_audits WHERE actor=$1 AND operation=$2 ORDER BY decision",
    )
    .bind(actor)
    .bind(format!("delivery.read/{id}"))
    .fetch_all(&r.pool)
    .await
    .unwrap();
    assert_eq!(records, ["AUTHORIZED", "NOT_VISIBLE"]);
    sqlx::raw_sql(&format!(
        "DROP TRIGGER {key} ON m5r_audits; DROP FUNCTION {key}()"
    ))
    .execute(&r.pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn stored_malformed_version_is_rejected_even_on_an_unmarked_first_edge() {
    let pool = common::create_pool().await;
    let (_, domain) = common::seed_principal_and_domain(&pool).await;
    let owner = common::seed_second_principal(&pool).await;
    common::seed_domain_owner(&pool, domain, owner).await;
    let reviewer = common::seed_second_principal(&pool).await;
    for variant in ["context", "nested", "neighbor", "mixed"] {
        let fx = seed_model3_draft(&pool, domain, reviewer, Some(schema())).await;
        if variant == "context" {
            sqlx::query("UPDATE workflow_definition_versions SET context_schema=$1 WHERE definition_version_id=$2")
                .bind(json!({"type":"object","x-workflow-delivery":null})).bind(fx.version_id)
                .execute(&pool).await.unwrap();
        } else {
            let marker = match variant {
                "nested" => {
                    json!({"type":"object","properties":{"x":{"x-workflow-delivery":null}}})
                }
                "neighbor" => schema(),
                _ => json!({"type":"object","x-workflow-delivery-stage-v1":1}),
            };
            sqlx::query("UPDATE workflow_transition_definitions SET submission_schema=$1 WHERE transition_id=$2")
                .bind(marker).bind(fx.terminate_work_failed).execute(&pool).await.unwrap();
        }
        // A historical version predating the first publication gate. Once published,
        // the fixture uses only the native execution path and immutable declarations.
        sqlx::query("UPDATE workflow_definition_versions SET version_status='PUBLISHED' WHERE definition_version_id=$1")
            .bind(fx.version_id).execute(&pool).await.unwrap();
        let id = fx.version_id;
        let r = Rig {
            pool: pool.clone(),
            domain,
            owner,
            reviewer,
            fx,
        };
        let (instance, _, v) = create_instance(&pool, owner, domain, id, &["m"]).await;
        let visit = current_visit_of(&pool, instance).await;
        let cmd = transition_command(owner, instance, v, r.fx.advance_start_work, None);
        r.invalid(cmd.clone()).await;
        r.invalid(cmd).await;
        assert_eq!(visit, current_visit_of(&pool, instance).await, "{variant}");
    }
}
