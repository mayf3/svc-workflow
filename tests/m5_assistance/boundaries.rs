use super::*;
use std::time::Duration;
use svc_workflow::application::workflow_instance::assistance::{
    get_assistance_case, request_assistance, resolve_assistance,
};
use svc_workflow::domain::{ids::*, workflow_instance::assistance::*};

pub async fn wait_for_writer(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) {
    tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM pg_locks l WHERE NOT l.granted
                 AND pg_backend_pid()=ANY(pg_blocking_pids(l.pid)))",
            )
            .fetch_one(&mut **tx)
            .await
            .unwrap();
            if blocked {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the other isolated backend did not reach the database barrier");
}

pub async fn internal_replay(p: &PgPool, c: &Case, key: &str, body: &Value) {
    use svc_workflow::application::workflow_instance::assistance::escalate_assistance_to_human;
    let result = escalate_assistance_to_human(
        p,
        EscalateAssistanceCommand {
            principal_id: PrincipalId::from_uuid(c.owner),
            idempotency_key: key.to_owned(),
            command_schema_version: "v1".into(),
            assistance_case_id: AssistanceCaseId::from_uuid(c.id),
            expected_workflow_state_version: c.version,
            escalation: serde_json::from_value(body["escalation"].clone()).unwrap(),
        },
    )
    .await
    .unwrap();
    assert!(result.replayed);
    assert_eq!(result.assistance_case_id, c.id);
    assert_eq!(result.status, AssistanceCaseStatus::HumanRequired);
}

pub async fn all_dispositions(p: &PgPool, m: &common::MockJwksServer) {
    for class in [
        "TECHNICAL",
        "EFFECT_UNKNOWN",
        "THIRD_PARTY_WAIT",
        "EXISTING_DECISION",
        "UNCLASSIFIED",
    ] {
        let c = Case::new(p, true, true, false).await;
        let (rev, hash) = c.route(p, class, 1, true, false, None).await;
        let before = c.snapshot(p).await;
        let (status, reply) = c.execute(p, m, c.owner, class, c.payload(rev, &hash)).await;
        assert_eq!(status, 422, "{class} {reply}");
        assert_eq!(reply["error"]["code"], "decision_routing_guard_failed");
        assert_eq!(c.snapshot(p).await, before);
    }
}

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
    refuse_predecessor_write(&p, &c).await;
    let replay = request_assistance(&p, original, 5).await.unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.assistance_case_id, id);
    let before = c.snapshot(&p).await;
    for _ in 0..2 {
        let (status, reply) = c.execute(&p, m, owner, "unproven", c.payload(0, "")).await;
        assert_eq!(status, 503);
        assert_eq!(reply["error"]["code"], "unavailable");
    }
    assert!(!sqlx::query_scalar::<_,bool>(
        "SELECT EXISTS(SELECT FROM workflow_command_receipts WHERE principal_id=$1 AND idempotency_key='unproven')")
        .bind(owner).fetch_one(&p).await.unwrap());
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

