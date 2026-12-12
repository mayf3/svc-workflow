use super::*;
use std::time::Duration;
use svc_workflow::application::workflow_instance::assistance::{
    get_assistance_case, request_assistance, resolve_assistance,
};
use svc_workflow::domain::{ids::*, workflow_instance::assistance::*};

pub async fn history(pool: &PgPool, url: &str, m: &common::MockJwksServer) {
    // Build an actual pre-0039 schema. No disabling triggers, mutating frozen
    // birth records, or forging an opt-in decision for a legacy row.
    let schema = format!("m5_history_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE SCHEMA {schema}"))
        .execute(pool)
        .await
        .unwrap();
    let p = sqlx::postgres::PgPoolOptions::new()
        .after_connect(move |conn, _| {
            let set = format!("SET search_path TO {schema}");
            Box::pin(async move {
                sqlx::query(&set).execute(conn).await?;
                Ok(())
            })
        })
        .connect(url)
        .await
        .unwrap();
    let migrations = sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
        .await
        .unwrap();
    for migration in migrations.iter().filter(|x| x.version < 39) {
        sqlx::raw_sql(&migration.sql).execute(&p).await.unwrap();
    }
    let (owner, domain) = support::seed(&p).await;
    let (def, _) = support::version(&p, domain, owner, json!({"type":"object"})).await;
    support::publish(&p, owner, def, None, "predecessor")
        .await
        .unwrap();
    let w = support::create(&p, owner, domain, def, json!({}))
        .await
        .unwrap();
    let original = RequestAssistanceCommand {
        principal_id: PrincipalId::from_uuid(owner),
        idempotency_key: "old-request".into(),
        command_schema_version: "v1".into(),
        workflow_instance_id: WorkflowInstanceId::from_uuid(w.workflow_instance_id),
        current_node_visit_id: NodeVisitId::from_uuid(w.current_node_visit_id),
        expected_workflow_state_version: 1,
        request: AssistancePayload {
            message: "legacy provenance missing".into(),
            supporting_payload: None,
        },
    };
    let pending = request_assistance(&p, original.clone(), 5).await.unwrap();
    let id = pending.assistance_case_id;
    sqlx::raw_sql(include_str!("../../migrations/0039_m5_assistance.sql"))
        .execute(&p)
        .await
        .unwrap();
    let c = Case {
        owner,
        domain,
        id,
        version: 2,
    };
    assert!(c.switch(&p, true).await);
    let replay = request_assistance(&p, original, 5).await.unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.assistance_case_id, id);
    let before = c.snapshot(&p).await;
    assert_eq!(
        c.execute(&p, m, owner, "unproven", c.payload(0, ""))
            .await
            .0,
        503
    );
    assert_eq!(c.snapshot(&p).await, before);
    get_assistance_case(&p, owner, id).await.unwrap();
    let result = resolve_assistance(
        &p,
        ResolveAssistanceCommand {
            principal_id: PrincipalId::from_uuid(owner),
            idempotency_key: "resolve-legacy".into(),
            command_schema_version: "v1".into(),
            assistance_case_id: AssistanceCaseId::from_uuid(id),
            expected_workflow_state_version: 2,
            resolution: AssistancePayload {
                message: "owner resolved the original issue".into(),
                supporting_payload: None,
            },
        },
    )
    .await
    .unwrap();
    assert_eq!(result.status, AssistanceCaseStatus::Resolved);
    p.close().await;
}

