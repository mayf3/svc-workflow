//! CTR-A48-002 / CTR-M5B-009. A receipt holding the global shared
//! publication fence must not borrow a second connection for its business work.
use super::*;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use std::time::Duration;
use svc_workflow::application::{
    definition::commands::{RawNodeDefinition, RawTransitionDefinition},
    definition_governance::{
        governance_archive_definition, governance_create_definition,
        governance_create_draft_version, governance_publish_version,
        governance_replace_draft_graph, DefinitionGovernanceError,
    },
};

fn graph() -> (Vec<RawNodeDefinition>, Vec<RawTransitionDefinition>) {
    let node = |key: &str, order_index: i32, terminal: bool| RawNodeDefinition {
        node_key: key.into(),
        display_name: key.into(),
        order_index,
        node_type: if terminal { "TERMINAL" } else { "NORMAL" }.into(),
        assignee_ref_type: (!terminal).then(|| "WORKFLOW_CREATOR".into()),
        fixed_principal_id: None,
        assignee_input_key: None,
        instructions: None,
        primary_advance_transition_key: None,
        metadata: None,
    };
    (
        vec![node("start", 1, false), node("done", 2, true)],
        vec![RawTransitionDefinition {
            transition_key: "finish".into(),
            display_name: "Finish".into(),
            source_node_key: "start".into(),
            target_node_key: "done".into(),
            transition_effect: "ADVANCE".into(),
            submission_schema: None,
            metadata: None,
        }],
    )
}

// Include persistent IDs and original rows. Replacing a graph again with
// equivalent text, or rebuilding a receipt/audit, must fail the replay check.
async fn facts(p: &PgPool, owner: Uuid, domain: Uuid, version: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
          'definitions',(SELECT jsonb_agg(to_jsonb(d)) FROM workflow_definitions d WHERE d.domain_id=$2),
          'versions',(SELECT jsonb_agg(to_jsonb(v)) FROM workflow_definition_versions v
                    JOIN workflow_definitions d USING(workflow_definition_id) WHERE d.domain_id=$2),
          'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.node_key) FROM workflow_node_definitions n
                   WHERE n.definition_version_id=$3),
          'edges',(SELECT jsonb_agg(to_jsonb(t)) FROM workflow_transition_definitions t
                   WHERE t.definition_version_id=$3),
          'receipts',(SELECT jsonb_object_agg(r.idempotency_key,to_jsonb(r))
                   FROM workflow_command_receipts r WHERE r.principal_id=$1),
          'audits',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.action,a.audit_id)
                   FROM workflow_security_audits a WHERE a.principal_id=$1),
          'epoch',(SELECT authority_epoch FROM workflow_m5_epochs WHERE domain_id=$2))"
    ).bind(owner).bind(domain).bind(version).fetch_one(p).await.unwrap()
}

