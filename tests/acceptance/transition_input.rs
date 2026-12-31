//! CTR-TIA-001/002. Exercise actual receipt reservations and competing writers.
use super::*;
use svc_workflow::application::workflow_instance::{
    execute_transition::execute_workflow_transition_with_context as with_context,
    idempotency::compute_transition_request_hash,
};
use ExecuteWorkflowTransitionError as Error;

#[path = "trace_evidence.rs"]
mod trace_evidence;

async fn receipt(
    r: &Rig,
    cmd: &ExecuteWorkflowTransitionCommand,
) -> Option<(Uuid, String, Option<i32>)> {
    sqlx::query_as(
        "SELECT command_id,receipt_status::text,response_status
        FROM workflow_command_receipts WHERE principal_id=$1 AND idempotency_key=$2",
    )
    .bind(cmd.principal_id.into_uuid())
    .bind(&cmd.idempotency_key)
    .fetch_optional(&r.pool)
    .await
    .unwrap()
}

async fn snapshot(r: &Rig, id: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_array(
        to_jsonb(i),
        (SELECT count(*) FROM workflow_node_visits WHERE workflow_instance_id=$1),
        (SELECT count(*) FROM workflow_submissions WHERE workflow_instance_id=$1),
        (SELECT count(*) FROM workflow_events WHERE workflow_instance_id=$1),
        (SELECT count(*) FROM workflow_context_revisions WHERE workflow_instance_id=$1),
        (SELECT count(*) FROM workflow_outbox WHERE workflow_instance_id=$1),
        (SELECT count(*) FROM workflow_activations WHERE workflow_instance_id=$1),
        (SELECT count(*) FROM workflow_acceptances WHERE workflow_instance_id=$1),
        (SELECT to_jsonb(c) FROM workflow_custody c WHERE workflow_instance_id=$1)
        ) FROM workflow_instances i WHERE i.workflow_instance_id=$1",
    )
    .bind(id)
    .fetch_one(&r.pool)
    .await
    .unwrap()
}

async fn input_rig() -> Rig {
    publish_input(json!({
        "type":"object","properties":{"digest":{"type":"string","pattern":"^[a-f0-9]{64}$"}},
        "required":["digest"],"additionalProperties":false,
        "x-control-plane":{"mode":"reference-only","maxBytes":128}
    }))
    .await
}

async fn publish_input(submission_schema: Value) -> Rig {
    let pool = common::create_pool().await;
    let (_, domain) = common::seed_principal_and_domain(&pool).await;
    let owner = common::seed_second_principal(&pool).await;
    common::seed_domain_owner(&pool, domain, owner).await;
    let reviewer = common::seed_second_principal(&pool).await;
    let fx = seed_model3_draft(&pool, domain, reviewer, Some(schema())).await;
    sqlx::query(
        "UPDATE workflow_transition_definitions SET submission_schema=$1 WHERE transition_id=$2",
    )
    .bind(submission_schema)
    .bind(fx.advance_start_work)
    .execute(&pool)
    .await
    .unwrap();
    publish_draft(&pool, owner, fx.version_id).await.unwrap();
    Rig {
        pool,
        owner,
        reviewer,
        domain,
        fx,
    }
}

fn initial(r: &Rig, id: Uuid, version: i32) -> ExecuteWorkflowTransitionCommand {
    transition_command(
        r.owner,
        id,
        version,
        r.fx.advance_start_work,
        Some(json!({"digest":"a".repeat(64)})),
    )
}

