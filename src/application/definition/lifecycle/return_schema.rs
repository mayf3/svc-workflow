//! Model 3 RETURN publication admission (CTR-SD-005, CTR-RSC-001..003).
//!
//! The offline reader and the locked writer use the same check. Detailed
//! findings are local to the holder of the candidate, never HTTP diagnostics.
use crate::domain::definition::{
    control_plane,
    error::{DefinitionError, GraphValidationError},
    model::{SemanticModelVersion, TransitionDefinition},
    prerequisite,
};
use crate::domain::enums::TransitionEffect;
use crate::domain::workflow_instance::submission::{
    collect_return_contract_errors, validate_submission_size,
};
use serde::Serialize;
use serde_json::Value;

mod shape;
mod witness;

#[derive(Debug, PartialEq, Eq, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Classification {
    OutOfScope,
    Compatible,
    Incompatible,
    Unproven,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy, Serialize)]
pub struct Assessment {
    pub classification: Classification,
    pub reason: &'static str,
    pub guidance: &'static str,
}

impl Assessment {
    const fn new(
        classification: Classification,
        reason: &'static str,
        guidance: &'static str,
    ) -> Self {
        Self {
            classification,
            reason,
            guidance,
        }
    }
}

use Classification::{Compatible, Incompatible, OutOfScope, Unproven};

const UNSUPPORTED: Assessment = Assessment::new(
    Unproven,
    "UNSUPPORTED_SCHEMA",
    "Review the unproved constraints without dropping business requirements.",
);
const RESOURCE: Assessment = Assessment::new(
    Unproven,
    "WITNESS_BUDGET",
    "Check safe integer bounds, minimum lengths, compact JSON and JSONB sizes.",
);
const BOUNDS: Assessment = Assessment::new(
    Incompatible,
    "EMPTY_REQUIRED_RANGE",
    "Make each required range satisfiable, including nonempty reasons.",
);

// The extra publication pass must never load a URI, even if a dialect or
// a nested ID changes how an otherwise local fragment would be resolved.
struct LocalOnly;

impl jsonschema::Retrieve for LocalOnly {
    fn retrieve(
        &self,
        _: &jsonschema::Uri<String>,
    ) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        Err("external schema retrieval is disabled".into())
    }
}

fn rejection() -> GraphValidationError {
    // Deliberately generic. The public static message and replay decoder are unchanged.
    GraphValidationError::new(
        "INVALID_SUBMISSION_SCHEMA",
        "RETURN submission schema did not pass publication checks",
    )
}

/// Inspect an original, unprojected edge. Invalid schemas retain the existing
/// schema error path. An out-of-scope edge provides no compatibility evidence.
/// This does not validate authority, actual visit ownership or the rest of a graph.
pub fn assess(
    model: SemanticModelVersion,
    effect: TransitionEffect,
    schema: &Option<Value>,
) -> Result<Assessment, GraphValidationError> {
    let (SemanticModelVersion::VisitActivation, TransitionEffect::Return, Some(raw)) =
        (model, effect, schema)
    else {
        return Ok(Assessment::new(
            OutOfScope,
            "NOT_SCHEMA_RETURN",
            "Apply the original model and transition rules.",
        ));
    };
    if prerequisite::contains_marker(raw) {
        return Err(rejection());
    }
    // Reuse the original syntax and local-reference gate, including when a
    // repository caller bypasses service preparation. Never resolve external refs.
    super::validation::check_schema_input(raw).map_err(|_| rejection())?;
    let validator = jsonschema::options()
        .with_retriever(LocalOnly)
        .build(raw)
        .map_err(|_| rejection())?;
    let payload = match shape::plan(raw).and_then(witness::build) {
        Ok(value) => value,
        Err(finding) => return Ok(finding),
    };

    // Only an unconstrained string or a uuid string is allowed for the visit.
    // No supported assertion couples it to any other field. Replacing the
    // example with any canonical UUID preserves format, contents of all
    // business fields, length, JSON escaping, alignment and the two size bounds.
    if validate_submission_size(&payload).is_err()
        || control_plane::enforce_submission_policy(schema, &payload).is_err()
        || !validator.is_valid(&payload)
        || !collect_return_contract_errors(&payload).is_empty()
    {
        return Ok(Assessment::new(
            Unproven,
            "WITNESS_REJECTED",
            "Check the complete minimal submission against the original constraints.",
        ));
    }
    Ok(Assessment::new(
        Compatible,
        "WITNESS_VERIFIED",
        "Verify actual references, authority and business data at execution.",
    ))
}

/// Publish only after the committed candidate has been locked and its digest
/// and expected revision have been verified. Never expose offline findings.
pub(crate) fn validate_publication(
    model: SemanticModelVersion,
    edges: &[TransitionDefinition],
) -> Result<(), DefinitionError> {
    let mut blocked = false;
    for edge in edges {
        let result = assess(model, edge.transition_effect, &edge.submission_schema)
            .map_err(|e| DefinitionError::GraphValidationFailed(vec![e]))?;
        blocked |= matches!(result.classification, Incompatible | Unproven);
    }
    if blocked {
        return Err(DefinitionError::GraphValidationFailed(vec![rejection()]));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
