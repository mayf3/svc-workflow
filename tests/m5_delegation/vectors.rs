//! mayf3/primitives@5a389dc9aa233e8014522565d68321c200d87240 M5CoreCases.vectors.
//! The expected table is the unchanged core.* subset of the Lean export
//! 686c2f2b29127d5208e02bb0c28ff9d878d894ee1348cbed73c06282019311da.
//! Core's workspace allowlist is an independent fixture input; each Svc
//! verdict below comes from a new authenticated call against real storage.
use super::*;

async fn verdict(s: &FixtureState, body: &Value) -> bool {
    let response = s
        .http
        .request("POST", DECISIONS, &s.recipient)
        .json(body)
        .send()
        .await
        .unwrap();
    let (status, p) = read(response).await;
    if status == 403 {
        assert_eq!(p["error"]["code"], "forbidden");
        assert!(p.get("binding_valid").is_none());
        return false;
    }
    assert_eq!(status, 200, "{p}");
    assert_eq!(p["correlation_id"], body["correlation_id"]);
    if p["verdict"] == "denied" {
        assert_eq!(p.as_object().unwrap().len(), 3);
        return false;
    }
    assert_eq!(p["verdict"], "allowed");
    assert_eq!(p.as_object().unwrap().len(), 8);
    assert_eq!(p["request_id"], body["request_id"]);
    for k in ["authority_epoch", "workflow_state_version"] {
        assert_eq!(p[k], body["binding"][k]);
    }
    assert_eq!(p["binding_valid"], true);
    assert_eq!(p["disclosure_granted"], true);
    true
}

pub(super) async fn run(s: &FixtureState) {
    let (base, payload) = s.projection(s.binding).await;
    for (key, bad) in [
        ("request_id", json!(Uuid::new_v4())),
        ("binding.target_session_id", json!("main")),
        ("binding.max_hop", json!(1)),
        ("binding.expires_at", json!("2100-01-01T00:00:00Z")),
        ("binding.issued_at", json!("2099-01-01T00:00:00Z")),
    ] {
        let mut q = base.clone();
        q["correlation_id"] = json!(Uuid::new_v4());
        if let Some(field) = key.strip_prefix("binding.") {
            q["binding"][field] = bad;
        } else {
            q[key] = bad;
        }
        assert!(!verdict(s, &q).await, "{key}");
    }
    for illegal in [
        json!("1"),
        json!(true),
        json!(9_007_199_254_740_992u64),
        json!(0),
        json!(null),
    ] {
        let mut q = base.clone();
        q["binding"]["authority_epoch"] = illegal;
        s.post(DECISIONS, &s.recipient, &q, 400).await;
    }
    let rows = include_str!("core-vectors.tsv");
    let mut observed = std::collections::BTreeMap::new();
    // Keep short-lived and revocation cases last. Inserting or revoking
    // policy advances the Domain epoch and intentionally voids prior issues.
    for name in [
        "allowedDownstream",
        "sameSource",
        "root",
        "version",
        "hash",
        "unlistedDownstream",
        "epoch",
        "recipient",
        "purpose",
        "instance",
        "visit",
        "stateVersion",
        "beforeExpiry",
        "atExpiry",
        "afterExpiry",
        "independentGrant",
    ] {
        let mut q = base.clone();
        let mut workspace_eligible = true;
        match name {
            "allowedDownstream" | "sameSource" => {}
            "unlistedDownstream" => workspace_eligible = false,
            "version" => {
                let mut altered = payload.clone();
                altered["definition_version"] = json!(Uuid::new_v4());
                q["content_digest"] = json!(digest(&altered, &q["binding"]));
            }
            "root" => q["root_instance_id"] = json!(Uuid::new_v4()),
            "hash" => q["content_digest"] = json!("0".repeat(64)),
            "epoch" => {
                q["binding"]["authority_epoch"] =
                    json!(q["binding"]["authority_epoch"].as_i64().unwrap() + 1)
            }
            "recipient" => q["binding"]["recipient_principal_id"] = json!(s.f.owner),
            "purpose" => q["binding"]["purpose"] = json!("another-purpose"),
            "instance" => q["instance_id"] = json!(Uuid::new_v4()),
            "visit" => q["visit_id"] = json!(Uuid::new_v4()),
            "stateVersion" => q["binding"]["workflow_state_version"] = json!(2),
            "beforeExpiry" | "atExpiry" | "afterExpiry" => {
                let short = s.disclosure(SUMMARY, 2).await;
                q = s.projection(short).await.0;
                if name != "beforeExpiry" {
                    let deadline = chrono::DateTime::parse_from_rfc3339(
                        q["binding"]["expires_at"].as_str().unwrap(),
                    )
                    .unwrap();
                    let offset = if name == "atExpiry" { 0 } else { 1 };
                    // Not an assertion about CPU scheduling at an exact tick.
                    // The exact inclusive/exclusive boundary is checked by
                    // half_open_authority_lifetime on the production predicate.
                    sqlx::query("SELECT pg_sleep(GREATEST(0,EXTRACT(EPOCH FROM $1::timestamptz-clock_timestamp())+$2::integer))")
                        .bind(deadline.with_timezone(&chrono::Utc)).bind(offset).execute(&s.pool).await.unwrap();
                }
            }
            "independentGrant" => {
                let binding = s.disclosure(SUMMARY, 300).await;
                q = s.projection(binding).await.0;
                assert!(verdict(s, &q).await);
                sqlx::query("UPDATE workflow_m5_disclosures SET revoked_at=clock_timestamp(),version=version+1 WHERE binding_id=$1")
                    .bind(binding).execute(&s.pool).await.unwrap();
                assert!(sqlx::query("UPDATE workflow_m5_disclosures SET revoked_at=NULL,version=version+1 WHERE binding_id=$1")
                    .bind(binding).execute(&s.pool).await.is_err());
            }
            _ => unreachable!(),
        }
        q["correlation_id"] = json!(Uuid::new_v4());
        let svc = verdict(s, &q).await;
        if name == "unlistedDownstream" {
            assert!(svc, "workspace denial must be independent");
        }
        let result = svc && workspace_eligible;
        observed.insert(format!("core.{name}"), result);
        eprintln!("core.{name}\tworkspace={workspace_eligible}\tsvc={svc}\taccepted={result}");
        if name == "allowedDownstream" {
            assert!(
                !verdict(s, &q).await,
                "a decision correlation is single use"
            );
        }
    }
    assert_eq!(observed.len(), 16);
    for row in rows.lines() {
        let parts: Vec<_> = row.split('\t').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[1], "accepted");
        let result = observed.remove(parts[0]).unwrap();
        assert_eq!(parts[2], result.to_string(), "{}", parts[0]);
    }
    assert!(observed.is_empty());
}
