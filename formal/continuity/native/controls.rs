// ACC-OC-007 controls. Separate database from the four enrolled roots.
use svc_workflow::application::workflow_instance::query_types::{
    CurrentExecutorType, ListGlobalInstances,
};
use svc_workflow::domain::workflow_instance::errors::CreateWorkflowInstanceError as CreateError;

async fn select_active(
    q: &WorkflowQueryService,
    actor: Uuid,
    lifecycle: Option<LifecycleFilter>,
    status: StatusFilter,
    executor: Option<CurrentExecutorType>,
) -> Vec<Uuid> {
    let result = q
        .list_global_instances(ListGlobalInstances {
            actor_principal_id: actor,
            before: None,
            limit: Some(100),
            definition_key: None,
            lifecycle,
            current_node_key: None,
            assignee_principal_id: None,
            status,
            current_executor_type: executor,
        })
        .await
        .unwrap();
    assert!(result.next_cursor.is_none());
    result
        .items
        .into_iter()
        .map(|x| x.instance.workflow_instance_id)
        .collect()
}

async fn create_in_test(
    pool: &PgPool,
    p: Uuid,
    domain: Uuid,
    dv: Uuid,
    reference: &str,
) -> Result<Uuid, CreateError> {
    let command = CreateWorkflowInstanceCommand {
        principal_id: PrincipalId::from_uuid(p),
        idempotency_key: key(),
        command_schema_version: "v1".into(),
        execution_class: WorkflowExecutionClass::Business,
        domain_id: DomainId::from_uuid(domain),
        definition_version_id: DefinitionVersionId::from_uuid(dv),
        external_reference: Some(reference.to_owned()),
        external_url: None,
        metadata: json!({}),
        context_payload: json!({}),
    };
    create_workflow_instance(pool, common::admitting_gate(), command)
        .await
        .map(|x| x.workflow_instance_id)
}

async fn protected_create(pool: &PgPool, p: Uuid, domain: Uuid, dv: Uuid, alias: &str) -> bool {
    // The controlled provider has a closed, empty initial namespace with two
    // pre-registered aliases. It retains the single intent even on lost ACK.
    // This assertion is expressly NOT a capability of the native raw index.
    let acquired = sqlx::query(
        "INSERT INTO oc_lab.claims(domain_id, source_id, goal, material, revision, alias)
         SELECT domain_id,source_id,goal,material,revision,alias FROM oc_lab.catalog
         WHERE domain_id=$1 AND alias=$2 ON CONFLICT DO NOTHING",
    )
    .bind(domain)
    .bind(alias)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    if acquired == 0 {
        return false;
    }
    assert_eq!(acquired, 1);
    create_in_test(pool, p, domain, dv, alias).await.unwrap();
    true
}

