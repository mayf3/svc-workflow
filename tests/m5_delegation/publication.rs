use super::*;

pub(super) async fn verify(s: &FixtureState) {
    let (q, _) = s.projection(s.binding).await;
    let before = business(s).await;
    let mut writer = s.pool.begin().await.unwrap();
    sqlx::query("UPDATE workflow_m5_disclosures SET revoked_at=clock_timestamp(),version=version+1 WHERE binding_id=$1")
        .bind(s.binding).execute(&mut *writer).await.unwrap();
    // The writer has fenced this Domain but has not committed. Readers cannot
    // use the previous version even though it remains visible to other txs.
    let blocked = s
        .detail("snapshot-v1", s.binding, s.instance, &s.issuer)
        .send()
        .await
        .unwrap();
    assert!(!blocked.headers().contains_key("workflow-m5-snapshot"));
    let (status, body) = read(blocked).await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "unavailable");
    assert!(body.get("detail").is_none());
    s.post(DECISIONS, &s.recipient, &q, 503).await;
    writer.commit().await.unwrap();
    let mut fresh = q.clone();
    fresh["correlation_id"] = json!(Uuid::new_v4());
    let verdict = s.post(DECISIONS, &s.recipient, &fresh, 200).await;
    assert_eq!(verdict["verdict"], "denied");
    assert_eq!(verdict.as_object().unwrap().len(), 3);
    let revoked = s
        .detail("snapshot-v1", s.binding, s.instance, &s.issuer)
        .send()
        .await
        .unwrap();
    assert_eq!(revoked.status(), 403);
    assert!(!revoked.headers().contains_key("workflow-m5-snapshot"));

    let restored = s.disclosure(SUMMARY, 300).await;
    let (new_request, _) = s.projection(restored).await;
    assert_ne!(new_request["request_id"], q["request_id"]);
    assert!(
        new_request["binding"]["authority_epoch"].as_i64()
            > q["binding"]["authority_epoch"].as_i64()
    );
    assert_eq!(
        s.post(DECISIONS, &s.recipient, &new_request, 200).await["verdict"],
        "allowed"
    );
    fresh["correlation_id"] = json!(Uuid::new_v4());
    assert_eq!(
        s.post(DECISIONS, &s.recipient, &fresh, 200).await["verdict"],
        "denied"
    );
    assert_eq!(business(s).await, before);
}

pub(super) async fn reassign(s: &FixtureState) {
    use svc_workflow::{
        application::workflow_instance::execute_transition::execute_workflow_transition,
        domain::{ids::*, workflow_instance::commands::ExecuteWorkflowTransitionCommand},
    };
    let (q, _) = s.projection(s.binding).await;
    // A separate synthetic workflow with an independently authorized
    // transition from the creator's draft to the Owner's task.
    execute_workflow_transition(
        &s.pool,
        common::admitting_gate(),
        ExecuteWorkflowTransitionCommand {
            principal_id: PrincipalId::from_uuid(s.f.agent),
            idempotency_key: Uuid::new_v4().to_string(),
            command_schema_version: "v1".to_owned(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(s.instance),
            expected_workflow_state_version: 1,
            transition_definition_id: TransitionId::from_uuid(s.f.advance),
            submission_payload: Some(json!({})),
        },
    )
    .await
    .unwrap();
    let (visit,actor):(Uuid,Uuid)=sqlx::query_as(
        "SELECT i.current_node_visit_id,v.assignee_principal_id FROM workflow_instances i
         JOIN workflow_node_visits v ON i.current_node_visit_id=v.node_visit_id WHERE i.workflow_instance_id=$1")
        .bind(s.instance).fetch_one(&s.pool).await.unwrap();
    assert_ne!(visit, s.visit);
    assert_eq!(actor, s.f.owner);
    let after_handoff = business(s).await;
    assert_eq!(
        s.post(DECISIONS, &s.recipient, &q, 200).await["verdict"],
        "denied"
    );
    let restricted = s
        .detail("snapshot-v1", s.binding, s.instance, &s.issuer)
        .send()
        .await
        .unwrap();
    assert!(!restricted.headers().contains_key("workflow-m5-snapshot"));
    let (status, body) = read(restricted).await;
    assert_eq!(status, 200);
    assert_eq!(body["visibility"], "historical_participant");
    assert_eq!(business(s).await, after_handoff);
}
