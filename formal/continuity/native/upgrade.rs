// Same definition and Owner as the registered article. The original v9 was
// seeded, but every v10 write goes through Svc definition governance.
async fn publish_upgrade(pool: &PgPool, graphs: &Value) -> Value {
    let o = Origin::load(pool, 1).await;
    let (domain, def, key, old): (Uuid, Uuid, String, Uuid) = sqlx::query_as(
        "SELECT o.domain_id, d.workflow_definition_id, d.definition_key, o.definition_version
         FROM oc_lab.origins o
         JOIN workflow_definition_versions v ON v.definition_version_id=o.definition_version
         JOIN workflow_definitions d ON d.workflow_definition_id=v.workflow_definition_id
          AND d.domain_id=o.domain_id AND NOT d.archived
         WHERE o.slot=1 AND o.root=$1 AND v.version_number=9
          AND v.semantic_model_version=3 AND v.version_status='PUBLISHED'
          AND (SELECT count(*) FROM workflow_instances)=4
          AND (SELECT count(*) FROM workflow_assistance_cases)=4",
    )
    .bind(o.root)
    .fetch_one(pool)
    .await
    .unwrap();
    let expected: Value = serde_json::from_str(&env::var("OC_EXPECTED").unwrap()).unwrap();
    assert_eq!(
        expected,
        json!([o.root, o.case_id, o.owner_id, domain, def, old])
    );
    publish_article_version(pool, graphs, old, def, key, o.owner_id).await
}

