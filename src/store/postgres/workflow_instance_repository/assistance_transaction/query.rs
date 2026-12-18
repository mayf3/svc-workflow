//! Caller-scoped Assistance V1 inbox and detail projections.

use super::*;

use crate::domain::workflow_instance::assistance::DecisionCohort;
use crate::domain::workflow_instance::owner_followup::{
    FollowupCoordinates, OwnerFollowupGap, OwnerFollowupView,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistanceNodeSummary {
    pub node_id: Uuid,
    pub node_key: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistanceCaseView {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_obligation: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_followup: Option<OwnerFollowupView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_followup_gap: Option<OwnerFollowupGap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governance_binding: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governance_terminal_proof: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prerequisite_readiness: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_command_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_cohort: Option<DecisionCohort>,
    pub assistance_case_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub status: AssistanceCaseStatus,
    pub domain_id: Uuid,
    pub definition_key: String,
    pub node: AssistanceNodeSummary,
    pub requested_by_principal_id: Uuid,
    pub request: AssistancePayload,
    pub escalated_by_principal_id: Option<Uuid>,
    pub escalation: Option<AssistancePayload>,
    pub resolved_by_principal_id: Option<Uuid>,
    pub resolution: Option<AssistancePayload>,
    pub workflow_state_version: i32,
    pub current_node_visit_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub escalated_at: Option<DateTime<Utc>>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub voided_at: Option<DateTime<Utc>>,
}

#[derive(Debug, FromRow)]
struct AssistanceViewRow {
    assistance_case_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    status: String,
    domain_id: Uuid,
    definition_key: String,
    node_id: Uuid,
    node_key: String,
    display_name: String,
    requested_by_principal_id: Uuid,
    request_payload: serde_json::Value,
    escalated_by_principal_id: Option<Uuid>,
    escalation_payload: Option<serde_json::Value>,
    resolved_by_principal_id: Option<Uuid>,
    resolution_payload: Option<serde_json::Value>,
    workflow_state_version: i32,
    current_node_visit_id: Uuid,
    created_at: DateTime<Utc>,
    escalated_at: Option<DateTime<Utc>>,
    resolved_at: Option<DateTime<Utc>>,
    voided_at: Option<DateTime<Utc>>,
}

impl TryFrom<AssistanceViewRow> for AssistanceCaseView {
    type Error = AssistanceError;
    fn try_from(row: AssistanceViewRow) -> Result<Self, Self::Error> {
        Ok(Self {
            owner_obligation: None,
            owner_followup: None,
            owner_followup_gap: None,
            governance_binding: None,
            governance_terminal_proof: None,
            prerequisite_readiness: None,
            request_command_id: None,
            decision_cohort: None,
            assistance_case_id: row.assistance_case_id,
            workflow_instance_id: row.workflow_instance_id,
            node_visit_id: row.node_visit_id,
            status: AssistanceCaseStatus::parse(&row.status)?,
            domain_id: row.domain_id,
            definition_key: row.definition_key,
            node: AssistanceNodeSummary {
                node_id: row.node_id,
                node_key: row.node_key,
                display_name: row.display_name,
            },
            requested_by_principal_id: row.requested_by_principal_id,
            request: serde_json::from_value(row.request_payload)
                .map_err(|error| AssistanceError::InternalConsistency(error.to_string()))?,
            escalated_by_principal_id: row.escalated_by_principal_id,
            escalation: row
                .escalation_payload
                .map(serde_json::from_value)
                .transpose()
                .map_err(|error| AssistanceError::InternalConsistency(error.to_string()))?,
            resolved_by_principal_id: row.resolved_by_principal_id,
            resolution: row
                .resolution_payload
                .map(serde_json::from_value)
                .transpose()
                .map_err(|error| AssistanceError::InternalConsistency(error.to_string()))?,
            workflow_state_version: row.workflow_state_version,
            current_node_visit_id: row.current_node_visit_id,
            created_at: row.created_at,
            escalated_at: row.escalated_at,
            resolved_at: row.resolved_at,
            voided_at: row.voided_at,
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistanceCursor {
    pub at: DateTime<Utc>,
    pub id: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistancePage {
    pub items: Vec<AssistanceCaseView>,
    pub next_cursor: Option<AssistanceCursor>,
}

/// Deliberately minimal cross-Domain projection for the coordinator inbox.
/// It must not grow workflow context, submission history, resolution data, or
/// any field that could be used to perform a workflow write.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanRequiredAssistanceCaseView {
    pub assistance_case_id: Uuid,
    pub status: AssistanceCaseStatus,
    pub created_at: DateTime<Utc>,
    pub escalated_at: DateTime<Utc>,
    pub domain_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub definition_key: String,
    pub node: AssistanceNodeSummary,
    pub requested_by_principal_id: Uuid,
    pub request: AssistancePayload,
    pub escalation: AssistancePayload,
}

impl TryFrom<AssistanceCaseView> for HumanRequiredAssistanceCaseView {
    type Error = AssistanceError;

    fn try_from(value: AssistanceCaseView) -> Result<Self, Self::Error> {
        if value.status != AssistanceCaseStatus::HumanRequired {
            return Err(AssistanceError::InternalConsistency(
                "coordinator projection received a non-HUMAN_REQUIRED case".to_string(),
            ));
        }
        Ok(Self {
            assistance_case_id: value.assistance_case_id,
            status: value.status,
            created_at: value.created_at,
            escalated_at: value.escalated_at.ok_or_else(|| {
                AssistanceError::InternalConsistency(
                    "HUMAN_REQUIRED case has no escalated_at".to_string(),
                )
            })?,
            domain_id: value.domain_id,
            workflow_instance_id: value.workflow_instance_id,
            definition_key: value.definition_key,
            node: value.node,
            requested_by_principal_id: value.requested_by_principal_id,
            request: value.request,
            escalation: value.escalation.ok_or_else(|| {
                AssistanceError::InternalConsistency(
                    "HUMAN_REQUIRED case has no escalation payload".to_string(),
                )
            })?,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanRequiredAssistancePage {
    pub items: Vec<HumanRequiredAssistanceCaseView>,
    pub next_cursor: Option<AssistanceCursor>,
}

#[derive(Debug, Clone, Copy)]
pub enum AssistanceListView {
    OwnerInbox,
    RequestedByMe,
}

async fn actor_enabled(pool: &PgPool, actor: Uuid) -> Result<(), AssistanceError> {
    match sqlx::query_scalar::<_, bool>("SELECT enabled FROM principals WHERE principal_id=$1")
        .bind(actor)
        .fetch_optional(pool)
        .await
        .map_err(storage)?
    {
        None => Err(AssistanceError::PrincipalNotFound),
        Some(false) => Err(AssistanceError::PrincipalDisabled),
        Some(true) => Ok(()),
    }
}

async fn actor_enabled_on_tx(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
) -> Result<(), AssistanceError> {
    match sqlx::query_scalar::<_, bool>("SELECT enabled FROM principals WHERE principal_id=$1")
        .bind(actor)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
    {
        None => Err(AssistanceError::PrincipalNotFound),
        Some(false) => Err(AssistanceError::PrincipalDisabled),
        Some(true) => Ok(()),
    }
}

const VIEW_SELECT: &str =
    "SELECT ac.assistance_case_id, ac.workflow_instance_id, ac.node_visit_id, ac.status,
            wi.domain_id, wd.definition_key, nd.node_id, nd.node_key, nd.display_name,
            ac.requested_by_principal_id, ac.request_payload,
            ac.escalated_by_principal_id, ac.escalation_payload,
            ac.resolved_by_principal_id, ac.resolution_payload,
            wi.workflow_state_version, wi.current_node_visit_id,
            ac.created_at, ac.escalated_at, ac.resolved_at, ac.voided_at
     FROM workflow_assistance_cases ac
     JOIN workflow_instances wi ON wi.workflow_instance_id=ac.workflow_instance_id
     JOIN workflow_definition_versions wdv ON wdv.definition_version_id=wi.definition_version_id
     JOIN workflow_definitions wd ON wd.workflow_definition_id=wdv.workflow_definition_id
     JOIN workflow_node_visits nv ON nv.node_visit_id=ac.node_visit_id
     JOIN workflow_node_definitions nd ON nd.node_id=nv.node_id";

pub(crate) async fn list_assistance(
    pool: &PgPool,
    actor: Uuid,
    view: AssistanceListView,
    status: Option<AssistanceCaseStatus>,
    before: Option<AssistanceCursor>,
    limit: u32,
) -> Result<AssistancePage, AssistanceError> {
    let mut tx = super::super::query_visibility::begin_snapshot(pool)
        .await
        .map_err(|e| AssistanceError::StorageError(e.to_string()))?;
    actor_enabled_on_tx(&mut tx, actor).await?;
    if !(1..=100).contains(&limit) {
        return Err(AssistanceError::InvalidPagination(
            "limit must be between 1 and 100".to_string(),
        ));
    }
    let (predicate, order_column) = match view {
        AssistanceListView::OwnerInbox => (
            "ac.status IN ('OWNER_PENDING','HUMAN_REQUIRED')
             AND EXISTS(SELECT 1 FROM domain_role_bindings b
               JOIN domains d ON d.domain_id=b.domain_id AND d.enabled=TRUE
               JOIN principals p ON p.principal_id=b.principal_id AND p.enabled=TRUE
               WHERE b.domain_id=wi.domain_id AND b.principal_id=$1
                 AND b.role_key='DOMAIN_OWNER' AND b.enabled=TRUE)
             AND $2::text IS NULL",
            "ac.created_at",
        ),
        AssistanceListView::RequestedByMe => (
            "ac.requested_by_principal_id=$1 AND ($2::text IS NULL OR ac.status=$2)",
            "ac.created_at",
        ),
    };
    let sql = format!(
        "{VIEW_SELECT} WHERE {predicate}
         AND ($3::timestamptz IS NULL OR ({order_column}, ac.assistance_case_id) < ($3,$4))
         ORDER BY {order_column} DESC, ac.assistance_case_id DESC LIMIT $5"
    );
    let rows = sqlx::query_as::<_, AssistanceViewRow>(&sql)
        .bind(actor)
        .bind(status.as_ref().map(AssistanceCaseStatus::as_str))
        .bind(before.map(|cursor| cursor.at))
        .bind(before.map(|cursor| cursor.id))
        .bind(i64::from(limit) + 1)
        .fetch_all(&mut *tx)
        .await
        .map_err(storage)?;
    let has_more = rows.len() > limit as usize;
    let mut items: Vec<AssistanceCaseView> = rows
        .into_iter()
        .take(limit as usize)
        .map(AssistanceCaseView::try_from)
        .collect::<Result<_, _>>()?;
    if matches!(view, AssistanceListView::OwnerInbox) {
        for item in &mut items {
            item.owner_obligation = super::super::owner_obligation::case_projection::project(
                &mut tx,
                item.assistance_case_id,
            )
            .await?;
            let coordinates = FollowupCoordinates {
                domain_id: item.domain_id,
                workflow_instance_id: item.workflow_instance_id,
                node_visit_id: item.node_visit_id,
                assistance_case_id: item.assistance_case_id,
            };
            let projection = crate::store::postgres::owner_followup::project_owner_followup(
                &mut tx,
                actor,
                coordinates,
            )
            .await
            .map_err(|error| AssistanceError::StorageError(error.to_string()))?;
            item.owner_followup = projection.owner_followup;
            item.owner_followup_gap = projection.owner_followup_gap;
        }
    }
    tx.commit().await.map_err(storage)?;
    let next_cursor = if has_more {
        items.last().map(|item| AssistanceCursor {
            at: item.created_at,
            id: item.assistance_case_id,
        })
    } else {
        None
    };
    Ok(AssistancePage { items, next_cursor })
}

async fn require_global_coordinator(pool: &PgPool, actor: Uuid) -> Result<(), AssistanceError> {
    actor_enabled(pool, actor).await?;
    let coordinator: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM global_role_bindings
         WHERE principal_id=$1 AND role_key='GLOBAL_WORKFLOW_COORDINATOR' AND enabled=TRUE)",
    )
    .bind(actor)
    .fetch_one(pool)
    .await
    .map_err(storage)?;
    if coordinator {
        Ok(())
    } else {
        Err(AssistanceError::GlobalCoordinatorRequired)
    }
}

pub(crate) async fn list_human_required_assistance(
    pool: &PgPool,
    actor: Uuid,
    before: Option<AssistanceCursor>,
    limit: u32,
) -> Result<HumanRequiredAssistancePage, AssistanceError> {
    require_global_coordinator(pool, actor).await?;
    if !(1..=100).contains(&limit) {
        return Err(AssistanceError::InvalidPagination(
            "limit must be between 1 and 100".to_string(),
        ));
    }
    let sql = format!(
        "{VIEW_SELECT}
         WHERE ac.status='HUMAN_REQUIRED'
           AND ($1::timestamptz IS NULL OR (ac.escalated_at, ac.assistance_case_id) < ($1,$2))
         ORDER BY ac.escalated_at DESC, ac.assistance_case_id DESC LIMIT $3"
    );
    let rows = sqlx::query_as::<_, AssistanceViewRow>(&sql)
        .bind(before.map(|cursor| cursor.at))
        .bind(before.map(|cursor| cursor.id))
        .bind(i64::from(limit) + 1)
        .fetch_all(pool)
        .await
        .map_err(storage)?;
    let has_more = rows.len() > limit as usize;
    let items: Vec<HumanRequiredAssistanceCaseView> = rows
        .into_iter()
        .take(limit as usize)
        .map(AssistanceCaseView::try_from)
        .map(|view| view.and_then(HumanRequiredAssistanceCaseView::try_from))
        .collect::<Result<_, _>>()?;
    let next_cursor = if has_more {
        items.last().map(|item| AssistanceCursor {
            at: item.escalated_at,
            id: item.assistance_case_id,
        })
    } else {
        None
    };
    Ok(HumanRequiredAssistancePage { items, next_cursor })
}

pub(crate) async fn get_assistance_case(
    pool: &PgPool,
    actor: Uuid,
    case_id: Uuid,
) -> Result<AssistanceCaseView, AssistanceError> {
    let mut tx = super::super::query_visibility::begin_snapshot(pool)
        .await
        .map_err(|e| AssistanceError::StorageError(e.to_string()))?;
    actor_enabled_on_tx(&mut tx, actor).await?;
    let sql = format!(
        "{VIEW_SELECT}
         WHERE ac.assistance_case_id=$2 AND (
           ac.requested_by_principal_id=$1
           OR EXISTS(SELECT 1 FROM domain_role_bindings b
             JOIN domains d ON d.domain_id=b.domain_id AND d.enabled=TRUE
             JOIN principals p ON p.principal_id=b.principal_id AND p.enabled=TRUE
             WHERE b.domain_id=wi.domain_id AND b.principal_id=$1
               AND b.role_key='DOMAIN_OWNER' AND b.enabled=TRUE))"
    );
    let row = sqlx::query_as::<_, AssistanceViewRow>(&sql)
        .bind(actor)
        .bind(case_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?
        .ok_or(AssistanceError::AssistanceCaseNotFoundOrNotVisible)?;
    let mut view = AssistanceCaseView::try_from(row)?;
    if let Some((binding, proof)) = super::governance_child::detail(&mut *tx, case_id).await? {
        view.governance_binding = Some(binding);
        view.governance_terminal_proof = proof;
    }
    if let Some(binding) = view.governance_binding.as_ref() {
        if let Some(child) = binding
            .pointer("/child/workflowInstanceId")
            .and_then(serde_json::Value::as_str)
            .and_then(|s| s.parse::<Uuid>().ok())
        {
            if super::super::prerequisite::reader_allowed(&mut tx, actor, child)
                .await
                .map_err(|e| AssistanceError::StorageError(e.to_string()))?
            {
                view.prerequisite_readiness = super::super::prerequisite::project(&mut tx, child)
                    .await
                    .map_err(|e| AssistanceError::StorageError(e.to_string()))?;
            }
        }
    }
    let current_owner:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM domain_role_bindings b JOIN domains d USING(domain_id) JOIN principals p ON p.principal_id=b.principal_id WHERE b.domain_id=$1 AND b.principal_id=$2 AND b.role_key='DOMAIN_OWNER' AND b.enabled AND d.enabled AND p.enabled)").bind(view.domain_id).bind(actor).fetch_one(&mut *tx).await.map_err(storage)?;
    if current_owner {
        let (request_command_id, managed): (Uuid, Option<bool>) = sqlx::query_as(
            "SELECT c.request_command_id, b.managed
             FROM workflow_assistance_cases c
             LEFT JOIN workflow_m5_case_births b
               ON b.assistance_case_id=c.assistance_case_id
              AND b.domain_id=$2
              AND b.workflow_instance_id=$3
              AND b.node_visit_id=$4
              AND b.request_command_id=c.request_command_id
              AND b.rule_version=1
             WHERE c.assistance_case_id=$1",
        )
        .bind(case_id)
        .bind(view.domain_id)
        .bind(view.workflow_instance_id)
        .bind(view.node_visit_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        view.request_command_id = Some(request_command_id);
        view.decision_cohort = Some(match managed {
            Some(true) => DecisionCohort::Managed,
            Some(false) => DecisionCohort::Legacy,
            None => DecisionCohort::Unknown,
        });
        view.owner_obligation =
            super::super::owner_obligation::case_projection::project(&mut tx, case_id).await?;
        let projection = crate::store::postgres::owner_followup::project_owner_followup(
            &mut tx,
            actor,
            FollowupCoordinates {
                domain_id: view.domain_id,
                workflow_instance_id: view.workflow_instance_id,
                node_visit_id: view.node_visit_id,
                assistance_case_id: case_id,
            },
        )
        .await
        .map_err(|error| AssistanceError::StorageError(error.to_string()))?;
        view.owner_followup = projection.owner_followup;
        view.owner_followup_gap = projection.owner_followup_gap;
    }
    tx.commit().await.map_err(storage)?;
    Ok(view)
}

pub(crate) async fn get_human_required_assistance_case(
    pool: &PgPool,
    actor: Uuid,
    case_id: Uuid,
) -> Result<HumanRequiredAssistanceCaseView, AssistanceError> {
    require_global_coordinator(pool, actor).await?;
    let sql = format!(
        "{VIEW_SELECT}
         WHERE ac.assistance_case_id=$1 AND ac.status='HUMAN_REQUIRED'"
    );
    let row = sqlx::query_as::<_, AssistanceViewRow>(&sql)
        .bind(case_id)
        .fetch_optional(pool)
        .await
        .map_err(storage)?
        .ok_or(AssistanceError::AssistanceCaseNotFoundOrNotVisible)?;
    HumanRequiredAssistanceCaseView::try_from(AssistanceCaseView::try_from(row)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::workflow_instance::owner_followup::{
        FollowupReason, FollowupState, OwnerFollowupGapKind,
    };
    use chrono::{Duration, TimeZone};

    fn case_view() -> AssistanceCaseView {
        let case_id = Uuid::new_v4();
        let instance_id = Uuid::new_v4();
        let visit_id = Uuid::new_v4();
        let node_id = Uuid::new_v4();
        let actor = Uuid::new_v4();
        let at = Utc.with_ymd_and_hms(2026, 12, 17, 10, 0, 0).unwrap();
        AssistanceCaseView {
            owner_obligation: Some(serde_json::json!({"version": 1})),
            owner_followup: None,
            owner_followup_gap: None,
            governance_binding: None,
            governance_terminal_proof: None,
            prerequisite_readiness: None,
            request_command_id: None,
            decision_cohort: None,
            assistance_case_id: case_id,
            workflow_instance_id: instance_id,
            node_visit_id: visit_id,
            status: AssistanceCaseStatus::OwnerPending,
            domain_id: Uuid::new_v4(),
            definition_key: "assistance".into(),
            node: AssistanceNodeSummary {
                node_id,
                node_key: "draft".into(),
                display_name: "Draft".into(),
            },
            requested_by_principal_id: actor,
            request: AssistancePayload {
                message: "Need help".into(),
                supporting_payload: None,
            },
            escalated_by_principal_id: None,
            escalation: None,
            resolved_by_principal_id: None,
            resolution: None,
            workflow_state_version: 2,
            current_node_visit_id: visit_id,
            created_at: at,
            escalated_at: None,
            resolved_at: None,
            voided_at: None,
        }
    }

    #[test]
    fn owner_followup_projection_serializes_top_level_siblings_and_omits_when_absent() {
        let mut view = case_view();
        let owner = Uuid::new_v4();
        let deadline = Utc.with_ymd_and_hms(2026, 12, 17, 11, 32, 5).unwrap();
        view.owner_followup = Some(OwnerFollowupView {
            owner_principal_id: owner,
            round: 2,
            reason: FollowupReason::OwnerChanged,
            state: FollowupState::Pending,
            deadline_at: deadline,
            next_check_at: Some(deadline - Duration::minutes(15)),
        });
        view.owner_followup_gap =
            Some(OwnerFollowupGap::new(OwnerFollowupGapKind::DeliveryUnknown));

        let value = serde_json::to_value(&view).unwrap();
        assert_eq!(
            value["ownerFollowup"],
            serde_json::json!({
                "ownerPrincipalId": owner.to_string(),
                "round": 2,
                "reason": "OWNER_CHANGED",
                "state": "PENDING",
                "deadlineAt": "2026-12-17T11:32:05Z",
                "nextCheckAt": "2026-12-17T11:17:05Z"
            })
        );
        assert_eq!(
            value["ownerFollowupGap"],
            serde_json::json!({
                "kind": "DELIVERY_UNKNOWN",
                "nextAction": "RECONCILE"
            })
        );
        // Existing Owner projection stays unchanged as a sibling.
        assert_eq!(value["ownerObligation"], serde_json::json!({"version": 1}));

        let mut absent = case_view();
        absent.owner_obligation = None;
        let value = serde_json::to_value(&absent).unwrap();
        assert!(value.get("ownerFollowup").is_none());
        assert!(value.get("ownerFollowupGap").is_none());
    }
}
