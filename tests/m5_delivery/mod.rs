//! ACC-M504B-008..012. Run each case with --exact in a disposable DB.
//! Snapshot, Git effects, local records and response are distinct witnesses.
mod boundary;
mod fixture;
mod timing;
mod workflow;

use fixture::{switch, Case};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, env, fs};
use uuid::Uuid;

fn compare<const N: usize>(name: &str, fields: [(&str, String); N]) {
    let tsv = fs::read_to_string(env::var_os("M5_VECTORS").expect("pinned Lean TSV")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(tsv.as_bytes())),
        "686c2f2b29127d5208e02bb0c28ff9d878d894ee1348cbed73c06282019311da"
    );
    let mut expected = BTreeMap::new();
    for line in tsv.lines() {
        let (group, rest) = line.split_once('\t').unwrap();
        if group == name {
            let (field, value) = rest.split_once('\t').unwrap();
            assert!(expected.insert(field, value).is_none());
        }
    }
    let observed: BTreeMap<_, _> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
    assert_eq!(observed.len(), N);
    assert_eq!(observed, expected, "{name}");
    for (field, value) in fields {
        eprintln!("{name}\t{field}\t{value}");
    }
}

async fn verify(case: &Case, name: &str, body: &Value) {
    let merged = body["decision"] == "GIT_MERGED";
    assert_eq!(body["merged"] == true, merged);
    assert!(body.get("deployed").is_none() && body.get("product_accepted").is_none());
    assert_eq!(case.receipt().await.as_ref(), body.get("receipt"));
    let (sends_a, effects_a) = case.host.stats("A");
    let (sends_b, effects_b) = case.host.stats("B");
    assert!(sends_a <= 1 && sends_b <= sends_a);
    compare(
        &format!("closure.{name}"),
        [
            ("reportedMerged", merged.to_string()),
            ("effectsA", effects_a.to_string()),
            ("effectsB", effects_b.to_string()),
            ("recordedA", case.recorded("A").await.to_string()),
            ("recordedB", case.recorded("B").await.to_string()),
        ],
    );
}

#[tokio::test]
async fn green() {
    let c = Case::new().await;
    let first = c.call("closure", 200).await;
    verify(&c, "green", &first).await;
    assert!(!c.pending().await);
    for mode in ["missing_oid", "wrong_oid", "unreachable", "wrong_intent"] {
        c.host.control("A", mode);
        let check = c.call("result", 202).await;
        assert_eq!(check["decision"], "PARTIAL", "{mode}");
        assert!(check.get("receipt").is_none() && check.get("merged").is_none());
        assert_eq!(c.receipt().await.unwrap(), first["receipt"]);
    }
    c.host.control("A", "confirmed");
    for op in ["reconcile", "result", "closure"] {
        assert_eq!(c.call(op, 200).await["receipt"], first["receipt"]);
    }
    let mut changed = c.closure.clone();
    changed["state_version"] = json!(999);
    c.send(changed, 409).await;
    assert_eq!(c.host.stats("A"), (1, 1));
    assert_eq!(c.host.stats("B"), (1, 1));
}

async fn rejected(name: &str) {
    let c = Case::new().await;
    c.host.control("B", name);
    let reply = c.call("closure", 422).await;
    assert_eq!(reply["decision"], "REJECTED");
    assert_ne!(reply["reason"], "INVALID_DELIVERY_BINDING");
    verify(&c, name, &reply).await;
    c.host.control("B", "confirmed");
    assert_eq!(c.call("closure", 422).await["reason"], reply["reason"]);
    assert_eq!(c.host.stats("A"), (0, 0));
    assert_eq!(c.host.stats("B"), (0, 0));
    assert!(!c.pending().await);
}

#[tokio::test]
async fn failed_gate() {
    rejected("failedGate").await
}
#[tokio::test]
async fn unrelated_success() {
    rejected("unrelatedSuccess").await
}
#[tokio::test]
async fn unrelated_skipped() {
    rejected("unrelatedSkipped").await
}
#[tokio::test]
async fn required_skipped() {
    rejected("requiredSkipped").await
}
#[tokio::test]
async fn head_changed() {
    rejected("headChanged").await
}
#[tokio::test]
async fn base_changed() {
    rejected("baseChanged").await
}

#[tokio::test]
async fn open_no_oid() {
    let c = Case::new().await;
    c.host.control("A", "openNoOid");
    let reply = c.call("closure", 202).await;
    assert_eq!(reply["decision"], "UNKNOWN");
    verify(&c, "openNoOid", &reply).await;
    c.call("closure", 202).await;
    c.call("reconcile", 202).await;
    assert_eq!(c.host.stats("A"), (1, 0));
    assert_eq!(c.host.stats("B"), (0, 0));
    assert!(c.pending().await);
}

