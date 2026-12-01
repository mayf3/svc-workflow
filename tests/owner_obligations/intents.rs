use super::*;

#[tokio::test]
async fn intents_ordinary_create_cannot_birth_managed_role() {
    let p = pool().await;
    let (owner, domain) = seed(&p).await;
    let (v, _) = managed_version(&p, domain, owner, "INTAKE").await;
    publish(&p, owner, v, None, "publish").await.unwrap();
    assert!(
        create(&p, owner, domain, v, json!({})).await.is_err(),
        "managed target must be internally policy created"
    );
}
#[tokio::test]
async fn intents_request_has_atomic_unique_intake_without_naked_chat() {
    let p = pool().await;
    let (owner, domain, pm, source, _, _) = policy_fixture(&p).await;
    publish(&p, owner, source, Some(pm), "source")
        .await
        .unwrap();
    let s = create(
        &p,
        owner,
        domain,
        source,
        json!({"ownerIntakeContext":{},"ownerReviewContext":{}}),
    )
    .await
    .unwrap();
    let c = request(&p, owner, s.workflow_instance_id, s.current_node_visit_id).await;
    let n:i64=sqlx::query_scalar("SELECT count(*) FROM workflow_owner_obligation_intents WHERE case_id=$1 AND kind='INTAKE' AND state='PENDING'").bind(c.assistance_case_id).fetch_one(&p).await.unwrap();
    assert_eq!(n, 1);
    let wakes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_outbox WHERE outbox_kind='OWNER_ASSISTANCE_WAKE'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(wakes, 0);
}
#[tokio::test]
async fn intents_auto_intake_is_one_exact_pair_under_concurrency_and_restart() {
    let p = pool().await;
    let (owner, domain, pm, source, _, _) = policy_fixture(&p).await;
    publish(&p, owner, source, Some(pm), "source")
        .await
        .unwrap();
    let s = create(
        &p,
        owner,
        domain,
        source,
        json!({"ownerIntakeContext":{},"ownerReviewContext":{}}),
    )
    .await
    .unwrap();
    request(&p, owner, s.workflow_instance_id, s.current_node_visit_id).await;
    use svc_workflow::store::postgres::{
        admission_gate::AdmissionGate,
        workflow_instance_repository::owner_obligation::reconcile::reconcile_pending,
    };
    let (a, b) = tokio::join!(
        reconcile_pending(&p, pm, crate::common::admitting_gate()),
        reconcile_pending(&p, pm, crate::common::admitting_gate())
    );
    assert!(a.is_ok(), "{a:?}");
    assert!(b.is_ok(), "{b:?}");
    assert!(reconcile_pending(&p, pm, crate::common::admitting_gate())
        .await
        .unwrap()
        .is_empty());
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_owner_managed_instances WHERE kind='INTAKE'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(n, 1);
    let pair:Vec<(String,i64)>=sqlx::query_as("SELECT r.command_type,count(e.event_id) FROM workflow_command_receipts r LEFT JOIN workflow_events e USING(command_id) WHERE r.command_type='AUTO_CREATE_AND_BIND_OWNER_INTAKE' GROUP BY r.command_id").fetch_all(&p).await.unwrap();
    assert_eq!(pair, vec![("AUTO_CREATE_AND_BIND_OWNER_INTAKE".into(), 2)]);
}
#[tokio::test]
async fn intents_config_actor_mismatch_stops_before_any_birth() {
    let p = pool().await;
    let (owner, domain, pm, source, _, _) = policy_fixture(&p).await;
    publish(&p, owner, source, Some(pm), "source")
        .await
        .unwrap();
    let s = create(
        &p,
        owner,
        domain,
        source,
        json!({"ownerIntakeContext":{},"ownerReviewContext":{}}),
    )
    .await
    .unwrap();
    request(&p, owner, s.workflow_instance_id, s.current_node_visit_id).await;
    svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::reconcile::reconcile_pending(&p,owner,crate::common::admitting_gate()).await.unwrap();
    let row: (String, String, Option<Uuid>) = sqlx::query_as(
        "SELECT state,stop_code,managed_instance_id FROM workflow_owner_obligation_intents",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(
        row,
        ("STOPPED".into(), "POLICY_ACTOR_MISMATCH".into(), None)
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_instances")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(n, 1);
}
#[tokio::test]
async fn intents_invalid_initial_context_is_known_failure_no_auto_business_facts() {
    let p = pool().await;
    let (owner, domain, pm, source, _, _) = policy_fixture_required(&p, true).await;
    publish(&p, owner, source, Some(pm), "source")
        .await
        .unwrap();
    let s = create(
        &p,
        owner,
        domain,
        source,
        json!({"ownerIntakeContext":{},"ownerReviewContext":{}}),
    )
    .await
    .unwrap();
    request(&p, owner, s.workflow_instance_id, s.current_node_visit_id).await;
    use svc_workflow::store::postgres::{
        admission_gate::AdmissionGate,
        workflow_instance_repository::owner_obligation::reconcile::reconcile_pending,
    };
    assert!(reconcile_pending(&p, pm, crate::common::admitting_gate())
        .await
        .unwrap()
        .is_empty());
    assert!(reconcile_pending(&p, pm, crate::common::admitting_gate())
        .await
        .unwrap()
        .is_empty());
    let row:(String,Option<Uuid>,String)=sqlx::query_as("SELECT state,managed_instance_id,outcome FROM workflow_owner_obligation_intents WHERE kind='INTAKE'").fetch_one(&p).await.unwrap();
    assert_eq!(
        row,
        (
            "BLOCKED_KNOWN".into(),
            None,
            "POLICY_INITIAL_CONTEXT_INVALID".into()
        )
    );
    let receipts:Vec<(i32,i64)>=sqlx::query_as("SELECT r.response_status,(SELECT count(*) FROM workflow_events e WHERE e.command_id=r.command_id) FROM workflow_command_receipts r WHERE r.command_type='AUTO_CREATE_AND_BIND_OWNER_INTAKE'").fetch_all(&p).await.unwrap();
    assert_eq!(receipts, vec![(422, 0)]);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_instances")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(n, 1);
}
#[tokio::test]
async fn intents_storage_fault_after_pair_rolls_back_all_birth_binding_and_receipt_then_reconciles()
{
    let p = pool().await;
    let (owner, domain, pm, source, _, _) = policy_fixture(&p).await;
    publish(&p, owner, source, Some(pm), "source")
        .await
        .unwrap();
    let s = create(
        &p,
        owner,
        domain,
        source,
        json!({"ownerIntakeContext":{},"ownerReviewContext":{}}),
    )
    .await
    .unwrap();
    request(&p, owner, s.workflow_instance_id, s.current_node_visit_id).await;
    sqlx::raw_sql("CREATE FUNCTION isolated_reject_managed() RETURNS TRIGGER LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'isolated fault after real pair'; END $$; CREATE TRIGGER isolated_reject_managed BEFORE INSERT ON workflow_owner_managed_instances FOR EACH ROW EXECUTE FUNCTION isolated_reject_managed();").execute(&p).await.unwrap();
    use svc_workflow::store::postgres::{
        admission_gate::AdmissionGate,
        workflow_instance_repository::owner_obligation::reconcile::reconcile_pending,
    };
    assert!(reconcile_pending(&p, pm, crate::common::admitting_gate())
        .await
        .is_err());
    let facts:(i64,i64,i64,i32)=sqlx::query_as("SELECT (SELECT count(*) FROM workflow_instances),(SELECT count(*) FROM workflow_governance_child_bindings),(SELECT count(*) FROM workflow_command_receipts WHERE command_type='AUTO_CREATE_AND_BIND_OWNER_INTAKE'),workflow_state_version FROM workflow_instances WHERE workflow_instance_id=$1").bind(s.workflow_instance_id).fetch_one(&p).await.unwrap();
    assert_eq!(facts, (1, 0, 0, 2));
    let state: (String, Option<Uuid>) = sqlx::query_as(
        "SELECT state,last_command_id FROM workflow_owner_obligation_intents WHERE kind='INTAKE'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(state, ("PENDING".into(), None));
    sqlx::query("DROP TRIGGER isolated_reject_managed ON workflow_owner_managed_instances")
        .execute(&p)
        .await
        .unwrap();
    assert_eq!(
        reconcile_pending(&p, pm, crate::common::admitting_gate())
            .await
            .unwrap()
            .len(),
        1
    );
}
#[tokio::test]
async fn intents_actual_request_receipt_and_wrong_policy_references_are_database_guarded() {
    let p = pool().await;
    let (owner, domain, pm, source, _, _) = policy_fixture(&p).await;
    publish(&p, owner, source, Some(pm), "source")
        .await
        .unwrap();
    let s = create(
        &p,
        owner,
        domain,
        source,
        json!({"ownerIntakeContext":{},"ownerReviewContext":{}}),
    )
    .await
    .unwrap();
    let case = request(&p, owner, s.workflow_instance_id, s.current_node_visit_id).await;
    let (intent,digest):(Uuid,String)=sqlx::query_as("SELECT intent_id,policy_digest FROM workflow_owner_obligation_intents WHERE case_id=$1 AND kind='INTAKE'").bind(case.assistance_case_id).fetch_one(&p).await.unwrap();
    assert!(sqlx::query(
        "UPDATE workflow_owner_obligation_intents SET policy_digest=$2 WHERE intent_id=$1"
    )
    .bind(intent)
    .bind("a".repeat(64))
    .execute(&p)
    .await
    .is_err());
    let actual: String = sqlx::query_scalar(
        "SELECT policy_digest FROM workflow_owner_obligation_intents WHERE intent_id=$1",
    )
    .bind(intent)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(actual, digest);
}

#[tokio::test]
async fn intents_one_storage_failure_does_not_abort_later_responsibilities() {
    let p = pool().await;
    let (owner, domain, pm, source, _, _) = policy_fixture(&p).await;
    publish(&p, owner, source, Some(pm), "source")
        .await
        .unwrap();
    for _ in 0..2 {
        let instance = create(
            &p,
            owner,
            domain,
            source,
            json!({"ownerIntakeContext":{},"ownerReviewContext":{}}),
        )
        .await
        .unwrap();
        request(
            &p,
            owner,
            instance.workflow_instance_id,
            instance.current_node_visit_id,
        )
        .await;
    }
    let ordered: Vec<(Uuid,Uuid)> = sqlx::query_as(
        "SELECT intent_id,case_id FROM workflow_owner_obligation_intents WHERE kind='INTAKE' AND state='PENDING' ORDER BY intent_id")
        .fetch_all(&p).await.unwrap();
    assert_eq!(ordered.len(), 2);
    let (failed_intent, failed_case) = ordered[0];
    let (_, healthy_case) = ordered[1];
    // Inject a storage failure only after the first real child's create/bind
    // work. The entire item's transaction must roll back, while the other
    // independently authorized responsibility can still materialize.
    sqlx::raw_sql(&format!("CREATE FUNCTION isolated_reject_one_managed() RETURNS TRIGGER LANGUAGE plpgsql AS $$ BEGIN IF NEW.case_id = '{failed_case}'::uuid THEN RAISE EXCEPTION 'isolated first-item fault'; END IF; RETURN NEW; END $$; CREATE TRIGGER isolated_reject_one_managed BEFORE INSERT ON workflow_owner_managed_instances FOR EACH ROW EXECUTE FUNCTION isolated_reject_one_managed();"))
        .execute(&p).await.unwrap();
    use svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::reconcile::reconcile_pending;
    let error = reconcile_pending(&p, pm, crate::common::admitting_gate())
        .await
        .unwrap_err();
    assert_eq!(
        error.status, 503,
        "the failed item must not be reported as success"
    );
    let failed:(String,Option<Uuid>,Option<Uuid>)=sqlx::query_as(
        "SELECT state,managed_instance_id,last_command_id FROM workflow_owner_obligation_intents WHERE intent_id=$1")
        .bind(failed_intent).fetch_one(&p).await.unwrap();
    assert_eq!(failed, ("PENDING".into(), None, None));
    let healthy: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_owner_managed_instances WHERE case_id=$1",
    )
    .bind(healthy_case)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(
        healthy, 1,
        "later item must make progress despite the first item's rollback"
    );
    let failed_facts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_owner_managed_instances WHERE case_id=$1",
    )
    .bind(failed_case)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(failed_facts, 0);
    sqlx::query("DROP TRIGGER isolated_reject_one_managed ON workflow_owner_managed_instances")
        .execute(&p)
        .await
        .unwrap();
    assert_eq!(
        reconcile_pending(&p, pm, crate::common::admitting_gate())
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(reconcile_pending(&p, pm, crate::common::admitting_gate())
        .await
        .unwrap()
        .is_empty());
    let facts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_owner_managed_instances WHERE kind='INTAKE'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(
        facts, 2,
        "recovery preserves each singleton and does not repeat the healthy child"
    );
}

#[tokio::test]
async fn intents_failed_full_page_cannot_starve_the_65th_or_a_low_key_insert() {
    use svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::reconcile::{
        reconcile_configured_with_cursor, ReconcileCursor,
    };
    let p = pool().await;
    let (owner, domain, pm, source, _, _) = policy_fixture(&p).await;
    publish(&p, owner, source, Some(pm), "source")
        .await
        .unwrap();
    let mut cursor = ReconcileCursor::default();
    assert!(
        reconcile_configured_with_cursor(
            &p,
            Some(pm),
            crate::common::admitting_gate(),
            &mut cursor,
        )
        .await
        .unwrap()
        .is_empty(),
        "an empty table must not pin traversal"
    );
    for _ in 0..65 {
        let instance = create(
            &p,
            owner,
            domain,
            source,
            json!({"ownerIntakeContext":{},"ownerReviewContext":{}}),
        )
        .await
        .unwrap();
        request(
            &p,
            owner,
            instance.workflow_instance_id,
            instance.current_node_visit_id,
        )
        .await;
    }
    let ordered: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT intent_id,case_id FROM workflow_owner_obligation_intents WHERE kind='INTAKE' AND state='PENDING' ORDER BY intent_id"
    ).fetch_all(&p).await.unwrap();
    assert_eq!(ordered.len(), 65);
    let healthy_case = ordered[64].1;
    // Sequence advancement survives a transaction rollback, so this measures
    // actual attempts while the fault rolls back every business/receipt fact.
    sqlx::raw_sql(&format!(
        r#"
        CREATE SEQUENCE isolated_materialize_attempts;
        CREATE TABLE isolated_healthy_owner_cases(case_id uuid PRIMARY KEY);
        INSERT INTO isolated_healthy_owner_cases VALUES ('{healthy_case}');
        CREATE FUNCTION isolated_fail_owner_prefix() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        BEGIN
            PERFORM nextval('isolated_materialize_attempts');
            IF NOT EXISTS(SELECT 1 FROM isolated_healthy_owner_cases WHERE case_id=NEW.case_id) THEN
                RAISE EXCEPTION 'isolated permanently failing prefix';
            END IF;
            RETURN NEW;
        END $$;
        CREATE TRIGGER isolated_fail_owner_prefix BEFORE INSERT ON workflow_owner_managed_instances
        FOR EACH ROW EXECUTE FUNCTION isolated_fail_owner_prefix();
    "#
    ))
    .execute(&p)
    .await
    .unwrap();
    let error = reconcile_configured_with_cursor(
        &p,
        Some(pm),
        crate::common::admitting_gate(),
        &mut cursor,
    )
    .await
    .unwrap_err();
    assert_eq!(error.status, 503);
    let attempts: i64 = sqlx::query_scalar("SELECT last_value FROM isolated_materialize_attempts")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(attempts, 64, "one failed page must remain bounded");
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_owner_obligation_intents WHERE state='PENDING' AND managed_instance_id IS NULL AND last_command_id IS NULL")
        .fetch_one(&p).await.unwrap();
    assert_eq!(
        pending, 65,
        "failed work must retain its original responsibility"
    );

    // Give one newly admitted real request a deterministic lower key, rather
    // than relying on random UUID ordering. All authority/receipt guards run.
    sqlx::raw_sql(
        r#"
        CREATE FUNCTION isolated_low_intent_key() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        BEGIN NEW.intent_id='00000000-0000-0000-0000-000000000001'; RETURN NEW; END $$;
        CREATE TRIGGER isolated_low_intent_key BEFORE INSERT ON workflow_owner_obligation_intents
        FOR EACH ROW EXECUTE FUNCTION isolated_low_intent_key();
    "#,
    )
    .execute(&p)
    .await
    .unwrap();
    let instance = create(
        &p,
        owner,
        domain,
        source,
        json!({"ownerIntakeContext":{},"ownerReviewContext":{}}),
    )
    .await
    .unwrap();
    let low_case = request(
        &p,
        owner,
        instance.workflow_instance_id,
        instance.current_node_visit_id,
    )
    .await;
    sqlx::query("DROP TRIGGER isolated_low_intent_key ON workflow_owner_obligation_intents")
        .execute(&p)
        .await
        .unwrap();
    sqlx::query("INSERT INTO isolated_healthy_owner_cases VALUES ($1)")
        .bind(low_case.assistance_case_id)
        .execute(&p)
        .await
        .unwrap();
    let low_id: Uuid = sqlx::query_scalar(
        "SELECT intent_id FROM workflow_owner_obligation_intents WHERE case_id=$1",
    )
    .bind(low_case.assistance_case_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert!(low_id < ordered[0].0);
    let result = reconcile_configured_with_cursor(
        &p,
        Some(pm),
        crate::common::admitting_gate(),
        &mut cursor,
    )
    .await
    .unwrap();
    assert_eq!(
        result.len(),
        1,
        "the 65th responsibility must progress on pass two"
    );
    let attempts: i64 = sqlx::query_scalar("SELECT last_value FROM isolated_materialize_attempts")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(attempts, 65, "pass two must not rescan the failed prefix");
    assert!(reconcile_configured_with_cursor(
        &p,
        Some(pm),
        crate::common::admitting_gate(),
        &mut cursor,
    )
    .await
    .is_err());
    let attempts: i64 = sqlx::query_scalar("SELECT last_value FROM isolated_materialize_attempts")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(
        attempts, 129,
        "a wrap still processes at most 64 responsibilities"
    );
    let healthy: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_owner_managed_instances WHERE case_id IN ($1,$2)",
    )
    .bind(healthy_case)
    .bind(low_case.assistance_case_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(healthy, 2, "a low-key insertion is reached on wrap");
    let failed: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_owner_obligation_intents WHERE state='PENDING' AND managed_instance_id IS NULL AND last_command_id IS NULL")
        .fetch_one(&p).await.unwrap();
    assert_eq!(failed, 64);
    sqlx::query("DROP TRIGGER isolated_fail_owner_prefix ON workflow_owner_managed_instances")
        .execute(&p)
        .await
        .unwrap();
    let mut recovered = 0;
    for _ in 0..2 {
        recovered += reconcile_configured_with_cursor(
            &p,
            Some(pm),
            crate::common::admitting_gate(),
            &mut cursor,
        )
        .await
        .unwrap()
        .len();
    }
    assert_eq!(recovered, 64);
    assert!(reconcile_configured_with_cursor(
        &p,
        Some(pm),
        crate::common::admitting_gate(),
        &mut cursor,
    )
    .await
    .unwrap()
    .is_empty());
    let mut restarted = ReconcileCursor::default();
    assert!(
        reconcile_configured_with_cursor(
            &p,
            Some(pm),
            crate::common::admitting_gate(),
            &mut restarted,
        )
        .await
        .unwrap()
        .is_empty(),
        "restart must not repeat a completed conversion"
    );
    let counts: (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM workflow_owner_managed_instances),(SELECT count(*) FROM workflow_command_receipts WHERE command_type='AUTO_CREATE_AND_BIND_OWNER_INTAKE'),(SELECT count(*) FROM workflow_owner_obligation_intents WHERE state='MATERIALIZED')")
        .fetch_one(&p).await.unwrap();
    assert_eq!(
        counts,
        (66, 66, 66),
        "each admitted responsibility materializes exactly once"
    );
}
