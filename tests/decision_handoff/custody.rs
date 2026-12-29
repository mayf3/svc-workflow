//! CTR-ADH-007. A handoff acknowledgement is not the stored transfer.
use super::*;

#[path = "mission.rs"]
mod mission;
#[path = "rollout.rs"]
mod rollout;
#[path = "technical.rs"]
mod technical;

struct Case {
    jwks: common::MockJwksServer,
    fixture: fixture::Fixture,
    pool: sqlx::PgPool,
    app: axum::Router,
    owner: Uuid,
    owner_token: String,
    assignee_token: String,
    id: Uuid,
    request: Uuid,
}

impl Case {
    async fn new() -> Self {
        Self::on(common::create_pool().await).await
    }

    async fn on(pool: sqlx::PgPool) -> Self {
        Self::born(pool, true).await
    }

    async fn born(pool: sqlx::PgPool, enrolled: bool) -> Self {
        let jwks = common::MockJwksServer::start().await;
        let app = build_app(pool.clone(), jwks.url.clone());
        let fixture = fixture::setup(&pool).await;
        let fixture::Fixture {
            domain,
            owner,
            agent: assignee,
            instance,
            visit,
            ..
        } = fixture;
        let token = |id| {
            common::v1_token(
                id,
                "workflow.execute workflow.read",
                "test-owner-client",
                300,
                &jwks.key_pair,
            )
        };
        let owner_token = token(owner);
        let assignee_token = token(assignee);
        let (st, _) = send_json(
            &app,
            Method::PUT,
            &format!("/internal/v1/domains/{domain}/decision-cohort"),
            &owner_token,
            None,
            Some(json!({"enabled":enrolled})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let (st, result) = send_json(
            &app,
            Method::POST,
            &format!("/internal/v1/workflow-instances/{instance}/assistance-cases"),
            &assignee_token,
            Some("technical-request"),
            Some(json!({
                "currentNodeVisitId":visit,"expectedWorkflowStateVersion":1,
                "request":{"message":"Recover failed local build and rerun the original check",
                    "supportingPayload":{"releaseConditionRef":"local-job:1:recheck",
                                        "condition":"Rerun original fixture and check its result"}}
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let id = Uuid::parse_str(result["assistanceCaseId"].as_str().unwrap()).unwrap();
        let request: Uuid = sqlx::query_scalar(
            "SELECT request_command_id FROM workflow_assistance_cases WHERE assistance_case_id=$1",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
        Self {
            request,
            jwks,
            fixture,
            pool,
            app,
            owner,
            owner_token,
            assignee_token,
            id,
        }
    }

    fn url(&self) -> String {
        format!("/internal/v1/assistance-cases/{}/decision-routing", self.id)
    }

    async fn route(&self, previous: i32, class: &str, with_condition: bool) {
        let mut disposition = json!({
            "kind":class, "responsiblePrincipalId":self.owner,
            "sourceAuthorityRef":format!("case:{}", self.id),
            "originalOperationRef":self.request
        });
        if with_condition {
            disposition["releaseConditionRef"] = json!("local-job:1:recheck");
        }
        let (st, row) = send_json(&self.app, Method::PUT, &self.url(), &self.owner_token, Some(&format!("route-{previous}")),
            Some(json!({"expectedWorkflowStateVersion":2,"expectedDecisionRevision":previous,
                        "classification":class,"evidenceRefs":[{"sourceType":"ci_log","id":"local-job:1"}],
                        "disposition":disposition,"questionDraft":null}))).await;
        assert_eq!(st, StatusCode::OK, "{row}");
        assert_eq!(row["decisionRevision"], previous + 1);
        assert_eq!(row["custodyState"], "PENDING_HANDOFF");
    }

    async fn record(
        &self,
        rev: i32,
        key: Uuid,
        token: &str,
        state: &str,
        receipt: &str,
    ) -> (StatusCode, Value) {
        send_json(
            &self.app,
            Method::PUT,
            &format!("{}/{rev}/custody/{key}", self.url()),
            token,
            None,
            Some(json!({"custodyState":state,"receiptRef":receipt})),
        )
        .await
    }

    async fn read(&self) -> Value {
        let (st, row) = send_json(
            &self.app,
            Method::GET,
            &self.url(),
            &self.owner_token,
            None,
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        row
    }
}

#[tokio::test]
async fn accepted_survives_ack_loss_late_wait_and_revision_change() {
    let c = Case::new().await;
    c.route(0, "TECHNICAL", true).await;
    let actor = &c.owner_token;
    let key = Uuid::new_v4();
    let wait_key = Uuid::new_v4();
    let wait = c.record(1, wait_key, actor, "WAITING", "wait:1").await;
    assert_eq!(wait.0, StatusCode::OK);
    let accepted = c.record(1, key, actor, "ACCEPTED", "receipt:1").await;
    assert_eq!(accepted.0, StatusCode::OK);
    // Simulate ACK loss: only the GET and replay with the same key can tell the client.
    let recovered = c.read().await;
    assert_eq!(recovered["custodyState"], "ACCEPTED");
    assert_eq!(recovered["custodyReceiptRef"], "receipt:1");
    assert_eq!(
        recovered["custodyResponsiblePrincipalId"],
        c.owner.to_string()
    );
    assert_eq!(
        c.record(1, key, actor, "ACCEPTED", "receipt:1").await,
        accepted
    );
    let overwrite = c.record(1, key, actor, "ACCEPTED", "receipt:2").await.0;
    let late = c.record(1, wait_key, actor, "WAITING", "wait:1").await.0;
    let after = c.read().await;
    c.route(1, "EFFECT_UNKNOWN", false).await;
    let stale = c
        .record(1, Uuid::new_v4(), actor, "WAITING", "wait:2")
        .await
        .0;
    let old: (String, Option<String>) = sqlx::query_as(
        "SELECT custody_state, custody_receipt_ref FROM workflow_decision_routings
         WHERE assistance_case_id=$1 AND decision_revision=1",
    )
    .bind(c.id)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    let current = c.read().await;
    eprintln!(
        "OBSERVE {}",
        json!({"phase":"handoff","overwrite":overwrite.as_u16(),"late":late.as_u16(),
        "after":after["custodyState"], "stale":stale.as_u16(),"old":old.0,
        "receipt_kept":old.1.as_deref()==Some("receipt:1"),"current":current["custodyState"]})
    );
    assert_eq!(after, recovered);
    assert_eq!(old, ("ACCEPTED".into(), Some("receipt:1".into())));
    assert_eq!(current["custodyState"], "PENDING_HANDOFF");
    assert_eq!([overwrite, late, stale], [StatusCode::CONFLICT; 3]);
}

#[tokio::test]
async fn no_wait_without_condition_or_acceptance_for_a_different_person() {
    let c = Case::new().await;
    c.route(0, "TECHNICAL", false).await;
    let wait = c
        .record(1, Uuid::new_v4(), &c.owner_token, "WAITING", "wait:1")
        .await
        .0;
    let other = c
        .record(1, Uuid::new_v4(), &c.assignee_token, "ACCEPTED", "self:1")
        .await
        .0;
    let row = c.read().await;
    eprintln!(
        "OBSERVE {}",
        json!({"phase":"pending","no_condition":wait.as_u16(),
        "other":other.as_u16(),"state":row["custodyState"]})
    );
    assert_eq!(row["custodyState"], "PENDING_HANDOFF");
    assert_eq!(wait, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(other, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn conflicting_acceptances_serialize_and_one_receipt_survives_restart() {
    let c = Case::new().await;
    c.route(0, "TECHNICAL", true).await;
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let (a, b) = tokio::join!(
        c.record(1, first, &c.owner_token, "ACCEPTED", "first"),
        c.record(1, second, &c.owner_token, "ACCEPTED", "second")
    );
    let (winner, loser) = if a.0 == StatusCode::OK {
        (a, b)
    } else {
        (b, a)
    };
    eprintln!(
        "OBSERVE {}",
        json!({"phase":"race_http","winner":winner.0.as_u16(),
        "loser":loser.0.as_u16()})
    );
    assert_eq!(winner.0, StatusCode::OK);
    assert_eq!(loser.0, StatusCode::CONFLICT);
    let row = c.read().await;
    assert_eq!(row["custodyReceiptRef"], winner.1["receiptRef"]);
    // Restart the reader on a new pool and router, with no in-process cache.
    let fresh = common::create_pool().await;
    let restored = build_app(fresh.clone(), c.jwks.url.clone());
    let (status, new_row) =
        send_json(&restored, Method::GET, &c.url(), &c.owner_token, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(new_row, row);
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_decision_custody_commits WHERE assistance_case_id=$1",
    )
    .bind(c.id)
    .fetch_one(&fresh)
    .await
    .unwrap();
    assert_eq!(count, 1);
    eprintln!(
        "OBSERVE {}",
        json!({"phase":"competing_accepts","commits":count,
        "winner":winner.0.as_u16(),"loser":loser.0.as_u16(),"new_pool_same":row==new_row})
    );
}

async fn legacy_pool() -> sqlx::PgPool {
    pool_through(43).await
}

async fn pool_through(version: i64) -> sqlx::PgPool {
    let base = common::create_pool().await;
    let schema = format!("legacy_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE SCHEMA {schema}"))
        .execute(&base)
        .await
        .unwrap();
    // Today's case writer also registers a timer. Keep that unrelated
    // fixture outside the exact v43 schema and migration ledger. The real
    // 0047 table in the first schema takes precedence after the upgrade.
    let timers = format!("{schema}_timers");
    sqlx::raw_sql(&format!(
        "CREATE SCHEMA {timers};
         CREATE TABLE {timers}.workflow_timers (LIKE workflow_timers INCLUDING ALL)"
    ))
    .execute(&base)
    .await
    .unwrap();
    let legacy = sqlx::postgres::PgPoolOptions::new()
        .after_connect(move |conn, _| {
            let set = format!("SET search_path TO {schema}, {timers}");
            Box::pin(async move {
                sqlx::query(&set).execute(conn).await?;
                Ok(())
            })
        })
        .connect_with(base.connect_options().as_ref().clone())
        .await
        .unwrap();
    let migrations = std::path::Path::new("migrations");
    let mut previous = sqlx::migrate::Migrator::new(migrations).await.unwrap();
    previous.migrations.to_mut().retain(|m| m.version <= version);
    previous.run(&legacy).await.unwrap();
    legacy
}

#[tokio::test]
async fn upgrade_43_preserves_receipts_across_failed_ddl_and_legacy_writer() {
    let legacy = legacy_pool().await;
    let migrations = std::path::Path::new("migrations");
    let c = Case::on(legacy.clone()).await;
    // The current writer requires v44. Seed only the predecessor's v43 columns.
    sqlx::query(
        "INSERT INTO workflow_decision_routings
        (assistance_case_id, decision_revision, domain_id, workflow_instance_id, node_visit_id,
         classification, evidence_refs, disposition, created_by_principal_id)
        SELECT assistance_case_id, 1, domain_id, workflow_instance_id, node_visit_id, 'TECHNICAL',
               $2, $3, $4 FROM workflow_m5_case_births WHERE assistance_case_id=$1",
    )
    .bind(c.id)
    .bind(json!([{"sourceType":"ci_log","id":"local-job:1"}]))
    .bind(json!({"kind":"TECHNICAL","responsiblePrincipalId":c.owner,
            "sourceAuthorityRef":format!("case:{}",c.id),"originalOperationRef":c.request,
            "releaseConditionRef":"local-job:1:recheck"}))
    .bind(c.owner)
    .execute(&legacy)
    .await
    .unwrap();
    let statement = "UPDATE workflow_decision_routings SET custody_state=$3,
                 custody_responsible_principal_id=$4, custody_receipt_ref=$5
                 WHERE assistance_case_id=$1 AND decision_revision=$2";
    let old_writer = |state: &'static str, receipt: &'static str| {
        sqlx::query(statement)
            .bind(c.id)
            .bind(1_i32)
            .bind(state)
            .bind(c.owner)
            .bind(receipt)
    };
    old_writer("ACCEPTED", "legacy-receipt")
        .execute(&legacy)
        .await
        .unwrap();
    let old = c.read().await;
    let ready = || send_json(&c.app, Method::GET, "/readyz", &c.owner_token, None, None);
    let (status, mismatch) = ready().await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(mismatch["error"]["code"], "migration_version_mismatch");

    let current = sqlx::migrate::Migrator::new(migrations).await.unwrap();
    let ddl = current.iter().find(|m| m.version == 44).unwrap();
    let mut tx = legacy.begin().await.unwrap();
    sqlx::raw_sql(&ddl.sql).execute(&mut *tx).await.unwrap();
    let aborted = sqlx::query("SELECT 1 / 0")
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        aborted.as_database_error().unwrap().code().as_deref(),
        Some("22012")
    );
    tx.rollback().await.unwrap();
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT to_regclass('workflow_decision_custody_commits') IS NULL AND
         (SELECT max(version) FROM _sqlx_migrations WHERE success)=43"
    )
    .fetch_one(&legacy)
    .await
    .unwrap());
    assert_eq!(c.read().await, old);

    current.run(&legacy).await.unwrap();
    current.run(&legacy).await.unwrap();
    assert_eq!(ready().await.0, StatusCode::OK);
    let blocked = old_writer("WAITING", "lost-receipt")
        .execute(&legacy)
        .await
        .unwrap_err();
    assert_eq!(
        blocked.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
    assert_eq!(
        c.record(1, Uuid::new_v4(), &c.owner_token, "ACCEPTED", "replacement")
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(c.read().await, old);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_decision_custody_commits")
        .fetch_one(&legacy)
        .await
        .unwrap();
    assert_eq!(count, 0, "a legacy request key cannot be reconstructed");
    c.route(1, "TECHNICAL", true).await;
    let key = Uuid::new_v4();
    // Fail the second statement in the isolated schema after inserting the
    // receipt. It must roll back both statements and leave the same key usable.
    sqlx::query("CREATE TRIGGER reject_projection BEFORE UPDATE OF custody_state
                 ON workflow_decision_routings FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record()")
        .execute(&legacy).await.unwrap();
    let rejected = c
        .record(2, key, &c.owner_token, "ACCEPTED", "new-receipt")
        .await
        .0;
    assert!(rejected.is_server_error());
    let orphan: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_decision_custody_commits")
        .fetch_one(&legacy)
        .await
        .unwrap();
    assert_eq!(orphan, 0);
    assert_eq!(c.read().await["custodyState"], "PENDING_HANDOFF");
    sqlx::query("DROP TRIGGER reject_projection ON workflow_decision_routings")
        .execute(&legacy)
        .await
        .unwrap();
    assert_eq!(
        c.record(2, key, &c.owner_token, "ACCEPTED", "new-receipt")
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(c.read().await["custodyReceiptRef"], "new-receipt");
    let change = sqlx::query(
        "UPDATE workflow_decision_custody_commits SET receipt_ref='edited'
                              WHERE assistance_case_id=$1 AND request_id=$2",
    )
    .bind(c.id)
    .bind(key)
    .execute(&legacy)
    .await
    .unwrap_err();
    assert_eq!(
        change.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
    eprintln!(
        "OBSERVE {}",
        json!({"phase":"upgrade","before":43,"after":44,
        "failed_ddl_rolled_back":true,"ready_before":503,"ready_after":200,
        "legacy_write":"23514","false_backfills":count,"new_revision":2,
        "orphan_receipts":orphan,"projection_failure":rejected.as_u16(),"receipt_edit":"23514"})
    );
}

async fn replace_owner(c: &Case) {
    change_owner(c, c.fixture.replacement_owner).await;
}

async fn change_owner(c: &Case, target: Uuid) {
    use svc_workflow::application::provisioning::replace_owner;
    use svc_workflow::domain::ids::{DomainId, PrincipalId};
    use svc_workflow::domain::provisioning::ReplaceOwnerCommand;
    replace_owner(
        &c.pool,
        &ReplaceOwnerCommand {
            domain_id: DomainId::from_uuid(c.fixture.domain),
            new_owner_id: PrincipalId::from_uuid(target),
        },
        &Uuid::new_v4().to_string(),
        "handoff-change",
        &PrincipalId::from_uuid(c.fixture.agent),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn no_custody_after_a_real_owner_change_or_case_closure() {
    let c = Case::new().await;
    c.route(0, "TECHNICAL", true).await;
    replace_owner(&c).await;
    let old = c
        .record(
            1,
            Uuid::new_v4(),
            &c.owner_token,
            "ACCEPTED",
            "former-owner",
        )
        .await
        .0;
    let current = common::v1_token(
        c.fixture.replacement_owner,
        "workflow.execute workflow.read",
        "test-owner-client",
        300,
        &c.jwks.key_pair,
    );
    let (st, _) = send_json(&c.app, Method::POST,
        &format!("/internal/v1/assistance-cases/{}/resolve", c.id), &current, Some("repaired"),
        Some(json!({"expectedWorkflowStateVersion":2,"resolution":{"message":"Repaired by successor"}}))).await;
    assert_eq!(st, StatusCode::OK);
    let late = c
        .record(1, Uuid::new_v4(), &current, "WAITING", "closed")
        .await
        .0;
    let (st, row) = send_json(&c.app, Method::GET, &c.url(), &current, None, None).await;
    assert_eq!(st, StatusCode::OK);
    eprintln!(
        "OBSERVE {}",
        json!({"phase":"owner_replaced","old_accepted":old.is_success(),
        "closed_accepted":late.is_success()})
    );
    assert!(!old.is_success());
    assert!(!late.is_success());
    assert_eq!(row["custodyState"], "PENDING_HANDOFF");
}

#[tokio::test]
async fn five_nonpersonal_routes_retain_the_original_duty_despite_repeated_advice() {
    let c = Case::new().await;
    for (i, kind) in [
        "TECHNICAL",
        "EFFECT_UNKNOWN",
        "THIRD_PARTY_WAIT",
        "EXISTING_DECISION",
        "UNCLASSIFIED",
    ]
    .iter()
    .enumerate()
    {
        c.route(i as i32, kind, true).await;
        for attempt in 0..2 {
            let (st, error) = send_json(&c.app,Method::POST,
                &format!("/internal/v1/assistance-cases/{}/escalate-to-human",c.id),&c.owner_token,
                Some(&format!("mistake-{i}-{attempt}")),Some(json!({
                    "expectedWorkflowStateVersion":2,
                    "escalation":{"message":"retry budget exhausted", "supportingPayload":{
                        "decisionRouting":{"decisionRevision":i+1,"questionDraftDigest":"0".repeat(64)}}}
                }))).await;
            assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(error["error"]["code"], "decision_routing_guard_failed");
        }
        let row = c.read().await;
        assert_eq!(row["classification"], *kind);
        assert_eq!(row["custodyState"], "PENDING_HANDOFF");
        let (status, cards, escalations):(String,i64,i64) = sqlx::query_as(
            "SELECT status, (SELECT count(*) FROM workflow_decision_questions WHERE assistance_case_id=$1),
              (SELECT count(*) FROM workflow_events WHERE workflow_instance_id=$2
                 AND event_type='ASSISTANCE_ESCALATED_TO_HUMAN')
             FROM workflow_assistance_cases WHERE assistance_case_id=$1")
            .bind(c.id).bind(c.fixture.instance).fetch_one(&c.pool).await.unwrap();
        eprintln!(
            "OBSERVE {}",
            json!({"phase":"route","kind":kind,"attempts":2,
            "status":status,"cards":cards,"escalations":escalations})
        );
        assert_eq!((status, cards, escalations), ("OWNER_PENDING".into(), 0, 0));
    }
}

async fn open_question(c: &Case, legacy: bool) -> (Uuid, String, Uuid) {
    let human = Uuid::new_v4();
    let token = sign_decision_human_token(
        &c.jwks.key_pair,
        human,
        "workflow.decision.answer workflow.decision.read",
    );
    let (st, _) = send_json(
        &c.app,
        Method::PUT,
        &format!(
            "/internal/v1/domains/{}/decision-designations",
            c.fixture.domain
        ),
        &c.owner_token,
        None,
        Some(json!({"humanPrincipalId":human,"active":true})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let route = json!({
        "expectedWorkflowStateVersion":2,"expectedDecisionRevision":0,
        "classification":"PERSONAL_DECISION","evidenceRefs":[{"sourceType":"acceptance","id":"scope"}],
        "disposition":{"kind":"PERSONAL_DECISION","responsiblePrincipalId":human},
        "questionDraft":{"recipientDesignationRef":human,"prompt":"Choose the attribution",
            "options":[{"optionId":"approve","label":"Use name","consequence":"Use agreed name"},
                       {"optionId":"DECLINE","label":"Decline","consequence":"Keep private"}]}
    });
    let r = if legacy {
        // 0043 did not yet store publication keys. Use only columns it owned.
        let draft: QuestionDraft = serde_json::from_value(route["questionDraft"].clone()).unwrap();
        let digest = compute_question_draft_digest(&draft).unwrap();
        sqlx::query(
            "INSERT INTO workflow_decision_routings
            (assistance_case_id, decision_revision, domain_id, workflow_instance_id, node_visit_id,
             classification,evidence_refs,disposition,question_draft,question_draft_digest,created_by_principal_id)
             SELECT assistance_case_id,1,domain_id,workflow_instance_id,node_visit_id,
                    'PERSONAL_DECISION',$2,$3,$4,$5,$6 FROM workflow_m5_case_births WHERE assistance_case_id=$1"
        ).bind(c.id).bind(&route["evidenceRefs"]).bind(&route["disposition"])
         .bind(&route["questionDraft"]).bind(&digest).bind(c.owner)
         .execute(&c.pool).await.unwrap();
        json!({"questionDraftDigest":digest})
    } else {
        let (st, r) = send_json(&c.app, Method::PUT, &c.url(), &c.owner_token, Some("first-route"), Some(route)).await;
        assert_eq!(st, StatusCode::OK);
        r
    };
    source::attest(&c.pool, c.id, "acceptance", "scope", None).await;
    let (st,result) = send_json(&c.app, Method::POST,
        &format!("/internal/v1/assistance-cases/{}/escalate-to-human",c.id),
        &c.owner_token,Some("attribution"),Some(json!({
            "expectedWorkflowStateVersion":2,
            "escalation":{"message":"Choice of attribution", "supportingPayload":{
                "decisionRouting":{"decisionRevision":1,"questionDraftDigest":r["questionDraftDigest"]}}}
        }))).await;
    assert_eq!(st, StatusCode::OK, "{result}");
    let question: Uuid = sqlx::query_scalar(
        "SELECT question_id FROM workflow_decision_questions WHERE assistance_case_id=$1",
    )
    .bind(c.id)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    (human,token,question)
}

#[tokio::test]
async fn current_owner_and_designation_are_needed_even_for_the_exact_link() {
    let c = Case::new().await;
    let (_,token,question) = open_question(&c, false).await;
    let inbox = Inbox {
        app: &c.app,
        human: &token,
        domain: c.fixture.domain,
        case: c.id,
        question,
    };
    assert_eq!(inbox.read("owner_current").await, (Some(1), Some(1)));
    replace_owner(&c).await;
    assert_eq!(inbox.read("owner_changed").await, (None, None));
    assert_eq!(
        fixture::case_status(&c.pool, c.id).await.0,
        "HUMAN_REQUIRED"
    );
}

#[tokio::test]
async fn routing_key_binds_the_request_and_recovery_preserves_actual_custody() {
    let c = Case::new().await;
    let key = Some("original");
    let mut input = json!({"expectedWorkflowStateVersion":2,"expectedDecisionRevision":0,
        "classification":"TECHNICAL","evidenceRefs":[{"sourceType":"ci_log","id":"local-job:1"}],
        "disposition":{"kind":"TECHNICAL","responsiblePrincipalId":c.fixture.agent,
            "sourceAuthorityRef":format!("case:{}",c.id),"originalOperationRef":c.request},
        "questionDraft":null});
    let (first, row) = send_json(
        &c.app,
        Method::PUT,
        &c.url(),
        &c.owner_token,
        key,
        Some(input.clone()),
    )
    .await;
    assert_eq!(first, StatusCode::OK);
    let (again, previous) = send_json(
        &c.app,
        Method::PUT,
        &c.url(),
        &c.owner_token,
        key,
        Some(input.clone()),
    )
    .await;
    let (impersonated, _) = c
        .record(1, Uuid::new_v4(), &c.owner_token, "ACCEPTED", "claimed")
        .await;
    let (taken, _) = c
        .record(1, Uuid::new_v4(), &c.assignee_token, "ACCEPTED", "self")
        .await;
    let (recover, actual) = send_json(
        &c.app,
        Method::PUT,
        &c.url(),
        &c.owner_token,
        key,
        Some(input.clone()),
    )
    .await;
    input["expectedDecisionRevision"] = json!(1);
    input["disposition"]["originalOperationRef"] = json!("other-job");
    let (changed, _) = send_json(
        &c.app,
        Method::PUT,
        &c.url(),
        &c.owner_token,
        key,
        Some(input.clone()),
    )
    .await;
    let (no_key, _) = send_json(
        &c.app,
        Method::PUT,
        &c.url(),
        &c.owner_token,
        None,
        Some(input),
    )
    .await;
    let current = c.read().await;
    eprintln!(
        "OBSERVE {}",
        json!({"phase":"routing_key","replay":again.as_u16(),"same":row==previous,
       "impersonated":impersonated.as_u16(),"self":taken.as_u16(),"recovery":recover.as_u16(),
       "changed":changed.as_u16(),"no_key":no_key.as_u16(),"revision":current["decisionRevision"],
       "state":current["custodyState"]})
    );
    assert_eq!(again, StatusCode::OK);
    assert_eq!(row, previous);
    assert_eq!(impersonated, StatusCode::FORBIDDEN);
    assert_eq!(taken, StatusCode::OK);
    assert_eq!(recover, StatusCode::OK);
    assert_eq!(actual, current);
    assert_eq!(changed, StatusCode::CONFLICT);
    assert_eq!(no_key, StatusCode::BAD_REQUEST);
    assert_eq!(current["decisionRevision"], 1);
    assert_eq!(current["custodyState"], "ACCEPTED");
    assert_eq!(current["custodyReceiptRef"], "self");
}

#[tokio::test]
async fn only_a_bound_local_offer_can_be_taken_or_registered_as_waiting() {
    // Persist the other case but release its local JWKS fixture first.
    let (other_case, other_command) = {
        let prior = Case::new().await;
        (prior.id, prior.request)
    };
    let c = Case::new().await;
    let mut decisions = Vec::new();
    for (idx, field, bad) in [
        (
            0,
            "sourceAuthorityRef",
            json!(format!("case:{}", other_case)),
        ),
        (1, "originalOperationRef", json!(other_command)),
        (2, "releaseConditionRef", json!("unrecorded-claim")),
        (3, "responsiblePrincipalId", json!(c.fixture.agent)),
    ] {
        let mut offer = json!({"kind":"TECHNICAL","responsiblePrincipalId":c.owner,
            "sourceAuthorityRef":format!("case:{}", c.id),"originalOperationRef":c.request,
            "releaseConditionRef":"local-job:1:recheck"});
        offer[field] = bad;
        let (st, _) = send_json(&c.app,Method::PUT,&c.url(),&c.owner_token,Some(&format!("offer-{idx}")),
            Some(json!({"expectedWorkflowStateVersion":2,"expectedDecisionRevision":idx,
                "classification":"TECHNICAL","evidenceRefs":[{"sourceType":"ci_log","id":"local-job:1"}],
                "disposition":offer,"questionDraft":null}))).await;
        assert_eq!(st, StatusCode::OK);
        let actor = if idx == 3 {
            sqlx::query(
                "UPDATE domain_role_bindings SET enabled=false
                WHERE domain_id=$1 AND principal_id=$2 AND role_key='DOMAIN_MEMBER'",
            )
            .bind(c.fixture.domain)
            .bind(c.fixture.agent)
            .execute(&c.pool)
            .await
            .unwrap();
            &c.assignee_token
        } else {
            &c.owner_token
        };
        let transition = if idx == 2 { "WAITING" } else { "ACCEPTED" };
        let (result, _) = c
            .record(idx + 1, Uuid::new_v4(), actor, transition, "proof")
            .await;
        decisions.push(result.as_u16());
    }
    let kept:i64=sqlx::query_scalar("SELECT count(*) FROM workflow_decision_routings
        WHERE assistance_case_id=$1 AND custody_state='PENDING_HANDOFF' AND custody_receipt_ref IS NULL")
        .bind(c.id).fetch_one(&c.pool).await.unwrap();
    eprintln!(
        "OBSERVE {}",
        json!({"phase":"source_offer","decisions":decisions,"pending":kept})
    );
    assert_eq!(decisions, [422, 422, 422, 403]);
    assert_eq!(kept, 4);
}

#[tokio::test]
async fn later_opt_in_cannot_move_an_original_legacy_case_into_managed_work() {
    let c = Case::born(common::create_pool().await, false).await;
    let (st, _) = send_json(
        &c.app,
        Method::PUT,
        &format!("/internal/v1/domains/{}/decision-cohort", c.fixture.domain),
        &c.owner_token,
        None,
        Some(json!({"enabled":true})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &c.app,
        Method::PUT,
        &c.url(),
        &c.owner_token,
        Some("late-enrollment"),
        Some(
            json!({"expectedWorkflowStateVersion":2,"expectedDecisionRevision":0,
            "classification":"UNCLASSIFIED","evidenceRefs":[],
            "disposition":{"kind":"UNCLASSIFIED","responsiblePrincipalId":c.owner,
                           "sourceAuthorityRef":format!("case:{}",c.id)},
            "questionDraft":null}),
        ),
    )
    .await;
    let (birth, routes, state): (bool, i64, String) = sqlx::query_as(
        "SELECT b.managed, (SELECT count(*) FROM workflow_decision_routings r
                            WHERE r.assistance_case_id=b.assistance_case_id), c.status
         FROM workflow_m5_case_births b JOIN workflow_assistance_cases c USING (assistance_case_id)
         WHERE b.assistance_case_id=$1",
    )
    .bind(c.id)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    eprintln!(
        "OBSERVE {}",
        json!({"phase":"legacy_enrollment","code":st.as_u16(),
                                    "managed":birth,"routes":routes,"state":state})
    );
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!((birth, routes, state.as_str()), (false, 0, "OWNER_PENDING"));
}