// Model the old UPDATE on the expanded schema. Check only the new
// constraint here so earlier event/receipt constraints cannot mask a failure.
async fn refuse_predecessor_write(p: &PgPool, c: &Case) {
    let before = c.snapshot(p).await;
    let mut old = p.begin().await.unwrap();
    let cmd = Uuid::new_v4();
    sqlx::query("INSERT INTO workflow_command_receipts(command_id,principal_id,idempotency_key,command_type,request_hash,receipt_status)
                VALUES($1,$2,'old-binary','ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN',repeat('a',64),'PROCESSING')")
        .bind(cmd).bind(c.owner).execute(&mut *old).await.unwrap();
    let touched=sqlx::query("UPDATE workflow_assistance_cases SET status='HUMAN_REQUIRED',
         escalated_by_principal_id=$2,escalation_payload=jsonb_build_object('message','old'),
         escalation_payload_digest=repeat('a',64),escalation_command_id=$3,escalated_at=now(),updated_at=now()
         WHERE assistance_case_id=$1 AND status='OWNER_PENDING'")
         .bind(c.id).bind(c.owner).bind(cmd).execute(&mut *old).await.unwrap();
    assert_eq!(touched.rows_affected(), 1);
    let failure = sqlx::query("SET CONSTRAINTS m5_require_witness IMMEDIATE")
        .execute(&mut *old)
        .await
        .unwrap_err();
    assert_eq!(
        failure.as_database_error().unwrap().message(),
        "missing M5 escalation proof"
    );
    old.rollback().await.unwrap();
    assert_eq!(before, c.snapshot(p).await);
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
        "expired_at_write",
        "commit_delay",
        "rollback",
    ] {
        let c = Case::new(p, true, true, false).await;
        let ttl = match mode {
            "expired" => Some(-1),
            "commit_delay" | "expired_at_write" => Some(2000),
            _ => None,
        };
        let (rev, digest) = c
            .route(p, "PERSONAL_DECISION", 1, true, mode != "missing", ttl)
            .await;
        let before = c.snapshot(p).await;
        if mode == "expired_at_write" {
            // FOR UPDATE can still inspect and lock the Case. Only the final
            // UPDATE needs RowExclusiveLock, incompatible with this SHARE.
            let mut barrier = p.begin().await.unwrap();
            sqlx::query("LOCK TABLE workflow_assistance_cases IN SHARE MODE")
                .execute(&mut *barrier)
                .await
                .unwrap();
            let write = c.execute(p, m, c.owner, mode, c.payload(rev, &digest));
            tokio::pin!(write);
            tokio::select! {
                r=&mut write=>panic!("expected the final conditional write to block: {r:?}"),
                ()=wait_for_writer(&mut barrier)=>{}
            }
            let final_update:bool=sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM pg_stat_activity a WHERE
                 pg_backend_pid()=ANY(pg_blocking_pids(a.pid)) AND a.query LIKE '%WITH tick AS MATERIALIZED%')")
                .fetch_one(&mut *barrier).await.unwrap();
            assert!(final_update);
            sqlx::query(
                "SELECT pg_sleep_until(expires_at + interval '1 millisecond')
                FROM workflow_m5_escalation_sources WHERE assistance_case_id=$1",
            )
            .bind(c.id)
            .execute(&mut *barrier)
            .await
            .unwrap();
            barrier.commit().await.unwrap();
            let (status, refusal) = write.await;
            assert_eq!(status, 422, "{refusal}");
            assert_eq!(refusal["error"]["code"], "decision_routing_guard_failed");
            assert_eq!(before, c.snapshot(p).await);
            continue;
        }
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
        if birth {
            refuse_predecessor_write(p, &c).await;
        }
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
    // A second owner is not the original requester. Remove that authority
    // between calls, then check success, conflict and PROCESSING lookup gates.
    let former = common::seed_domain_member(p, c.domain, true).await;
    sqlx::query("UPDATE domain_role_bindings SET enabled=false WHERE domain_id=$1 AND role_key='DOMAIN_OWNER'")
        .bind(c.domain).execute(p).await.unwrap();
    sqlx::query(
        "INSERT INTO domain_role_bindings(binding_id,domain_id,principal_id,role_key)
                 VALUES ($1,$2,$3,'DOMAIN_OWNER')",
    )
    .bind(Uuid::new_v4())
    .bind(c.domain)
    .bind(former)
    .execute(p)
    .await
    .unwrap();
    let body = c.payload(0, "");
    let hash = jcs_canonicalize::sha256_jcs_hex(&json!({
        "commandSchemaVersion":"v1","commandType":kind,
        "routeParameters":{"assistanceCaseId":c.id},"requestBody":{"principalId":former,"body":body}
    }))
    .unwrap();
    sqlx::query("INSERT INTO workflow_command_receipts(command_id,principal_id,idempotency_key,command_type,request_hash,receipt_status)
         VALUES($1,$2,'held',$3,$4,'PROCESSING')")
        .bind(Uuid::new_v4()).bind(former).bind(kind).bind(hash).execute(p).await.unwrap();
    let mut changed = body.clone();
    changed["escalation"]["message"] = json!("different");
    for enabled in [true, false] {
        if !enabled {
            sqlx::query("UPDATE domain_role_bindings SET enabled=false WHERE domain_id=$1 AND role_key='DOMAIN_OWNER'")
                .bind(c.domain).execute(p).await.unwrap();
        }
        for (key, payload, status) in [
            ("held", body.clone(), 425),
            ("held", changed.clone(), 409),
            ("denied", body.clone(), 422),
            ("denied", body.clone(), 422),
        ] {
            let (rc, error) = c.execute(p, m, former, key, payload).await;
            assert_eq!(rc, if enabled { status } else { 403 }, "{error}");
            if !enabled {
                assert_eq!(error["error"]["code"], "not_domain_owner");
            }
        }
    }
}

async fn create_case(
    p: &PgPool,
    owner: Uuid,
    instance: Uuid,
    visit: Uuid,
    system: bool,
    key: &str,
) -> Result<Uuid, AssistanceError> {
    if system {
        use svc_workflow::application::workflow_instance::execution_escalation::{
            compute_escalation_request_hash, create_system_execution_escalation,
        };
        use svc_workflow::store::postgres::workflow_instance_repository::execution_escalation::SystemEscalationCommand;
        let reason = "ATTEMPTS_EXHAUSTED";
        let command = SystemEscalationCommand {
            workflow_instance_id: instance,
            node_visit_id: visit,
            principal_id: owner,
            reason: reason.into(),
            attempt_count: Some(3),
            last_attempt_id: None,
            dispatch_intent_id: None,
            request_hash: compute_escalation_request_hash(
                &instance,
                &visit,
                reason,
                Some(3),
                None,
                None,
            )?,
            idempotency_key: key.into(),
        };
        Ok(create_system_execution_escalation(p, command)
            .await?
            .assistance_case_id)
    } else {
        let command = RequestAssistanceCommand {
            principal_id: PrincipalId::from_uuid(owner),
            idempotency_key: key.into(),
            command_schema_version: "v1".into(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(instance),
            current_node_visit_id: NodeVisitId::from_uuid(visit),
            expected_workflow_state_version: 1,
            request: AssistancePayload {
                message: "isolated cohort test".into(),
                supporting_payload: None,
            },
        };
        Ok(request_assistance(p, command, 5).await?.assistance_case_id)
    }
}

pub async fn first_enrollment(p: &PgPool) {
    for system in [false, true] {
        let (owner, domain) = support::seed(p).await;
        let (definition, _) = support::version(p, domain, owner, json!({"type":"object"})).await;
        support::publish(p, owner, definition, None, "first-enrollment")
            .await
            .unwrap();
        let w = support::create(p, owner, domain, definition, json!({}))
            .await
            .unwrap();
        let instance = w.workflow_instance_id;
        let visit = w.current_node_visit_id;
        // Disposable schema only. Storage failure is not a legacy exemption.
        sqlx::query("ALTER TABLE workflow_decision_cohorts RENAME TO offline_cohorts")
            .execute(p)
            .await
            .unwrap();
        let failed = create_case(p, owner, instance, visit, system, "birth").await;
        sqlx::query("ALTER TABLE offline_cohorts RENAME TO workflow_decision_cohorts")
            .execute(p)
            .await
            .unwrap();
        assert!(
            matches!(failed, Err(AssistanceError::StorageError(_))),
            "{failed:?}"
        );
        let empty:bool=sqlx::query_scalar("SELECT NOT EXISTS(SELECT FROM workflow_assistance_cases WHERE workflow_instance_id=$1)")
        .bind(instance).fetch_one(p).await.unwrap();
        assert!(empty);
        let mut enrollment = p.begin().await.unwrap();
        sqlx::query("INSERT INTO workflow_decision_cohorts(domain_id,enabled,updated_by_principal_id) VALUES($1,true,$2)")
       .bind(domain).bind(owner).execute(&mut *enrollment).await.unwrap();
        let request = create_case(p, owner, instance, visit, system, "birth");
        tokio::pin!(request);
        tokio::select! {
            result=&mut request=>panic!("birth crossed first enrollment transaction: {result:?}"),
            ()=wait_for_writer(&mut enrollment)=>{}
        }
        enrollment.commit().await.unwrap();
        let id = request.await.unwrap();
        adh::set_domain_cohort(p, domain, false, owner)
            .await
            .unwrap();
        assert_eq!(
            create_case(p, owner, instance, visit, system, "birth")
                .await
                .unwrap(),
            id
        );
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
}

// A STOP is observable through authorized actions even without a change of
// workflow state. Hold an actual reader fence, then exercise the STOP writer
// in a second transaction and roll back the fixture.
pub async fn stop_under_publication(p: &PgPool, domain: Uuid, intent: Uuid) {
    let mut reader = p.begin().await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock_shared(51303,1),
                      pg_advisory_xact_lock_shared(51304,hashtext($1::uuid::text))",
    )
    .bind(domain)
    .execute(&mut *reader)
    .await
    .unwrap();
    let version = "SELECT authority_epoch FROM workflow_m5_epochs WHERE domain_id=$1";
    let before: i64 = sqlx::query_scalar(version)
        .bind(domain)
        .fetch_one(&mut *reader)
        .await
        .unwrap();
    let mut writer = p.begin().await.unwrap();
    {
        let stop = sqlx::query(
            "UPDATE workflow_owner_obligation_intents SET state='STOPPED',
              outcome='OPERATION_REJECTED_ZERO_FACTS',stop_code='OPERATION_REJECTED_ZERO_FACTS'
              WHERE intent_id=$1 AND state='MATERIALIZED'",
        )
        .bind(intent)
        .execute(&mut *writer);
        tokio::pin!(stop);
        tokio::select! {
            r=&mut stop => panic!("STOP skipped the publication fence {r:?}"),
            ()=wait_for_writer(&mut reader)=>{}
        }
        reader.rollback().await.unwrap();
        assert_eq!(stop.await.unwrap().rows_affected(), 1);
    }
    let after: i64 = sqlx::query_scalar(version)
        .bind(domain)
        .fetch_one(&mut *writer)
        .await
        .unwrap();
    assert!(after > before);
    writer.rollback().await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(version)
            .bind(domain)
            .fetch_one(p)
            .await
            .unwrap(),
        before
    );
}
