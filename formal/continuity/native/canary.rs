// A fresh test-only PG, no enrolled instances, daemon, dispatcher or provider.
// The synthetic Owner alone marks the new article as NON_BUSINESS_TEST.
async fn plan_canary(pool: &PgPool, graphs: &Value) -> Value {
    assert!(!split_domains());
    let empty: bool = sqlx::query_scalar(
        "SELECT to_regnamespace('oc_lab') IS NULL AND NOT EXISTS(SELECT 1 FROM workflow_instances)
         AND NOT EXISTS(SELECT 1 FROM workflow_definitions)",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(empty);
    let (owner, def, old) = seed_blueprint(pool, graphs["article9"].clone(), 9, None).await;
    let (domain, key): (Uuid, String) = sqlx::query_as(
        "SELECT domain_id,definition_key FROM workflow_definitions WHERE workflow_definition_id=$1",
    )
    .bind(def)
    .fetch_one(pool)
    .await
    .unwrap();
    let scheduler = fixture::seed_agent(pool, "canary-scheduler").await;
    sqlx::query(
        "INSERT INTO global_role_bindings(binding_id,principal_id,role_key,enabled)
                 VALUES($1,$2,'GLOBAL_SCHEDULER_READ',TRUE)",
    )
    .bind(id())
    .bind(scheduler)
    .execute(pool)
    .await
    .unwrap();
    let published = publish_article_version(pool, graphs, old, def, key, owner).await;
    assert_eq!(
        published["rejected_updates"],
        json!(["23000", "23000", "23000", "23000", "23000", "23000"])
    );
    json!({"domain":domain,"owner":owner,"definition":def,"original_definition_version":old,
           "definition_version":published["definition_version"],"native_digest":published["native_digest"]})
}

fn canary_sha(text: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn canary_transport(path: &str, body: &str) -> Value {
    json!({"mode":"text","sourcePath":path,"body":body,"sha256":canary_sha(body)})
}

async fn apply_canary(pool: &PgPool) -> Value {
    assert!(!split_domains());
    let (domain, owner, def, old, dv, native): (Uuid, Uuid, Uuid, Uuid, Uuid, String) =
        sqlx::query_as(
            "SELECT d.domain_id,b.principal_id,d.workflow_definition_id,old.definition_version_id,
                    v.definition_version_id,v.definition_digest
             FROM workflow_definitions d
             JOIN workflow_definition_versions old USING(workflow_definition_id)
             JOIN workflow_definition_versions v USING(workflow_definition_id)
             JOIN domain_role_bindings b ON b.domain_id=d.domain_id AND b.role_key='DOMAIN_OWNER'
              AND b.enabled AND b.principal_id=v.published_by_principal_id
             WHERE old.version_number=9 AND old.version_status='PUBLISHED'
              AND v.version_number=10 AND v.version_status='PUBLISHED' AND v.semantic_model_version=3
              AND to_regnamespace('oc_lab') IS NULL
              AND (SELECT count(*) FROM workflow_definitions)=1
              AND (SELECT count(*) FROM workflow_instances)<=1",
        ).fetch_one(pool).await.unwrap();
    let call = env::var("OC_CANARY_CALL").unwrap();
    assert!(
        call.len() == 64
            && call
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    let expected: Value = serde_json::from_str(&env::var("OC_EXPECTED").unwrap()).unwrap();
    assert_eq!(
        expected,
        json!({"domain":domain,"owner":owner,"definition":def,"original_definition_version":old,
           "definition_version":dv,"native_digest":native})
    );
    let scheduler: Uuid = sqlx::query_scalar(
        "SELECT principal_id FROM global_role_bindings
                WHERE enabled AND role_key='GLOBAL_SCHEDULER_READ'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let q = WorkflowQueryService::new(pool.clone());
    // Both an actual authorized query and a rejected control. A denial
    // cannot be interpreted as an empty authorized page.
    assert!(matches!(
        q.list_due_dispatch_intents(owner, 100, None).await,
        Err(WorkflowQueryError::SchedulerReadRoleRequired)
    ));
    let mut due = vec![q
        .list_due_dispatch_intents(scheduler, 100, None)
        .await
        .unwrap()
        .len()];
    let text = format!(
        "屋顶的雨水经过滤网流入储水桶。\n园丁在晴天用收集的雨水浇灌花坛。\n试验批次 {call}"
    );
    let context = json!({"title":"雨水的第二次旅行","description":"隔离测试稿",
        "acceptanceCriteria":"核实两段素材后生成提纲","sourceArtifactRef":"fixture/source.txt",
        "artifactTransport":canary_transport("fixture/source.txt",&text)});
    let created = create_workflow_instance(
        pool,
        common::admitting_gate(),
        CreateWorkflowInstanceCommand {
            principal_id: PrincipalId::from_uuid(owner),
            idempotency_key: format!("oc-v10:{call}:{dv}:create"),
            command_schema_version: "v1".into(),
            execution_class: WorkflowExecutionClass::NonBusinessTest,
            domain_id: DomainId::from_uuid(domain),
            definition_version_id: DefinitionVersionId::from_uuid(dv),
            external_reference: Some(format!("oc-v10:{call}")),
            external_url: None,
            metadata: json!({"syntheticCallSha256":call}),
            context_payload: context.clone(),
        },
    )
    .await
    .unwrap();
    due.push(
        q.list_due_dispatch_intents(scheduler, 100, None)
            .await
            .unwrap()
            .len(),
    );
    let root = created.workflow_instance_id;
    let ctx = created.current_context_revision_id;
    let mut visit = created.current_node_visit_id;
    assert_eq!(
        (created.workflow_state_version, created.event_sequence),
        (1, 1)
    );
    // Each consumer reads its predecessor from the actual typed runtime row.
    let mut input: Value = sqlx::query_scalar(
        "SELECT payload FROM workflow_context_revisions
        WHERE context_revision_id=$1 AND workflow_instance_id=$2 AND revision_number=1",
    )
    .bind(ctx)
    .bind(root)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(input, context);
    let mut trail = vec![json!({"visit":visit,"sequence":1,"actor":owner,"submission":null})];
    for (i, node) in ["sourcing", "outlining"].iter().enumerate() {
        let version = (i + 1) as i32;
        let (actor, edge): (Uuid, Uuid) = sqlx::query_as(
            "SELECT v.assignee_principal_id,n.primary_advance_transition_id
             FROM workflow_node_visits v JOIN workflow_node_definitions n USING(node_id)
             WHERE v.workflow_instance_id=$1 AND v.node_visit_id=$2 AND n.definition_version_id=$3
              AND n.node_key=$4",
        )
        .bind(root)
        .bind(visit)
        .bind(dv)
        .bind(node)
        .fetch_one(pool)
        .await
        .unwrap();
        let transport = &input["artifactTransport"];
        let body = string(transport, "body");
        assert_eq!(transport, &canary_transport("fixture/source.txt", body));
        let lines: Vec<_> = body.lines().collect();
        assert_eq!(lines.len(), 3);
        let payload = if i == 0 {
            json!({"materialSummary":format!("{}{}",lines[0],lines[1]),"artifactTransport":transport})
        } else {
            assert_eq!(
                input["materialSummary"],
                format!("{}{}", lines[0], lines[1])
            );
            let outline = format!(
                "一、{}\n二、{}\n素材摘要 {}",
                lines[0],
                lines[1],
                canary_sha(body)
            );
            json!({"outlineRef":"fixture/outline.txt","outlineSha256":canary_sha(&outline),
                   "artifactTransport":canary_transport("fixture/outline.txt",&outline)})
        };
        let result = execute_workflow_transition(
            pool,
            common::admitting_gate(),
            ExecuteWorkflowTransitionCommand {
                principal_id: PrincipalId::from_uuid(actor),
                idempotency_key: format!("oc-v10:{call}:{dv}:{root}:{visit}:{edge}"),
                command_schema_version: "v1".into(),
                workflow_instance_id: WorkflowInstanceId::from_uuid(root),
                expected_workflow_state_version: version,
                transition_definition_id: TransitionId::from_uuid(edge),
                submission_payload: Some(payload.clone()),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            (
                result.workflow_instance_id,
                result.current_context_revision_id,
                result.source_node_visit_id
            ),
            (root, ctx, visit)
        );
        assert_eq!(
            (result.workflow_state_version, result.event_sequence),
            (version + 1, version + 1)
        );
        assert!(result.assistance_case_id.is_none());
        let submission = result.submission_id.unwrap();
        input = sqlx::query_scalar(
            "SELECT payload FROM workflow_submissions
             WHERE workflow_instance_id=$1 AND submission_id=$2 AND source_node_visit_id=$3",
        )
        .bind(root)
        .bind(submission)
        .bind(visit)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(input, payload);
        due.push(
            q.list_due_dispatch_intents(scheduler, 100, None)
                .await
                .unwrap()
                .len(),
        );
        visit = result.current_node_visit_id;
        trail.push(
            json!({"visit":visit,"sequence":version+1,"actor":actor,"submission":submission}),
        );
    }
    assert_eq!(due, vec![0, 0, 0, 0]);
    json!({"scheduler":scheduler,"business_due":due,"owner_denied":true,
           "call_sha256":call,"root":root,"context":ctx,"definition_version":dv,"trail":trail})
}
