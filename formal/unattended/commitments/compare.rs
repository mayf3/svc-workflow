//! Synthetic local principals and payloads. Each run is confined to a disposable socket.
#![allow(dead_code)]
mod common;
#[path = "fixture/mod.rs"]
mod fixture;

use fixture::{setup_with_schema, transition_command};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use svc_workflow::application::workflow_instance::execute_transition::execute_workflow_transition;
use svc_workflow::domain::workflow_instance::errors::ExecuteWorkflowTransitionError;

fn checksum(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}

async fn observe(pool: &PgPool, name: &str, schema: &Value, body: Value, expected: bool) {
    let f = setup_with_schema(pool, schema.clone()).await;
    let mut cmd = transition_command(&f, 1);
    cmd.submission_payload = Some(body.clone());
    let r = execute_workflow_transition(pool, common::admitting_gate(), cmd).await;
    let status = match r {
        Ok(x) => {
            assert_eq!(x.workflow_state_version, 2);
            "admitted"
        }
        Err(ExecuteWorkflowTransitionError::SubmissionValidationFailed(_)) => "schema_rejected",
        Err(e) => panic!("{name} unexpected result {e:?}"),
    };
    assert_eq!(status == "admitted", expected, "{name}");
    let stored:Vec<Value>=sqlx::query_scalar("SELECT payload FROM workflow_submissions WHERE workflow_instance_id=$1 AND source_node_visit_id=$2")
         .bind(f.instance).bind(f.visit).fetch_all(pool).await.unwrap();
    let terminal:bool=sqlx::query_scalar("SELECT n.node_type='TERMINAL' FROM workflow_instances w JOIN workflow_node_visits v ON v.node_visit_id=w.current_node_visit_id JOIN workflow_node_definitions n ON n.node_id=v.node_id WHERE w.workflow_instance_id=$1")
       .bind(f.instance).fetch_one(pool).await.unwrap();
    assert_eq!(stored.len(), usize::from(expected));
    if expected {
        assert_eq!(stored[0], body);
    }
    assert_eq!(terminal, expected);
    let data = &body["artifactTransport"];
    let text = data["body"].as_str().filter(|v| !v.is_empty());
    let match_digest = text.is_some_and(|b| {
        let sha = checksum(b);
        data["mode"] == "text"
            && data["sha256"] == sha
            && body["outlineSha256"] == sha
            && data["sourcePath"] == body["outlineRef"]
            && sha == checksum("fixture note")
    });
    println!(
        "DRN {}",
        json!({"probe":name,"result":status,"submissions":stored.len(),
      "fixtureTerminal":terminal,"matchingText":match_digest,"inlineText":text.is_some(),
      "declaresPass":body["verificationResult"]=="passed", "syntheticPayload":body,
      "schemaHash":checksum(&serde_json::to_string(schema).unwrap())})
    );
}

#[tokio::test]
async fn compare_actual_service() {
    let pool = common::create_pool().await;
    let guard:bool=sqlx::query_scalar("SELECT inet_server_addr() IS NULL AND current_setting('listen_addresses')='' AND current_setting('port')='55439' AND current_setting('is_superuser')='off' AND current_user='unattended_fixture' AND (SELECT count(*)=44 FROM _sqlx_migrations WHERE success)").fetch_one(&pool).await.unwrap();
    assert!(guard);
    let s: Value = serde_json::from_str(include_str!("fixture/schemas.json")).unwrap();
    let sha = checksum("fixture note");
    let mut item = json!({"outlineRef":"local.md","outlineSha256":sha});
    observe(&pool, "old-local", &s["outline9"], item.clone(), true).await;
    observe(&pool, "new-local", &s["outline10"], item.clone(), false).await;
    let mut data = json!({"sourcePath":"local.md","sha256":sha,"mode":"text"});
    item["artifactTransport"] = data.clone();
    observe(&pool, "new-no-body", &s["outline10"], item.clone(), true).await;
    data["body"] = json!("different note");
    item["artifactTransport"] = data.clone();
    observe(&pool, "new-mismatch", &s["outline10"], item.clone(), true).await;
    data["body"] = json!("fixture note");
    item["artifactTransport"] = data.clone();
    observe(&pool, "new-match", &s["outline10"], item.clone(), true).await;
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut mixed = item.clone();
    mixed["artifactTransport"]["bodyBase64"] = json!(STANDARD.encode("fixture note"));
    observe(&pool, "new-mixed", &s["outline10"], mixed.clone(), true).await;
    mixed["artifactTransport"]
        .as_object_mut()
        .unwrap()
        .remove("body");
    observe(
        &pool,
        "new-wrong-mode",
        &s["outline10"],
        mixed.clone(),
        true,
    )
    .await;
    mixed["artifactTransport"]["mode"] = json!("base64");
    observe(&pool, "new-base64", &s["outline10"], mixed.clone(), true).await;
    mixed["artifactTransport"]["bodyBase64"] = json!("bad!");
    observe(&pool, "new-invalid-base64", &s["outline10"], mixed, true).await;
    let mut other = item.clone();
    other["artifactTransport"]["body"] = json!("");
    observe(&pool, "new-empty", &s["outline10"], other.clone(), true).await;
    other["artifactTransport"]["body"] = json!("another note");
    other["artifactTransport"]["sha256"] = json!(checksum("another note"));
    other["outlineSha256"] = json!(checksum("another note"));
    observe(
        &pool,
        "new-self-consistent-wrong-content",
        &s["outline10"],
        other,
        true,
    )
    .await;
    item["outlineSha256"] = json!("0".repeat(64));
    observe(&pool, "new-wrong-root", &s["outline10"], item.clone(), true).await;
    item["artifactTransport"]["sha256"] = json!("bad");
    observe(&pool, "new-bad-shape", &s["outline10"], item, false).await;
    let mut verdict = json!({"summary":"fixture","verificationResult":"failed"});
    observe(&pool, "old-failed", &s["verdict9"], verdict.clone(), true).await;
    verdict["artifactTransport"] = data.clone();
    observe(&pool, "new-failed", &s["verdict10"], verdict.clone(), false).await;
    verdict["verificationResult"] = json!("passed");
    observe(&pool, "new-pass", &s["verdict10"], verdict, true).await;
    let note = json!({"approvalNotes":"fixture pending explicit review","artifactTransport":data});
    observe(&pool, "approval-text", &s["approval10"], note, true).await;
    let mut consent = json!({"platform":"fixture.invalid","authorizationSource":"synthetic","authorizedAt":"fixture"});
    observe(
        &pool,
        "missing-authorization",
        &s["consent7"],
        consent.clone(),
        false,
    )
    .await;
    consent["authorizationEvidence"] = json!("synthetic fixture only, grants no authority");
    observe(&pool, "unverified-claim", &s["consent7"], consent, true).await;
    let read = json!({"url":"https://fixture.invalid","postId":"fixture","contentVersion":"example","platformReadback":"local fixture","verificationResult":"passed"});
    observe(&pool, "unverified-readback", &s["readback7"], read, true).await;
    pool.close().await;
}
