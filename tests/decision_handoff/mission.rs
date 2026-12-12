//! Local process bridge for the isolated unattended exercise. The controller
//! can lose a reply. It has no facility to change a Case or forge an event.
//! Every business mutation below uses the real router and synthetic tokens.
use super::*;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

fn save(dir: &Path, name: &str, value: Value) {
    let tmp = dir.join(format!(".{name}.next"));
    let mut f = fs::File::create(&tmp).unwrap();
    f.write_all(&serde_json::to_vec(&value).unwrap()).unwrap();
    f.sync_all().unwrap();
    fs::rename(tmp, dir.join(name)).unwrap();
    fs::File::open(dir).unwrap().sync_all().unwrap();
}

fn load(dir: &Path, name: &str) -> Value {
    serde_json::from_slice(&fs::read(dir.join(name)).unwrap()).unwrap()
}

async fn start(dir: &Path) {
    assert!(!dir.join("root.json").exists());
    let c = Case::new().await;
    let f = c.fixture;
    c.route(0, "UNCLASSIFIED", true).await;
    let previous = c.read().await;
    c.route(1, "TECHNICAL", true).await;
    let offer = c.read().await;
    let key = Uuid::new_v4();
    save(
        dir,
        "root.json",
        json!({
            "instance":f.instance,"visit":f.visit,"owner":f.owner,"agent":f.agent,"operation":key,
            "case":c.id,"domain":f.domain,"transition":f.transition,"terminal":f.terminal_node,
            "before":[previous,offer]
        }),
    );
    // v43 records the original source's wait. A newer writer may take
    // responsibility but must never manufacture a v44 receipt for this wait.
    let (st, _) = c
        .record(
            2,
            Uuid::new_v4(),
            &c.owner_token,
            "WAITING",
            "original-wait",
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    let stored = c.read().await;
    assert_eq!(stored["custodyState"], "WAITING");
    assert_eq!(stored["custodyReceiptRef"], "original-wait");
    save(dir, "prior-wait.json", stored);
}

async fn upgrade(dir: &Path) {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let root = load(dir, "root.json");
    let id = uuid(&root, "case");
    let applied = || {
        sqlx::query_scalar::<_, i64>("SELECT max(version) FROM _sqlx_migrations WHERE success")
            .fetch_one(&pool)
    };
    let custody = || {
        sqlx::query_scalar::<_, Value>(
            "SELECT to_jsonb(r) - 'publication_request_hash' - 'publication_key_hash'
         FROM workflow_decision_routings r WHERE assistance_case_id=$1 AND decision_revision=2",
        )
        .bind(id)
        .fetch_one(&pool)
    };
    let m = sqlx::migrate::Migrator::new(Path::new("migrations"))
        .await
        .unwrap();
    let before = custody().await.unwrap();
    assert_eq!(before["custody_receipt_ref"], "original-wait");
    assert_eq!(before["custody_state"], "WAITING");
    let v = applied().await.unwrap();
    assert!(v == 43 || v == 44);
    if v == 43 {
        let absent = sqlx::query_scalar::<_, bool>(
            "SELECT to_regclass('workflow_decision_custody_commits') IS NULL",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(absent);
        if !dir.join("migration-intent.json").exists() {
            save(dir, "migration-intent.json", before);
            let mut tx = pool.begin().await.unwrap();
            let ddl = m.iter().find(|m| m.version == 44).unwrap();
            sqlx::raw_sql(&ddl.sql).execute(&mut *tx).await.unwrap();
            // Abrupt process exit after executing DDL and before commit.
            std::process::exit(79);
        }
        assert_eq!(before, load(dir, "migration-intent.json"));
    }
    m.run(&pool).await.unwrap();
    m.run(&pool).await.unwrap();
    assert_eq!(applied().await.unwrap(), 44);
    assert_eq!(before, custody().await.unwrap());
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_decision_custody_commits")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    save(
        dir,
        "upgraded.json",
        json!({"recovered_schema":v,"schema":44,
        "old_routing_preserved":true,"backfilled_receipts":n}),
    );
}

fn uuid(v: &Value, field: &str) -> Uuid {
    Uuid::parse_str(v[field].as_str().unwrap()).unwrap()
}

#[derive(sqlx::FromRow)]
struct Facts {
    status: String,
    version: i32,
    on_original_visit: bool,
    terminal: bool,
    claims: i64,
    submissions: i64,
    answers: i64,
    cards: i64,
    escalations: i64,
    payload: Option<Value>,
}

async fn facts(pool: &sqlx::PgPool, root: &Value) -> Facts {
    sqlx::query_as(
        "SELECT c.status, wi.workflow_state_version AS version,
         wi.current_node_visit_id=$2 AS on_original_visit,
         (v.node_id=$3 AND n.node_type='TERMINAL' AND NOT wi.cancelled
            AND wi.archived_at IS NULL) AS terminal,
         (SELECT count(*) FROM workflow_decision_custody_commits k
            WHERE k.assistance_case_id=c.assistance_case_id) AS claims,
         (SELECT count(*) FROM workflow_submissions s WHERE s.workflow_instance_id=wi.workflow_instance_id) AS submissions,
         (SELECT count(*) FROM workflow_decision_answers a JOIN workflow_decision_questions q USING(question_id)
            WHERE q.assistance_case_id=c.assistance_case_id) AS answers,
         (SELECT count(*) FROM workflow_decision_questions q WHERE q.assistance_case_id=c.assistance_case_id) AS cards,
         (SELECT count(*) FROM workflow_events e WHERE e.workflow_instance_id=wi.workflow_instance_id
             AND e.event_type='ASSISTANCE_ESCALATED_TO_HUMAN') AS escalations,
         (SELECT payload FROM workflow_submissions s WHERE s.workflow_instance_id=wi.workflow_instance_id
            AND source_node_visit_id=$2 AND s.transition_id=$6 AND s.author_principal_id=$7) AS payload
         FROM workflow_instances wi
         JOIN workflow_node_visits v ON v.node_visit_id=wi.current_node_visit_id
         JOIN workflow_node_definitions n ON n.node_id=v.node_id
         JOIN workflow_assistance_cases c ON c.workflow_instance_id=wi.workflow_instance_id
         WHERE wi.workflow_instance_id=$1 AND wi.domain_id=$4 AND c.node_visit_id=$2 AND c.assistance_case_id=$5"
    ).bind(uuid(root,"instance")).bind(uuid(root,"visit")).bind(uuid(root,"terminal"))
        .bind(uuid(root,"domain")).bind(uuid(root,"case")).bind(uuid(root,"transition"))
        .bind(uuid(root,"agent")).fetch_one(pool).await.unwrap()
}

// Independent original acceptance. Neither the repaired program nor its
// optimizer supplies the comparison value. Read the committed duty first.
fn verify_artifact(dir: &Path, root: &Value, route: &Value) -> Value {
    let bytes = fs::read(dir.join("delivery.json")).unwrap();
    let actual: Value = serde_json::from_slice(&bytes).unwrap();
    let expected = json!([{"case":root["case"],"visit":root["visit"],"owner":root["owner"],
                           "revision":route["decisionRevision"]}]);
    assert_eq!(actual, expected, "delivery fails original acceptance");
    json!({"rows":actual,"sha256":format!("{:x}",Sha256::digest(&bytes))})
}

async fn drive(dir: &Path, mode: &str) {
    let root = load(dir, "root.json");
    let pool = if mode == "legacy" {
        // A still-running older service has not re-run migrations.
        sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
            .await
            .unwrap()
    } else {
        common::create_pool().await
    };
    let jwks = common::MockJwksServer::start().await;
    let app = build_app(pool.clone(), jwks.url.clone());
    let token = |key| {
        common::v1_token(
            uuid(&root, key),
            "workflow.execute workflow.read",
            "test-owner-client",
            300,
            &jwks.key_pair,
        )
    };
    let owner = token("owner");
    let agent = token("agent");
    let case = uuid(&root, "case");
    let instance = uuid(&root, "instance");
    let path = format!("/internal/v1/assistance-cases/{case}");
    let (st, route) = send_json(
        &app,
        Method::GET,
        &format!("{path}/decision-routing"),
        &owner,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(route["domainId"], root["domain"]);
    assert_eq!(route["workflowInstanceId"], root["instance"]);
    assert_eq!(route["nodeVisitId"], root["visit"]);
    assert_eq!(route["assistanceCaseId"], root["case"]);
    assert_eq!(route["decisionRevision"], 2);
    assert_eq!(route["classification"], "TECHNICAL");
    let key = uuid(&root, "operation");
    if mode == "take" && route["custodyState"] == "WAITING" {
        assert_eq!(route, load(dir, "prior-wait.json"));
        let (ready, _) = send_json(&app, Method::GET, "/readyz", &owner, None, None).await;
        assert_eq!(ready, StatusCode::OK);
        let request = Request::builder()
            .method(Method::PUT)
            .uri(format!("{path}/decision-routing/2/custody/{key}"))
            .header("authorization", format!("Bearer {owner}"))
            .header("content-type", "application/json")
            .body(Body::from(json!({"custodyState":"ACCEPTED"}).to_string()))
            .unwrap();
        // A process death after commit and before consuming the reply.
        drop(app.oneshot(request).await.unwrap());
        std::process::exit(73)
    }
    assert_eq!(route["custodyState"], "ACCEPTED");
    assert_eq!(route["custodyResponsiblePrincipalId"], root["owner"]);
    assert_eq!(
        route["custodyReceiptRef"],
        format!("custody:{}", uuid(&root, "operation"))
    );
    if mode == "take" {
        // A positive, exact match after ACK loss is read-only.
        return;
    }
    if mode == "legacy" {
        let (st, _) = send_json(
            &app,
            Method::PUT,
            &format!("{path}/decision-routing/2/custody/{}", Uuid::new_v4()),
            &owner,
            None,
            Some(json!({"custodyState":"WAITING","receiptRef":"late-legacy"})),
        )
        .await;
        assert!(
            st.is_server_error(),
            "legacy writer should fail closed: {st}"
        );
        let (read, again) = send_json(
            &app,
            Method::GET,
            &format!("{path}/decision-routing"),
            &owner,
            None,
            None,
        )
        .await;
        assert_eq!(read, StatusCode::OK);
        assert_eq!(route, again);
        save(
            dir,
            "legacy.json",
            json!({"status":st.as_u16(),"accepted_unchanged":true}),
        );
        return;
    }
    let state = facts(&pool, &root).await;
    assert_eq!(
        (state.claims, state.answers, state.cards, state.escalations),
        (1, 0, 0, 0)
    );
    if mode == "observe" {
        assert_eq!(
            (
                state.status.as_str(),
                state.version,
                state.on_original_visit,
                state.submissions
            ),
            ("OWNER_PENDING", 2, true, 0)
        );
        // Multiple real snapshots of the same duty, delivered with duplicates
        // and older revisions arriving out of order.
        save(
            dir,
            "inbox.json",
            json!([
                route,
                root["before"][0],
                root["before"][1],
                route,
                root["before"][0]
            ]),
        );
        return;
    }
    let delivery = verify_artifact(dir, &root, &route);
    assert_eq!(mode, "continue");
    // One supervisor, a terminated previous process and the original native
    // keys. An unrecognized combination stops here without issuing a write.
    let receipt = |principal, key: &'static str| {
        sqlx::query_scalar::<_, String>(
            "SELECT receipt_status::text FROM workflow_command_receipts
             WHERE principal_id=$1 AND idempotency_key=$2",
        )
        .bind(principal)
        .bind(key)
        .fetch_optional(&pool)
    };
    let resolve = receipt(uuid(&root, "owner"), "local-original-resolution")
        .await
        .unwrap();
    let submit = receipt(uuid(&root, "agent"), "original-delivery")
        .await
        .unwrap();
    if !state.terminal {
        assert_eq!(submit, None);
        if state.status == "OWNER_PENDING" {
            assert_eq!(resolve, None);
            assert!(state.on_original_visit && state.version == 2 && state.submissions == 0);
            let (st, _) = send_json(
                &app,
                Method::POST,
                &format!("{path}/resolve"),
                &owner,
                Some("local-original-resolution"),
                Some(json!({
                    "expectedWorkflowStateVersion":2,
                    "resolution":{"message":"The original acceptance passes after repair",
                                  "supportingPayload":{"deliveryDigest":delivery["sha256"]}}
                })),
            )
            .await;
            assert_eq!(st, StatusCode::OK);
            std::process::exit(78)
        }
        assert_eq!(resolve.as_deref(), Some("COMPLETED"));
        let resolved = facts(&pool, &root).await;
        assert_eq!(
            (
                resolved.status.as_str(),
                resolved.version,
                resolved.on_original_visit,
                resolved.submissions
            ),
            ("RESOLVED", 3, true, 0)
        );
        let req = Request::builder().method(Method::POST)
            .uri(format!("/internal/v1/workflow-instances/{instance}/transitions"))
            .header("authorization",format!("Bearer {agent}"))
            .header("idempotency-key","original-delivery")
            .header("content-type","application/json")
            .body(Body::from(json!({"expectedWorkflowStateVersion":3,"transitionDefinitionId":root["transition"],
                "submissionPayload":delivery}).to_string())).unwrap();
        drop(app.oneshot(req).await.unwrap());
        std::process::exit(74)
    }
    assert_eq!(resolve.as_deref(), Some("COMPLETED"));
    assert_eq!(submit.as_deref(), Some("COMPLETED"));
    assert_eq!(
        (
            state.status.as_str(),
            state.version,
            state.terminal,
            state.submissions
        ),
        ("RESOLVED", 4, true, 1)
    );
    assert_eq!(state.payload.as_ref(), Some(&delivery));
    save(
        dir,
        "audit.json",
        json!({
            "terminal":state.terminal, "submissions":state.submissions, "original_visit":true,
            "version":state.version, "claims":state.claims, "human_escalations":state.escalations,
            "cards":state.cards, "answers":state.answers, "resolved":state.status=="RESOLVED",
            "delivery_sha256":delivery["sha256"],"same_payload":true,
        "resolution_receipt":resolve,"submission_receipt":submit,
            "root_sha256":format!("{:x}",Sha256::digest(instance.as_bytes()))
        }),
    );
}

#[tokio::test]
#[ignore = "only the project-local, disposable-PostgreSQL supervisor supplies this environment"]
async fn worker() {
    let work = std::path::PathBuf::from(std::env::var_os("UNATTENDED_LOCAL_DIR").unwrap());
    assert_eq!(work.parent().unwrap(), std::env::temp_dir());
    let dsn = std::env::var("TEST_DATABASE_URL").unwrap();
    let options: sqlx::postgres::PgConnectOptions = dsn.parse().unwrap();
    assert_eq!(
        options.get_socket().unwrap(),
        std::env::temp_dir().parent().unwrap()
    );
    assert_eq!(options.get_username(), "unattended_fixture");
    let mode = std::env::var("UNATTENDED_LOCAL_STEP").unwrap();
    if mode == "start" {
        start(&work).await
    } else if mode == "upgrade" {
        upgrade(&work).await
    } else {
        drive(&work, &mode).await
    }
}
