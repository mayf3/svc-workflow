use super::*;
use std::collections::{BTreeMap, BTreeSet};

struct Run<'a> {
    svc: &'a Service,
    id: Uuid,
    forward: Uuid,
    back: Uuid,
}

impl<'a> Run<'a> {
    async fn start(svc: &'a Service, draft: &Draft, name: &str, schema: Value) -> Self {
        let (_, edges) = svc.repository().get_complete_graph(draft.id).await.unwrap();
        let by_key: BTreeMap<_, _> = edges
            .iter()
            .map(|t| (t.transition_key.as_str(), t))
            .collect();
        assert_eq!(by_key.len(), 4);
        assert_eq!(
            by_key["stop"].transition_effect,
            TransitionEffect::Terminate
        );
        assert_eq!(by_key["stop"].submission_schema, Some(original()));
        let original = smv3_graph_with_schemas(draft.id);
        for (idx, k) in ["advance_1", "advance_2"].iter().enumerate() {
            assert_eq!(
                by_key[k].submission_schema.as_ref().unwrap(),
                &original["transitions"][idx]["submission_schema"]
            );
        }
        assert_eq!(
            by_key[name]
                .submission_schema
                .as_ref()
                .unwrap_or(&Value::Null),
            &schema
        );
        let inst = create_workflow_instance(
            &svc.pool,
            AdmissionGate::disabled(),
            make_create_command(svc.owner, svc.domain, draft.id),
        )
        .await
        .unwrap();
        let run = Self {
            svc,
            id: inst.workflow_instance_id,
            forward: by_key["advance_1"].transition_id.into_uuid(),
            back: by_key[name].transition_id.into_uuid(),
        };
        let bound: Uuid = sqlx::query_scalar(
            "SELECT definition_version_id FROM workflow_instances
            WHERE workflow_instance_id=$1",
        )
        .bind(run.id)
        .fetch_one(&svc.pool)
        .await
        .unwrap();
        assert_eq!(bound, draft.id);
        run
    }

    async fn position(&self) -> (Uuid, i32) {
        sqlx::query_as(
            "SELECT current_node_visit_id,workflow_state_version
            FROM workflow_instances WHERE workflow_instance_id=$1",
        )
        .bind(self.id)
        .fetch_one(&self.svc.pool)
        .await
        .unwrap()
    }

    async fn context(&self) -> (Uuid, Value, i64) {
        sqlx::query_as(
            "SELECT c.context_revision_id,c.payload,
                (SELECT count(*) FROM workflow_context_revisions r WHERE r.workflow_instance_id=i.workflow_instance_id)
             FROM workflow_instances i
             JOIN workflow_context_revisions c ON c.context_revision_id=i.current_context_revision_id
                  AND c.workflow_instance_id=i.workflow_instance_id
             WHERE i.workflow_instance_id=$1",
        )
        .bind(self.id)
        .fetch_one(&self.svc.pool)
        .await
        .unwrap()
    }

    async fn apply(&self, edge: Uuid, version: i32, payload: Value, idem: &str) -> (u16, Value) {
        let mut command =
            json!({"transitionDefinitionId":edge,"expectedWorkflowStateVersion":version});
        if !payload.is_null() {
            command["submissionPayload"] = payload;
        }
        self.svc
            .send(
                "POST",
                &format!("/workflow-instances/{}/transitions", self.id),
                &self.svc.token,
                idem,
                command,
            )
            .await
    }

    async fn advance(&self, text: &str) -> (Uuid, Uuid) {
        let (visit, v) = self.position().await;
        let result = self
            .apply(self.forward, v, json!({"summary":text}), &key())
            .await;
        assert_eq!(result.0, 200, "{result:?}");
        let (id, payload): (Uuid, Value) = sqlx::query_as(
            "SELECT submission_id,payload FROM workflow_submissions
            WHERE workflow_instance_id=$1 AND source_node_visit_id=$2 AND transition_id=$3",
        )
        .bind(self.id)
        .bind(visit)
        .bind(self.forward)
        .fetch_one(&self.svc.pool)
        .await
        .unwrap();
        assert_eq!(payload, json!({"summary":text}));
        (visit, id)
    }

