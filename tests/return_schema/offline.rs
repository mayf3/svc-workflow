use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn inspect(input: Value, status: i32) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_return-schema-preflight"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&input).unwrap())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(status));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("private-example"));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("private-example"));
    if status == 2 {
        assert!(output.stdout.is_empty());
        Value::Null
    } else {
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

#[test]
fn offline_input_cannot_silently_drop_a_missing_or_misspelled_schema() {
    for edge in [
        json!({"transition_effect":"RETURN"}),
        json!({"transition_effect":"RETURN","submissionSchema":original()}),
        json!({"transition_effect":"RETURN","submission_schema":null,"unexpected":true}),
    ] {
        inspect(json!({"semantic_model_version":3,"transitions":[edge]}), 2);
    }
    let report = inspect(
        json!({"semantic_model_version":3,"transitions":[
            {"transition_effect":"RETURN","submission_schema":{"$ref":"https://example.invalid/private-example"}},
            {"transition_effect":"RETURN","submission_schema":null},
            {"transition_effect":"TERMINATE","submission_schema":original()},
            {"transition_effect":"ADVANCE","submission_schema":original()},
        ]}),
        1,
    );
    assert_eq!(report["out_of_scope"], 3);
    assert_eq!(report["evaluated"], 1);
    assert_eq!(report["findings"][0]["error"], "INVALID_SUBMISSION_SCHEMA");
    for index in 1..4 {
        assert_eq!(
            report["findings"][index]["result"]["classification"],
            "OUT_OF_SCOPE"
        );
    }
    let good = inspect(
        json!({"semantic_model_version":3,"transitions":[
            {"transition_effect":"RETURN","submission_schema":repaired(false)}
        ]}),
        0,
    );
    assert_eq!(
        good["findings"][0]["result"]["classification"],
        "COMPATIBLE"
    );
}

fn boundaries() -> Vec<(Value, Classification)> {
    use Classification::*;
    let mut cases = vec![(original(), Incompatible), (repaired(true), Compatible)];
    for policy in [
        json!({"mode":"reference-only","maxBytes":1}),
        json!({"mode":"reference-only"}),
        json!({"mode":"unknown"}),
        Value::Null,
    ] {
        let mut schema = repaired(false);
        schema["x-control-plane"] = policy;
        cases.push((schema, Unproven));
    }
    for k in ["rootCauseNodeVisitId", "reasonCode", "reason"] {
        for (def, kind) in [
            (json!({"type":"integer"}), Incompatible),
            (json!({"type":"boolean"}), Incompatible),
            (json!({"type":"null"}), Incompatible),
            (json!({"type":["string","boolean"]}), Unproven),
            (json!({"type":"string","pattern":"^x"}), Unproven),
        ] {
            let mut schema = repaired(false);
            schema["properties"][k] = def;
            cases.push((schema, kind));
        }
    }
    for (bounds, kind) in [
        (json!({"type":"string"}), Compatible),
        (json!({"type":"string","minLength":0}), Compatible),
        (json!({"type":"string","maxLength":0}), Incompatible),
        (json!({"type":"string","minLength":320}), Compatible),
        (json!({"type":"string","minLength":321}), Unproven),
    ] {
        for key in ["reason", "reasonCode"] {
            let mut schema = repaired(false);
            schema["properties"][key] = bounds.clone();
            cases.push((schema, kind));
        }
    }
    for (n, kind) in [(1, Compatible), (270000, Unproven)] {
        cases.push((
            json!({"type":"object","required":["items"],"properties":{
                "items":{"type":"array","minItems":n,"items":{"type":"string"}}
            }}),
            kind,
        ));
    }
    // Keep the candidate small enough for the existing HTTP body limit.
    // In the second case escaping the key pushes only the compact witness
    // over its limit, despite the binary form fitting comfortably.
    for (name, kind) in [
        ("a\n\"\\证据".to_owned(), Compatible),
        ("\u{1}".repeat(80_000), Unproven),
    ] {
        let mut schema = json!({"type":"object","required":[name]});
        schema["properties"] =
            json!({(name):{"type":"array","minItems":200_000,"items":{"type":"string"}}});
        cases.push((schema, kind));
    }
    let mut fixed = repaired(false);
    fixed["properties"]["rootCauseNodeVisitId"]["const"] =
        json!("00000000-0000-4000-8000-000000000001");
    cases.push((fixed, Unproven));
    cases.push((json!({"type":"object","allOf":[{}]}), Unproven));
    cases.push((json!({"type":"object","maxProperties":2}), Incompatible));
    cases.push((
        json!({"type":"object","maxProperties":3,"required":["reason","reasonCode"]}),
        Compatible,
    ));
    cases
}

#[tokio::test]
async fn offline_and_locked_http_agree_for_every_boundary_candidate() {
    let svc = Service::start().await;
    let cases = boundaries();
    let edges: Vec<_> = cases
        .iter()
        .map(|(s, _)| json!({"transition_effect":"RETURN","submission_schema":s}))
        .collect();
    let report = inspect(json!({"semantic_model_version":3,"transitions":edges}), 1);
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), cases.len());
    assert_eq!(report["evaluated"], cases.len());
    for (index, (schema, expected)) in cases.into_iter().enumerate() {
        assert_eq!(findings[index]["index"], index);
        assert_eq!(
            findings[index]["result"]["classification"],
            json!(expected),
            "{schema}"
        );
        assert!(findings[index]["result"]["guidance"].is_string());
        let draft = svc.draft().await;
        svc.replace(&draft, "back", schema.clone()).await;
        let before = svc.snapshot(draft.id).await;
        let row = before["edges"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["transition_effect"] == "RETURN")
            .unwrap();
        assert_eq!(row["submission_schema"], schema);
        let response = svc.publish(&draft, &key(), None).await;
        // Captured by the test harness. Use --show-output to join synthetic
        // review evidence to the independent SQL readback by version ID.
        println!(
            "RSC_BOUNDARY {}",
            json!({"id":draft.id, "index":index, "expected":expected,
            "assessed":findings[index]["result"], "http":response.0})
        );
        if expected == Classification::Compatible {
            assert_eq!(response.0, 200, "{schema}: {response:?}");
            assert_eq!(
                svc.snapshot(draft.id).await["version"]["version_status"],
                "PUBLISHED"
            );
        } else {
            assert_blocked(&response);
            assert_eq!(svc.snapshot(draft.id).await, before);
        }
    }
}