#[tokio::test]
async fn bad_first_digest_can_be_corrected_at_one_position() {
    let r = input_rig().await;
    let (id, _, v) = r.start().await;
    let good = initial(&r, id, v);
    let before = snapshot(&r, id).await;
    let mut bad = good.clone();
    bad.submission_payload = Some(json!({"digest":"a".repeat(63)}));
    assert!(matches!(
        r.submit(bad.clone()).await,
        Err(Error::SubmissionValidationFailed(_))
    ));
    assert_eq!(receipt(&r, &bad).await, None);
    assert_eq!(before, snapshot(&r, id).await);
    let first = r.submit(good.clone()).await.unwrap();
    let after = snapshot(&r, id).await;
    let row = receipt(&r, &good).await.unwrap();
    assert_eq!((row.1.as_str(), row.2), ("COMPLETED", Some(200)));
    assert_eq!(
        first.submission_id,
        r.submit(good).await.unwrap().submission_id
    );
    assert!(matches!(
        r.submit(bad.clone()).await,
        Err(Error::IdempotencyConflict { .. })
    ));
    assert_eq!(receipt(&r, &bad).await, Some(row));
    assert_eq!(after, snapshot(&r, id).await);
}

#[tokio::test]
async fn missing_oversize_inline_and_bad_envelopes_are_not_admitted() {
    let r = input_rig().await;
    let (id, _, v) = r.start().await;
    let good = initial(&r, id, v);
    let before = snapshot(&r, id).await;
    for (n, bad) in [
        None,
        Some(json!({"digest":"a".repeat(1024*1024)})),
        Some(json!({"body":true})),
        Some(json!({"digest":"a".repeat(160)})),
    ]
    .into_iter()
    .enumerate()
    {
        let mut cmd = good.clone();
        cmd.submission_payload = bad;
        let error = r.submit(cmd).await.unwrap_err();
        assert!(matches!(
            (n, error),
            (0, Error::SubmissionRequired)
                | (1, Error::SizeLimitExceeded(_))
                | (2, Error::ControlPlaneInlineBodyForbidden { .. })
                | (3, Error::ControlPlanePayloadTooLarge { .. })
        ));
        assert_eq!(receipt(&r, &good).await, None);
        assert_eq!(snapshot(&r, id).await, before);
    }
    let err = with_context(
        &r.pool,
        common::admitting_gate(),
        good.clone(),
        3,
        Some(json!([])),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, Error::InvalidInput(_)));
    assert_eq!(receipt(&r, &good).await, None);
    assert_eq!(snapshot(&r, id).await, before);
    r.submit(good).await.unwrap();
}

#[tokio::test]
async fn rejection_by_context_policy_or_foreign_reference_remains_final() {
    let r = input_rig().await;
    let (id, _, v) = r.start().await;
    let good = initial(&r, id, v);
    let err = with_context(
        &r.pool,
        common::admitting_gate(),
        good.clone(),
        3,
        Some(json!({})),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, Error::InvalidInput(_)));
    assert!(matches!(
        r.submit(good).await,
        Err(Error::IdempotencyConflict { .. })
    ));
    let (other, _, v) = r.start().await;
    let at = r.submit(initial(&r, other, v)).await.unwrap();
    let visit = at.source_node_visit_id;
    let (fid, _, fv) = r.start().await;
    let foreign = r
        .submit(initial(&r, fid, fv))
        .await
        .unwrap()
        .source_node_visit_id;
    let mut cmd = transition_command(
        r.reviewer,
        other,
        at.workflow_state_version,
        r.fx.return_work_start,
        Some(json!({})),
    );
    let before = snapshot(&r, other).await;
    assert!(matches!(
        r.submit(cmd.clone()).await,
        Err(Error::InvalidReturnReferences(_))
    ));
    assert_eq!(receipt(&r, &cmd).await, None);
    assert_eq!(snapshot(&r, other).await, before);
    cmd.submission_payload =
        Some(json!({"reason":"incorrect","reasonCode":"OTHER","rootCauseNodeVisitId":visit}));
    let mut alien = cmd.clone();
    alien.submission_payload.as_mut().unwrap()["rootCauseNodeVisitId"] = json!(foreign);
    assert!(matches!(
        r.submit(alien.clone()).await,
        Err(Error::InvalidReturnReferences(_))
    ));
    assert!(matches!(
        r.submit(cmd.clone()).await,
        Err(Error::IdempotencyConflict { .. })
    ));
    assert_eq!(snapshot(&r, other).await, before);
    cmd.idempotency_key = Uuid::new_v4().to_string();
    r.submit(cmd).await.unwrap();
}

