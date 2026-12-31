//! CTR-TIA-001/002. A published first ADVANCE can require an evidence pointer.
//! The issuing workbench checks its source. The schema only checks its shape.
use super::*;
use axum::response::IntoResponse;
use sha2::{Digest, Sha256};
use svc_workflow::http::error::ApiError;

fn evidence_schema() -> Value {
    serde_json::from_str(include_str!(
        "../../docs/runbooks/examples/transition-input/trace-evidence-submission.json"
    ))
    .unwrap()
}

fn ordinary_input() -> Value {
    json!({"requirementSha256": "a".repeat(64), "planSha256": "b".repeat(64)})
}

#[tokio::test]
async fn missing_or_malformed_evidence_returns_422_then_same_key_advances_once() {
    let r = publish_input(evidence_schema()).await;
    let (id, _, v) = r.start().await;
    let mut cmd = transition_command(r.owner, id, v, r.fx.advance_start_work, None);
    let before = snapshot(&r, id).await;
    assert_eq!(before[2], 0);
    assert!(r.rows(id).await.is_empty());

    for invalid in [
        None,
        Some(Value::Null),
        Some(json!(42)),
        Some(json!("c".repeat(63))),
        Some(json!("c".repeat(65))),
        Some(json!("C".repeat(64))),
        Some(json!("g".repeat(64))),
    ] {
        let mut body = ordinary_input();
        if let Some(value) = invalid {
            body["traceEvidenceSha256"] = value;
        }
        cmd.submission_payload = Some(body);
        // Use the transition handler's service and response mapping in process.
        let err = with_context(&r.pool, common::admitting_gate(), cmd.clone(), 3, None)
            .await
            .unwrap_err();
        let response = ApiError::from_transition(err).into_response();
        assert_eq!(response.status(), 422);
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        let envelope: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(envelope["error"]["code"], "submission_validation_failed");
        assert_eq!(receipt(&r, &cmd).await, None);
        assert_eq!(snapshot(&r, id).await, before);
    }

    let mut corrected = ordinary_input();
    corrected["traceEvidenceSha256"] = json!(hex::encode(Sha256::digest(b"fixture trace")));
    cmd.submission_payload = Some(corrected.clone());
    let first = r.submit(cmd.clone()).await.unwrap();
    assert_eq!(first.workflow_state_version, v + 1);
    assert_eq!(
        r.submit(cmd).await.unwrap().submission_id,
        first.submission_id
    );
    let rows: Vec<(Uuid, Value)> = sqlx::query_as(
        "SELECT submission_id,payload FROM workflow_submissions WHERE workflow_instance_id=$1",
    )
    .bind(id)
    .fetch_all(&r.pool)
    .await
    .unwrap();
    assert_eq!(rows, vec![(first.submission_id.unwrap(), corrected)]);
    assert!(r.rows(id).await.is_empty());
}

#[tokio::test]
async fn an_unrelated_digest_satisfies_shape_but_does_not_prove_delivery() {
    let r = publish_input(evidence_schema()).await;
    let (id, _, v) = r.start().await;
    let mut body = ordinary_input();
    body["traceEvidenceSha256"] = json!(hex::encode(Sha256::digest(b"unrelated source")));
    let cmd = transition_command(r.owner, id, v, r.fx.advance_start_work, Some(body));
    assert!(r.submit(cmd).await.unwrap().submission_id.is_some());
    assert!(r.rows(id).await.is_empty());
}

#[tokio::test]
async fn ordinary_input_without_trace_evidence_still_advances() {
    let r = Rig::new(true, true).await;
    let (id, _, v) = r.start().await;
    let cmd = transition_command(
        r.owner,
        id,
        v,
        r.fx.advance_start_work,
        Some(ordinary_input()),
    );
    assert_eq!(r.submit(cmd).await.unwrap().workflow_state_version, v + 1);
}
