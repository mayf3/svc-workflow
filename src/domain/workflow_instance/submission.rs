//! Pure checks shared by transition execution and publication witnesses.
//! Instance ownership and visit references remain transaction-local.
use super::errors::ExecuteWorkflowTransitionError;
use uuid::Uuid;

pub(crate) const SUBMISSION_LIMIT: usize = 1_048_576;

/// Validate submission payload size (≤ 1 MiB).
pub(crate) fn validate_submission_size(
    payload: &serde_json::Value,
) -> Result<(), ExecuteWorkflowTransitionError> {
    let serialized = serde_json::to_vec(payload).map_err(|e| {
        ExecuteWorkflowTransitionError::SizeLimitExceeded(format!(
            "submission serialization failed: {}",
            e
        ))
    })?;

    if serialized.len() > SUBMISSION_LIMIT {
        return Err(ExecuteWorkflowTransitionError::SizeLimitExceeded(
            "submission payload exceeds 1 MiB".to_string(),
        ));
    }

    Ok(())
}

/// Pure contract-field validation for RETURN submissions.
///
/// Returns a list of human-readable errors for missing/malformed RETURN
/// contract fields (`rootCauseNodeVisitId`, `reasonCode`, `reason`,
/// optional `relatedSubmissionIds`). Empty list means the payload carries
/// all fields in the correct shape; instance-ownership checks still run
/// against the DB in `validate_return_references`.
///
/// Extracted as a pure function so property-based tests can cover the
/// contract without a database.
pub(crate) fn collect_return_contract_errors(payload: &serde_json::Value) -> Vec<String> {
    let mut contract_errors: Vec<String> = Vec::new();

    // rootCauseNodeVisitId: required, must be a valid UUID
    match payload.get("rootCauseNodeVisitId").and_then(|v| v.as_str()) {
        Some(s) => {
            if Uuid::parse_str(s).is_err() {
                contract_errors.push(format!("rootCauseNodeVisitId is not a valid UUID: '{}'", s));
            }
        }
        None => {
            contract_errors
                .push("rootCauseNodeVisitId is required and must be a valid UUID".to_string());
        }
    }

    // reasonCode / reason: required
    if payload.get("reasonCode").is_none() {
        contract_errors.push("reasonCode is required for RETURN submissions".to_string());
    }
    if payload.get("reason").is_none() {
        contract_errors.push("reason is required for RETURN submissions".to_string());
    }

    // relatedSubmissionIds: optional, but if present must be an array of UUID strings
    match payload.get("relatedSubmissionIds") {
        None => {}
        Some(v) if v.is_array() => {
            for entry in v.as_array().expect("checked is_array") {
                match entry.as_str() {
                    Some(s) => {
                        if Uuid::parse_str(s).is_err() {
                            contract_errors.push(format!(
                                "relatedSubmissionIds entry is not a valid UUID: '{}'",
                                s
                            ));
                        }
                    }
                    None => contract_errors
                        .push("relatedSubmissionIds entries must be strings".to_string()),
                }
            }
        }
        Some(_) => {
            contract_errors.push(
                "relatedSubmissionIds must be an array of UUID strings when present".to_string(),
            );
        }
    }

    contract_errors
}