#[tokio::test]
async fn concurrent_invalid_and_valid_writers_have_at_most_one_effect() {
    let r = input_rig().await;
    let (id, _, v) = r.start().await;
    let a = initial(&r, id, v);
    let mut b = a.clone();
    b.submission_payload = Some(json!({"digest":"b".repeat(64)}));
    let mut bad = b.clone();
    bad.submission_payload = None;
    let (left, right, rejected) =
        tokio::join!(r.submit(a.clone()), r.submit(b.clone()), r.submit(bad));
    assert!(matches!(
        rejected,
        Err(Error::SubmissionRequired | Error::IdempotencyConflict { .. })
    ));
    let (winner, posted) = match (left, right) {
        (Ok(one), Err(Error::IdempotencyConflict { .. })) => (a, one),
        (Err(Error::IdempotencyConflict { .. }), Ok(one)) => (b, one),
        pair => panic!("expected exactly one winner: {pair:?}"),
    };
    assert_eq!(
        r.submit(winner).await.unwrap().submission_id,
        posted.submission_id
    );
    assert_eq!(snapshot(&r, id).await[2], 1);
}

#[tokio::test]
async fn delivery_checks_distinguish_structural_input_from_a_false_attestation() {
    let r = Rig::new(true, true).await;
    let (id, _, v) = r.start().await;
    let good = r.produce(id, v).await;
    let mut bad = good.clone();
    bad.submission_payload = Some(json!("invalid"));
    assert!(matches!(
        r.submit(bad).await,
        Err(Error::SubmissionValidationFailed(_))
    ));
    assert_eq!(receipt(&r, &good).await, None);
    assert!(r.rows(id).await.is_empty());
    let (a, b) = tokio::join!(r.submit(good.clone()), r.submit(good));
    assert_eq!(a.unwrap().submission_id, b.unwrap().submission_id);
    assert_eq!(r.rows(id).await.len(), 1);
    let (other, _, v) = r.start().await;
    let good = r.produce(other, v).await;
    let mut bad = good.clone();
    bad.submission_payload.as_mut().unwrap()["deliveryAttestation"]["artifactSha256"] =
        json!("0".repeat(64));
    r.invalid(bad).await;
    assert!(matches!(
        r.submit(good).await,
        Err(Error::IdempotencyConflict { .. })
    ));
    assert!(r.rows(other).await.is_empty());
}

#[tokio::test]
async fn existing_processing_and_historical_failures_take_precedence() {
    let r = input_rig().await;
    let (id, _, v) = r.start().await;
    let before = snapshot(&r, id).await;
    for pending in [true, false] {
        let mut cmd = initial(&r, id, v);
        cmd.submission_payload = Some(json!({"digest":"b".repeat(63)}));
        let command = Uuid::new_v4();
        let hash = compute_transition_request_hash(
            &cmd.command_schema_version,
            &cmd.idempotency_key,
            &cmd.principal_id,
            &cmd.workflow_instance_id,
            v,
            &cmd.transition_definition_id,
            &cmd.submission_payload,
        )
        .unwrap();
        sqlx::query("INSERT INTO workflow_command_receipts (command_id,principal_id,idempotency_key,
                       command_type,request_hash) VALUES($1,$2,$3,'EXECUTE_WORKFLOW_TRANSITION',$4)")
            .bind(command).bind(r.owner).bind(&cmd.idempotency_key).bind(hash).execute(&r.pool).await.unwrap();
        if !pending {
            sqlx::query(
                "UPDATE workflow_command_receipts SET receipt_status='COMPLETED',
                           response_status=422,response_body=$1 WHERE command_id=$2",
            )
            .bind(json!({"error":"submission_validation_failed","detail":"historical"}))
            .bind(command)
            .execute(&r.pool)
            .await
            .unwrap();
        }
        let original = receipt(&r, &cmd).await.unwrap();
        let first = r.submit(cmd.clone()).await.unwrap_err();
        cmd.submission_payload = Some(json!({"digest":"a".repeat(64)}));
        let corrected = r.submit(cmd.clone()).await.unwrap_err();
        if pending {
            assert!(matches!(first, Error::CommandStillProcessing));
            assert!(matches!(corrected, Error::CommandStillProcessing));
        } else {
            assert!(
                matches!(first,Error::SubmissionValidationFailed(ref detail) if detail=="historical"),
                "{first:?}"
            );
            assert!(matches!(corrected, Error::IdempotencyConflict { .. }));
        }
        assert_eq!(receipt(&r, &cmd).await, Some(original));
        assert_eq!(snapshot(&r, id).await, before);
    }
}

