//! Control-plane thinning guard for transition submission payloads.
//!
//! Bound to the thin control-plane slice of mayf3/primitives#38 (merged at
//! `e46a165cf7f9b7504a34029c3b1aef667ba04837`). An edge opts in by declaring
//! the `x-control-plane` extension keyword on its `submission_schema`:
//!
//! ```json
//! { "x-control-plane": { "mode": "reference-only", "maxBytes": 4096 } }
//! ```
//!
//! When declared, submission payloads for that transition must carry
//! lightweight references and digests only: inline body carrier keys are
//! rejected (`inline_body_forbidden`) and the canonical serialization size
//! is bounded (`control_plane_payload_too_large`). The effective bound is
//! the smaller of the schema-declared `maxBytes` (default 4096) and the
//! deployment ceiling `WORKFLOW_POLICY_CONTROL_PLANE_MAX_BYTES` (default
//! 4096). Edges without the keyword are completely untouched, which keeps
//! pre-existing definitions (including the transitional blog v10) fully
//! compatible. Error codes and names are plain engineering terms.

use serde_json::Value;

/// Deployment-default control-plane payload bound in bytes.
pub const CONTROL_PLANE_MAX_BYTES_DEFAULT: u32 = 4096;

/// The submission schema extension keyword that opts an edge into the guard.
pub const CONTROL_PLANE_KEYWORD: &str = "x-control-plane";

/// The only guard mode currently defined.
pub const CONTROL_PLANE_MODE_REFERENCE_ONLY: &str = "reference-only";

/// Environment variable that caps the effective payload bound deployment-wide.
pub const CONTROL_PLANE_CEILING_ENV: &str = "WORKFLOW_POLICY_CONTROL_PLANE_MAX_BYTES";

/// Keys that carry inline body content and are forbidden under
/// `reference-only` policy, at any depth of the payload.
pub const INLINE_BODY_FIELDS: [&str; 6] = [
    "body",
    "bodyBase64",
    "content",
    "bytes",
    "data",
    "payloadBase64",
];

/// Nested scan bound; deeper payloads are treated as not carrying inline
/// bodies (the schema validator and the 1 MiB size limit still apply).
const MAX_SCAN_DEPTH: usize = 16;

/// Deployment-wide ceiling, read once per submission check. Follows the
/// established env-read-with-default pattern of the application policy layer.
pub fn control_plane_ceiling_from_env() -> u32 {
    std::env::var(CONTROL_PLANE_CEILING_ENV)
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|v| *v >= 1)
        .unwrap_or(CONTROL_PLANE_MAX_BYTES_DEFAULT)
}

/// The effective per-edge policy resolved from the schema keyword and the
/// deployment ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlPlanePolicy {
    pub max_bytes: u32,
}

/// A deterministic guard rejection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlPlaneViolation {
    /// Payload carries an inline body carrier key.
    InlineBodyForbidden { field: String },
    /// Canonical JSON serialization exceeds the effective bound.
    PayloadTooLarge { size: usize, limit: u32 },
}

impl ControlPlaneViolation {
    /// Structured error code surfaced as a 422 by the HTTP adapter.
    pub fn code(&self) -> &'static str {
        match self {
            ControlPlaneViolation::InlineBodyForbidden { .. } => "inline_body_forbidden",
            ControlPlaneViolation::PayloadTooLarge { .. } => "control_plane_payload_too_large",
        }
    }
}

/// Resolve the policy from a submission schema. `None` when the schema does
/// not opt in (no keyword, unknown mode, or malformed keyword).
pub fn parse_policy(schema: &Value, ceiling: u32) -> Option<ControlPlanePolicy> {
    let keyword = schema.get(CONTROL_PLANE_KEYWORD)?;
    let mode = keyword.get("mode").and_then(|m| m.as_str())?;
    if mode != CONTROL_PLANE_MODE_REFERENCE_ONLY {
        return None;
    }
    let declared = keyword
        .get("maxBytes")
        .and_then(|v| v.as_u64())
        .map(|v| v.min(u64::from(u32::MAX)) as u32)
        .unwrap_or(CONTROL_PLANE_MAX_BYTES_DEFAULT);
    let max_bytes = declared.min(ceiling.max(1));
    Some(ControlPlanePolicy { max_bytes })
}

fn find_inline_field(value: &Value, depth: usize) -> Option<String> {
    if depth > MAX_SCAN_DEPTH {
        return None;
    }
    match value {
        Value::Object(map) => {
            for key in map.keys() {
                if INLINE_BODY_FIELDS.contains(&key.as_str()) {
                    return Some(key.clone());
                }
            }
            for child in map.values() {
                if let Some(hit) = find_inline_field(child, depth + 1) {
                    return Some(hit);
                }
            }
            None
        }
        Value::Array(items) => items
            .iter()
            .find_map(|item| find_inline_field(item, depth + 1)),
        _ => None,
    }
}

/// Canonical serialization size in bytes (matches how submissions are stored).
pub fn serialized_size(value: &Value) -> usize {
    serde_json::to_vec(value)
        .map(|bytes| bytes.len())
        .unwrap_or(usize::MAX)
}

