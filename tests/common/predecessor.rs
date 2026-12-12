//! Restore the exact synthetic rows emitted by a pinned predecessor.
//! The fixture supplies values only. Table names and their order are fixed.
use serde_json::{json, Value};
use sqlx::PgPool;

pub async fn restore(p: &PgPool, bytes: &[u8]) -> Value {
    let fixture: Value = serde_json::from_slice(bytes).unwrap();
    let mut tx = p.begin().await.unwrap();
    sqlx::query("SET CONSTRAINTS ALL DEFERRED")
        .execute(&mut *tx)
        .await
        .unwrap();
    let tables = [
        "principals",
        "domains",
        "domain_role_bindings",
        "workflow_command_receipts",
        "workflow_definitions",
        "workflow_definition_versions",
        "workflow_node_definitions",
        "workflow_transition_definitions",
        "workflow_instances",
        "workflow_context_revisions",
        "workflow_node_visits",
        "workflow_events",
        "workflow_forum_bindings",
        "workflow_activations",
        "workflow_outbox",
        "workflow_security_audits",
    ];
    assert_eq!(fixture.as_object().unwrap().len(), tables.len());
    for table in tables {
        let mut rows = fixture[table].clone();
        // Follow the predecessor's real order. Once published, the graph
        // rejects inserts. Restore the draft, nodes and edges, then publish.
        if table == "workflow_definition_versions" {
            for row in rows.as_array_mut().unwrap() {
                row["version_status"] = json!("DRAFT");
                for field in [
                    "definition_digest",
                    "published_at",
                    "published_by_principal_id",
                ] {
                    row[field] = Value::Null;
                }
            }
        }
        let inserted = sqlx::query(&format!(
            "INSERT INTO {table} SELECT * FROM jsonb_populate_recordset(NULL::{table}, $1)"
        ))
        .bind(&rows)
        .execute(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            inserted.rows_affected() as usize,
            fixture[table].as_array().unwrap().len()
        );
        if table == "workflow_transition_definitions" {
            let changed = sqlx::query(
                "UPDATE workflow_definition_versions v
                 SET version_status=f.version_status, published_at=f.published_at,
                 published_by_principal_id=f.published_by_principal_id,
                 definition_digest=f.definition_digest, updated_at=f.updated_at
                 FROM jsonb_populate_recordset(NULL::workflow_definition_versions,$1) f
                 WHERE f.definition_version_id=v.definition_version_id",
            )
            .bind(&fixture["workflow_definition_versions"])
            .execute(&mut *tx)
            .await
            .unwrap();
            assert_eq!(changed.rows_affected(), 1);
        }
    }
    tx.commit().await.unwrap();

    // Compare all 16 tables as multisets after the real constraints fired.
    for table in tables {
        let matches: bool = sqlx::query_scalar(&format!(
            "WITH stored AS (SELECT to_jsonb(t) AS item FROM {table} t),
                  input AS (SELECT value AS item FROM jsonb_array_elements($1))
             SELECT NOT EXISTS(
                 (TABLE stored EXCEPT ALL TABLE input)
                  UNION ALL
                 (TABLE input EXCEPT ALL TABLE stored))"
        ))
        .bind(&fixture[table])
        .fetch_one(p)
        .await
        .unwrap();
        assert!(matches, "predecessor mismatch for {table}");
    }
    fixture
}