#[tokio::test]
async fn merged_no_oid() {
    let c = Case::new().await;
    for slot in ["A", "B"] {
        c.host.control(slot, "late");
    }
    let before = c.call("closure", 202).await;
    assert_eq!(before["decision"], "UNKNOWN");
    for slot in ["A", "B"] {
        assert_eq!(c.host.stats(slot), (1, 0));
        assert!(c.host.complete(slot));
        c.host.control(slot, "missing_oid");
    }
    let hidden = c.call("reconcile", 202).await;
    assert_eq!(hidden["decision"], "UNKNOWN");
    verify(&c, "mergedNoOid", &hidden).await;
    assert!(c.pending().await);
    for slot in ["A", "B"] {
        c.host.control(slot, "confirmed");
    }
    assert_eq!(c.call("result", 200).await["decision"], "GIT_MERGED");
    assert!(!c.pending().await);
    assert_eq!(c.host.stats("A"), (1, 1));
    assert_eq!(c.host.stats("B"), (1, 1));
}

async fn partial() -> Case {
    let c = Case::new().await;
    c.host.control("B", "late");
    assert_eq!(c.call("closure", 202).await["decision"], "PARTIAL");
    assert!(c.pending().await && c.receipt().await.is_none());
    assert_eq!(c.host.stats("A"), (1, 1));
    assert_eq!(c.host.stats("B"), (1, 0));
    c
}

#[tokio::test]
async fn partial_retry() {
    let c = partial().await;
    let again = c.call("reconcile", 202).await;
    assert_eq!(again["decision"], "PARTIAL");
    verify(&c, "partialRetry", &again).await;
    c.call("result", 202).await;
    c.call("closure", 202).await;
    let mut another = c.closure.clone();
    another["idempotency_key"] = json!(Uuid::new_v4());
    another["expected_revision"] = json!(sqlx::query_scalar::<_, i64>(
        "SELECT revision FROM m5r_roots"
    )
    .fetch_one(&c.s.pool)
    .await
    .unwrap());
    c.send(another, 409).await;
    assert!(c.pending().await);
    assert_eq!(c.host.stats("A"), (1, 1));
    assert_eq!(c.host.stats("B"), (1, 0));
}

#[tokio::test]
async fn late_commit_retry() {
    let c = partial().await;
    c.call("result", 202).await;
    assert!(c.host.complete("B"));
    let success = c.call("reconcile", 200).await;
    assert_eq!(c.call("result", 200).await["receipt"], success["receipt"]);
    verify(&c, "lateCommitRetry", &success).await;
    assert!(!c.pending().await);
}

#[tokio::test]
async fn delayed_commit() {
    let c = Case::new().await;
    c.host.control("A", "late_unproven");
    assert_eq!(c.call("closure", 202).await["decision"], "UNKNOWN");
    assert_eq!(switch(&c.s, "stop").await, 4);
    let (sends, before) = c.host.stats("A");
    assert_eq!(sends, 1);
    assert!(c.host.complete("A"));
    let after = c.host.stats("A").1;
    c.host.control("A", "confirmed");
    for op in ["result", "reconcile", "reconcile", "closure"] {
        assert_eq!(c.call(op, 202).await["decision"], "PARTIAL");
    }
    assert!(c.recorded("A").await && !c.recorded("B").await && c.pending().await);
    assert_eq!(c.host.stats("B"), (0, 0));
    let (sends, last) = c.host.stats("A");
    assert_eq!(sends, 1);
    compare(
        "handoff.delayedCommit",
        [
            ("before", before.to_string()),
            ("after", after.to_string()),
            ("final", last.to_string()),
        ],
    );
}

#[tokio::test]
async fn ambiguous_submission() {
    let c = Case::with_payload(json!({"urls":[
      "https://github.com/mayf3/mayf3-hybrid-workbench/pull/6",
      "https://github.com/mayf3/it-ops-control-plane/pull/2",
      "https://github.com/mayf3/dsh-agent-core/pull/87"]}))
    .await;
    assert_eq!(
        c.call("closure", 422).await["reason"],
        "INVALID_DELIVERY_BINDING"
    );
    assert_eq!(c.host.stats("A"), (0, 0));
    assert_eq!(c.host.stats("B"), (0, 0));
    assert!(!c.pending().await);
}
