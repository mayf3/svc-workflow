//! Structural receipt binding (CTR-CD-003). Only an independent reviewer
//! asserts that the product is acceptable. The service verifies its identity.
use super::{
    error::GraphValidationError,
    model::{SemanticModelVersion, WorkflowGraph},
};
use crate::domain::enums::{NodeType, TransitionEffect};
use serde_json::Value;
use uuid::Uuid;

pub(crate) const OPT_IN: &str = "x-workflow-delivery";
const OTHER: [&str; 2] = [
    "x-workflow-delivery-binding-v1",
    "x-workflow-delivery-stage-v1",
];

pub(crate) fn contains(value: &Value, name: &str) -> bool {
    match value {
        Value::Object(m) => m.contains_key(name) || m.values().any(|v| contains(v, name)),
        Value::Array(a) => a.iter().any(|v| contains(v, name)),
        _ => false,
    }
}

pub(crate) fn opted_in(schema: &Value) -> bool {
    schema.get(OPT_IN).and_then(Value::as_u64) == Some(1)
        && schema
            .as_object()
            .is_some_and(|m| !m.values().any(|v| contains(v, OPT_IN)))
}

pub(crate) fn other_binding(schema: &Value) -> bool {
    OTHER.iter().any(|name| contains(schema, name))
}

pub(crate) fn validate(
    model: SemanticModelVersion,
    graph: &WorkflowGraph,
) -> Vec<GraphValidationError> {
    let mut errors = Vec::new();
    if graph
        .context_schema
        .as_ref()
        .is_some_and(|s| contains(s, OPT_IN))
    {
        errors.push(GraphValidationError::new(
            "DELIVERY_MARKER_MISPLACED",
            "delivery marker is not permitted in a context schema",
        ));
    }
    let mixed = graph
        .context_schema
        .iter()
        .chain(
            graph
                .transitions
                .iter()
                .filter_map(|t| t.submission_schema.as_ref()),
        )
        .any(other_binding);
    for edge in &graph.transitions {
        let Some(schema) = edge.submission_schema.as_ref() else {
            continue;
        };
        if !contains(schema, OPT_IN) {
            continue;
        }
        if mixed
            || !opted_in(schema)
            || model != SemanticModelVersion::VisitActivation
            || !matches!(edge.transition_effect, TransitionEffect::Advance)
            || !graph.nodes.iter().any(|n| {
                n.node_id == edge.source_node_id
                    && n.node_type == NodeType::TASK
                    && n.primary_advance_transition_id == Some(edge.transition_id)
            })
            || !graph
                .nodes
                .iter()
                .any(|n| n.node_id == edge.target_node_id && n.node_type == NodeType::TERMINAL)
        {
            errors.push(GraphValidationError::new(
                "INVALID_DELIVERY_MARKER",
                "expected an unmixed root marker on a model 3 primary TASK to TERMINAL advance",
            ));
        }
    }
    errors
}

#[derive(Debug, PartialEq)]
pub(crate) struct Declaration<'a> {
    pub producer: Uuid,
    pub input: &'a str,
    pub artifact: &'a str,
}

pub(crate) fn declaration(payload: &Value) -> Option<Declaration<'_>> {
    let row = payload.get("deliveryAttestation")?.as_object()?;
    if row.len() != 4 || row.get("verdict")?.as_str()? != "PASS" {
        return None;
    }
    let id = row.get("producerSubmissionId")?.as_str()?;
    let producer = Uuid::parse_str(id).ok()?;
    let input = row.get("inputDigest")?.as_str()?;
    let artifact = row.get("artifactSha256")?.as_str()?;
    if producer.is_nil()
        || producer.to_string() != id
        || input == artifact
        || ![input, artifact].iter().all(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
    {
        return None;
    }
    Some(Declaration {
        producer,
        input,
        artifact,
    })
}
