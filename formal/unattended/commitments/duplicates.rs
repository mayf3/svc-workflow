// Only loaded by the isolated test harness. Fork the same disposable DB
// at the review visit so IDs, start times and versions are truly identical.
use svc_workflow::application::workflow_instance::{
    archive::archive_workflow_instance,
    cancel::cancel_workflow_instance,
    query_types::{LifecycleFilter, ListAssignedToMe, ListDomainInstances, StatusFilter},
};
use svc_workflow::domain::workflow_instance::commands::{
    ArchiveWorkflowInstanceCommand, CancelWorkflowInstanceCommand,
};

async fn visible(
    q: &WorkflowQueryService,
    t: &Task,
    subscriber: Uuid,
    domain: Uuid,
) -> (Value, Value) {
    let item = detail(q, t, subscriber, true).await;
    assert_eq!(item["visibility"], "historical_participant");
    let summary = &item["detail"]["instance"];
    assert_eq!(summary["is_terminal"], false);
    assert_eq!(summary["current_node"]["node_key"], "outline_review");
    assert!(!summary.as_object().unwrap().contains_key("cancelled"));
    assert!(!summary.as_object().unwrap().contains_key("archived_at"));
    let projected = q
        .list_assigned_to_me(ListAssignedToMe {
            actor_principal_id: subscriber,
            before: None,
            limit: Some(20),
        })
        .await
        .unwrap();
    assert!(projected.items.is_empty() && projected.next_cursor.is_none());
    let request = |actor| ListDomainInstances {
        actor_principal_id: actor,
        domain_id: domain,
        before: None,
        limit: Some(20),
        definition_key: None,
        lifecycle: Some(LifecycleFilter::Active),
        current_node_key: None,
        assignee_principal_id: None,
        status: StatusFilter::Active,
    };
    let denied = q.list_domain_instances(request(subscriber)).await;
    assert!(matches!(
        denied,
        Err(WorkflowQueryError::WorkflowInstanceNotFoundOrNotVisible)
    ));
    let active = q.list_domain_instances(request(t.owner)).await.unwrap();
    assert!(
        active.next_cursor.is_none()
            && active
                .items
                .iter()
                .all(|row| row.workflow_instance_id == t.root)
    );
    let full = detail(q, t, t.owner, true).await;
    assert_eq!(full["visibility"], "full");
    let row = &full["detail"]["instance"];
    assert_eq!(
        summary["workflow_state_version"],
        row["workflow_state_version"]
    );
    let facts = json!({"version":row["workflow_state_version"],"terminal":row["is_terminal"],
        "cancelled":row["cancelled"].as_bool().unwrap(),"archived":!row["archived_at"].is_null(),
        "assigned":projected.items.len(),"denied":true,"ownerActive":active.items.len(),
        "restrictedFields":summary.as_object().unwrap().len()});
    (item, facts)
}

