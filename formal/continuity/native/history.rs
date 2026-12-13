// Isolated migration controls. Both clients use the same private Unix socket.
const TIP: i64 = 44;

async fn migration_control(pool: &PgPool, graphs: &Value, phase: &str) -> Vec<Value> {
    match phase {
        "human" => vec![census(pool, graphs).await],
        "migrate" => vec![],
        "late-control" => late_control(pool, graphs).await,
        "conflict42" => vec![lock_conflict(pool).await],
        "reentry-missing" | "reentry-request" => vec![request_again(pool, graphs, phase).await],
        "reentry-read" | "reentry-control" => vec![inspect_reentry(pool, graphs, phase).await],
        _ => panic!("unknown test phase"),
    }
}

async fn lock_conflict(pool: &PgPool) -> Value {
    use sqlx::migrate::{MigrateError, Migrator};
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations WHERE success")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(count, 35);
    // Uncommitted name contention in the test DB. Do not modify the migration.
    let mut busy = pool.begin().await.unwrap();
    sqlx::query("CREATE TABLE m5r_cutovers(dummy integer)")
        .execute(&mut *busy)
        .await
        .unwrap();
    let mut migrating = pool.acquire().await.unwrap();
    sqlx::query("SET lock_timeout='800ms'")
        .execute(&mut *migrating)
        .await
        .unwrap();
    let m = Migrator::new(std::path::Path::new("migrations"))
        .await
        .unwrap();
    let (blocked, code) = match m.run_direct(&mut *migrating).await.unwrap_err() {
        MigrateError::ExecuteMigration(e, v) => {
            assert_eq!(v, 42);
            let code = e.as_database_error().unwrap().code().unwrap().into_owned();
            assert_eq!(code, "55P03");
            (v, code)
        }
        other => panic!("wrong migration phase {other:?}"),
    };
    migrating.close().await.unwrap();
    busy.rollback().await.unwrap();
    let tip: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM _sqlx_migrations HAVING max(version)=41 AND bool_and(success)
        AND to_regclass('m5r_clearance') IS NULL AND to_regclass('m5r_cutovers') IS NULL",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(tip, 41);
    json!({"blocked":blocked,"code":code,"durable":tip})
}

// Test-only private fixture. This function never creates a real question or message.
async fn late_control(pool: &PgPool, graphs: &Value) -> Vec<Value> {
    use axum::response::IntoResponse;
    use svc_workflow::application::workflow_instance::assistance::escalate_assistance_to_human;
    use svc_workflow::domain::workflow_instance::assistance::EscalateAssistanceCommand;
    use svc_workflow::store::postgres::decision_handoff as dh;
    let people: Vec<(Uuid, Uuid)> =
        sqlx::query_as("SELECT DISTINCT domain_id,owner_id FROM oc_lab.origins")
            .fetch_all(pool)
            .await
            .unwrap();
    assert_eq!(people.len(), 2);
    for (d, a) in people {
        let (fake, _) = common::seed_principal_and_domain(pool).await;
        dh::set_domain_cohort(pool, d, true, a).await.unwrap();
        dh::set_human_designation(pool, d, fake, true, a)
            .await
            .unwrap();
        assert!(dh::is_domain_cohort_enabled_pool(pool, d).await.unwrap());
    }
    let q = WorkflowQueryService::new(pool.clone());
    let mut result = Vec::new();
    for i in 0..4 {
        let o = Origin::load(pool, i).await;
        let t = load_task(pool, o.root, o.owner_id, graph_for(graphs, i)).await;
        let c = t.current(pool).await;
        assert!(o.pending && c.3 == o.baseline + 1 && c.1 == o.visit);
        let current = observe(&q, &t, &o, &c).await;
        let actions = current["owner_actions"].as_array().unwrap();
        assert!(actions
            .iter()
            .any(|a| a["operation"] == "resolve_assistance"
                && a["assistance_case_id"] == json!(o.case_id)));
        assert!(!actions
            .iter()
            .any(|a| a["operation"] == "escalate_assistance" || a["operation"] == "transition"));
        let r=dh::put_decision_routing(pool,o.owner_id,o.case_id,serde_json::from_value(json!({
            "expectedWorkflowStateVersion":c.3,"expectedDecisionRevision":0,"classification":"UNCLASSIFIED",
            "evidenceRefs":[],"disposition":{"kind":"UNCLASSIFIED","responsiblePrincipalId":o.owner_id,
                 "sourceAuthorityRef":format!("case:{}",o.case_id)},"questionDraft":null})).unwrap()).await.unwrap_err();
        assert_eq!(r.code(), "managed_routing_not_applicable");
        let routing = r.code();
        let status = r.into_response().status().as_u16();
        assert_eq!(status, 409);
        let a = adopt_stock_owner_intake(
            pool,
            AdoptStockOwnerIntakeCommand {
                principal_id: PrincipalId::from_uuid(o.owner_id),
                idempotency_key: format!("past-stock:{}", o.case_id),
                command_schema_version: "v1".into(),
                assistance_case_id: AssistanceCaseId::from_uuid(o.case_id),
                current_node_visit_id: NodeVisitId::from_uuid(o.visit),
                expected_workflow_state_version: c.3,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(a, AssistanceError::AssistanceStatusConflict));
        let k = format!("past-ask:{}", o.case_id);
        let e = escalate_assistance_to_human(
            pool,
            EscalateAssistanceCommand {
                principal_id: PrincipalId::from_uuid(o.owner_id),
                idempotency_key: k.clone(),
                command_schema_version: "v1".into(),
                assistance_case_id: AssistanceCaseId::from_uuid(o.case_id),
                expected_workflow_state_version: c.3,
                escalation: fixture::payload("Non-business proof fixture, no real question"),
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(e, AssistanceError::UnprovenCaseBirth));
        assert_eq!((e.code(), e.status_code()), ("unavailable", 503));
        let sealed: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS(SELECT FROM workflow_command_receipts WHERE idempotency_key=$1)",
        )
        .bind(k)
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(sealed);
        assert_eq!(t.current(pool).await, c);
        let rechecked = observe(&q, &t, &o, &c).await;
        assert_eq!(current["owner_actions"], rechecked["owner_actions"]);
        result.push(
            json!({"slot":i,"root":o.root,"case":o.case_id,"ownerActions":actions,
            "route":[routing,status],"intake":[a.code(),a.status_code()],
            "escalation":[e.code(),e.status_code()],"noEscalationReceipt":sealed,"state":c.3}),
        );
    }
    result
}
