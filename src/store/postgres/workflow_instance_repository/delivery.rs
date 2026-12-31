//! CTR-CD-003. This transaction already owns the command, publication
//! scope and current instance. No separate writer can seal an old result.
use crate::domain::{
    definition::{delivery, digest},
    workflow_instance::errors::ExecuteWorkflowTransitionError as Error,
};
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub(super) struct Seal {
    activation: Uuid,
    producer: Uuid,
    author: Uuid,
    input: String,
    artifact: String,
}

#[derive(sqlx::FromRow)]
struct Source {
    activation_id: Uuid,
    producer_principal_id: Uuid,
    product: Value,
    input: Value,
    event_data: Value,
    event_data_digest: String,
}

fn invalid() -> Error {
    Error::SubmissionValidationFailed(
        "delivery requires an independent review of the exact current producer submission".into(),
    )
}
fn storage(_: sqlx::Error) -> Error {
    Error::StorageError("delivery evidence unavailable".into())
}

/// Called with the instance's exact definition version already locked. Only
/// skip the full graph read when there is no reserved key anywhere. This also
/// catches JSON null, nested markers and a mixed *unselected* transition.
pub(super) async fn validate_version(
    tx: &mut Transaction<'_, Postgres>,
    version: Uuid,
    model: i16,
) -> Result<(), Error> {
    use crate::domain::definition::model::{SemanticModelVersion, WorkflowGraph};
    let marked: Option<(Option<Value>,)> = sqlx::query_as(
        r#"SELECT v.context_schema FROM workflow_definition_versions v
            WHERE v.definition_version_id=$1 AND (
                v.context_schema @? '$.**."x-workflow-delivery"' OR EXISTS(
                  SELECT FROM workflow_transition_definitions t
                   WHERE t.definition_version_id=$1
                     AND t.submission_schema @? '$.**."x-workflow-delivery"'))"#,
    )
    .bind(version)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let Some((context_schema,)) = marked else {
        return Ok(());
    };
    let (nodes, transitions) =
        crate::store::postgres::definition_repository::graph_on_tx(tx, version)
            .await
            .map_err(storage)?;
    let graph = WorkflowGraph {
        nodes,
        transitions,
        context_schema,
    };
    let model = SemanticModelVersion::try_from(model).map_err(|_| invalid())?;
    if !delivery::validate(model, &graph).is_empty() {
        return Err(Error::SubmissionValidationFailed(
            "invalid delivery marker in the current definition".into(),
        ));
    }
    Ok(())
}

pub(super) struct Review<'a> {
    pub instance: Uuid,
    pub visit: Uuid,
    pub actor: Uuid,
    pub schema: Option<&'a Value>,
    pub payload: Option<&'a Value>,
    pub primary_terminal: bool,
    pub confirmed_human: bool,
}

pub(super) async fn verify(
    tx: &mut Transaction<'_, Postgres>,
    review: Review<'_>,
) -> Result<Option<Seal>, Error> {
    let Some(schema) = review
        .schema
        .filter(|s| delivery::contains(s, delivery::OPT_IN))
    else {
        return Ok(None);
    };
    if !review.primary_terminal || !delivery::opted_in(schema) || delivery::other_binding(schema) {
        return Err(invalid());
    }
    let claim = review
        .payload
        .and_then(delivery::declaration)
        .ok_or_else(invalid)?;
    let rows: Vec<Source> = sqlx::query_as(
        r#"SELECT d.activation_id,d.producer_principal_id,p.payload AS product,c.payload AS input,
                  e.event_data,e.event_data_digest
             FROM workflow_delivery_sources d
             JOIN workflow_events e ON e.event_id=d.producer_event_id
             JOIN workflow_instances i ON i.workflow_instance_id=d.workflow_instance_id
             JOIN workflow_submissions p ON p.submission_id=d.producer_submission_id
             JOIN workflow_context_revisions c ON c.context_revision_id=d.context_revision_id
            WHERE d.workflow_instance_id=$1 AND i.current_node_visit_id=$2 AND d.review_visit_id=$2
              AND d.reviewer_principal_id=$3 AND d.producer_submission_id=$4
              AND d.input_digest=$5 AND d.artifact_sha256=$6
              AND ((d.review_kind='HUMAN_WORK_ITEM' AND $7)
                 OR (d.review_kind='DISPATCH_INTENT' AND NOT $7))
              AND NOT EXISTS (SELECT FROM workflow_activation_closures x WHERE x.activation_id=d.activation_id)
              AND NOT EXISTS (SELECT FROM workflow_events other
                   WHERE other.workflow_instance_id=i.workflow_instance_id
                     AND other.target_node_visit_id=d.review_visit_id
                     AND other.event_id<>d.producer_event_id AND other.transition_effect IS NOT NULL)
            LIMIT 2"#,
    )
    .bind(review.instance)
    .bind(review.visit)
    .bind(review.actor)
    .bind(claim.producer)
    .bind(claim.input)
    .bind(claim.artifact)
    .bind(review.confirmed_human)
    .fetch_all(&mut **tx)
    .await
    .map_err(storage)?;
    let [source] = rows.as_slice() else {
        return Err(invalid());
    };
    for (value, expected) in [
        (&source.product, claim.artifact),
        (&source.input, claim.input),
        (&source.event_data, source.event_data_digest.as_str()),
    ] {
        if digest::compute_json_digest(value).as_deref() != Ok(expected) {
            return Err(invalid());
        }
    }
    Ok(Some(Seal {
        activation: source.activation_id,
        producer: claim.producer,
        author: source.producer_principal_id,
        input: claim.input.to_owned(),
        artifact: claim.artifact.to_owned(),
    }))
}

impl Seal {
    pub(super) async fn insert(
        self,
        tx: &mut Transaction<'_, Postgres>,
        instance: Uuid,
        event: Uuid,
        reviewer: Uuid,
        submission: Uuid,
    ) -> Result<(), Error> {
        let recorded: Uuid = sqlx::query_scalar(
            "INSERT INTO workflow_acceptances
             (workflow_instance_id,activation_id,terminal_event_id,reviewer_submission_id,
              producer_submission_id,producer_principal_id,reviewer_principal_id,input_digest,artifact_sha256)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING acceptance_id",
        )
        .bind(instance).bind(self.activation).bind(event).bind(submission)
        .bind(self.producer).bind(self.author).bind(reviewer).bind(self.input).bind(self.artifact)
        .fetch_one(&mut **tx).await.map_err(storage)?;
        if recorded.is_nil() {
            return Err(Error::InternalConsistency(
                "missing delivery receipt".into(),
            ));
        }
        super::sealed_wake::enqueue(tx, recorded, instance, event)
            .await.map_err(|_|Error::StorageError("delivery queue unavailable".into()))
    }
}