#[tokio::test]
async fn lifecycle_fork() {
    let pool = common::create_pool().await;
    let private:bool=sqlx::query_scalar("SELECT inet_server_addr() IS NULL AND current_setting('listen_addresses')='' AND current_setting('port')='55439' AND current_setting('is_superuser')='off' AND current_user='unattended_fixture' AND current_database()='svc_prereq_20261029_impl_unattended' AND (SELECT count(*)=44 FROM _sqlx_migrations WHERE success)").fetch_one(&pool).await.unwrap();
    assert!(private);
    let graphs: Value = serde_json::from_str(include_str!("all.json")).unwrap();
    let t = seed(&pool, graphs["article9"].clone(), 9).await;
    let mut previous = vec![];
    loop {
        let c = t.current(&pool).await;
        if c.0 == "outline_review" {
            break;
        }
        assert!(c.3 < 3);
        previous.push(c.2.unwrap());
        let edge = t.edge(&c.0, false);
        t.advance(&pool, &c, edge, edge["fixture"].clone()).await;
    }
    let c = t.current(&pool).await;
    assert_eq!(c.3, 3);
    let domain: Uuid = sqlx::query_scalar(
        "SELECT domain_id FROM workflow_instances WHERE workflow_instance_id=$1",
    )
    .bind(t.root)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(previous.len(), 2);
    let subscriber = previous[0];
    assert_ne!(subscriber, previous[1]);
    let actor: Uuid = sqlx::query_scalar(
        "SELECT created_by_principal_id FROM workflow_instances WHERE workflow_instance_id=$1",
    )
    .bind(t.root)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(actor, subscriber);
    let orig = WorkflowQueryService::new(pool.clone());
    let (initial, start) = visible(&orig, &t, subscriber, domain).await;
    drop(orig);
    pool.close().await;
    let admin = PgPool::connect(&common::admin_database_url())
        .await
        .unwrap();
    let private:bool=sqlx::query_scalar("SELECT inet_server_addr() IS NULL AND current_setting('listen_addresses')='' AND current_setting('port')='55439' AND current_setting('is_superuser')='off' AND current_user='unattended_fixture'").fetch_one(&admin).await.unwrap();
    assert!(private);
    sqlx::query("CREATE DATABASE fixture_cancelled TEMPLATE svc_prereq_20261029_impl_unattended")
        .execute(&admin)
        .await
        .unwrap();
    sqlx::query("CREATE DATABASE fixture_voided TEMPLATE svc_prereq_20261029_impl_unattended")
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let voided = PgPool::connect(&format!("{}/fixture_voided", common::test_database_base()))
        .await
        .unwrap();
    let qv = WorkflowQueryService::new(voided.clone());

    let live = PgPool::connect(&common::test_database_url()).await.unwrap();
    let cancelled = PgPool::connect(&format!(
        "{}/fixture_cancelled",
        common::test_database_base()
    ))
    .await
    .unwrap();
    let ql = WorkflowQueryService::new(live.clone());
    let qc = WorkflowQueryService::new(cancelled.clone());
    let (clone, copy) = visible(&qc, &t, subscriber, domain).await;
    assert_eq!((initial, start.clone()), (clone, copy));

    let case = t.request(&live, &c).await;
    let pending = t.request(&voided, &c).await;
    let (other4, control) = visible(&qv, &t, subscriber, domain).await;
    let result = cancel_workflow_instance(
        &cancelled,
        CancelWorkflowInstanceCommand {
            principal_id: PrincipalId::from_uuid(t.owner),
            idempotency_key: key(),
            command_schema_version: "v1".into(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(t.root),
            expected_workflow_state_version: c.3,
            reason: "cancel private fork".into(),
        },
        &fixture::request_hash("cancel private fork"),
    )
    .await
    .unwrap();
    let (l4, a4) = visible(&ql, &t, subscriber, domain).await;
    let (c4, b4) = visible(&qc, &t, subscriber, domain).await;
    let equal4 = serde_json::to_vec(&l4).unwrap() == serde_json::to_vec(&c4).unwrap();
    assert!(equal4);
    assert_eq!((&other4, &control), (&l4, &a4));
    cancel_workflow_instance(
        &voided,
        CancelWorkflowInstanceCommand {
            principal_id: PrincipalId::from_uuid(t.owner),
            idempotency_key: key(),
            command_schema_version: "v1".into(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(t.root),
            expected_workflow_state_version: c.3 + 1,
            reason: "cancel pending".into(),
        },
        &fixture::request_hash("cancel pending"),
    )
    .await
    .unwrap();
    let status: String = sqlx::query_scalar(
        "SELECT status FROM workflow_assistance_cases WHERE assistance_case_id=$1",
    )
    .bind(pending)
    .fetch_one(&voided)
    .await
    .unwrap();
    assert_eq!(status, "VOIDED");
    t.resolve_control(&live, &t.current(&live).await, case)
        .await;
    archive_workflow_instance(
        &cancelled,
        ArchiveWorkflowInstanceCommand {
            principal_id: PrincipalId::from_uuid(t.owner),
            idempotency_key: key(),
            command_schema_version: "v1".into(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(t.root),
            expected_workflow_state_version: result.workflow_state_version,
            reason: "cleanup_cancelled".to_string(),
        },
        &fixture::request_hash("archive private fork"),
    )
    .await
    .unwrap();
    let (l5, a5) = visible(&ql, &t, subscriber, domain).await;
    let (c5, b5) = visible(&qc, &t, subscriber, domain).await;
    let equal5 = serde_json::to_vec(&l5).unwrap() == serde_json::to_vec(&c5).unwrap();
    assert!(equal5);
    let (other5, void5) = visible(&qv, &t, subscriber, domain).await;
    let equal_after_request =
        serde_json::to_vec(&l5).unwrap() == serde_json::to_vec(&other5).unwrap();
    assert!(equal_after_request);
    for q in [&ql, &qc, &qv] {
        let (additional, _) = visible(q, &t, previous[1], domain).await;
        assert_eq!(additional, l5);
    }
    // No task IDs, timestamps or raw response bodies leave this test.
    println!(
        "FORK {}",
        json!({"before":start,"live":[a4,a5],"other":[b4,b5],"voided":void5,"caseStatus":status,"creatorAndPriorActor":true,"byteEquality":[equal4,equal5,equal_after_request]})
    );
    live.close().await;
    cancelled.close().await;
    voided.close().await;
}
