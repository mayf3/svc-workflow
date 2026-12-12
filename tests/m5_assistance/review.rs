//! Real Owner policy, INTAKE terminal, REVIEW slot and HTTP readback.
use super::*;
use svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::{
    reads, reconcile,
};

pub async fn run(p: &PgPool, m: &common::MockJwksServer, mode: &str) {
    // Each operation gets its own materialized REVIEW. Changing classification
    // in a claimed slot would exercise idempotency instead of the actual guard.
    let cases: &[&str] = match mode {
        "denied" => &[
            "TECHNICAL",
            "EFFECT_UNKNOWN",
            "THIRD_PARTY_WAIT",
            "EXISTING_DECISION",
            "UNCLASSIFIED",
            "no-proof",
            "empty",
            "inactive",
            "revised",
            "wrong-digest",
            "designation-aba",
            "lost-denial",
        ],
        "success" => &["success", "lost-success"],
        "unknown" => &["not-owned", "pending"],
        "rollback" => &["rollback"],
        _ => panic!("unrecognized REVIEW scenario {mode}"),
    };
    for case in cases {
        scenario(p, m, case).await;
        println!("REVIEW {case} PASS");
    }
}

const KIND: &str = "ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN";
const SLOT: &str = "owner-decision";

fn sha(value: Value) -> String {
    jcs_canonicalize::sha256_jcs_hex(&value).unwrap()
}

fn refused(code: &str) -> Value {
    json!({"error":{"code":code,"message":"Owner obligation request refused"}})
}

struct Review<'a> {
    p: &'a PgPool,
    m: &'a common::MockJwksServer,
    app: axum::Router,
    case: &'a Case,
    instance: Uuid,
    visit: Uuid,
    path: String,
    body: Value,
}

impl Review<'_> {
    fn business(&self) -> String {
        sha(json!({"operation":self.body["operation"],"arguments":self.body["arguments"]}))
    }

    fn concrete(&self, body: &Value) -> String {
        sha(
            json!({"managedInstanceId":self.instance,"nodeVisitId":self.visit,"slotKey":SLOT,"body":body}),
        )
    }

    fn command_hash(&self) -> String {
        let mut args = self.body["arguments"].clone();
        let id = args
            .as_object_mut()
            .unwrap()
            .remove("assistanceCaseId")
            .unwrap();
        assert_eq!(id, json!(self.case.id));
        sha(json!({"commandSchemaVersion":"v1","commandType":KIND,
            "routeParameters":{"assistanceCaseId":id},
            "requestBody":{"principalId":self.case.owner,"body":args}}))
    }

    async fn post(&self, actor: Uuid, body: Value) -> (u16, Value) {
        http_support::http(
            self.app.clone(),
            actor,
            self.m,
            "POST",
            &self.path,
            None,
            body,
        )
        .await
    }

    async fn get(&self, actor: Uuid, suffix: &str) -> (u16, Value) {
        let url = format!("/internal/v1/workflow-instances/{}/{suffix}", self.instance);
        http_support::http(
            self.app.clone(),
            actor,
            self.m,
            "GET",
            &url,
            None,
            Value::Null,
        )
        .await
    }

    // The reader knows the managed instance only. No SQL lookup, receipt,
    // execute response or caller-selected effect identity is used to recover.
    async fn recover(&self, actor: Uuid) -> (Value, Value) {
        let (status, managed) = self.get(actor, "owner-obligation").await;
        assert_eq!(status, 200, "{managed}");
        assert_eq!(managed["caseId"], json!(self.case.id));
        assert_eq!(managed["currentNode"]["nodeVisitId"], json!(self.visit));
        let op = &managed["currentNode"]["operation"];
        assert_eq!(op["slotKey"], SLOT);
        let effect = op["effect"]["effectId"]
            .as_str()
            .expect("discover original effect");
        let (status, projection) = self
            .get(actor, &format!("operation-effects/{effect}"))
            .await;
        assert_eq!(status, 200, "{projection}");
        assert_eq!(projection, op["effect"]);
        assert_eq!(projection["requestDigest"], self.concrete(&self.body));
        (managed, projection)
    }

    // Compare the whole original row pair on every recovery/replay. Also
    // catch an extra claim under a new identity or an orphan command.
    async fn facts(&self) -> Value {
        sqlx::query_scalar(
            "SELECT jsonb_build_object(
               'effect',(SELECT to_jsonb(e) FROM workflow_operation_effects e WHERE e.case_id=$1),
               'receipt',(SELECT to_jsonb(r) FROM workflow_command_receipts r
                 WHERE r.principal_id=$2 AND r.idempotency_key LIKE 'owner-effect:%'),
               'intent',(SELECT to_jsonb(i) FROM workflow_owner_obligation_intents i
                 WHERE i.case_id=$1 AND i.kind='REVIEW'),
               'outbox',(SELECT count(*) FROM workflow_outbox))",
        )
        .bind(self.case.id)
        .bind(self.case.owner)
        .fetch_one(self.p)
        .await
        .unwrap()
    }

    async fn conflicts(&self) {
        let mut changed = self.body.clone();
        changed["arguments"]["escalation"]["message"] = json!("changed");
        let mut revision = self.body.clone();
        revision["arguments"]["escalation"]["supportingPayload"]["decisionRouting"]
            ["decisionRevision"] = json!(99);
        for args in [changed, revision] {
            assert_eq!(
                self.post(self.case.owner, args).await,
                (409, refused("idempotency_conflict"))
            );
        }
    }
}

