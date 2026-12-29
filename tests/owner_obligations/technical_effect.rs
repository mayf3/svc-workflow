//! Technical proposal and acceptance cannot displace an unsettled effect.
use super::*;
use svc_workflow::store::postgres::decision_handoff as adh;

#[tokio::test]
async fn open_effect_keeps_both_writers_on_readback() {
    let p = pool().await;
    let (owner, _, _, managed, _, _, instance) =
        operation_fixture_with_cohort(&p, false, true).await;
    let (id, command, version): (Uuid, Uuid, i32) = sqlx::query_as(
        "SELECT c.assistance_case_id,c.request_command_id,w.workflow_state_version
         FROM workflow_assistance_cases c JOIN workflow_instances w USING (workflow_instance_id)
         WHERE c.workflow_instance_id=$1 AND c.node_visit_id=w.current_node_visit_id",
    )
    .bind(instance)
    .fetch_one(&p)
    .await
    .unwrap();
    let offer = |previous| {
        serde_json::from_value(json!({
        "expectedWorkflowStateVersion":version,"expectedDecisionRevision":previous,
        "classification":"TECHNICAL","evidenceRefs":[{"sourceType":"ci_log","id":"condition:1"}],
        "disposition":{"kind":"REPAIR","responsiblePrincipalId":owner,
        "sourceAuthorityRef":format!("case:{id}"),"originalOperationRef":command},"questionDraft":null
    })).unwrap()
    };
    let published = adh::put_decision_routing(&p, owner, id, offer(0))
        .await
        .unwrap();
    assert_eq!(published.decision_revision, 1);
    let effect = Uuid::new_v4();
    // Fault injection on the actual INTAKE slot. No success or business
    // receipt is inserted, and the original command is never invoked.
    let inserted=sqlx::query("INSERT INTO workflow_operation_effects
        (effect_id,case_id,managed_instance_id,definition_version_id,node_definition_id,slot_key,
         descriptor_key,descriptor_version,descriptor_hash,definition_graph_digest,
         first_authorizing_visit_id,actor_principal_id,business_intent_digest,concrete_request_digest,state)
        SELECT $1,m.case_id,w.workflow_instance_id,w.definition_version_id,n.node_id,
               n.metadata->'workflowOperation'->>'slotKey',d->>'key',(d->>'version')::int,d->>'hash',
               a.intake_graph_digest,v.node_visit_id,$2,$3,$3,'PREPARED'
          FROM workflow_owner_managed_instances m
          JOIN workflow_instances w USING (workflow_instance_id)
          JOIN workflow_node_visits v ON v.node_visit_id=w.current_node_visit_id
          JOIN workflow_node_definitions n ON n.node_id=v.node_id
          JOIN workflow_owner_policy_approvals a ON a.source_definition_version_id=m.policy_source_version_id
          CROSS JOIN LATERAL jsonb_array_elements(n.metadata->'workflowOperation'->'allowedOperations') d
         WHERE m.workflow_instance_id=$4 AND m.case_id=$5")
        .bind(effect).bind(owner).bind("a".repeat(64)).bind(managed).bind(id)
        .execute(&p).await.unwrap();
    assert_eq!(inserted.rows_affected(), 1);
    let request = Uuid::new_v4();
    let processing = Uuid::new_v4();
    for state in ["PREPARED", "STARTED", "UNKNOWN"] {
        if state == "STARTED" {
            sqlx::query(
                "INSERT INTO workflow_command_receipts
                (command_id,principal_id,idempotency_key,command_type,request_hash,receipt_status)
                VALUES($1,$2,$3,'CREATE_WORKFLOW_INSTANCE',$4,'PROCESSING')",
            )
            .bind(processing)
            .bind(owner)
            .bind(format!("owner-effect:{effect}"))
            .bind("b".repeat(64))
            .execute(&p)
            .await
            .unwrap();
        }
        if state != "PREPARED" {
            sqlx::query(
                "UPDATE workflow_operation_effects SET state=$1,command_id=$2 WHERE effect_id=$3",
            )
            .bind(state)
            .bind(processing)
            .bind(effect)
            .execute(&p)
            .await
            .unwrap();
        }
        let custody = adh::put_custody(
            &p,
            owner,
            id,
            1,
            request,
            serde_json::from_value(json!({"custodyState":"ACCEPTED"})).unwrap(),
        )
        .await
        .unwrap_err();
        let route = adh::put_decision_routing(&p, owner, id, offer(1))
            .await
            .unwrap_err();
        assert_eq!(
            (custody.code(), route.code()),
            ("custody_conflict", "custody_conflict")
        );
        let current = adh::get_decision_routing(&p, owner, id).await.unwrap();
        assert_eq!(current.decision_revision, 1);
        assert_eq!(current.custody_state, "PENDING_HANDOFF");
        let facts:(String,i64)=sqlx::query_as("SELECT state,(SELECT count(*) FROM workflow_decision_custody_commits WHERE assistance_case_id=$1)
           FROM workflow_operation_effects WHERE effect_id=$2 AND case_id=$1").bind(id).bind(effect).fetch_one(&p).await.unwrap();
        assert_eq!(facts, (state.to_string(), 0));
        println!("HANDOFF {state} guards retained case, effect and original key");
    }
}
