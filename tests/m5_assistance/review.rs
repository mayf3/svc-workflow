//! Real Owner policy, INTAKE terminal, REVIEW slot and HTTP readback.
use super::*;
use svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::{
    reads, reconcile,
};

pub async fn run(p: &PgPool, m: &common::MockJwksServer, mode: &str) {
    let (owner, domain) = support::seed(p).await;
    let pm = support::actor(p).await;
    let (intake, it) = support::managed_version(p, domain, owner, "INTAKE").await;
    support::publish(p, owner, intake, None, "intake")
        .await
        .unwrap();
    let (review_version, rt) = support::managed_version(p, domain, owner, "REVIEW").await;
    let registry = svc_workflow::domain::definition::owner_obligation::registry();
    let op = registry
        .iter()
        .find(|r| r["descriptor"]["key"] == "workflow.assistance.escalate_to_human")
        .unwrap()["descriptor"]
        .clone();
    let metadata = json!({"workflowOperation":{"version":1,"slotKey":"owner-decision","allowedOperations":[op],"requiredForAdvance":true}});
    sqlx::query("UPDATE workflow_node_definitions SET metadata=$2 WHERE definition_version_id=$1 AND node_key='task'")
        .bind(review_version).bind(metadata).execute(p).await.unwrap();
    support::publish(p, owner, review_version, None, "review")
        .await
        .unwrap();
    let schema = json!({
        "type":"object","required":["ownerIntakeContext","ownerReviewContext"],
        "properties":{"ownerIntakeContext":{"type":"object"},"ownerReviewContext":{"type":"object"}},
        "x-workflow-owner-obligation-v1":{"version":1,"intakeDefinitionVersionId":intake,
        "intakeAcceptanceTransitionId":it,"reviewDefinitionVersionId":review_version,"reviewCompletionTransitionId":rt}
    });
    let (source, _) = support::version(p, domain, owner, schema).await;
    support::publish(p, owner, source, Some(pm), "source")
        .await
        .unwrap();
    let w = support::create(
        p,
        owner,
        domain,
        source,
        json!({"ownerIntakeContext":{},"ownerReviewContext":{}}),
    )
    .await
    .unwrap();
    adh::set_domain_cohort(p, domain, true, owner)
        .await
        .unwrap();
    let id = support::request(p, owner, w.workflow_instance_id, w.current_node_visit_id)
        .await
        .assistance_case_id;
    reconcile::reconcile_pending(p, pm, common::admitting_gate())
        .await
        .unwrap();
    let (child,advance):(Uuid,Uuid)=sqlx::query_as(
        "SELECT w.workflow_instance_id,n.primary_advance_transition_id FROM workflow_owner_managed_instances m
         JOIN workflow_instances w USING(workflow_instance_id)
         JOIN workflow_node_visits v ON v.node_visit_id=w.current_node_visit_id
         JOIN workflow_node_definitions n USING(node_id) WHERE m.kind='INTAKE' AND m.case_id=$1"
    ).bind(id).fetch_one(p).await.unwrap();
    support::transition(p, owner, child, 1, advance, None)
        .await
        .unwrap();
    let (qa,binding):(Uuid,Value)=sqlx::query_as(
        "SELECT v.assignee_principal_id,b.receipt FROM workflow_instances w
         JOIN workflow_node_visits v ON v.node_visit_id=w.current_node_visit_id
         JOIN workflow_governance_child_bindings b ON b.governance_child_instance_id=w.workflow_instance_id
         WHERE w.workflow_instance_id=$1"
    ).bind(child).fetch_one(p).await.unwrap();
    let acceptance = json!({"governanceAcceptance":{"bindingId":binding["bindingId"],
        "acceptanceContractDigest":binding["acceptanceContractDigest"],
        "sourceRequestPayloadDigest":binding["source"]["requestPayloadDigest"],"verdict":"NOT_ACCEPTED"}});
    support::transition(p, qa, child, 2, it, Some(acceptance))
        .await
        .unwrap();
    reconcile::reconcile_pending(p, pm, common::admitting_gate())
        .await
        .unwrap();
    let (review, intent): (Uuid, Uuid) = sqlx::query_as(
        "SELECT managed_instance_id,intent_id FROM workflow_owner_obligation_intents
         WHERE case_id=$1 AND kind='REVIEW' AND state='MATERIALIZED'",
    )
    .bind(id)
    .fetch_one(p)
    .await
    .unwrap();
    let current = reads::managed(p, owner, review, Some(pm)).await.unwrap();
    let visit: Uuid =
        serde_json::from_value(current["currentNode"]["nodeVisitId"].clone()).unwrap();
    let version: i32 = sqlx::query_scalar(
        "SELECT workflow_state_version FROM workflow_instances WHERE workflow_instance_id=$1",
    )
    .bind(w.workflow_instance_id)
    .fetch_one(p)
    .await
    .unwrap();
    let c = Case {
        owner,
        domain,
        id,
        version,
    };
    let (rev, hash) = c
        .route(
            p,
            "PERSONAL_DECISION",
            1,
            true,
            matches!(mode, "success" | "rollback"),
            None,
        )
        .await;
    let mut args = c.payload(rev, &hash);
    args["assistanceCaseId"] = json!(id);
    args["escalation"]["supportingPayload"]["intentCancelRef"] = json!(intent);
    let mut body = json!({"expectedWorkflowStateVersion":1,"expectedSourceWorkflowStateVersion":version,
        "operation":op,"arguments":args});
    let path=format!("/internal/v1/workflow-instances/{review}/node-visits/{visit}/operation-effects/owner-decision:execute");
    let app = http_support::app(p, m, pm).await;
    let before = c.snapshot(p).await;
    if mode == "unknown" {
        // Synthetic outcome-loss control, with no failure or invented command.
        let digest = svc_workflow::domain::definition::digest::compute_json_digest(
            &json!({"operation":op,"arguments":args}),
        )
        .unwrap();
        sqlx::query("INSERT INTO workflow_operation_effects
             (effect_id,case_id,managed_instance_id,definition_version_id,node_definition_id,slot_key,
              descriptor_key,descriptor_version,descriptor_hash,definition_graph_digest,
              first_authorizing_visit_id,actor_principal_id,business_intent_digest,concrete_request_digest,state)
             SELECT $1,$2,$3,$4,v.node_id,'owner-decision',$5,$6,$7,a.review_graph_digest,
                    v.node_visit_id,$8,$9,$9,'STARTED' FROM workflow_node_visits v
             JOIN workflow_owner_managed_instances m ON m.workflow_instance_id=v.workflow_instance_id
             JOIN workflow_owner_policy_approvals a ON a.source_definition_version_id=m.policy_source_version_id
             WHERE v.node_visit_id=$10")
            .bind(Uuid::new_v4()).bind(id).bind(review).bind(review_version).bind(op["key"].as_str().unwrap())
            .bind(op["version"].as_i64().unwrap() as i32).bind(op["hash"].as_str().unwrap())
            .bind(owner).bind(&digest).bind(visit).execute(p).await.unwrap();
        for state in ["STARTED", "UNKNOWN"] {
            if state == "UNKNOWN" {
                sqlx::query("UPDATE workflow_operation_effects SET state='UNKNOWN' WHERE managed_instance_id=$1")
                    .bind(review).execute(p).await.unwrap();
            }
            let (rc, error) =
                http_support::http(app.clone(), owner, m, "POST", &path, None, body.clone()).await;
            assert_eq!(rc, 503, "{state} {error}");
            assert_eq!(error["error"]["code"], "outcome_unknown");
        }
        assert_eq!(c.snapshot(p).await, before);
        return;
    }
    if mode == "rollback" {
        // Abort after the guarded Case change and Q insertion, before the
        // witness can persist. No Guard-A stop or outer effect may survive.
        sqlx::raw_sql(&format!(
            "CREATE FUNCTION test_effect_rollback() RETURNS trigger LANGUAGE plpgsql AS $$
                BEGIN RAISE EXCEPTION 'isolated final write rejection'; END $$;
             CREATE TRIGGER test_effect_rollback BEFORE INSERT ON workflow_m5_escalation_witnesses
                FOR EACH ROW WHEN (NEW.assistance_case_id='{id}') EXECUTE FUNCTION test_effect_rollback();"
        )).execute(p).await.unwrap();
        let identities="SELECT jsonb_build_object(
           'intents',(SELECT jsonb_agg(to_jsonb(i) ORDER BY intent_id) FROM workflow_owner_obligation_intents i WHERE i.case_id=$1),
           'effects',(SELECT count(*) FROM workflow_operation_effects WHERE case_id=$1),
           'receipts',(SELECT count(*) FROM workflow_command_receipts WHERE principal_id=$2),
           'outbox',(SELECT count(*) FROM workflow_outbox))";
        let original: Value = sqlx::query_scalar(identities)
            .bind(id)
            .bind(owner)
            .fetch_one(p)
            .await
            .unwrap();
        let (status, error) = http_support::http(app, owner, m, "POST", &path, None, body).await;
        assert_eq!(status, 503, "{error}");
        assert_eq!(error["error"]["code"], "service_unavailable");
        assert_eq!(c.snapshot(p).await, before);
        let after: Value = sqlx::query_scalar(identities)
            .bind(id)
            .bind(owner)
            .fetch_one(p)
            .await
            .unwrap();
        assert_eq!(original, after);
        return;
    }
    let (status, first) =
        http_support::http(app.clone(), owner, m, "POST", &path, None, body.clone()).await;
    let after = c.snapshot(p).await;
    let (repeat, second) =
        http_support::http(app.clone(), owner, m, "POST", &path, None, body.clone()).await;
    if mode == "success" {
        assert_eq!((status, repeat), (200, 200), "{first} {second}");
        assert_eq!(first["state"], "SUCCEEDED");
        assert_eq!(first["effectId"], second["effectId"]);
        assert_eq!(first["resultDigest"], second["resultDigest"]);
        assert_eq!(second["replayed"], true);
        assert_eq!(after["witnesses"], 1);
        assert_eq!(after["questions"], 1);
        assert_eq!(after["events"], 1);
    } else {
        assert_eq!((status, repeat), (422, 409), "{first} {second}");
        assert_eq!(
            first,
            json!({"error":{"code":"decision_routing_guard_failed","message":"Owner obligation request refused"}})
        );
        assert_eq!(second["error"]["code"], "operation_rejected_zero_facts");
        let reason: String = sqlx::query_scalar(
            "SELECT stop_code FROM workflow_owner_obligation_intents WHERE intent_id=$1",
        )
        .bind(intent)
        .fetch_one(p)
        .await
        .unwrap();
        assert_eq!(reason, "OPERATION_REJECTED_ZERO_FACTS");
        assert_eq!(after, before);
    }
    let (effect, state, receipt): (Uuid, String, i32) = sqlx::query_as(
        "SELECT e.effect_id,e.state,r.response_status FROM workflow_operation_effects e
         JOIN workflow_command_receipts r USING(command_id) WHERE e.managed_instance_id=$1",
    )
    .bind(review)
    .fetch_one(p)
    .await
    .unwrap();
    assert_eq!(receipt, i32::from(status));
    let (read, projection) = http_support::http(
        app.clone(),
        owner,
        m,
        "GET",
        &format!("/internal/v1/workflow-instances/{review}/operation-effects/{effect}"),
        None,
        Value::Null,
    )
    .await;
    assert_eq!(read, 200, "{projection}");
    assert_eq!(
        state,
        if mode == "success" {
            "SUCCEEDED"
        } else {
            "REJECTED_ZERO_FACTS"
        }
    );
    assert_eq!(projection["state"], state, "{projection}");
    body["arguments"]["escalation"]["message"] = json!("changed");
    let (changed, error) = http_support::http(app, owner, m, "POST", &path, None, body).await;
    assert_eq!(changed, 409);
    assert_eq!(error["error"]["code"], "idempotency_conflict");
    assert_eq!(c.snapshot(p).await, after);
}