// Shared definition path for the separate, unbound NON_BUSINESS_TEST exercise.
async fn publish_article_version(
    pool: &PgPool,
    graphs: &Value,
    old: Uuid,
    def: Uuid,
    key: String,
    owner: Uuid,
) -> Value {
    use svc_workflow::application::{
        definition::commands::{RawNodeDefinition, RawTransitionDefinition},
        definition_governance::{
            governance_create_draft_version, governance_publish_version,
            governance_replace_draft_graph,
        },
    };
    let graph = &graphs["article10"];
    // Reuse the exact synthetic principal for each fixed v9 assignment.
    // Empty metadata and permitted actors are properties of this pinned graph.
    assert_eq!(graphs["article9"]["nodes"], graph["nodes"]);
    let previous: Vec<(String, Option<Uuid>)> = sqlx::query_as(
        "SELECT node_key,fixed_principal_id FROM workflow_node_definitions
         WHERE definition_version_id=$1 ORDER BY order_index",
    )
    .bind(old)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(previous.len(), graph["nodes"].as_array().unwrap().len());
    let mut nodes = Vec::new();
    for (n, (key, actor)) in graph["nodes"].as_array().unwrap().iter().zip(previous) {
        assert_eq!(n["key"], key);
        assert_eq!(n["metadataKeys"], json!([]));
        assert_eq!(actor.is_some(), n["by"] == "FIXED_PRINCIPAL");
        nodes.push(RawNodeDefinition {
            node_key: key.clone(),
            display_name: key,
            order_index: n["order"].as_i64().unwrap() as i32,
            node_type: string(n, "type").into(),
            assignee_ref_type: n["by"].as_str().map(str::to_owned),
            fixed_principal_id: actor,
            assignee_input_key: None,
            instructions: None,
            primary_advance_transition_key: n["primary"].as_str().map(str::to_owned),
            metadata: None,
        });
    }
    let mut edges = Vec::new();
    for e in graph["edges"].as_array().unwrap() {
        assert_eq!(e["permittedOrdinals"], json!([]));
        edges.push(RawTransitionDefinition {
            transition_key: string(e, "key").into(),
            display_name: string(e, "key").into(),
            source_node_key: string(e, "from").into(),
            target_node_key: string(e, "to").into(),
            transition_effect: string(e, "effect").into(),
            submission_schema: (!e["schema"].is_null()).then(|| e["schema"].clone()),
            metadata: None,
        });
    }
    // Build the client revision from the requested graph before creating the
    // draft. Svc separately computes its JCS digest from the locked rows.
    nodes.sort_by(|a, b| a.node_key.cmp(&b.node_key));
    edges.sort_by(|a, b| a.transition_key.cmp(&b.transition_key));
    let revision = svc_workflow::domain::definition::digest::compute_json_digest(&json!({
        "definition_key":key, "version_number":10,"json_schema_dialect":null,
        "validator_version":null,"context_schema":graph["context"],"nodes":nodes,"transitions":edges
    }))
    .unwrap();
    let context = Some(graph["context"].clone());
    let draft = governance_create_draft_version(
        pool,
        owner,
        &format!("oc-v10-draft:{def}"),
        "isolated",
        def,
        context.clone(),
        None,
        None,
        None,
        3,
    )
    .await
    .unwrap();
    assert_eq!(draft.version_number, 10);
    assert_eq!(draft.workflow_definition_id.into_uuid(), def);
    let dv = draft.id.into_uuid();
    assert_ne!(dv, old);
    governance_replace_draft_graph(
        pool,
        owner,
        &format!("oc-v10-graph:{dv}"),
        "isolated",
        dv,
        context,
        nodes,
        edges,
    )
    .await
    .unwrap();
    if split_domains() {
        let repair = Origin::load(pool, 0).await;
        assert_ne!(repair.owner_id, owner);
        // Identical draft and expected revision. Only the actor and its
        // command key differ. On replay, both existing receipts are read.
        let state =
            "SELECT to_jsonb(v) FROM workflow_definition_versions v WHERE definition_version_id=$1";
        let before: Value = sqlx::query_scalar(state)
            .bind(dv)
            .fetch_one(pool)
            .await
            .unwrap();
        let denied = governance_publish_version(
            pool,
            repair.owner_id,
            &format!("oc-foreign-publish:{dv}"),
            "isolated",
            dv,
            Some(revision.clone()),
            common::admitting_gate(),
        )
        .await
        .unwrap_err();
        assert_eq!(
            (denied.status_code(), denied.label()),
            (404, "definition_not_found")
        );
        let after: Value = sqlx::query_scalar(state)
            .bind(dv)
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(before, after);
    }
    let published = governance_publish_version(
        pool,
        owner,
        &format!("oc-v10-publish:{dv}"),
        "isolated",
        dv,
        Some(revision.clone()),
        common::admitting_gate(),
    )
    .await
    .unwrap();
    assert_eq!(published.id.into_uuid(), dv);
    assert_eq!(published.version_status.to_string(), "PUBLISHED");
    assert_eq!(published.definition_digest.as_ref(), Some(&revision));
    assert_eq!(
        published.published_by_principal_id.unwrap().into_uuid(),
        owner
    );
    // Every negative challenge has its own rollback. A missing row, a
    // different constraint, or an unexpectedly successful UPDATE fails.
    let mut rejected = Vec::new();
    for version in [old, dv] {
        for (statement, prefix) in [
            ("UPDATE workflow_definition_versions SET context_schema='{}' WHERE definition_version_id=$1","immutable field: definition_version"),
            ("UPDATE workflow_node_definitions SET display_name='changed' WHERE definition_version_id=$1 AND node_key='approval'","graph_immutable: cannot UPDATE on workflow_node_definitions"),
            ("UPDATE workflow_transition_definitions SET display_name='changed' WHERE definition_version_id=$1 AND transition_key='verified'","graph_immutable: cannot UPDATE on workflow_transition_definitions"),
        ]{
            let mut tx=pool.begin().await.unwrap();
            let result=sqlx::query(statement).bind(version).execute(&mut *tx).await;
            tx.rollback().await.unwrap();
            let error=result.unwrap_err();
            let db=error.as_database_error().unwrap();
            assert_eq!(db.code().as_deref(),Some("23000"));
            assert!(db.message().starts_with(prefix) && db.message().contains("PUBLISHED"));
            rejected.push(db.code().unwrap().into_owned());
        }
    }
    json!({"definition_version":dv,"native_digest":revision,"rejected_updates":rejected})
}