/// Enforce the policy against a submission payload: inline carrier keys are
/// rejected first (deterministic order), then the byte bound.
pub fn enforce(policy: &ControlPlanePolicy, payload: &Value) -> Result<(), ControlPlaneViolation> {
    if let Some(field) = find_inline_field(payload, 0) {
        return Err(ControlPlaneViolation::InlineBodyForbidden { field });
    }
    let size = serialized_size(payload);
    if size > policy.max_bytes as usize {
        return Err(ControlPlaneViolation::PayloadTooLarge {
            size,
            limit: policy.max_bytes,
        });
    }
    Ok(())
}

/// One-stop entry for the transition paths: no-op for schemas that do not
/// opt in, deterministic rejection otherwise.
pub fn enforce_submission_policy(
    schema: &Option<Value>,
    payload: &Value,
) -> Result<(), ControlPlaneViolation> {
    let Some(schema) = schema else {
        return Ok(());
    };
    let Some(policy) = parse_policy(schema, control_plane_ceiling_from_env()) else {
        return Ok(());
    };
    enforce(&policy, payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reference_payload() -> Value {
        json!({
            "implementationSummary": " shipped the reference exchange ",
            "gitBranchOrPrUrl": "https://github.com/mayf3/svc-workflow/pull/1",
            "gitCommitSha": "e46a165cf7f9b7504a34029c3b1aef667ba04837",
            "testExitCodeZero": true,
            "evidenceRefs": [{
                "artifactId": "blog-outline",
                "sha256": "3b5d2f3c4cf4e46bef4e7b8b6c9c1ad0e2f3a4b5c6d7e8f90123456789abcdef",
                "mediaType": "application/json",
            }],
        })
    }

    fn schema_with(bound: u32) -> Value {
        json!({
            "type": "object",
            "x-control-plane": {"mode": "reference-only", "maxBytes": bound},
        })
    }

    #[test]
    fn no_keyword_means_no_policy() {
        let schema = json!({"type": "object", "properties": {"body": {"type": "string"}}});
        assert!(parse_policy(&schema, 4096).is_none());
        assert!(enforce_submission_policy(&Some(schema), &json!({"body": "x"})).is_ok());
    }

    #[test]
    fn unknown_mode_is_ignored() {
        let schema = json!({"x-control-plane": {"mode": "inline-body"}});
        assert!(parse_policy(&schema, 4096).is_none());
    }

    #[test]
    fn declared_bound_is_used_when_under_ceiling() {
        let policy = parse_policy(&schema_with(64), 4096).expect("policy");
        assert_eq!(policy.max_bytes, 64);
    }

    #[test]
    fn declared_bound_is_capped_by_ceiling() {
        let policy = parse_policy(&schema_with(8192), 4096).expect("policy");
        assert_eq!(policy.max_bytes, 4096);
    }

    #[test]
    fn missing_max_bytes_falls_back_to_default() {
        let schema = json!({"x-control-plane": {"mode": "reference-only"}});
        let policy = parse_policy(&schema, 4096).expect("policy");
        assert_eq!(policy.max_bytes, CONTROL_PLANE_MAX_BYTES_DEFAULT);
    }

    #[test]
    fn reference_payload_passes() {
        let policy = parse_policy(&schema_with(4096), 4096).expect("policy");
        enforce(&policy, &reference_payload()).expect("clean reference payload");
    }

    #[test]
    fn top_level_inline_body_is_rejected() {
        let policy = parse_policy(&schema_with(4096), 4096).expect("policy");
        let mut payload = reference_payload();
        payload["body"] = json!("large document body");
        let violation = enforce(&policy, &payload).expect_err("inline body");
        assert_eq!(violation.code(), "inline_body_forbidden");
        assert_eq!(
            violation,
            ControlPlaneViolation::InlineBodyForbidden {
                field: "body".to_string(),
            }
        );
    }

    #[test]
    fn nested_inline_base64_is_rejected() {
        let policy = parse_policy(&schema_with(4096), 4096).expect("policy");
        let payload = json!({"evidenceRefs": [{"mediaType": {"content": "x"}}]});
        let violation = enforce(&policy, &payload).expect_err("nested content");
        assert_eq!(
            violation,
            ControlPlaneViolation::InlineBodyForbidden {
                field: "content".to_string(),
            }
        );
    }

    #[test]
    fn oversized_payload_is_rejected_with_size() {
        let policy = parse_policy(&schema_with(64), 4096).expect("policy");
        let violation = enforce(&policy, &reference_payload()).expect_err("oversized");
        match violation {
            ControlPlaneViolation::PayloadTooLarge { size, limit } => {
                assert_eq!(limit, 64);
                assert!(size > 64);
            }
            other => panic!("unexpected violation: {other:?}"),
        }
    }

    #[test]
    fn none_schema_is_a_no_op() {
        assert!(enforce_submission_policy(&None, &json!({"body": "x"})).is_ok());
    }
}