// An existing graph may predate current publication rules. Seed the DRAFT
// shapes, freeze them, then create and submit via the actual application.
async fn retained(model: i16, context: Option<Value>, schema: Value) {
    let r = input_rig().await;
    let (_, version, node, edge) = common::seed_workflow_definition(&r.pool, r.domain).await;
    let kind = match model {
        1 => "DRAFT",
        2 => "NORMAL",
        3 => "TASK",
        _ => unreachable!(),
    };
    sqlx::query(
        "UPDATE workflow_node_definitions SET node_type=$1::node_type,
        fixed_principal_id=$2,primary_advance_transition_id=$3 WHERE node_id=$4",
    )
    .bind(kind)
    .bind(r.owner)
    .bind(edge)
    .bind(node)
    .execute(&r.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE workflow_transition_definitions SET submission_schema=$1 WHERE transition_id=$2",
    )
    .bind(schema)
    .bind(edge)
    .execute(&r.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE workflow_definition_versions SET semantic_model_version=$1,context_schema=$2
                     WHERE definition_version_id=$3",
    )
    .bind(model)
    .bind(context)
    .bind(version)
    .execute(&r.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE workflow_definition_versions SET version_status='PUBLISHED' WHERE definition_version_id=$1")
        .bind(version).execute(&r.pool).await.unwrap();
    let (id, _, v) = create_instance(&r.pool, r.owner, r.domain, version, &["a"]).await;
    let before = snapshot(&r, id).await;
    let mut cmd = transition_command(r.owner, id, v, edge, Some(json!("invalid")));
    let bad = r.submit(cmd.clone()).await.unwrap_err();
    assert!(
        matches!(bad, Error::SubmissionValidationFailed(_)),
        "{model}: {bad:?}"
    );
    let original = receipt(&r, &cmd).await.unwrap();
    assert_eq!(original.2, Some(422));
    cmd.submission_payload = Some(json!({}));
    assert!(matches!(
        r.submit(cmd.clone()).await,
        Err(Error::IdempotencyConflict { .. })
    ));
    assert_eq!(receipt(&r, &cmd).await, Some(original));
    assert_eq!(snapshot(&r, id).await, before);
}

#[tokio::test]
async fn legacy_versions_and_binding_declarations_preserve_receipts() {
    for model in [1, 2] {
        retained(model, None, json!({"type":"object"})).await;
    }
    for context in [
        json!({"x-workflow-delivery-binding-v1":null}),
        json!({"allOf":[{"x-workflow-delivery-binding-v1":{}}]}),
    ] {
        retained(3, Some(context), json!({"type":"object"})).await;
    }
}

#[tokio::test]
async fn a_broken_stored_schema_is_never_a_client_correction() {
    retained(3, None, json!({"type":"bad-declaration"})).await;
}
