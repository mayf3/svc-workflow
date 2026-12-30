use super::super::{
    query_authorized_actions::transition_identity_state, transition_validation as native,
};
use super::material::Material;
use super::{digest, missing, read_tx, sha, storage, unavailable, Actor, MaterialAuthority, Tx};
use crate::auth::work_item::Confirmation;
use crate::domain::workflow_instance::errors::ExecuteWorkflowTransitionError as TransitionError;
use crate::http::error::ApiError;
use crate::store::postgres::decision_handoff;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub(super) struct Task {
    pub activation_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub definition_version_id: Uuid,
    pub node_visit_id: Uuid,
    pub workflow_state_version: i32,
    node_id: Uuid,
    title: String,
    instructions: Option<String>,
    context: Option<Value>,
    bound: bool,
    artifact_id: Option<String>,
    artifact_version: Option<String>,
    artifact_digest: Option<String>,
    active_version: bool,
}

#[derive(Serialize)]
struct Item {
    item_key: String,
    activation_id: Uuid,
    workflow_instance_id: Uuid,
    definition_version_id: Uuid,
    node_visit_id: Uuid,
    workflow_state_version: i32,
    title: String,
    instructions: Option<String>,
    requires_verification: bool,
    options: Vec<OptionView>,
}

#[derive(Serialize)]
struct OptionView {
    transition_id: Uuid,
    effect: String,
    consequence: String,
    material: Option<Material>,
    submission_digest: Option<String>,
    action_digest: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FixedOption {
    material: Requirement,
    // Explicit null means that this edge requires no submission. Missing is pending.
    submission: Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Requirement {
    None,
    Required,
}

#[derive(sqlx::FromRow)]
struct Edge {
    transition_id: Uuid,
    effect: String,
    consequence: String,
    declaration: Option<Value>,
    submission_schema: Option<Value>,
    target_metadata: Option<Value>,
}

// The issuer consults the same projection without manufacturing a token
// or a signed Actor. This coordinate alone never authorizes a write.
pub(super) struct Subject {
    pub principal: Uuid,
    pub domain: Uuid,
    pub epoch: i64,
}
impl From<&Actor> for Subject {
    fn from(a: &Actor) -> Self {
        Self {
            principal: a.principal,
            domain: a.domain,
            epoch: a.epoch,
        }
    }
}

pub(super) async fn tasks(
    tx: &mut Tx<'_>,
    actor: &Subject,
    activation: Option<Uuid>,
) -> Result<Vec<Task>, ApiError> {
    sqlx::query_as(
      "SELECT a.activation_id,w.workflow_instance_id,w.definition_version_id,
              v.node_visit_id,w.workflow_state_version,n.node_id,n.display_name AS title,n.instructions,
              c.payload AS context,w.require_artifact_binding AS bound,
              w.artifact_id,w.artifact_version,w.artifact_digest,
              (dv.version_status IN ('PUBLISHED','DEPRECATED') AND dv.revoked_at IS NULL) AS active_version
       FROM workflow_activations a JOIN workflow_instances w USING(workflow_instance_id)
       JOIN workflow_definition_versions dv ON dv.definition_version_id=w.definition_version_id
       JOIN workflow_definitions d ON d.workflow_definition_id=dv.workflow_definition_id AND d.domain_id=w.domain_id
       JOIN workflow_node_visits v ON v.node_visit_id=a.node_visit_id
          AND v.node_visit_id=w.current_node_visit_id AND v.workflow_instance_id=w.workflow_instance_id
       JOIN workflow_node_definitions n ON v.node_id=n.node_id AND n.definition_version_id=w.definition_version_id
       LEFT JOIN workflow_context_revisions c ON c.context_revision_id=w.current_context_revision_id
          AND c.workflow_instance_id=w.workflow_instance_id
       WHERE w.domain_id=$1 AND a.owner_principal_id=$2 AND v.assignee_principal_id=$2
          AND a.activation_kind='HUMAN_WORK_ITEM' AND n.node_type='TASK' AND dv.semantic_model_version=3
          AND w.semantic_model_version=3 AND NOT w.cancelled AND w.archived_at IS NULL
          AND ($3::uuid IS NULL OR a.activation_id=$3)
          AND NOT EXISTS (SELECT FROM workflow_activation_closures x WHERE x.activation_id=a.activation_id)
       ORDER BY a.activation_id"
    ).bind(actor.domain).bind(actor.principal).bind(activation)
     .fetch_all(&mut **tx).await.map_err(storage)
}

impl Task {
    fn pointer(&self, req: &Requirement) -> Option<Option<Material>> {
        let frozen = self.context.as_ref()?.get("workItemMaterial");
        let from_context = match frozen {
            None => None,
            Some(v) => Some(serde_json::from_value::<Material>(v.clone()).ok()?),
        };
        let from_instance = match (
            &self.artifact_id,
            &self.artifact_version,
            &self.artifact_digest,
        ) {
            (None, None, None) => None,
            (Some(id), Some(ver), Some(hash)) => Some(Material {
                entity_id: id.clone(),
                revision: ver.clone(),
                sha256: hash.clone(),
            }),
            _ => return None,
        };
        if from_context.is_some() && from_instance.is_some() && from_instance != from_context {
            return None;
        }
        match (req, from_instance.or(from_context)) {
            (Requirement::None, None) if !self.bound => Some(None),
            (Requirement::Required, Some(m)) if m.valid() => Some(Some(m)),
            _ => None,
        }
    }

    async fn cleared(&self, tx: &mut Tx<'_>) -> Result<bool, ApiError> {
        if !self.active_version || self.context.is_none() {
            return Ok(false);
        }
        let blocked: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM workflow_assistance_cases c WHERE c.node_visit_id=$1
                AND (c.status IN ('OWNER_PENDING','HUMAN_REQUIRED') OR EXISTS
                 (SELECT FROM workflow_operation_effects e WHERE e.case_id=c.assistance_case_id
                  AND e.state IN ('UNKNOWN','PREPARED','STARTED'))))",
        )
        .bind(self.node_visit_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(storage)?;
        if blocked {
            return Ok(false);
        }
        // CTR-ADH-005: a question by itself says nothing about how the case
        // was resolved. Accept the original, independent owner receipt only
        // with its exact committed event. A linked answer has its own proof.
        let rows: Vec<(Uuid,Uuid,Option<Uuid>,bool)> = sqlx::query_as(
            "SELECT c.assistance_case_id,q.question_id,l.verification_receipt_id,
                    EXISTS (
                      SELECT FROM workflow_command_receipts r
                      JOIN workflow_events e USING(command_id)
                      JOIN workflow_instances w ON w.workflow_instance_id=e.workflow_instance_id
                      WHERE r.command_id=c.resolution_command_id AND c.status='RESOLVED'
                        AND r.command_type='RESOLVE_WORKFLOW_ASSISTANCE'
                        AND r.receipt_status='COMPLETED' AND r.response_status=200
                        AND r.principal_id=c.resolved_by_principal_id
                        AND e.actor_principal_id=r.principal_id AND e.event_type='ASSISTANCE_RESOLVED'
                        AND e.workflow_instance_id=c.workflow_instance_id AND w.domain_id=q.domain_id
                        AND e.source_node_visit_id=c.node_visit_id AND e.target_node_visit_id=c.node_visit_id
                        AND q.node_visit_id=c.node_visit_id AND q.workflow_instance_id=c.workflow_instance_id
                        AND e.event_sequence=e.new_workflow_state_version AND e.event_sequence<=w.workflow_state_version
                        AND e.event_data->>'assistanceCaseId'=c.assistance_case_id::text
                        AND e.event_data->>'newStatus'='RESOLVED'
                        AND NOT (r.response_body ? 'humanGateResolutionLink')
                        AND r.response_body->>'status'='RESOLVED'
                        AND r.response_body->>'assistanceCaseId'=c.assistance_case_id::text
                        AND r.response_body->>'workflowInstanceId'=c.workflow_instance_id::text
                        AND r.response_body->>'nodeVisitId'=c.node_visit_id::text
                        AND r.response_body->>'workflowStateVersion'=e.new_workflow_state_version::text
                        AND r.response_body->>'eventSequence'=e.event_sequence::text
                    ) AS independently_resolved
               FROM workflow_assistance_cases c JOIN workflow_decision_questions q
                 ON q.assistance_case_id=c.assistance_case_id
               LEFT JOIN workflow_decision_resolution_links l ON l.question_id=q.question_id
              WHERE c.node_visit_id=$1 AND c.workflow_instance_id=$2",
        )
        .bind(self.node_visit_id)
        .bind(self.workflow_instance_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(storage)?;
        for (case, question, receipt, independent) in rows {
            let Some(id) = receipt else {
                if independent {
                    continue;
                }
                return Ok(false);
            };
            if decision_handoff::load_resolution_link(tx, case, question, id, None)
                .await?
                .is_none()
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    async fn edges(&self, tx: &mut Tx<'_>, selected: Option<Uuid>) -> Result<Vec<Edge>, ApiError> {
        sqlx::query_as(
            "SELECT t.transition_id,t.transition_effect::text AS effect,t.display_name AS consequence,
              t.metadata->'humanWorkItem' AS declaration,t.submission_schema,k.metadata AS target_metadata
              FROM workflow_transition_definitions t JOIN workflow_node_definitions k
                ON k.node_id=t.target_node_id AND t.definition_version_id=k.definition_version_id
             WHERE t.source_node_id=$1 AND t.definition_version_id=$2
               AND ($3::uuid IS NULL OR t.transition_id=$3) ORDER BY t.transition_id"
        ).bind(self.node_id).bind(self.definition_version_id).bind(selected)
         .fetch_all(&mut **tx).await.map_err(storage)
    }
}

fn gate<T>(r: Result<T, TransitionError>) -> Result<Option<T>, ApiError> {
    match r {
        Ok(t) => Ok(Some(t)),
        Err(TransitionError::StorageError(_) | TransitionError::InternalConsistency(_)) => {
            Err(unavailable())
        }
        Err(_) => Ok(None),
    }
}

struct Selection {
    view: OptionView,
    submission: Option<Value>,
}

impl Task {
    async fn choice(
        &self,
        tx: &mut Tx<'_>,
        actor: &Subject,
        e: Edge,
        max_returns: u32,
        writing: bool,
    ) -> Result<Option<Selection>, ApiError> {
        let Some(declaration) = e.declaration else {
            return Ok(None);
        };
        let Ok(spec) = serde_json::from_value::<FixedOption>(declaration) else {
            return Ok(None);
        };
        let Some(material) = self.pointer(&spec.material) else {
            return Ok(None);
        };
        if e.consequence.trim().is_empty() {
            return Ok(None);
        }
        let identity = transition_identity_state(
            tx,
            self.workflow_instance_id,
            actor.domain,
            self.context.as_ref(),
            actor.principal,
            e.transition_id,
            max_returns,
        )
        .await;
        let target = match identity {
            Err(err @ TransitionError::ReturnPolicyExhausted { .. }) if writing => {
                return Err(ApiError::from_transition(err))
            }
            result => match gate(result)? {
                Some(v) => v,
                None => return Ok(None),
            },
        };
        let submission = (!spec.submission.is_null()).then_some(spec.submission);
        if let Some(v) = submission.as_ref() {
            if native::validate_submission_size(v).is_err()
                || native::validate_control_plane_policy(&e.submission_schema, v).is_err()
                || native::validate_submission_schema(&e.submission_schema, v).is_err()
                || (e.effect == "RETURN"
                    && gate(
                        native::validate_return_references(tx, v, self.workflow_instance_id).await,
                    )?
                    .is_none())
            {
                return Ok(None);
            }
        } else if e.submission_schema.is_some() {
            return Ok(None);
        }
        if gate(
            native::validate_transition_hard_gates(
                tx,
                self.workflow_instance_id,
                e.target_metadata.as_ref(),
                submission.as_ref(),
                actor.principal,
                target,
            )
            .await,
        )?
        .is_none()
        {
            return Ok(None);
        }
        let submission_digest = submission.as_ref().map(digest).transpose()?;
        let m = material.as_ref();
        let action_digest = digest(&json!([
            "hwi/1",
            actor.domain,
            actor.principal,
            actor.epoch.to_string(),
            self.workflow_instance_id,
            self.definition_version_id,
            self.node_visit_id,
            self.activation_id,
            self.workflow_state_version.to_string(),
            e.transition_id,
            e.effect,
            m.map(|v| &v.entity_id),
            m.map(|v| &v.revision),
            m.map(|v| &v.sha256),
            submission_digest
        ]))?;
        Ok(Some(Selection {
            view: OptionView {
                transition_id: e.transition_id,
                effect: e.effect,
                consequence: e.consequence,
                material,
                submission_digest,
                action_digest,
            },
            submission,
        }))
    }
}

impl Task {
    async fn view(
        &self,
        tx: &mut Tx<'_>,
        actor: &Subject,
        max: u32,
        authority: &MaterialAuthority,
    ) -> Result<Item, ApiError> {
        let mut options = Vec::new();
        if self.cleared(tx).await? {
            let mut current = None;
            for edge in self.edges(tx, None).await? {
                let Some(selection) = self.choice(tx, actor, edge, max, false).await? else {
                    continue;
                };
                if let Some(m) = &selection.view.material {
                    // Every option refers to the same frozen entity on this task.
                    if current.is_none() {
                        current = Some(
                            authority
                                .verify(m, actor.domain, self.activation_id, None)
                                .await,
                        )
                    }
                    if current != Some(true) {
                        continue;
                    }
                }
                options.push(selection.view);
            }
        }
        Ok(Item {
            item_key: format!("work-item:{}", self.activation_id),
            activation_id: self.activation_id,
            workflow_instance_id: self.workflow_instance_id,
            definition_version_id: self.definition_version_id,
            node_visit_id: self.node_visit_id,
            workflow_state_version: self.workflow_state_version,
            title: self.title.clone(),
            instructions: self.instructions.clone(),
            requires_verification: options.is_empty(),
            options,
        })
    }

    pub(super) async fn grant_option(
        &self,
        tx: &mut Tx<'_>,
        subject: &Subject,
        selected: Uuid,
        max: u32,
        authority: &MaterialAuthority,
    ) -> Result<Value, ApiError> {
        let item = self.view(tx, subject, max, authority).await?;
        let option = item
            .options
            .iter()
            .find(|o| o.transition_id == selected)
            .ok_or_else(missing)?;
        let m = option.material.as_ref();
        Ok(
            json!({"activationId":item.activation_id,"transitionId":selected,
            "instanceId":item.workflow_instance_id,"definitionVersionId":item.definition_version_id,
            "visitId":item.node_visit_id,"stateVersion":item.workflow_state_version,"effect":option.effect,
            "entityId":m.map(|x|&x.entity_id),"revision":m.map(|x|&x.revision),
            "sha256":m.map(|x|&x.sha256),"submissionDigest":option.submission_digest,
            "questionSha256":digest(&json!(item))?}),
        )
    }

    pub(super) async fn confirmed(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        c: &Confirmation,
        max: u32,
        authority: &MaterialAuthority,
    ) -> Result<Option<Value>, ApiError> {
        if self.workflow_instance_id != c.workflow_instance_id
            || self.activation_id != c.activation_id
            || self.node_visit_id != c.node_visit_id
            || self.definition_version_id != c.definition_version_id
            || self.workflow_state_version != c.expected_state_version
        {
            return Err(super::conflict());
        }
        if !self.cleared(tx).await? {
            return Err(super::reject());
        }
        let edge = self
            .edges(tx, Some(c.transition_id))
            .await?
            .pop()
            .ok_or_else(super::conflict)?;
        let s = self
            .choice(tx, &actor.into(), edge, max, true)
            .await?
            .ok_or_else(super::reject)?;
        if c.action_digest != s.view.action_digest
            || c.submission_digest != s.view.submission_digest
            || c.entity_id.as_ref() != s.view.material.as_ref().map(|m| &m.entity_id)
            || c.revision.as_ref() != s.view.material.as_ref().map(|m| &m.revision)
            || c.sha256.as_ref() != s.view.material.as_ref().map(|m| &m.sha256)
        {
            return Err(super::conflict());
        }
        match (s.view.material, c.material_lock_id) {
            (None, None) => {}
            (Some(m), Some(id)) if !id.is_nil() => {
                if !authority
                    .verify(
                        &m,
                        actor.domain,
                        c.activation_id,
                        Some((&c.action_digest, &c.idempotency_key, id)),
                    )
                    .await
                {
                    return Err(unavailable());
                }
            }
            _ => return Err(super::reject()),
        }
        Ok(s.submission)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Page {
    pub domain_id: Uuid,
    limit: Option<usize>,
    offset: Option<usize>,
    snapshot_id: Option<String>,
}

pub(crate) async fn list(
    pool: &PgPool,
    actor: &Actor,
    page: Page,
    max: u32,
    authority: &MaterialAuthority,
) -> Result<Value, ApiError> {
    if actor.domain != page.domain_id {
        return Err(missing());
    }
    let mut tx = read_tx(pool, actor).await?;
    let limit = page.limit.unwrap_or(100);
    let offset = page.offset.unwrap_or_default();
    if !(1..=200).contains(&limit) || page.snapshot_id.as_ref().is_some_and(|s| !sha(s)) {
        return Err(ApiError::bad_request(
            "invalid_page",
            "invalid range or snapshot",
        ));
    }
    let mut items = Vec::new();
    for task in tasks(&mut tx, &actor.into(), None).await? {
        items.push(task.view(&mut tx, &actor.into(), max, authority).await?);
    }
    if items
        .windows(2)
        .any(|pair| pair[0].item_key >= pair[1].item_key)
    {
        return Err(unavailable());
    }
    let snapshot = digest(&json!([
        "human-work-items/1",
        actor.domain,
        actor.principal,
        actor.client,
        actor.epoch.to_string(),
        items
    ]))?;
    if (offset != 0 && page.snapshot_id.is_none())
        || page.snapshot_id.is_some_and(|s| s != snapshot)
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "stale_snapshot",
            "restart from the first page",
        ));
    }
    let total = items.len();
    if offset > total {
        return Err(ApiError::bad_request(
            "invalid_offset",
            "offset exceeds total",
        ));
    }
    let end = offset.saturating_add(limit).min(total);
    super::authorize(&mut tx, actor, false).await?;
    tx.commit().await.map_err(storage)?;
    Ok(json!({"schema_version":"svc-workflow-actionable-items.v2",
        "snapshot_id":snapshot,"total_items":total,"next_offset":(end<total).then_some(end),
        "items":&items[offset..end]}))
}

pub(crate) async fn one(
    pool: &PgPool,
    actor: &Actor,
    id: Uuid,
    max: u32,
    authority: &MaterialAuthority,
) -> Result<Value, ApiError> {
    let mut tx = read_tx(pool, actor).await?;
    let task = tasks(&mut tx, &actor.into(), Some(id))
        .await?
        .pop()
        .ok_or_else(missing)?;
    let item = task.view(&mut tx, &actor.into(), max, authority).await?;
    super::authorize(&mut tx, actor, false).await?;
    tx.commit().await.map_err(storage)?;
    Ok(json!(item))
}
