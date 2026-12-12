//! Negative controls crossing the pinned verifier, real Git and offline gh.
use super::{host, sample, Fixture};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf, process::Stdio, time::Instant};
use tokio::{
    process::Command,
    time::{timeout, Duration},
};

#[tokio::test]
async fn approval_and_repository_boundaries() {
    let (fx, client, [a, b]) = sample();
    for (mode, why) in [
        ("missingApproval", "DELIVERY_PROVENANCE_MISMATCH"),
        ("revoked", "DELIVERY_PROVENANCE_MISMATCH"),
        ("unprotected", "POLICY_AUTHORITY_MISMATCH"),
        ("swappedBuild", "DELIVERY_PROVENANCE_MISMATCH"),
        ("swappedRun", "CHECK_PROVENANCE_INVALID"),
        ("unsupported", "CONDITIONAL_HOST_UNSUPPORTED"),
    ] {
        fx.control("A", mode);
        assert_eq!(
            client.snapshot(&a.target.member).await.unwrap_err().code(),
            why,
            "{mode}"
        );
    }
    fx.control("A", "confirmed");
    let mut member = a.target.member.clone();
    member.repo_id = b.target.member.repo_id;
    assert_eq!(
        client.snapshot(&member).await.unwrap_err(),
        host::HostError::Mismatch
    );
    member.repo_id = a.target.member.repo_id;
    member.repo = "mayf3/dsh-agent-core".into();
    member.pr = 87;
    assert_eq!(
        client.snapshot(&member).await.unwrap_err(),
        host::HostError::Mismatch
    );
    client.preflight(&a.target).await.unwrap();
    assert_eq!(fx.stats("A"), (0, 0));
    assert_eq!(fx.stats("B"), (0, 0));
}

#[tokio::test]
async fn frozen_adg_failures() {
    let (fx, client, [a, _]) = sample();
    for (mode, reason) in [
        ("prClosed", "PR_STATE_INVALID"),
        ("prMissing", "PR_MISSING"),
        ("missingRef", "REMOTE_REF_MISSING"),
        ("ghError", "PR_AUTHORITY_UNAVAILABLE"),
        ("ghMalformed", "PR_AUTHORITY_UNAVAILABLE"),
        ("ghTimeout", "PR_AUTHORITY_UNAVAILABLE"),
    ] {
        fx.control("A", mode);
        let start = Instant::now();
        assert_eq!(
            client.snapshot(&a.target.member).await.unwrap_err().code(),
            reason,
            "{mode}"
        );
        if mode == "ghTimeout" {
            // Deliberately exercise ADG's own 15 s subprocess deadline.
            assert!(start.elapsed() >= Duration::from_secs(14));
        }
    }
    fx.control("A", "confirmed");
    client.preflight(&a.target).await.unwrap();
    assert_eq!(fx.stats("A"), (0, 0));
}

async fn invoke(fx: &Fixture, input: Value, omit: &str) -> (i32, Value) {
    let path = PathBuf::from(env::var_os("M5_ADG_REPO").unwrap())
        .join("tools/validate_anchored_delivery.py");
    assert!(path.is_absolute());
    assert_eq!(
        hex::encode(Sha256::digest(fs::read(&path).unwrap())),
        "f43b9d0bd3be67f256a18c186df40c8b5de584c45d23d65b3466ee07dbf85688"
    );
    let db = fx.dir.join("A");
    let evidence = fx.dir.join("input.json");
    fs::write(&evidence, serde_json::to_vec(&input).unwrap()).unwrap();
    let mut cmd = Command::new("/opt/homebrew/bin/python3");
    cmd.args(["-I", "-B"])
        .arg(path)
        .arg("--evidence-file")
        .arg(&evidence)
        .arg("--authority")
        .arg(&db)
        .args(["--pr-repository", host::A])
        .current_dir(&fx.dir)
        .env_clear()
        .env("PATH", fx.dir.join("tools"))
        .env("HOME", &fx.dir)
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    if omit != "--authoritative-remote" {
        cmd.arg("--authoritative-remote").arg(&db);
    }
    if omit != "--target-ref" {
        cmd.args(["--target-ref", "refs/heads/repair"]);
    }
    let out = timeout(Duration::from_secs(45), cmd.output())
        .await
        .unwrap()
        .unwrap();
    fs::remove_file(evidence).unwrap();
    assert!(out.stderr.is_empty());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["gates"].as_array().unwrap().len(), 6);
    (out.status.code().unwrap(), report)
}

#[tokio::test]
async fn frozen_cli_missing_coordinates_forged_chain_and_high_weak_policy() {
    let (fx, client, [a, _]) = sample();
    client.preflight(&a.target).await.unwrap();
    let m = &a.target.member;
    let good = json!({"candidate_head":m.candidate_head,"required_base":m.required_base,
        "pr_id":m.pr.to_string(),"tested_head":m.candidate_head,
        "tested_artifact_digest":m.artifact_digest,"delivered_artifact_digest":m.artifact_digest,
        "observed_remote_head":m.candidate_head,"pr_head":m.candidate_head,
        "gate_checks_required":["ci","review"],"gate_checks_candidate":["ci","review"]});
    let (exit, positive) = invoke(&fx, good.clone(), "").await;
    assert_eq!(exit, 0);
    assert_eq!(positive["can_advance"], true);
    for (case, gate, reason) in [
        ("--authoritative-remote", 1, "REMOTE_AUTHORITY_UNAVAILABLE"),
        ("--target-ref", 1, "REMOTE_AUTHORITY_UNAVAILABLE"),
        ("forged", 0, "ANCESTOR_MISSING"),
        ("weak", 3, "GATE_POLICY_NOT_ADMITTED"),
    ] {
        let mut input = good.clone();
        if case == "forged" {
            let other = fs::read_to_string(fx.dir.join("otherA")).unwrap();
            input["required_base"] = json!(other);
            input["claimedChain"] = json!([other, m.candidate_head]);
        } else if case == "weak" {
            input["policy_version_required"] = json!(1);
            input["policy_version_candidate"] = json!(99999);
            input["gate_checks_candidate"] = json!(["ci"]);
        }
        let (exit, report) = invoke(&fx, input, case).await;
        assert_eq!(exit, 1);
        assert_eq!(report["can_advance"], false);
        assert_eq!(report["verdict"], "ADVANCE_REJECTED");
        assert_eq!(report["claimed_chain_ignored"], true);
        assert_eq!(report["gates"][gate]["reason_code"], reason);
        assert_eq!(
            report["gates"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|g| g["ok"] == false)
                .count(),
            1
        );
    }
    assert_eq!(fx.stats("A"), (0, 0));
}