async fn census(pool: &PgPool, graphs: &Value) -> Value {
    let (human, domain) = common::seed_principal_domain_with_owner(pool).await;
    let same = Some((domain, human));
    let human_only = seed_local(pool, graphs["distribution7"].clone(), 7, same).await;
    assert_eq!(human_only.current(pool).await.2, Some(human));
    let reader = fixture::seed_agent(pool, "test-reader").await;
    sqlx::query(
        "INSERT INTO global_role_bindings(binding_id,principal_id,role_key,enabled)
        VALUES($1,$2,'GLOBAL_WORKFLOW_READER',TRUE)",
    )
    .bind(id())
    .bind(reader)
    .execute(pool)
    .await
    .unwrap();
    let q = WorkflowQueryService::new(pool.clone());
    let active = || Some(LifecycleFilter::Active);
    let agent = || Some(CurrentExecutorType::Agent);
    let first = select_active(&q, reader, active(), StatusFilter::Active, agent()).await;
    let all = select_active(&q, reader, active(), StatusFilter::Active, None).await;
    let humans = select_active(
        &q,
        reader,
        active(),
        StatusFilter::Active,
        Some(CurrentExecutorType::Human),
    )
    .await;
    assert!(first.is_empty());
    assert_eq!(all, vec![human_only.root]);
    assert_eq!(humans, all);
    let projected = q
        .list_assigned_to_me(ListAssignedToMe {
            actor_principal_id: reader,
            before: None,
            limit: Some(20),
        })
        .await
        .unwrap();
    assert!(projected.items.is_empty() && projected.next_cursor.is_none());

    // Leave an actual cancelled agent and a terminal task next to the human.
    let stopped = seed_local(pool, graphs["repair9"].clone(), 9, same).await;
    cancel_workflow_instance(
        pool,
        CancelWorkflowInstanceCommand {
            principal_id: PrincipalId::from_uuid(human),
            idempotency_key: key(),
            command_schema_version: "v1".into(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(stopped.root),
            expected_workflow_state_version: 1,
            reason: "controlled cancellation".to_owned(),
        },
        &fixture::request_hash("controlled cancellation"),
    )
    .await
    .unwrap();
    let terminal = seed_local(pool, graphs["repair9"].clone(), 9, same).await;
    for _ in 0..3 {
        let c = terminal.current(pool).await;
        let edge = terminal.edge(&c.0, false);
        terminal
            .advance(pool, &c, edge, edge["fixture"].clone())
            .await;
    }
    assert_eq!(terminal.current(pool).await.0, "done");
    let full = select_active(&q, reader, active(), StatusFilter::Active, agent()).await;
    let no_status = select_active(&q, reader, active(), StatusFilter::All, agent()).await;
    let no_lifecycle = select_active(&q, reader, None, StatusFilter::Active, agent()).await;
    let no_executor = select_active(&q, reader, active(), StatusFilter::Active, None).await;
    let all_types = select_active(&q, reader, None, StatusFilter::Active, None).await;
    assert!(full.is_empty());
    assert_eq!(no_status, vec![stopped.root]);
    // A terminal has no executor. Dropping lifecycle can therefore give the
    // same bytes in this profile, but does not prove that the filter was sent.
    assert_eq!(no_lifecycle, full);
    assert_eq!(no_executor, all);
    assert!(all_types.len() == 2 && all_types.contains(&terminal.root));

    let (creator,version):(Uuid,Uuid)=sqlx::query_as(
        "SELECT created_by_principal_id,definition_version_id FROM workflow_instances WHERE workflow_instance_id=$1")
        .bind(terminal.root).fetch_one(pool).await.unwrap();
    let (a, b) = tokio::join!(
        create_in_test(pool, creator, domain, version, "same-ref"),
        create_in_test(pool, creator, domain, version, "same-ref")
    );
    assert!(matches!(
        (a, b),
        (Ok(_), Err(CreateError::DuplicateActiveExternalReference))
            | (Err(CreateError::DuplicateActiveExternalReference), Ok(_))
    ));
    let (a, b) = tokio::join!(
        create_in_test(pool, creator, domain, version, "unprotected-A"),
        create_in_test(pool, creator, domain, version, "unprotected-B")
    );
    assert_ne!(a.unwrap(), b.unwrap());

    sqlx::query("CREATE SCHEMA oc_lab")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TABLE oc_lab.catalog(domain_id uuid NOT NULL, source_id uuid NOT NULL,
        goal uuid NOT NULL, material uuid NOT NULL, revision integer NOT NULL, alias text NOT NULL,
        PRIMARY KEY(domain_id,alias))",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TABLE oc_lab.claims(LIKE oc_lab.catalog,
        PRIMARY KEY(domain_id,source_id,goal,material,revision))",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO oc_lab.catalog VALUES($1,$2,$3,$4,1,'controlled-A'),($1,$2,$3,$4,1,'controlled-B')")
         .bind(domain).bind(id()).bind(id()).bind(id()).execute(pool).await.unwrap();
    let (a, b) = tokio::join!(
        protected_create(pool, creator, domain, version, "controlled-A"),
        protected_create(pool, creator, domain, version, "controlled-B")
    );
    assert_ne!(a, b);
    // Ambiguous acknowledgement: a new observer asks only for original-key facts.
    let effects: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER(WHERE external_reference='same-ref'),
            count(*) FILTER(WHERE external_reference IN ('unprotected-A','unprotected-B')),
            count(*) FILTER(WHERE external_reference IN ('controlled-A','controlled-B')),
            (SELECT count(*) FROM oc_lab.claims)
         FROM workflow_instances w JOIN workflow_events e USING(workflow_instance_id)
          JOIN workflow_command_receipts r USING(command_id)
         WHERE w.domain_id=$1 AND e.event_type='INSTANCE_CREATED'
          AND r.command_type='CREATE_WORKFLOW_INSTANCE' AND r.principal_id=w.created_by_principal_id
          AND r.receipt_status='COMPLETED' AND r.response_status BETWEEN 200 AND 299",
    )
    .bind(domain)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(effects, (1, 2, 1, 1));
    json!({"human_only":{"agent":first.len(),"human":humans.len(),"all":all.len(),"personal":projected.items.len()},
        "agent_pool":{"all_filters":full.len(),"without_status":no_status.len(),"without_lifecycle":no_lifecycle.len(),
            "without_executor":no_executor.len(),"terminal_in_unfiltered":all_types.contains(&terminal.root)},
        "native_raw_reference":effects.0,"unprotected_aliases":effects.1,
        "controlled_aliases":effects.2,"controlled_claims":effects.3})
}