async fn scenario(p: &PgPool, m: &common::MockJwksServer, mode: &str) {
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
    let success = matches!(mode, "success" | "lost-success");
    let class = match mode {
        "TECHNICAL" | "EFFECT_UNKNOWN" | "THIRD_PARTY_WAIT" | "EXISTING_DECISION"
        | "UNCLASSIFIED" => mode,
        _ => "PERSONAL_DECISION",
    };
    let (rev, mut hash) = c
        .route(
            p,
            class,
            usize::from(mode != "empty"),
            mode != "inactive",
            !matches!(mode, "no-proof" | "lost-denial"),
            None,
        )
        .await;
    assert_eq!(rev, 1);
    let approved_digest = hash.clone();
    let (stored, human): (String, Option<Uuid>) = sqlx::query_as(
        "SELECT classification::text,(question_draft->>'recipientDesignationRef')::uuid
         FROM workflow_decision_routings WHERE assistance_case_id=$1 AND decision_revision=$2",
    )
    .bind(id)
    .bind(rev)
    .fetch_one(p)
    .await
    .unwrap();
    assert_eq!(stored, class);
    match mode {
        "wrong-digest" => hash = "0".repeat(64),
        "designation-aba" => {
            for enabled in [false, true] {
                adh::set_human_designation(p, domain, human.unwrap(), enabled, owner)
                    .await
                    .unwrap();
            }
        }
        "revised" => {
            let replacement:Value=sqlx::query_scalar(
                "SELECT jsonb_build_object('expectedWorkflowStateVersion',$2::int,
                  'expectedDecisionRevision',decision_revision,'classification',classification,
                  'questionDraft',question_draft,'disposition',disposition,'evidenceRefs',evidence_refs)
                 FROM workflow_decision_routings WHERE assistance_case_id=$1"
            ).bind(id).bind(version).fetch_one(p).await.unwrap();
            let next = adh::put_decision_routing(
                p,
                owner,
                id,
                serde_json::from_value(replacement).unwrap(),
            )
            .await
            .unwrap();
            assert_eq!(next.decision_revision, rev + 1);
            assert_eq!(next.question_draft_digest.as_deref(), Some(hash.as_str()));
            source::attest(p, id, "acceptance", "release", None).await;
        }
        _ => {}
    }
    let mut args = c.payload(rev, &hash);
    args["assistanceCaseId"] = json!(id);
    args["escalation"]["supportingPayload"]["intentCancelRef"] = json!(intent);
    let body = json!({"expectedWorkflowStateVersion":1,"expectedSourceWorkflowStateVersion":version,
        "operation":op,"arguments":args});
    let path=format!("/internal/v1/workflow-instances/{review}/node-visits/{visit}/operation-effects/owner-decision:execute");
    let app = http_support::app(p, m, pm).await;
    let r = Review {
        p,
        m,
        app: app.clone(),
        case: &c,
        instance: review,
        visit,
        path: path.clone(),
        body: body.clone(),
    };
    let before = c.snapshot(p).await;
    if mode == "success" {
        boundaries::stop_under_publication(p, domain, intent).await;
        writer_order::backoff(p, domain, intent).await;
        let mut ordinary = c.payload(rev, &hash);
        ordinary["intentCancelRef"] = json!(intent);
        let (rc, refusal) = c.execute(p, m, owner, "ordinary-review", ordinary).await;
        assert_eq!(rc, 409, "ordinary owner must not consume REVIEW: {refusal}");
        assert_eq!(refusal["error"]["code"], "governed_operation_required");
        assert_eq!(c.snapshot(p).await, before);
    }
    if mode == "not-owned" {
        // The server chooses the new effect UUID; only the isolated DB can
        // occupy its exact service key between PREPARED and acquisition.
        let original = r.facts().await;
        sqlx::raw_sql(&format!(
            "CREATE SEQUENCE test_m5_acquired;
             CREATE FUNCTION test_m5_processing() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 INSERT INTO workflow_command_receipts
                     (command_id,principal_id,idempotency_key,command_type,request_hash,receipt_status)
                 VALUES (gen_random_uuid(),NEW.actor_principal_id,'owner-effect:'||NEW.effect_id,
                         '{KIND}','{}','PROCESSING');
                 PERFORM nextval('test_m5_acquired');
                 RETURN NEW;
             END $$;
             CREATE TRIGGER test_m5_processing AFTER INSERT ON workflow_operation_effects
               FOR EACH ROW WHEN (NEW.case_id='{id}' AND NEW.state='PREPARED')
               EXECUTE FUNCTION test_m5_processing();",r.command_hash()
        )).execute(p).await.unwrap();
        let outcome = r.post(owner, body).await;
        // A sequence survives transaction rollback and proves fixture entry.
        let called: bool = sqlx::query_scalar("SELECT is_called FROM test_m5_acquired")
            .fetch_one(p)
            .await
            .unwrap();
        sqlx::raw_sql(
            "DROP TRIGGER test_m5_processing ON workflow_operation_effects;
                       DROP FUNCTION test_m5_processing(); DROP SEQUENCE test_m5_acquired;",
        )
        .execute(p)
        .await
        .unwrap();
        assert!(called);
        assert_eq!(outcome, (503, refused("outcome_unknown")));
        let (code, read) = r.get(owner, "owner-obligation").await;
        assert_eq!(code, 200);
        assert_eq!(
            read["currentNode"]["operation"]["effect"],
            json!({"state":"NOT_STARTED"})
        );
        assert_eq!(r.facts().await, original);
        assert_eq!(c.snapshot(p).await, before);
        return;
    }
    if mode == "pending" {
        // Simulate each lost-outcome phase. STARTED and UNKNOWN retain the
        // original processing command; neither phase invents a failure.
        let effect = Uuid::new_v4();
        let command = Uuid::new_v4();
        sqlx::query("INSERT INTO workflow_operation_effects
             (effect_id,case_id,managed_instance_id,definition_version_id,node_definition_id,slot_key,
              descriptor_key,descriptor_version,descriptor_hash,definition_graph_digest,
              first_authorizing_visit_id,actor_principal_id,business_intent_digest,concrete_request_digest,state)
             SELECT $1,$2,$3,$4,v.node_id,'owner-decision',$5,$6,$7,a.review_graph_digest,
                    v.node_visit_id,$8,$9,$10,'PREPARED' FROM workflow_node_visits v
             JOIN workflow_owner_managed_instances m ON m.workflow_instance_id=v.workflow_instance_id
             JOIN workflow_owner_policy_approvals a ON a.source_definition_version_id=m.policy_source_version_id
             WHERE v.node_visit_id=$11")
            .bind(effect).bind(id).bind(review).bind(review_version).bind(op["key"].as_str().unwrap())
            .bind(op["version"].as_i64().unwrap() as i32).bind(op["hash"].as_str().unwrap())
            .bind(owner).bind(r.business()).bind(r.concrete(&body)).bind(visit).execute(p).await.unwrap();
        for state in ["PREPARED", "STARTED", "UNKNOWN"] {
            if state == "STARTED" {
                sqlx::query("INSERT INTO workflow_command_receipts
                        (command_id,principal_id,idempotency_key,command_type,request_hash,receipt_status)
                        VALUES ($1,$2,$3,$4,$5,'PROCESSING')")
                    .bind(command).bind(owner).bind(format!("owner-effect:{effect}"))
                    .bind(KIND).bind(r.command_hash()).execute(p).await.unwrap();
            }
            let mut expected =
                json!({"state":state,"effectId":effect,"requestDigest":r.concrete(&body)});
            if state != "PREPARED" {
                sqlx::query("UPDATE workflow_operation_effects SET state=$2,command_id=$3 WHERE effect_id=$1")
                    .bind(effect).bind(state).bind(command).execute(p).await.unwrap();
                expected["commandId"] = json!(command);
            }
            let original = r.facts().await;
            assert_eq!(
                r.post(owner, body.clone()).await,
                (503, refused("outcome_unknown")),
                "{state}"
            );
            let (managed, read) = r.recover(owner).await;
            assert_eq!(read, expected);
            assert_eq!(managed["state"], "ACTIVE");
            r.conflicts().await;
            assert_eq!(r.facts().await, original);
            assert_eq!(c.snapshot(p).await, before);
        }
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
    let first = if matches!(mode, "lost-success" | "lost-denial") {
        // Simulate loss after dispatch: drop the entire response, including
        // status and headers. Recovery uses neither SQL nor a second execution.
        let token = common::v1_token(
            owner,
            "workflow.execute workflow.read",
            "gcr-http",
            300,
            &m.key_pair,
        );
        let request = Request::post(path.as_str())
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        drop(app.oneshot(request).await.unwrap());
        None
    } else {
        Some(r.post(owner, body.clone()).await)
    };
    let original = r.facts().await;
    let after = c.snapshot(p).await;
    let (managed, projection) = r.recover(owner).await;
    assert_eq!(r.facts().await, original, "GET must be observational");
    assert_eq!(c.snapshot(p).await, after);
    let e = &original["effect"];
    let receipt = &original["receipt"];
    let command: Uuid = serde_json::from_value(projection["commandId"].clone()).unwrap();
    let effect: Uuid = serde_json::from_value(projection["effectId"].clone()).unwrap();
    let effect_path = format!("operation-effects/{effect}");
    assert_eq!(e["effect_id"], json!(effect));
    assert_eq!(e["case_id"], json!(id));
    assert_eq!(e["managed_instance_id"], json!(review));
    assert_eq!(e["definition_version_id"], json!(review_version));
    assert_eq!(
        e["node_definition_id"],
        current["currentNode"]["nodeDefinitionId"]
    );
    assert_eq!(e["first_authorizing_visit_id"], json!(visit));
    assert_eq!(e["slot_key"], SLOT);
    assert_eq!(e["logical_occurrence"], 1);
    assert_eq!(e["actor_principal_id"], json!(owner));
    assert_eq!(e["business_intent_digest"], r.business());
    assert_eq!(e["concrete_request_digest"], r.concrete(&body));
    assert_eq!(e["command_id"], json!(command));
    assert_eq!(receipt["command_id"], json!(command));
    assert_eq!(receipt["command_type"], KIND);
    assert_eq!(receipt["principal_id"], json!(owner));
    assert_eq!(receipt["idempotency_key"], format!("owner-effect:{effect}"));
    assert_eq!(receipt["request_hash"], r.command_hash());
    assert_eq!(receipt["receipt_status"], "COMPLETED");
    assert_eq!(
        receipt["response_digest"],
        sha(receipt["response_body"].clone())
    );
    let mut expected_get = json!({"effectId":effect,"state":e["state"],"commandId":command,
        "requestDigest":r.concrete(&body)});
    let replay = if success {
        assert_eq!(e["state"], "SUCCEEDED");
        assert!(e["failure"].is_null());
        assert_eq!(e["result"], receipt["response_body"]);
        assert_eq!(e["result_digest"], receipt["response_digest"]);
        assert_eq!(receipt["response_status"], 200);
        let result = &e["result"];
        assert_eq!(result["assistanceCaseId"], json!(id));
        assert_eq!(result["workflowInstanceId"], json!(w.workflow_instance_id));
        assert_eq!(result["nodeVisitId"], json!(w.current_node_visit_id));
        assert_eq!(result["workflowStateVersion"], version + 1);
        assert_eq!(result["eventSequence"], version + 1);
        assert_eq!(result["status"], "HUMAN_REQUIRED");
        expected_get["result"] = result.clone();
        expected_get["resultDigest"] = e["result_digest"].clone();
        let mut reply = json!({"effectId":effect,"state":"SUCCEEDED","commandId":command,
            "result":result,"resultDigest":e["result_digest"],"replayed":false});
        if let Some(answer) = first {
            assert_eq!(answer, (200, reply.clone()));
        }
        assert_eq!(after["case_status"], "HUMAN_REQUIRED");
        assert_eq!(after["command"], json!(command));
        assert_eq!(after["version"], version + 1);
        for key in ["witnesses", "questions", "events", "linked_deadlines"] {
            assert_eq!(after[key], 1, "{key}");
        }
        let witness:Value=sqlx::query_scalar(
            "SELECT to_jsonb(w) FROM workflow_m5_escalation_witnesses w WHERE assistance_case_id=$1"
        ).bind(id).fetch_one(p).await.unwrap();
        assert_eq!(witness["command_id"], json!(command));
        assert_eq!(witness["request_hash"], r.command_hash());
        assert_eq!(witness["decision_revision"], rev);
        assert_eq!(witness["question_draft_digest"], hash);
        reply["replayed"] = json!(true);
        (200, reply)
    } else {
        if let Some(answer) = first {
            assert_eq!(
                answer,
                (422, refused("decision_routing_guard_failed")),
                "{mode}"
            );
        }
        assert_eq!(e["state"], "REJECTED_ZERO_FACTS");
        assert!(e["result"].is_null() && e["result_digest"].is_null());
        assert_eq!(e["last_outcome_code"], "decision_routing_guard_failed");
        let failure = json!({"error":"decision_routing_guard_failed"});
        assert_eq!(receipt["response_status"], 422);
        assert_eq!(receipt["response_body"], failure);
        assert_eq!(e["failure"], failure);
        expected_get["failure"] = failure;
        assert_eq!(managed["state"], "STOPPED");
        assert_eq!(managed["stop"]["code"], "OPERATION_REJECTED_ZERO_FACTS");
        assert_eq!(managed["stop"]["effectId"], json!(effect));
        assert_eq!(managed["stop"]["responsibilityId"], json!(intent));
        assert_eq!(original["intent"]["last_command_id"], json!(command));
        let stops: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM workflow_owner_obligation_intents
              WHERE case_id=$1 AND kind='STOP' AND managed_instance_id=$2 AND last_command_id=$3
                AND state='STOPPED' AND stop_code='OPERATION_REJECTED_ZERO_FACTS'",
        )
        .bind(id)
        .bind(review)
        .bind(command)
        .fetch_one(p)
        .await
        .unwrap();
        assert_eq!(stops, 1);
        assert_eq!(after, before);
        (409, refused("operation_rejected_zero_facts"))
    };
    assert_eq!(projection, expected_get);
    // Explicit contract probes after independent recovery. Changing the CAS
    // during a probe must not replace the original concrete request hash.
    let mut new_cas = body.clone();
    new_cas["expectedWorkflowStateVersion"] = json!(2);
    new_cas["expectedSourceWorkflowStateVersion"] = json!(version + 1);
    assert_ne!(r.concrete(&body), r.concrete(&new_cas));
    for input in [body.clone(), new_cas] {
        assert_eq!(r.post(owner, input).await, replay);
    }
    r.conflicts().await;
    assert_eq!(r.post(owner, body.clone()).await, replay);
    assert_eq!(r.facts().await, original);
    assert_eq!(r.recover(owner).await.1, projection);
    assert_eq!(c.snapshot(p).await, after);
    if mode == "wrong-digest" {
        // Even with the right digest, a new ordinary key must not retry the
        // rejected managed escalation after its original REVIEW has stopped.
        let ordinary = c.payload(rev, &approved_digest);
        let (status, refusal) = c
            .execute(p, m, owner, "after-stopped-review", ordinary)
            .await;
        assert_eq!(
            status, 409,
            "stopped REVIEW must retain its original effect"
        );
        assert_eq!(refusal["error"]["code"], "governed_operation_required");
        assert_eq!(c.snapshot(p).await, after);
        assert_eq!(r.facts().await, original);
        let (rc, detail) = http_support::http(
            r.app.clone(),
            owner,
            m,
            "GET",
            &format!("/internal/v1/workflow-instances/{}", w.workflow_instance_id),
            None,
            Value::Null,
        )
        .await;
        assert_eq!(rc, 200);
        let actions = detail["detail"]["authorized_actions"].as_array().unwrap();
        assert!(!actions
            .iter()
            .any(|a| a["operation"] == "escalate_assistance"));
    }
    if mode == "no-proof" {
        let next = replace_owner(p, domain).await;
        assert_eq!(r.recover(next).await.1, projection);
        for actor in [owner, next] {
            assert_eq!(
                r.post(actor, body.clone()).await,
                (403, refused("not_domain_owner"))
            );
        }
    }
    if success {
        let state = reads::managed(p, owner, review, Some(pm)).await.unwrap();
        assert_eq!(state["state"], "ACTIVE");
        for version in [1, 2] {
            let (actor, step): (Uuid,Uuid) = sqlx::query_as(
                "SELECT v.assignee_principal_id,n.primary_advance_transition_id
                 FROM workflow_instances w JOIN workflow_node_visits v ON v.node_visit_id=w.current_node_visit_id
                 JOIN workflow_node_definitions n USING(node_id) WHERE w.workflow_instance_id=$1")
                .bind(review).fetch_one(p).await.unwrap();
            let completion = (version == 2).then(|| json!({"reviewOutcome":"HUMAN_REQUIRED"}));
            support::transition(p, actor, review, version, step, completion)
                .await
                .unwrap();
            if version == 1 {
                // QA is a distinct assignee. The authorization check has
                // precedence over the now-stale visit, even for the Owner.
                assert_eq!(
                    r.post(owner, body.clone()).await,
                    (403, refused("not_domain_owner"))
                );
                assert_eq!(r.get(owner, &effect_path).await, (200, projection.clone()));
            }
        }
        assert_eq!(
            reads::managed(p, owner, review, Some(pm)).await.unwrap()["state"],
            "COMPLETED"
        );
        assert_eq!(c.snapshot(p).await, after);
    }
    if matches!(mode, "lost-success" | "lost-denial") {
        let disabled =
            sqlx::query("UPDATE principals SET enabled=false WHERE principal_id=$1 AND enabled")
                .bind(owner)
                .execute(p)
                .await
                .unwrap();
        assert_eq!(disabled.rows_affected(), 1);
        let hidden = (404, refused("workflow_instance_not_found_or_not_visible"));
        assert_eq!(r.get(owner, "owner-obligation").await, hidden);
        assert_eq!(r.get(owner, &effect_path).await, hidden);
        assert_eq!(r.post(owner, body).await, hidden);
    }
    let final_facts = r.facts().await;
    assert_eq!(final_facts["effect"], original["effect"]);
    assert_eq!(final_facts["receipt"], original["receipt"]);
    assert_eq!(c.snapshot(p).await, after);
}

async fn replace_owner(p: &PgPool, domain: Uuid) -> Uuid {
    use svc_workflow::domain::{
        ids::{DomainId, PrincipalId},
        provisioning::ReplaceOwnerCommand,
    };
    let coordinator = support::actor(p).await;
    let next = support::actor(p).await;
    sqlx::query(
        "INSERT INTO global_role_bindings(binding_id,principal_id,role_key)
                 VALUES ($1,$2,'GLOBAL_WORKFLOW_COORDINATOR')",
    )
    .bind(Uuid::new_v4())
    .bind(coordinator)
    .execute(p)
    .await
    .unwrap();
    svc_workflow::application::provisioning::replace_owner(
        p,
        &ReplaceOwnerCommand {
            domain_id: DomainId::from_uuid(domain),
            new_owner_id: PrincipalId::from_uuid(next),
        },
        "review-transfer",
        "test",
        &PrincipalId::from_uuid(coordinator),
    )
    .await
    .unwrap();
    next
}
