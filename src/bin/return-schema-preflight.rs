//! Local-only review of an unprojected snapshot. Reads stdin, writes a
//! bounded vocabulary of findings by input position. No DB or service access.
//! See docs/return-schema-preflight.md for the input and exit status contract.
use serde::Deserialize;
use serde_json::{json, Value};
use std::io;
use std::process::ExitCode;
use svc_workflow::{
    application::definition::return_schema::{assess, Classification},
    domain::{definition::model::SemanticModelVersion, enums::TransitionEffect},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Candidate {
    semantic_model_version: SemanticModelVersion,
    transitions: Vec<Edge>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    transition_effect: TransitionEffect,
    // Mandatory member. Use JSON null for an absent schema. Missing or
    // incorrectly named members must not turn a candidate into a silent skip.
    submission_schema: Value,
}

fn main() -> ExitCode {
    if std::env::args_os().len() != 1 {
        eprintln!(
            "Usage: return-schema-preflight < candidate.json (see docs/return-schema-preflight.md)"
        );
        return ExitCode::from(2);
    }
    let Ok(input) = serde_json::from_reader::<_, Candidate>(io::stdin().lock()) else {
        eprintln!("Invalid input. Supply the unprojected snapshot described in docs/return-schema-preflight.md.");
        return ExitCode::from(2);
    };
    let mut blocked = false;
    let mut skipped = 0;
    let mut findings = Vec::new();
    for (index, edge) in input.transitions.into_iter().enumerate() {
        let schema = (!edge.submission_schema.is_null()).then_some(edge.submission_schema);
        match assess(
            input.semantic_model_version,
            edge.transition_effect,
            &schema,
        ) {
            Ok(result) => {
                match result.classification {
                    Classification::Incompatible | Classification::Unproven => blocked = true,
                    Classification::OutOfScope => skipped += 1,
                    Classification::Compatible => {}
                }
                findings.push(json!({"index": index, "result": result}));
            }
            Err(_) => {
                blocked = true;
                findings.push(json!({"index": index, "error": "INVALID_SUBMISSION_SCHEMA",
                    "guidance": "Resolve existing schema syntax, annotation and reference errors first."}));
            }
        }
    }
    let report = json!({
        "evaluated": findings.len() - skipped,
        "out_of_scope": skipped,
        "findings": findings
    });
    if serde_json::to_writer(io::stdout().lock(), &report).is_err() {
        return ExitCode::from(2);
    }
    ExitCode::from(u8::from(blocked))
}
