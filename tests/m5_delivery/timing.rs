//! ACC-M504B-009..012, ACC-A49-004. Each case uses its own disposable PG.
//! Inspect ref transactions and granted checks separately from Svc receipts.
use super::Case;
use serde_json::{json, Value};

async fn queued_pair() -> Case {
    let c = Case::new().await;
    for slot in ["A", "B"] {
        c.host.control(slot, "late");
    }
    assert_eq!(c.call("closure", 202).await["decision"], "UNKNOWN");
    for (slot, stage) in [("A", "execute"), ("B", "admit_queued")] {
        assert_eq!(c.host.stats(slot), (1, 0));
        assert_eq!(c.host.entries(slot), vec![(stage.to_owned(), true)]);
        let state = c.host.inspect(slot);
        assert!(state["queued"].is_string());
        assert_eq!(state["facts"], json!([]));
        assert_eq!(state["trace"], json!([]));
        assert_eq!(
            state["base"],
            state["intent"]["target"]["member"]["required_base"]
        );
        assert_eq!(
            state["head"],
            state["intent"]["target"]["member"]["candidate_head"]
        );
    }
    c
}

fn denied(c: &Case, slot: &str, reason: &str) -> Value {
    let before = c.host.inspect(slot);
    let mut entries = c.host.entries(slot);
    assert!(!c.host.complete(slot));
    entries.push(("execute".into(), true));
    // The host reached the live check *after* passing the original ticket.
    assert_eq!(c.host.entries(slot), entries);
    let after = c.host.inspect(slot);
    for key in ["base", "head", "intent", "queued", "policy", "epoch"] {
        assert_eq!(after[key], before[key], "{slot} {key}");
    }
    assert_eq!(
        after["trace"].as_array().unwrap().last().unwrap()["result"],
        reason
    );
    assert_eq!(after["facts"], json!([]));
    assert_eq!(c.host.stats(slot), (1, 0));
    after
}

async fn unresolved(c: &Case) {
    let result = c.call("result", 202).await;
    assert_eq!(result["decision"], "UNKNOWN");
    assert!(result.get("receipt").is_none());
    assert!(c.pending().await && c.receipt().await.is_none());
    for slot in ["A", "B"] {
        assert!(!c.recorded(slot).await);
        assert_eq!(c.host.stats(slot), (1, 0));
    }
}

#[tokio::test]
async fn target_cannot_outlive_plan() {
    let c = Case::new().await;
    c.host.control("A", "longLease");
    let denied = c.call("closure", 422).await;
    assert_eq!(denied["decision"], "REJECTED");
    assert_eq!(denied["reason"], "DELIVERY_DEADLINE_EXCEEDED");
    c.host.control("A", "confirmed");
    assert_eq!(c.call("closure", 422).await["reason"], denied["reason"]);
    assert!(!c.pending().await && c.receipt().await.is_none());
    for slot in ["A", "B"] {
        assert_eq!(c.host.stats(slot), (0, 0));
        assert!(c.host.entries(slot).is_empty());
    }
}

#[tokio::test]
async fn expiry_after_pg_before_git() {
    let c = queued_pair().await;
    for (slot, change, delta) in [("A", "at_expiry", 0), ("B", "after_expiry", 1)] {
        let armed = c.host.change(slot, change);
        let deadline = armed["intent"]["target"]["expires_at"].as_i64().unwrap();
        let after = denied(&c, slot, "ABORT");
        assert_eq!(after["trace"][0]["at"], deadline + delta);
    }
    unresolved(&c).await;
}

#[tokio::test]
async fn moved_refs_at_execution() {
    let c = queued_pair().await;
    for (slot, field, reason) in [("A", "base", "BASE"), ("B", "head", "HEAD")] {
        let original = c.host.inspect(slot);
        let moved = c.host.change(slot, field);
        assert_ne!(original[field], moved[field]);
        assert_eq!(original["intent"], moved["intent"]);
        denied(&c, slot, reason);
    }
    unresolved(&c).await;
}

#[tokio::test]
async fn changed_policy_and_restored_values_keep_new_epoch() {
    let mut c = queued_pair().await;
    let a = c.host.inspect("A");
    let changed = c.host.change("A", "policy");
    assert_ne!(changed["policy"], a["policy"]);
    denied(&c, "A", "POLICY");
    let original = c.host.inspect("B");
    let changed = c.host.change("B", "policy");
    assert_ne!(changed["policy"], original["policy"]);
    let restored = c.host.change("B", "restore_policy");
    for key in ["policy", "base", "head", "intent"] {
        assert_eq!(restored[key], original[key]);
    }
    assert_eq!(changed["epoch"], original["epoch"].as_i64().unwrap() + 1);
    assert_eq!(restored["epoch"], original["epoch"].as_i64().unwrap() + 2);
    c.host.restart();
    assert_eq!(c.host.inspect("B"), restored);
    denied(&c, "B", "EPOCH");
    unresolved(&c).await;
}

#[tokio::test]
async fn restart_recovers_original_effect_and_queued_member() {
    let mut c = Case::new().await;
    c.host.control("A", "lost_ack");
    assert_eq!(c.call("closure", 202).await["decision"], "UNKNOWN");
    assert_eq!(c.host.stats("B"), (0, 0));
    let a = c.host.inspect("A");
    assert_eq!(a["facts"].as_array().unwrap().len(), 1);
    assert_eq!(a["facts"][0]["intent"], a["intent"]);
    assert_eq!(a["facts"][0]["event"]["oid"], a["base"]);
    assert_eq!(a["trace"][0]["result"], "COMMIT");
    assert!(!c.recorded("A").await);
    c.host.restart();
    assert_eq!(c.host.inspect("A"), a);
    for fault in [
        "wrong_oid",
        "wrong_intent",
        "missing_oid",
        "unreachable",
        "bad_read_mac",
    ] {
        c.host.control("A", fault);
        let result = c.call("result", 202).await;
        assert_eq!(result["decision"], "UNKNOWN", "{fault}");
        assert!(!c.recorded("A").await);
        assert_eq!(c.host.stats("B"), (0, 0));
    }
    c.host.control("A", "confirmed");
    c.host.control("B", "late");
    assert_eq!(c.call("closure", 202).await["decision"], "PARTIAL");
    assert!(c.recorded("A").await && !c.recorded("B").await);
    assert_eq!(c.host.entries("B"), vec![("admit_confirmed".into(), true)]);
    let b = c.host.inspect("B");
    assert!(b["queued"].is_string());
    c.host.restart();
    assert_eq!(c.host.inspect("B"), b);
    assert!(c.host.complete("B"));
    let b = c.host.inspect("B");
    assert_eq!(b["facts"].as_array().unwrap().len(), 1);
    assert_eq!(b["facts"][0]["event"]["oid"], b["base"]);
    assert_eq!(b["facts"][0]["intent"], b["intent"]);
    c.host.restart();
    assert_eq!(c.host.inspect("B"), b);
    let success = c.call("result", 200).await;
    assert_eq!(success["decision"], "GIT_MERGED");
    assert_eq!(success["receipt"], c.receipt().await.unwrap());
    assert_eq!(c.call("closure", 200).await["receipt"], success["receipt"]);
    assert!(!c.pending().await);
    for slot in ["A", "B"] {
        assert_eq!(c.host.stats(slot), (1, 1));
        assert!(!c.host.complete(slot));
    }
}
