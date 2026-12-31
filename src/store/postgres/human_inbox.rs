//! CTR-HIA-001..005. A clock can make a condition discoverable, but
//! can never be the actor on an assistance request or decision question.
//! All pages are slices of an authorized, transaction-consistent projection.

use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::timers::{register_timer, TimerKind, TimerRegistration};
use crate::http::error::ApiError;

mod projection;
pub(super) mod recovery;

pub const VISIT_STEP_SLA_PREFIX: &str = "visit-step-sla:";

pub fn visit_step_sla_target_key(node_visit_id: Uuid) -> String {
    format!("{VISIT_STEP_SLA_PREFIX}{node_visit_id}")
}

fn positive_i64(val: Option<&Value>) -> Option<i64> {
    let v = val?;
    if let Some(n) = v.as_i64() {
        return (n > 0).then_some(n);
    }
    if let Some(f) = v.as_f64() {
        if f.is_finite() && f > 0.0 {
            let secs = f.round() as i64;
            return (secs > 0).then_some(secs);
        }
    }
    None
}

/// Pure SLA duration resolver for a newly entered visit.
///
/// Rules:
/// - `TERMINAL` and `human_gate` visits never arm an autonomous SLA escalation
///   timer (`human_gate` visits already hold `ball_owner = USER`).
/// - Explicit `node_metadata.sla_seconds` (> 0) wins first.
/// - Explicit `node_metadata.sla_hours`:
///   * if `> 0`, arms `hours * 3600` seconds;
///   * if explicitly `null` (e.g. `personal_lite_v1`), falls through ONLY to
///     instance `context_payload.opt_in_sla_hours` (> 0), never inheriting a
///     domain/template default.
/// - On `node_key == "intake"`, checks `node_metadata.intake_sla_hours` then
///   `version_metadata.intake_sla_hours` (`cto_workbench_build_order_v2`).
/// - Otherwise checks `context_payload.opt_in_sla_hours` (> 0).
pub fn resolve_visit_sla_seconds(
    node_key: &str,
    node_type: &str,
    node_metadata: Option<&Value>,
    version_metadata: Option<&Value>,
    context_payload: Option<&Value>,
) -> Option<i64> {
    let upper_type = node_type.trim().to_ascii_uppercase();
    if upper_type == "TERMINAL" || upper_type == "HUMAN_GATE" {
        return None;
    }
    if node_metadata
        .and_then(|m| m.get("human_gate"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        return None;
    }

    if let Some(secs) = positive_i64(node_metadata.and_then(|m| m.get("sla_seconds"))) {
        return Some(secs.clamp(1, 30 * 86_400));
    }

    let node_sla_field = node_metadata.and_then(|m| m.get("sla_hours"));
    if let Some(hours) = positive_i64(node_sla_field) {
        return Some((hours.saturating_mul(3_600)).clamp(1, 30 * 86_400));
    }
    let explicit_null_sla = node_sla_field.is_some_and(Value::is_null);

    if !explicit_null_sla && node_key == "intake" {
        if let Some(hours) = positive_i64(node_metadata.and_then(|m| m.get("intake_sla_hours"))) {
            return Some((hours.saturating_mul(3_600)).clamp(1, 30 * 86_400));
        }
        if let Some(hours) = positive_i64(version_metadata.and_then(|m| m.get("intake_sla_hours")))
        {
            return Some((hours.saturating_mul(3_600)).clamp(1, 30 * 86_400));
        }
    }

    if let Some(opt_hours) = positive_i64(context_payload.and_then(|c| c.get("opt_in_sla_hours"))) {
        return Some((opt_hours.saturating_mul(3_600)).clamp(1, 30 * 86_400));
    }

    None
}

/// Atomically arm a `TimerKind::StepSla` row in the caller's create/transition
/// transaction whenever the entered node declares a positive SLA.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn arm_visit_sla_timer_on_tx(
    tx: &mut Transaction<'_, Postgres>,
    domain_id: Uuid,
    definition_version_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    node_id: Uuid,
    context_revision_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let meta_row: Option<(
        String,
        String,
        Option<Value>,
        Option<Value>,
        String,
        Option<Value>,
    )> = sqlx::query_as(
        "SELECT nd.node_key,
                    nd.node_type::text,
                    nd.metadata,
                    dv.metadata,
                    wi.execution_class::text,
                    cr.payload
               FROM workflow_node_definitions nd
               JOIN workflow_definition_versions dv
                 ON dv.definition_version_id = nd.definition_version_id
               JOIN workflow_instances wi
                 ON wi.workflow_instance_id = $3
               LEFT JOIN workflow_context_revisions cr
                 ON cr.context_revision_id = $4
                AND cr.workflow_instance_id = wi.workflow_instance_id
              WHERE nd.node_id = $1
                AND nd.definition_version_id = $2",
    )
    .bind(node_id)
    .bind(definition_version_id)
    .bind(workflow_instance_id)
    .bind(context_revision_id)
    .fetch_optional(&mut **tx)
    .await?;

    let Some((
        node_key,
        node_type,
        node_metadata,
        version_metadata,
        execution_class,
        context_payload,
    )) = meta_row
    else {
        return Ok(false);
    };

    if execution_class != "BUSINESS" {
        return Ok(false);
    }

    let Some(sla_seconds) = resolve_visit_sla_seconds(
        &node_key,
        &node_type,
        node_metadata.as_ref(),
        version_metadata.as_ref(),
        context_payload.as_ref(),
    ) else {
        return Ok(false);
    };

    let owner_principal_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT b.principal_id
           FROM domain_role_bindings b
           JOIN domains d ON d.domain_id = b.domain_id AND d.enabled = TRUE
           JOIN principals p ON p.principal_id = b.principal_id AND p.enabled = TRUE
          WHERE b.domain_id = $1 AND b.role_key = 'DOMAIN_OWNER' AND b.enabled = TRUE",
    )
    .bind(domain_id)
    .fetch_optional(&mut **tx)
    .await?;

    let deadline = Utc::now() + Duration::seconds(sla_seconds);
    register_timer(
        tx,
        &TimerRegistration {
            timer_kind: TimerKind::StepSla,
            target_key: visit_step_sla_target_key(node_visit_id),
            workflow_instance_id,
            node_visit_id,
            owner_principal_id,
            target_agent_id: None,
            execution_class,
            next_fire_at: deadline,
            hard_deadline_at: Some(deadline),
            max_attempts: 5,
            escalation_reason: Some("SLA_EXHAUSTED".to_string()),
            generation: 1,
        },
    )
    .await?;
    Ok(true)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionableOptionView {
    pub option_id: String,
    pub label: String,
    pub consequence: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition_definition_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition_effect: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resolve_visit_sla_honors_intake_cto_template_and_personal_lite_null_guard() {
        // 1. CTO workbench order v2: intake_sla_hours = 2 -> 7200s
        let cto_ver_meta = json!({ "intake_sla_hours": 2 });
        let cto_node_meta = json!({ "role_slot": "hr", "intake_sla_hours": 2 });
        assert_eq!(
            resolve_visit_sla_seconds(
                "intake",
                "TASK",
                Some(&cto_node_meta),
                Some(&cto_ver_meta),
                None
            ),
            Some(7_200)
        );

        // 2. personal_lite_v1: sla_hours explicitly null -> None (no false M25 storm)
        let lite_node_meta = json!({ "sla_hours": null, "surface": "personal_workbench" });
        let lite_ctx = json!({ "title": "Synthetic Hardware Kit", "opt_in_sla_hours": null });
        assert_eq!(
            resolve_visit_sla_seconds(
                "open_work",
                "TASK",
                Some(&lite_node_meta),
                None,
                Some(&lite_ctx)
            ),
            None
        );

        // 3. personal_lite_v1 with explicit opt_in_sla_hours = 4 -> 14400s
        let opt_in_ctx = json!({ "title": "Synthetic Rush Sample", "opt_in_sla_hours": 4 });
        assert_eq!(
            resolve_visit_sla_seconds(
                "open_work",
                "TASK",
                Some(&lite_node_meta),
                None,
                Some(&opt_in_ctx)
            ),
            Some(14_400)
        );

        // 4. human_gate and TERMINAL nodes never arm autonomous SLA escalation timers
        let gate_meta = json!({ "human_gate": true, "sla_hours": 2 });
        assert_eq!(
            resolve_visit_sla_seconds("owner_decision", "TASK", Some(&gate_meta), None, None),
            None
        );
        assert_eq!(
            resolve_visit_sla_seconds("completed", "TERMINAL", Some(&cto_node_meta), None, None),
            None
        );
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub enum Reader {
    Human { actor: Uuid, domain: Uuid },
    Agent { actor: Uuid, domain: Option<Uuid> },
}

#[derive(Debug, Clone, Serialize)]
pub struct ActionableHumanItem {
    pub item_key: String,
    pub kind: &'static str,
    pub admission: &'static str,
    pub domain_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub workflow_state_version: i32,
    pub node_visit_id: Uuid,
    pub title: String,
    pub prompt: String,
    pub options: Vec<ActionableOptionView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistance_case_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_revision: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_summary: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fault_domain: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ActionableHumanInboxPage {
    pub schema_version: &'static str,
    pub total_items: usize,
    pub items: Vec<ActionableHumanItem>,
    pub next_offset: Option<usize>,
    pub snapshot_id: String,
}

fn incomplete() -> ApiError {
    ApiError::service_unavailable("inbox_incomplete", "the inbox could not be fully verified")
}

fn storage(_: sqlx::Error) -> ApiError {
    incomplete()
}

fn stale() -> ApiError {
    ApiError::new(
        axum::http::StatusCode::CONFLICT,
        "inbox_snapshot_changed",
        "restart the inbox read from the first page",
    )
}

fn page(
    reader: Reader,
    generation: &Value,
    mut items: Vec<ActionableHumanItem>,
    limit: usize,
    offset: usize,
    expected: Option<&str>,
) -> Result<ActionableHumanInboxPage, ApiError> {
    const SCHEMA: &str = "svc-workflow-actionable-items.v2";
    items.sort_unstable_by(|a, b| a.item_key.cmp(&b.item_key));
    if items
        .windows(2)
        .any(|pair| pair[0].item_key == pair[1].item_key)
    {
        return Err(incomplete());
    }
    let bytes =
        serde_json::to_vec(&(SCHEMA, reader, generation, &items)).map_err(|_| incomplete())?;
    let snapshot_id = hex::encode(Sha256::digest(bytes));
    if expected.is_some_and(|x| x != snapshot_id) || (offset > 0 && expected.is_none()) {
        return Err(stale());
    }
    let total_items = items.len();
    if offset > total_items {
        return Err(ApiError::bad_request(
            "invalid_offset",
            "offset exceeds the visible item count",
        ));
    }
    let end = offset.saturating_add(limit).min(total_items);
    Ok(ActionableHumanInboxPage {
        schema_version: SCHEMA,
        total_items,
        items: items.drain(offset..end).collect(),
        next_offset: (end < total_items).then_some(end),
        snapshot_id,
    })
}

/// The read authorization and every source of the denominator use a single
/// read-only cut. Every subsequent request repeats authorization before it
/// can compare a fingerprint. Neither a page nor its token grants write access.
pub async fn list_actionable_human_items(
    pool: &PgPool,
    reader: Reader,
    limit: usize,
    offset: usize,
    expected: Option<&str>,
) -> Result<ActionableHumanInboxPage, ApiError> {
    if !(1..=200).contains(&limit) {
        return Err(ApiError::bad_request(
            "invalid_limit",
            "limit must be between 1 and 200",
        ));
    }
    let mut tx = pool.begin().await.map_err(storage)?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
    let (generation, items) = match reader {
        Reader::Agent { actor, domain } => projection::creator(&mut tx, actor, domain).await?,
        Reader::Human { actor, domain } => projection::human(&mut tx, actor, domain).await?,
    };
    tx.commit().await.map_err(storage)?;
    page(reader, &generation, items, limit, offset, expected)
}