async fn exercise(p: &PgPool) {
    let (owner, domain) = support::seed(p).await;
    // Force a storage failure *after* the business insert and its audit.
    // No definition, generation, receipt or audit may survive independently.
    let before = facts(p, owner, domain, Uuid::nil()).await;
    sqlx::raw_sql(
        "CREATE FUNCTION test_m5_receipt_failure() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'isolated completion failure'; END $$;
         CREATE TRIGGER test_m5_receipt_failure BEFORE UPDATE ON workflow_command_receipts
         FOR EACH ROW WHEN (NEW.idempotency_key='forced-completion-failure'
             AND NEW.receipt_status='COMPLETED') EXECUTE FUNCTION test_m5_receipt_failure();",
    )
    .execute(p)
    .await
    .unwrap();
    let failure = governance_create_definition(
        p,
        owner,
        "forced-completion-failure",
        "failure",
        domain,
        "isolated-order",
        "Definition lock order",
        None,
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(
        failure,
        DefinitionGovernanceError::StorageError(_)
    ));
    assert_eq!(facts(p, owner, domain, Uuid::nil()).await, before);
    sqlx::raw_sql(
        "DROP TRIGGER test_m5_receipt_failure ON workflow_command_receipts;
                   DROP FUNCTION test_m5_receipt_failure();",
    )
    .execute(p)
    .await
    .unwrap();
    println!("Definition completion failure rolled back business, audit, epoch and receipt");
    // A storage error in the nested write can leave the outer connection
    // usable. It must never commit PROCESSING. Retry the same key below.
    sqlx::raw_sql(
        "CREATE FUNCTION test_m5_definition_failure() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'isolated insert failure'; END $$;
         CREATE TRIGGER test_m5_definition_failure AFTER INSERT ON workflow_definitions
         FOR EACH ROW WHEN (NEW.definition_key='isolated-order')
         EXECUTE FUNCTION test_m5_definition_failure();",
    )
    .execute(p)
    .await
    .unwrap();
    let error = governance_create_definition(
        p,
        owner,
        "create",
        "first",
        domain,
        "isolated-order",
        "Definition lock order",
        None,
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, DefinitionGovernanceError::StorageError(_)));
    let after = facts(p, owner, domain, Uuid::nil()).await;
    assert_eq!(
        after["receipts"]["create"]["receipt_status"],
        Value::Null,
        "transient insert failure stranded the command"
    );
    assert_eq!(after, before);
    sqlx::raw_sql(
        "DROP TRIGGER test_m5_definition_failure ON workflow_definitions;
         DROP FUNCTION test_m5_definition_failure();",
    )
    .execute(p)
    .await
    .unwrap();
    println!("Definition insert failure fully rolled back before same-key retry");
    let mut original = None;
    for request in ["first", "replay"] {
        let create = |key: &'static str| {
            governance_create_definition(
                p,
                owner,
                key,
                request,
                domain,
                "isolated-order",
                "Definition lock order",
                None,
                None,
            )
        };
        let definition = create("create")
            .await
            .expect("definition create on one connection");
        assert_eq!(definition.domain_id.into_uuid(), domain);
        assert!(!definition.archived);
        let id = definition.id.into_uuid();

        // A different command key but the same (domain,definition_key) hits
        // PostgreSQL 23505. Business rollback must leave the outer transaction
        // usable to record the original deterministic failure and commit it.
        let duplicate = create("duplicate").await.unwrap_err();
        assert_eq!(duplicate, DefinitionGovernanceError::DefinitionKeyConflict);
        let schema = json!({"type":"object"});
        let draft = governance_create_draft_version(
            p,
            owner,
            "draft",
            request,
            id,
            Some(schema.clone()),
            None,
            None,
            None,
            2,
        )
        .await
        .expect("draft on one connection");
        assert_eq!(draft.workflow_definition_id.into_uuid(), id);
        let version = draft.id.into_uuid();
        let (nodes, transitions) = graph();
        governance_replace_draft_graph(
            p,
            owner,
            "graph",
            request,
            version,
            Some(schema),
            nodes,
            transitions,
        )
        .await
        .expect("graph on one connection");
        let published = governance_publish_version(
            p,
            owner,
            "publish",
            request,
            version,
            None,
            common::admitting_gate(),
        )
        .await
        .expect("prepare and publish on one connection");
        assert_eq!(published.id, draft.id);
        assert!(published.published_at.is_some() && published.definition_digest.is_some());
        let archived = governance_archive_definition(p, owner, "archive", request, id)
            .await
            .expect("archive on one connection");
        assert!(archived.archived && archived.archived_at.is_some());
        assert_eq!(archived.id, definition.id);

        let rows = facts(p, owner, domain, version).await;
        for (key, count) in [
            ("definitions", 1),
            ("versions", 1),
            ("nodes", 2),
            ("edges", 1),
            ("audits", 5),
        ] {
            assert_eq!(rows[key].as_array().unwrap().len(), count, "{key}");
        }
        assert_eq!(rows["definitions"][0]["archived"], true);
        assert_eq!(rows["versions"][0]["definition_version_id"], json!(version));
        assert_eq!(rows["versions"][0]["version_status"], "PUBLISHED");
        assert_eq!(
            rows["versions"][0]["published_by_principal_id"],
            json!(owner)
        );
        assert_eq!(
            rows["versions"][0]["definition_digest"],
            json!(published.definition_digest)
        );
        assert_eq!(rows["edges"][0]["transition_key"], "finish");
        let receipts = &rows["receipts"];
        assert_eq!(receipts.as_object().unwrap().len(), 6);
        for (key, kind, status, body) in [
            ("create", "DEFINITION_CREATE", 200, json!(definition)),
            (
                "duplicate",
                "DEFINITION_CREATE",
                409,
                json!({"error":"definition_key_conflict"}),
            ),
            ("draft", "DEFINITION_CREATE_DRAFT", 200, json!(draft)),
            ("graph", "DEFINITION_REPLACE_DRAFT", 200, Value::Null),
            ("publish", "DEFINITION_PUBLISH", 200, json!(published)),
            ("archive", "DEFINITION_ARCHIVE", 200, json!(archived)),
        ] {
            let receipt = &receipts[key];
            assert_eq!(receipt["command_type"], kind, "{key}");
            assert_eq!(receipt["receipt_status"], "COMPLETED", "{key}");
            assert_eq!(receipt["response_status"], status, "{key}");
            assert_eq!(receipt["response_body"], body, "{key}");
        }
        // The second pass is after archival, where fresh draft work would
        // fail. The original results, including the rejection, must survive.
        if let Some(first) = &original {
            assert_eq!(&rows, first);
        } else {
            original = Some(rows);
        }
    }
}

pub(super) async fn run(suite: &PgPool) {
    let url = std::env::var("TEST_DATABASE_URL").expect("explicit isolated database");
    assert_eq!(std::env::var("DATABASE_URL").unwrap(), url);
    let socket = PathBuf::from(std::env::var_os("PGHOST").expect("explicit private socket"));
    let options: PgConnectOptions = url.parse().unwrap();
    assert!(socket.is_absolute());
    assert_eq!(options.get_socket(), Some(&socket));
    let p = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(2))
        .connect_with(options)
        .await
        .unwrap();
    let identity = "SELECT current_database()::text,current_schema()::text,pg_backend_pid()";
    let (db, schema, pid): (String, String, i32) =
        sqlx::query_as(identity).fetch_one(&p).await.unwrap();
    let (base_db, base_schema, _): (String, String, i32) =
        sqlx::query_as(identity).fetch_one(suite).await.unwrap();
    assert_eq!((db, schema), (base_db, base_schema));
    let result = tokio::time::timeout(Duration::from_secs(15), exercise(&p)).await;
    let final_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&p)
        .await
        .unwrap();
    p.close().await;
    result.expect("definition governance exhausted its one-connection budget");
    assert_eq!(pid, final_pid);
    println!("Definition governance: one connection, five writes, unique rejection and six original receipts replayed");
}