    async fn projection(&self, name: &str) -> Value {
        let response = self
            .svc
            .ok(
                "GET",
                &format!("/workflow-instances/{}", self.id),
                Value::Null,
            )
            .await;
        response["detail"]["outgoing_transitions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["transition_key"] == name)
            .unwrap()["submission_schema"]
            .clone()
    }

    async fn reject(&self, payload: Value, code: &str) {
        let before = self.position().await;
        let (status, error) = self.apply(self.back, before.1, payload, &key()).await;
        assert_eq!(status, 422, "{error}");
        assert_eq!(error["error"]["code"], code);
        assert_eq!(self.position().await, before);
    }

    async fn counts(&self) -> (i64, i64, i64, i64, i64) {
        sqlx::query_as("SELECT (SELECT count(*) FROM workflow_node_visits WHERE workflow_instance_id=$1),
            (SELECT count(*) FROM workflow_submissions WHERE workflow_instance_id=$1),
            (SELECT count(*) FROM workflow_events WHERE workflow_instance_id=$1),
            (SELECT count(*) FROM workflow_events WHERE workflow_instance_id=$1 AND transition_effect='RETURN'
              AND event_data->>'transition_definition_id'=$2),
            (SELECT count(*) FROM workflow_assistance_cases WHERE workflow_instance_id=$1)")
            .bind(self.id).bind(self.back.to_string()).fetch_one(&self.svc.pool).await.unwrap()
    }

    async fn return_once(&self, payload: Value) -> Uuid {
        let (source, v) = self.position().await;
        let context = self.context().await;
        assert_eq!(context.1, json!({"type":"object"}));
        assert_eq!(context.2, 1);
        let idem = key();
        let answer = self.apply(self.back, v, payload.clone(), &idem).await;
        assert_eq!(answer.0, 200, "{answer:?}");
        let current = self.position().await;
        assert_ne!(source, current.0);
        assert_eq!(answer.1["workflowStateVersion"], current.1);
        let counts = self.counts().await;
        assert_eq!(
            self.apply(self.back, v, payload.clone(), &idem).await,
            answer
        );
        assert_eq!(self.counts().await, counts);
        assert_eq!(self.position().await, current);
        assert_eq!(self.context().await, context);
        let (target,stored):(Uuid,Option<Value>)=sqlx::query_as(
            "SELECT e.target_node_visit_id,s.payload FROM workflow_events e
             LEFT JOIN workflow_submissions s ON s.submission_id=e.submission_id
             WHERE e.workflow_instance_id=$1 AND e.source_node_visit_id=$2 AND e.transition_effect='RETURN'")
            .bind(self.id).bind(source).fetch_one(&self.svc.pool).await.unwrap();
        assert_eq!(target, current.0);
        assert_eq!(stored.unwrap_or(Value::Null), payload);
        target
    }
}

const TARGETS: [&str; 7] = [
    "plan-redo",
    "handoff-redo",
    "candidate-redo",
    "close-redo",
    "guide-redo",
    "proposal-redo",
    "report-redo",
];

#[tokio::test]
async fn exact_seven_targets_and_both_repairs_publish_and_execute() {
    let svc = Service::start().await;
    let mut blocked = BTreeSet::new();
    let mut passed = BTreeSet::new();
    let mut versions = BTreeSet::new();
    for name in TARGETS {
        let first = svc.draft().await;
        assert!(versions.insert(first.id));
        svc.replace(&first, name, original()).await;
        let before = svc.snapshot(first.id).await;
        let mut rows = before["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["transition_effect"] == "RETURN");
        let stored = rows.next().unwrap();
        assert!(rows.next().is_none());
        assert_eq!(stored["transition_key"], name);
        assert_eq!(stored["submission_schema"], original());
        assert_blocked(&svc.publish(&first, &key(), None).await);
        assert_eq!(before, svc.snapshot(first.id).await);
        assert!(blocked.insert(stored["transition_key"].as_str().unwrap().to_owned()));

        for related in [false, true] {
            let draft = svc.draft().await;
            assert!(versions.insert(draft.id));
            let schema = repaired(related);
            svc.replace(&draft, name, schema.clone()).await;
            let result = svc.publish(&draft, &key(), None).await;
            assert_eq!(result.0, 200, "{result:?}");
            let run = Run::start(&svc, &draft, name, schema.clone()).await;
            let (first_visit, item) = run.advance("first").await;
            let projection = run.projection(name).await;
            println!(
                "RSC_PROJECTION {}",
                json!({"id":draft.id, "source_id":first.id,
                "name":name, "related":related, "projection":projection, "instance":run.id})
            );
            assert_eq!(projection["required"], schema["required"]);
            assert_eq!(
                projection["properties"]["reason"],
                original()["properties"]["reason"]
            );
            let payload = submission(first_visit);
            run.reject(Value::Null, "submission_required").await;
            let mut extra = payload.clone();
            extra["relatedSubmissionIds"] = json!([item]);
            if !related {
                // The query projection can offer a field the stored closed schema forbids.
                assert!(projection["properties"]["relatedSubmissionIds"].is_object());
                run.reject(extra, "submission_validation_failed").await;
            }
            let target = run.return_once(payload).await;
            assert_ne!(target, first_visit);
            let (corrected, second) = run.advance("corrected").await;
            assert_eq!(target, corrected);
            assert_ne!(item, second);
            assert_eq!(run.counts().await, (4, 3, 4, 1, 0));
            assert!(passed.insert((name, related)));
        }
    }
    assert_eq!(blocked, BTreeSet::from(TARGETS.map(str::to_owned)));
    assert_eq!(
        passed,
        TARGETS
            .into_iter()
            .flat_map(|name| [(name, false), (name, true)])
            .collect()
    );
}

async fn published(svc: &Service, schema: Value) -> Draft {
    let draft = svc.draft().await;
    svc.replace(&draft, "back", schema).await;
    let answer = svc.publish(&draft, &key(), None).await;
    assert_eq!(answer.0, 200, "{answer:?}");
    draft
}

#[tokio::test]
async fn preserve_five_keys_and_open_business_fields_and_legacy_no_submission() {
    let svc = Service::start().await;
    let five =
        smv3_graph_with_schemas(Uuid::new_v4())["transitions"][2]["submission_schema"].clone();
    let open = json!({"type":"object","required":["failureEvidence","rollbackAction"],
        "properties":{"failureEvidence":{"type":"string"},"rollbackAction":{"type":"string"}}});
    for (schema, extra) in [
        (
            five,
            json!({"returnReason":"incomplete","missingEvidence":["example"]}),
        ),
        (
            open,
            json!({"failureEvidence":"absent","rollbackAction":"revise"}),
        ),
    ] {
        let draft = published(&svc, schema.clone()).await;
        let run = Run::start(&svc, &draft, "back", schema).await;
        let (v, _) = run.advance("original").await;
        let projected = run.projection("back").await;
        let mut payload = submission(v);
        payload
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        for name in extra.as_object().unwrap().keys() {
            assert!(projected["required"]
                .as_array()
                .unwrap()
                .iter()
                .any(|k| k == name));
            let mut missing = payload.clone();
            missing.as_object_mut().unwrap().remove(name);
            run.reject(missing, "submission_validation_failed").await;
        }
        run.return_once(payload).await;
    }
    let draft = published(&svc, Value::Null).await;
    let run = Run::start(&svc, &draft, "back", Value::Null).await;
    run.advance("original").await;
    run.return_once(Value::Null).await;
    assert_eq!(run.counts().await, (3, 1, 3, 1, 0));
}

#[tokio::test]
async fn correction_reuses_the_original_http_key_before_admission_only() {
    let svc = Service::start().await;
    let draft = published(&svc, repaired(true)).await;
    let run = Run::start(&svc, &draft, "back", repaired(true)).await;
    let start = run.position().await;
    let facts = run.counts().await;
    let idem = key();
    let bad = json!({"summary": ""});
    let good = json!({"summary": "corrected"});

    let rejected = run.apply(run.forward, start.1, bad.clone(), &idem).await;
    assert_eq!(rejected.0, 422, "{rejected:?}");
    assert_eq!(rejected.1["error"]["code"], "submission_validation_failed");
    assert_eq!(run.position().await, start);
    assert_eq!(run.counts().await, facts);

    let accepted = run.apply(run.forward, start.1, good.clone(), &idem).await;
    assert_eq!(accepted.0, 200, "{accepted:?}");
    let once = run.counts().await;
    assert_eq!(once.1, facts.1 + 1);
    assert_eq!(run.apply(run.forward, start.1, good, &idem).await, accepted);
    assert_eq!(run.apply(run.forward, start.1, bad, &idem).await.0, 409);
    assert_eq!(run.counts().await, once);
}

#[tokio::test]
async fn foreign_references_fail_and_budget_exhaustion_survives_real_owner_resolution() {
    use svc_workflow::application::workflow_instance::assistance::resolve_assistance;
    use svc_workflow::domain::ids::{AssistanceCaseId, PrincipalId};
    use svc_workflow::domain::workflow_instance::assistance::{
        AssistancePayload, ResolveAssistanceCommand,
    };
    let svc = Service::start().await;
    let draft = published(&svc, repaired(true)).await;
    let run = Run::start(&svc, &draft, "back", repaired(true)).await;
    let other = Run::start(&svc, &draft, "back", repaired(true)).await;
    let (foreign, foreign_id) = other.advance("other").await;
    let (v, item) = run.advance("first").await;
    let before = run.counts().await;
    run.reject(submission(foreign), "invalid_return_references")
        .await;
    let mut payload = submission(v);
    payload["relatedSubmissionIds"] = json!([foreign_id]);
    run.reject(payload.clone(), "invalid_return_references")
        .await;
    assert_eq!(run.counts().await, before);
    payload["relatedSubmissionIds"] = json!([item]);
    run.return_once(payload).await;
    let (v, _) = run.advance("second").await;
    run.return_once(submission(v)).await;
    assert_eq!(run.counts().await.4, 0);
    let (v, _) = run.advance("third").await;
    let target = run.return_once(submission(v)).await;
    let (case,bound,status):(Uuid,Uuid,String)=sqlx::query_as(
        "SELECT assistance_case_id,node_visit_id,status FROM workflow_assistance_cases WHERE workflow_instance_id=$1")
        .bind(run.id).fetch_one(&svc.pool).await.unwrap();
    assert_eq!((bound, status.as_str()), (target, "OWNER_PENDING"));
    assert_eq!(run.counts().await, (7, 6, 8, 3, 1));
    let pending = run.position().await;
    let refused = run
        .apply(run.forward, pending.1, json!({"summary":"pending"}), &key())
        .await;
    assert_eq!(refused.0, 409);
    assert_eq!(refused.1["error"]["code"], "assistance_open");
    resolve_assistance(
        &svc.pool,
        ResolveAssistanceCommand {
            principal_id: PrincipalId::from_uuid(svc.owner),
            idempotency_key: key(),
            command_schema_version: "v1".into(),
            assistance_case_id: AssistanceCaseId::from_uuid(case),
            expected_workflow_state_version: pending.1,
            resolution: AssistancePayload {
                message: "Reviewed in isolation".into(),
                supporting_payload: None,
            },
        },
    )
    .await
    .unwrap();

    // Return from the correct source after resolving assistance. All other
    // prerequisites are valid, so the test must reach the actual budget check.
    let (v, _) = run.advance("last correction").await;
    let (_, version) = run.position().await;
    let last = run.counts().await;
    let idem = key();
    let rejected = run.apply(run.back, version, submission(v), &idem).await;
    assert_eq!(rejected.0, 409, "{rejected:?}");
    assert_eq!(rejected.1["error"]["code"], "return_policy_exhausted");
    assert_eq!(
        run.apply(run.back, version, submission(v), &idem).await,
        rejected
    );
    assert_eq!(run.counts().await, last);
    assert_eq!((last.3, last.4), (3, 1));
}

#[tokio::test]
async fn accepted_structure_does_not_bypass_target_gates() {
    let svc = Service::start().await;
    for gate in [
        json!({"host_runner_receipt_required":true}),
        json!({"sod_must_differ_from":"submitter_principal_id"}),
    ] {
        let open = json!({"type":"object"});
        let draft = svc.draft().await;
        svc.replace(&draft, "back", open.clone()).await;
        sqlx::query(
            "UPDATE workflow_node_definitions SET metadata=$2
            WHERE definition_version_id=$1 AND node_key='step_1'",
        )
        .bind(draft.id)
        .bind(&gate)
        .execute(&svc.pool)
        .await
        .unwrap();
        let response = svc.publish(&draft, &key(), None).await;
        assert_eq!(response.0, 200, "{response:?}");
        let run = Run::start(&svc, &draft, "back", open.clone()).await;
        let (visit, _) = run.advance("original").await;
        let counts = run.counts().await;
        let payload = submission(visit);
        assert!(jsonschema::validator_for(&open).unwrap().is_valid(&payload));
        run.reject(payload, "submission_validation_failed").await;
        assert_eq!(run.counts().await, counts);
    }
}

#[tokio::test]
async fn new_admission_neither_rebinds_nor_revalidates_historical_instances() {
    let svc = Service::start().await;
    let previous = svc.draft().await;
    let historical =
        json!({"type":"object","x-control-plane":{"mode":"reference-only","maxBytes":1}});
    svc.replace(&previous, "back", historical.clone()).await;
    // Only the historical fixture bypasses today's service entrypoint.
    sqlx::query("UPDATE workflow_definition_versions SET version_status='PUBLISHED',
        definition_digest=$2,published_at=now(),published_by_principal_id=$3 WHERE definition_version_id=$1")
        .bind(previous.id).bind(svc.digest(previous.id).await).bind(svc.owner)
        .execute(&svc.pool).await.unwrap();
    let old = Run::start(&svc, &previous, "back", historical.clone()).await;
    let (v, _) = old.advance("first").await;
    let position = old.position().await;
    let prior = svc.snapshot(previous.id).await;
    let new = svc
        .ok(
            "POST",
            &format!("{}/versions", previous.base),
            json!({"semanticModelVersion":3}),
        )
        .await;
    let draft = Draft {
        id: new["definitionVersionId"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap(),
        base: previous.base.clone(),
    };
    svc.replace(&draft, "back", historical).await;
    assert_blocked(&svc.publish(&draft, &key(), None).await);
    svc.replace(&draft, "back", repaired(false)).await;
    assert_eq!(svc.publish(&draft, &key(), None).await.0, 200);
    assert_eq!(old.position().await, position);
    old.reject(submission(v), "control_plane_payload_too_large")
        .await;
    assert_eq!(svc.snapshot(previous.id).await, prior);
    let binding: Uuid = sqlx::query_scalar(
        "SELECT definition_version_id FROM workflow_instances WHERE workflow_instance_id=$1",
    )
    .bind(old.id)
    .fetch_one(&svc.pool)
    .await
    .unwrap();
    assert_eq!(binding, previous.id);
}
