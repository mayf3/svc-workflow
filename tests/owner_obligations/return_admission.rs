//! Test ordering against an actual approval writer in a per-test database.
use super::*;
use svc_workflow::application::definition_governance::DefinitionGovernanceError;

#[tokio::test]
async fn incompatible_return_precedes_approval_but_storage_fault_is_not_a_schema_error() {
    let p = pool().await;
    let (owner, _, pm, source, _, _) = policy_fixture(&p).await;
    let entry = Uuid::new_v4();
    let advance = Uuid::new_v4();
    let back = Uuid::new_v4();
    for (node, ordinal) in [("done", 2), ("task", 1)] {
        sqlx::query(
            "UPDATE workflow_node_definitions SET order_index=$3
                     WHERE definition_version_id=$1 AND node_key=$2",
        )
        .bind(source)
        .bind(node)
        .bind(ordinal)
        .execute(&p)
        .await
        .unwrap();
    }
    let task: Uuid = sqlx::query_scalar(
        "SELECT node_id FROM workflow_node_definitions
                                      WHERE definition_version_id=$1 AND node_key='task'",
    )
    .bind(source)
    .fetch_one(&p)
    .await
    .unwrap();
    sqlx::query("INSERT INTO workflow_node_definitions
          (node_id,definition_version_id,node_key,display_name,order_index,node_type,assignee_ref_type,fixed_principal_id)
          VALUES ($1,$2,'entry','Entry',0,'TASK','FIXED_PRINCIPAL',$3)")
        .bind(entry).bind(source).bind(owner).execute(&p).await.unwrap();
    sqlx::query("INSERT INTO workflow_transition_definitions
          (transition_id,definition_version_id,transition_key,display_name,source_node_id,target_node_id,transition_effect,submission_schema)
          VALUES ($1,$2,'forward','Forward',$3,$4,'ADVANCE',NULL), ($5,$2,'back','Back',$4,$3,'RETURN',$6)")
        .bind(advance).bind(source).bind(entry).bind(task).bind(back)
        .bind(json!({"type":"object","additionalProperties":false})).execute(&p).await.unwrap();
    sqlx::query(
        "UPDATE workflow_node_definitions SET primary_advance_transition_id=$1 WHERE node_id=$2",
    )
    .bind(advance)
    .bind(entry)
    .execute(&p)
    .await
    .unwrap();

    // A rolled-back approval can look identical to an approval never attempted.
    // Make the attempted insert fail distinguishably, then prove the fault fires
    // once the very same edge is fixed.
    sqlx::raw_sql(
        "CREATE FUNCTION trip_approval() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        BEGIN RAISE EXCEPTION 'isolated approval fault'; END $$;
        CREATE TRIGGER trip_approval BEFORE INSERT ON workflow_owner_policy_approvals
        FOR EACH ROW EXECUTE FUNCTION trip_approval()",
    )
    .execute(&p)
    .await
    .unwrap();
    // A domain owner alone cannot approve this policy. Neither an absent
    // nor a disabled policy actor may learn the new diagnostic.
    for (actor, idem) in [(None, "missing-actor"), (Some(pm), "disabled-actor")] {
        if actor.is_some() {
            sqlx::query("UPDATE principals SET enabled=FALSE WHERE principal_id=$1")
                .bind(pm)
                .execute(&p)
                .await
                .unwrap();
        }
        for _ in 0..2 {
            let denied = publish(&p, owner, source, actor, idem).await;
            assert!(
                matches!(denied, Err(DefinitionGovernanceError::DefinitionNotFound)),
                "{idem}: {denied:?}"
            );
        }
        let denied: (i32, Value, String, i64) = sqlx::query_as(
            "SELECT r.response_status,r.response_body,v.version_status::text,
            (SELECT count(*) FROM workflow_owner_policy_approvals WHERE source_definition_version_id=v.definition_version_id)
            FROM workflow_command_receipts r CROSS JOIN workflow_definition_versions v
            WHERE r.principal_id=$1 AND r.idempotency_key=$2 AND v.definition_version_id=$3")
            .bind(owner).bind(idem).bind(source).fetch_one(&p).await.unwrap();
        assert_eq!(
            denied,
            (
                404,
                json!({"error":"definition_not_found"}),
                "DRAFT".into(),
                0
            )
        );
    }
    sqlx::query("UPDATE principals SET enabled=TRUE WHERE principal_id=$1")
        .bind(pm)
        .execute(&p)
        .await
        .unwrap();
    // Re-enabling cannot turn a completed denial into a new evaluation.
    assert!(matches!(
        publish(&p, owner, source, Some(pm), "disabled-actor").await,
        Err(DefinitionGovernanceError::DefinitionNotFound)
    ));
    let result = publish(&p, owner, source, Some(pm), "bad-schema").await;
    assert!(
        matches!(
            result,
            Err(DefinitionGovernanceError::GraphValidationFailed(_))
        ),
        "{result:?}"
    );
    let (body, state, approvals): (Value, String, i64) = sqlx::query_as(
        "SELECT r.response_body,v.version_status::text,
            (SELECT count(*) FROM workflow_owner_policy_approvals WHERE source_definition_version_id=v.definition_version_id)
         FROM workflow_command_receipts r CROSS JOIN workflow_definition_versions v
         WHERE r.principal_id=$1 AND r.idempotency_key='bad-schema' AND r.response_status=422
           AND v.definition_version_id=$2",
    )
    .bind(owner)
    .bind(source)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!((state.as_str(), approvals), ("DRAFT", 0));
    assert_eq!(
        body["details"]["errors"][0]["code"],
        "INVALID_SUBMISSION_SCHEMA"
    );

    sqlx::query(
        "UPDATE workflow_transition_definitions SET submission_schema=$1 WHERE transition_id=$2",
    )
    .bind(json!({"type":"object"}))
    .bind(back)
    .execute(&p)
    .await
    .unwrap();
    let fault = publish(&p, owner, source, Some(pm), "approval-fault").await;
    assert!(
        matches!(fault, Err(DefinitionGovernanceError::StorageError(_))),
        "{fault:?}"
    );
    let after:(String,i64,i64)=sqlx::query_as("SELECT version_status::text,
        (SELECT count(*) FROM workflow_owner_policy_approvals WHERE source_definition_version_id=$1),
        (SELECT count(*) FROM workflow_command_receipts WHERE idempotency_key='approval-fault')
        FROM workflow_definition_versions WHERE definition_version_id=$1")
        .bind(source).fetch_one(&p).await.unwrap();
    assert_eq!(after, ("DRAFT".into(), 0, 0));

    sqlx::raw_sql("DROP TRIGGER trip_approval ON workflow_owner_policy_approvals; DROP FUNCTION trip_approval()")
        .execute(&p).await.unwrap();
    let published = publish(&p, owner, source, Some(pm), "approved")
        .await
        .unwrap();
    assert_eq!(
        publish(&p, owner, source, Some(pm), "approved")
            .await
            .unwrap(),
        published
    );
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_owner_policy_approvals
                                  WHERE source_definition_version_id=$1",
    )
    .bind(source)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(n, 1);
}