pub async fn temporal(p: &PgPool, m: &common::MockJwksServer) {
    let clock:(bool,bool,bool,bool,bool)=sqlx::query_as(
        "WITH t AS (SELECT clock_timestamp() AS a), x AS (SELECT a,a+interval '60s' AS b FROM t)
         SELECT workflow_m5_witness_current(a,b,a),workflow_m5_witness_current(a,b,b),
            workflow_m5_witness_current(a,b,a-interval '1us'),workflow_m5_witness_current(a,b,b-interval '1us'),
            workflow_m5_witness_current(a,b+interval '1us',a) FROM x"
    ).fetch_one(p).await.unwrap();
    assert_eq!(clock, (true, false, false, true, false));
    for mode in [
        "expired",
        "missing",
        "revoked",
        "designation_aba",
        "commit_delay",
        "rollback",
    ] {
        let c = Case::new(p, true, true, false).await;
        let ttl = match mode {
            "expired" => Some(-1),
            "commit_delay" => Some(2000),
            _ => None,
        };
        let (rev, digest) = c
            .route(p, "PERSONAL_DECISION", 1, true, mode != "missing", ttl)
            .await;
        let before = c.snapshot(p).await;
        if mode == "designation_aba" {
            let human:Uuid=sqlx::query_scalar("SELECT human_principal_id FROM workflow_decision_human_designations WHERE domain_id=$1")
                .bind(c.domain).fetch_one(p).await.unwrap();
            for active in [false, true] {
                adh::set_human_designation(p, c.domain, human, active, c.owner)
                    .await
                    .unwrap();
            }
        }
        if mode == "revoked" {
            let mut pending = p.begin().await.unwrap();
            sqlx::query("UPDATE workflow_m5_escalation_sources SET revoked=true WHERE assistance_case_id=$1")
                .bind(c.id).execute(&mut *pending).await.unwrap();
            let fut = c.execute(p, m, c.owner, mode, c.payload(rev, &digest));
            tokio::pin!(fut);
            tokio::select! {
                result=&mut fut=>panic!("writer skipped revoke barrier {result:?}"),
                _=tokio::time::sleep(Duration::from_millis(100))=>{}
            }
            pending.commit().await.unwrap();
            let (rc, err) = fut.await;
            assert_eq!(rc, 422, "{err}");
            assert_eq!(before, c.snapshot(p).await);
            continue;
        }
        if mode == "commit_delay" || mode == "rollback" {
            // An isolated AFTER trigger delays or aborts the outer transaction
            // only once the real final conditional write has already fired.
            let action = if mode == "rollback" {
                "RAISE EXCEPTION 'isolated rollback';"
            } else {
                "PERFORM pg_sleep_until(NEW.expires_at + interval '10ms');"
            };
            sqlx::raw_sql(&format!(
                "CREATE FUNCTION test_{mode}() RETURNS trigger LANGUAGE plpgsql AS $$
                    BEGIN {action} RETURN NEW; END $$;
                 CREATE TRIGGER test_{mode} AFTER INSERT ON workflow_m5_escalation_witnesses
                    FOR EACH ROW WHEN (NEW.assistance_case_id='{}') EXECUTE FUNCTION test_{mode}();",c.id
            )).execute(p).await.unwrap();
        }
        let (status, result) = c
            .execute(p, m, c.owner, mode, c.payload(rev, &digest))
            .await;
        if mode == "commit_delay" {
            assert_eq!(status, 200, "{result}");
            let valid:bool=sqlx::query_scalar(
                "SELECT issued_at<=evaluated_at AND evaluated_at<expires_at AND expires_at<clock_timestamp()
                 FROM workflow_m5_escalation_witnesses WHERE assistance_case_id=$1"
            ).bind(c.id).fetch_one(p).await.unwrap();
            assert!(valid);
        } else {
            assert_eq!(
                status,
                if mode == "rollback" { 503 } else { 422 },
                "{mode} {result}"
            );
            assert_eq!(before, c.snapshot(p).await);
        }
    }
}

pub async fn system_and_processing(p: &PgPool, m: &common::MockJwksServer) {
    for birth in [false, true] {
        let c = Case::new(p, birth, true, true).await;
        assert_eq!(c.switch(p, !birth).await, !birth);
        let (rc, body) = c
            .execute(p, m, c.owner, "system-born", c.payload(0, ""))
            .await;
        assert_eq!(rc, if birth { 422 } else { 200 }, "{body}");
    }
    let c = Case::new(p, true, false, false).await;
    let body = c.payload(0, "");
    let kind = "ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN";
    let hash = jcs_canonicalize::sha256_jcs_hex(&json!({
        "commandSchemaVersion":"v1","commandType":kind,
        "routeParameters":{"assistanceCaseId":c.id},
        "requestBody":{"principalId":c.owner,"body":body}
    }))
    .unwrap();
    sqlx::query(
        "INSERT INTO workflow_command_receipts(command_id,principal_id,idempotency_key,command_type,request_hash,receipt_status)
         VALUES($1,$2,'processing',$3,$4,'PROCESSING')"
    ).bind(Uuid::new_v4()).bind(c.owner).bind(kind).bind(hash).execute(p).await.unwrap();
    let (rc, error) = c.execute(p, m, c.owner, "processing", body).await;
    assert_eq!(rc, 425, "{error}");
    assert_eq!(error["error"]["code"], "command_still_processing");
}

pub async fn first_enrollment(p: &PgPool) {
    let (owner, domain) = support::seed(p).await;
    let (definition, _) = support::version(p, domain, owner, json!({"type":"object"})).await;
    support::publish(p, owner, definition, None, "first-enrollment")
        .await
        .unwrap();
    let w = support::create(p, owner, domain, definition, json!({}))
        .await
        .unwrap();
    let mut enrollment = p.begin().await.unwrap();
    sqlx::query("INSERT INTO workflow_decision_cohorts(domain_id,enabled,updated_by_principal_id) VALUES ($1,true,$2)")
        .bind(domain).bind(owner).execute(&mut *enrollment).await.unwrap();
    let request = support::request(p, owner, w.workflow_instance_id, w.current_node_visit_id);
    tokio::pin!(request);
    tokio::select! {
        result=&mut request=>panic!("birth crossed first enrollment transaction: {result:?}"),
        _=tokio::time::sleep(Duration::from_millis(100))=>{}
    }
    enrollment.commit().await.unwrap();
    let id = request.await.assistance_case_id;
    adh::set_domain_cohort(p, domain, false, owner)
        .await
        .unwrap();
    let pinned: bool = sqlx::query_scalar(
        "SELECT managed FROM workflow_m5_case_births WHERE assistance_case_id=$1",
    )
    .bind(id)
    .fetch_one(p)
    .await
    .unwrap();
    assert!(pinned);
    assert!(sqlx::query(
        "UPDATE workflow_m5_case_births SET managed=false WHERE assistance_case_id=$1"
    )
    .bind(id)
    .execute(p)
    .await
    .is_err());
}
