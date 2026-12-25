//! Phase 0 SSOT Convergence: Engine-native Visit SLA Arming, In-Place
//! `HUMAN_REQUIRED` Self-Escalation (with Fallback Decision Question Synthesis),
//! and Unified `actionable-items` Human Inbox Projection.
//!
//! Architectural invariants enforced:
//! 1. **No Dead-End TERMINAL Escalation (Module 25 fix)**:
//!    When an intake/step/owner-pending SLA timer expires, the engine NEVER
//!    terminates the workflow instance into a dead `TERMINAL` node. Instead,
//!    inside the timer settlement DB transaction, it opens/escalates an
//!    assistance case on the *current active visit* to `HUMAN_REQUIRED` and
//!    synthesizes a fallback structured decision question so 18768 surfaces an
//!    actionable card and resolving it lets the original instance continue
//!    (e.g. `intake -> build`).
//! 2. **1:1 Faithful Blocking Projection (Module 23 + GAP-5 + GAP-8)**:
//!    `list_actionable_human_items` unions:
//!      - Active `WORKFLOW_CREATOR` `human_gate` visits (`surface = personal_workbench`)
//!      - Active `HUMAN_REQUIRED` assistance cases (with fallback options when
//!        no explicit `workflow_decision_questions` row was published)
//!      - SLA-expired `OWNER_PENDING` backstop cases (for M5-witness-locked domains)
//!    and classifies `fault_domain` so `personal` collapses shared infra faults
//!    into `<= 1` DomainCard(d) while preserving `member_count` and `member_ids`.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::domain::definition::digest;
use crate::domain::workflow_instance::events::{
    AssistanceEventData, ASSISTANCE_ESCALATED_TO_HUMAN_EVENT_TYPE,
    ASSISTANCE_REQUESTED_EVENT_TYPE, EVENT_SCHEMA_VERSION,
};
use crate::store::postgres::decision_handoff::DecisionOption;
use crate::store::postgres::timers::{
    cancel_timer_by_key, register_timer, TimerKind, TimerRegistration, TimerRow,
};

pub const VISIT_STEP_SLA_PREFIX: &str = "visit-step-sla:";

pub fn visit_step_sla_target_key(node_visit_id: Uuid) -> String {
    format!("{VISIT_STEP_SLA_PREFIX}{node_visit_id}")
}

fn sha256_hex(material: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(material.as_bytes());
    hex::encode(hasher.finalize())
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

/// Synthesize deterministic fallback structured options for an SLA-escalated or
/// question-less `HUMAN_REQUIRED` assistance case.
pub fn synthesize_fallback_decision_options(node_key: &str) -> Vec<DecisionOption> {
    vec![
        DecisionOption {
            option_id: "resume_and_retry".to_string(),
            label: format!("解除阻塞并在节点 `{node_key}` 继续推进"),
            consequence: "关闭当前协助单并释放 assistance_open 锁，原工作流实例保持在当前节点继续流转（如 intake -> build）。".to_string(),
        },
        DecisionOption {
            option_id: "reassign_or_intervene".to_string(),
            label: "人工介入/改派处理后恢复流转".to_string(),
            consequence: "记录本人处置意见并关闭协助单，原实例不终止、可立即继续后续转换。".to_string(),
        },
        DecisionOption {
            option_id: "cancel_workflow".to_string(),
            label: "终止并关闭该工作流实例".to_string(),
            consequence: "确认无需继续执行，由调用方按取消流程收口实例。".to_string(),
        },
    ]
}

/// Pure shared-fault-domain classifier supporting GAP-5 quotient projection.
///
/// Returns `Some(domain)` only for shared infrastructure/dependency faults so
/// normal business decisions never collapse together.
pub fn classify_fault_domain(
    request_payload: Option<&Value>,
    escalation_payload: Option<&Value>,
) -> Option<String> {
    for payload in [escalation_payload, request_payload].into_iter().flatten() {
        for candidate in [
            payload.get("faultDomain"),
            payload.get("fault_domain"),
            payload
                .get("supportingPayload")
                .and_then(|s| s.get("faultDomain").or_else(|| s.get("fault_domain"))),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(s) = candidate.as_str() {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }

    let combined = format!(
        "{} {}",
        request_payload
            .map(Value::to_string)
            .unwrap_or_default()
            .to_ascii_lowercase(),
        escalation_payload
            .map(Value::to_string)
            .unwrap_or_default()
            .to_ascii_lowercase()
    );
    if combined.contains("auth-4001")
        || combined.contains("127.0.0.1:4001")
        || combined.contains("localhost:4001")
        || combined.contains("jwks_unreachable")
        || combined.contains("auth_unavailable")
        || combined.contains("token_mint_failed")
    {
        return Some("auth-4001".to_string());
    }
    None
}

/// Pure classifier for `OWNER_PENDING` assistance requests that explicitly
/// require direct human sign-off (e.g. meta-workflow Break-Glass / dual-sign
/// or `human_only_policy_or_auth`) and therefore should surface immediately in
/// the human inbox without waiting for the 30-minute SLA anti-spam buffer.
pub fn is_immediate_human_signoff_payload(request_payload: &Value) -> bool {
    const IMMEDIATE_BOOL_KEYS: &[&str] = &[
        "immediateHumanInbox",
        "immediate_human_inbox",
        "requiresHumanSignoff",
        "requires_human_signoff",
        "humanBreakGlass",
        "human_break_glass",
        "targetsMetaWorkflow",
        "targets_meta_workflow",
    ];
    const FAULT_CLASS_KEYS: &[&str] = &["faultClass", "fault_class"];

    let scopes = [
        Some(request_payload),
        request_payload.get("supportingPayload"),
    ];

    for scope in scopes.into_iter().flatten() {
        for key in IMMEDIATE_BOOL_KEYS {
            if let Some(val) = scope.get(*key) {
                if val.as_bool() == Some(true)
                    || val
                        .as_str()
                        .is_some_and(|s| s.trim().eq_ignore_ascii_case("true"))
                {
                    return true;
                }
            }
        }
        for key in FAULT_CLASS_KEYS {
            if scope
                .get(*key)
                .and_then(Value::as_str)
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("human_only_policy_or_auth"))
            {
                return true;
            }
        }
    }
    false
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
    let meta_row: Option<(String, String, Option<Value>, Option<Value>, String, Option<Value>)> =
        sqlx::query_as(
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

#[allow(clippy::too_many_arguments)]
async fn ensure_fallback_decision_question_on_tx(
    tx: &mut Transaction<'_, Postgres>,
    domain_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    assistance_case_id: Uuid,
    escalation_event_id: Uuid,
    escalated_at: DateTime<Utc>,
    fallback_human_principal_id: Uuid,
    node_key: &str,
    node_display_name: &str,
    reason: &str,
) -> Result<bool, sqlx::Error> {
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT question_id FROM workflow_decision_questions WHERE assistance_case_id = $1",
    )
    .bind(assistance_case_id)
    .fetch_optional(&mut **tx)
    .await?;
    if existing.is_some() {
        return Ok(false);
    }

    let designation: Option<(Uuid, i64)> = sqlx::query_as(
        "SELECT human_principal_id, designation_epoch
           FROM workflow_decision_human_designations
          WHERE domain_id = $1 AND active = TRUE
          ORDER BY designation_epoch DESC, human_principal_id ASC
          LIMIT 1",
    )
    .bind(domain_id)
    .fetch_optional(&mut **tx)
    .await?;

    let (designated_human_id, designation_epoch) =
        designation.unwrap_or((fallback_human_principal_id, 1));

    let prompt = format!(
        "节点「{node_display_name}」(`{node_key}`) 已超过 SLA 时限（原因：{reason}），请选择后续处理方式："
    );
    let options = synthesize_fallback_decision_options(node_key);
    let options_json = serde_json::to_value(&options).unwrap_or_else(|_| json!([]));
    let evidence_summary = json!({
        "source": "engine_sla_in_place_escalation",
        "workflowInstanceId": workflow_instance_id,
        "nodeVisitId": node_visit_id,
        "assistanceCaseId": assistance_case_id,
        "nodeKey": node_key,
        "reason": reason,
    });
    let draft_material = json!({
        "prompt": prompt,
        "options": options_json,
        "recipientDesignationRef": designated_human_id,
    });
    let draft_digest = digest::compute_json_digest(&draft_material)
        .unwrap_or_else(|_| sha256_hex(&draft_material.to_string()));
    let resolution_due_at = escalated_at + Duration::hours(24);

    let inserted_qid: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO workflow_decision_questions
            (question_id, domain_id, workflow_instance_id, node_visit_id, assistance_case_id,
             escalation_event_id, source_decision_revision, current_revision,
             designated_human_principal_id, designation_epoch, escalation_at, resolution_due_at)
         VALUES ($1, $2, $3, $4, $5, $1, NULL, 1, $6, $7, $8, $9)
         ON CONFLICT (assistance_case_id) DO NOTHING
         RETURNING question_id",
    )
    .bind(escalation_event_id)
    .bind(domain_id)
    .bind(workflow_instance_id)
    .bind(node_visit_id)
    .bind(assistance_case_id)
    .bind(designated_human_id)
    .bind(designation_epoch)
    .bind(escalated_at)
    .bind(resolution_due_at)
    .fetch_optional(&mut **tx)
    .await?;

    if let Some(qid) = inserted_qid {
        sqlx::query(
            "INSERT INTO workflow_decision_question_revisions
                (question_id, source_revision, active, prompt, options, evidence_summary,
                 question_draft_digest, designated_human_principal_id)
             VALUES ($1, 1, TRUE, $2, $3, $4, $5, $6)
             ON CONFLICT (question_id, source_revision) DO NOTHING",
        )
        .bind(qid)
        .bind(&prompt)
        .bind(&options_json)
        .bind(&evidence_summary)
        .bind(&draft_digest)
        .bind(designated_human_id)
        .execute(&mut **tx)
        .await?;
        return Ok(true);
    }

    Ok(false)
}

async fn mint_completed_policy_receipt_on_tx(
    tx: &mut Transaction<'_, Postgres>,
    receipt_id: Uuid,
    principal_id: Uuid,
    idempotency_key: &str,
    command_type: &str,
    body_json: &Value,
) -> Result<(), sqlx::Error> {
    let receipt_digest =
        digest::compute_json_digest(body_json).unwrap_or_else(|_| sha256_hex(&body_json.to_string()));
    let request_hash = sha256_hex(idempotency_key);
    sqlx::query(
        "INSERT INTO workflow_command_receipts
             (command_id, principal_id, idempotency_key, command_type, request_hash, receipt_status)
         VALUES ($1, $2, $3, $4, $5, 'PROCESSING')",
    )
    .bind(receipt_id)
    .bind(principal_id)
    .bind(idempotency_key)
    .bind(command_type)
    .bind(&request_hash)
    .execute(&mut **tx)
    .await?;

    sqlx::query(
        "UPDATE workflow_command_receipts
            SET receipt_status = 'COMPLETED',
                response_status = 200,
                response_body = $2,
                response_digest = $3,
                completed_at = now()
          WHERE command_id = $1",
    )
    .bind(receipt_id)
    .bind(body_json)
    .bind(&receipt_digest)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// In-place DB-transactional escalation executed when an SLA timer fires on an
/// active visit (`TimerKind::StepSla` or `TimerKind::HrEscalationSla`).
///
/// Never transitions the workflow to a `TERMINAL` node: keeps the instance on
/// its current active visit, opens/escalates the visit's assistance case to
/// `HUMAN_REQUIRED` (when not M5-witness-locked), and auto-synthesizes a
/// fallback `workflow_decision_questions` row.
pub(crate) async fn escalate_expired_visit_in_place_on_tx(
    tx: &mut Transaction<'_, Postgres>,
    timer_row: &TimerRow,
    reason: &str,
) -> Result<bool, sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct LiveVisitSnapshot {
        domain_id: Uuid,
        workflow_state_version: i32,
        current_context_revision_id: Option<Uuid>,
        current_node_visit_id: Option<Uuid>,
        created_by_principal_id: Uuid,
        cancelled: bool,
        archived_at: Option<DateTime<Utc>>,
        node_id: Uuid,
        assignee_principal_id: Option<Uuid>,
        node_key: String,
        display_name: String,
        node_type: String,
    }

    let snap: Option<LiveVisitSnapshot> = sqlx::query_as(
        "SELECT wi.domain_id,
                wi.workflow_state_version,
                wi.current_context_revision_id,
                wi.current_node_visit_id,
                wi.created_by_principal_id,
                wi.cancelled,
                wi.archived_at,
                nv.node_id,
                nv.assignee_principal_id,
                nd.node_key,
                nd.display_name,
                nd.node_type::text AS node_type
           FROM workflow_instances wi
           JOIN workflow_node_visits nv
             ON nv.node_visit_id = wi.current_node_visit_id
            AND nv.workflow_instance_id = wi.workflow_instance_id
           JOIN workflow_node_definitions nd
             ON nd.node_id = nv.node_id
            AND nd.definition_version_id = wi.definition_version_id
          WHERE wi.workflow_instance_id = $1",
    )
    .bind(timer_row.workflow_instance_id)
    .fetch_optional(&mut **tx)
    .await?;

    let Some(snap) = snap else {
        return Ok(false);
    };
    if snap.cancelled
        || snap.archived_at.is_some()
        || snap.current_node_visit_id != Some(timer_row.node_visit_id)
        || snap.node_type == "TERMINAL"
    {
        return Ok(false);
    }
    let Some(assignee_id) = snap.assignee_principal_id else {
        return Ok(false);
    };
    let Some(context_revision_id) = snap.current_context_revision_id else {
        return Ok(false);
    };

    let owner_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT b.principal_id
           FROM domain_role_bindings b
           JOIN domains d ON d.domain_id = b.domain_id AND d.enabled = TRUE
           JOIN principals p ON p.principal_id = b.principal_id AND p.enabled = TRUE
          WHERE b.domain_id = $1 AND b.role_key = 'DOMAIN_OWNER' AND b.enabled = TRUE",
    )
    .bind(snap.domain_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(owner_id) = owner_id else {
        return Ok(false);
    };

    let mut cur_version = snap.workflow_state_version;
    let existing_case: Option<(Uuid, String, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT assistance_case_id, status, escalated_at
           FROM workflow_assistance_cases
          WHERE node_visit_id = $1
            AND status IN ('OWNER_PENDING', 'HUMAN_REQUIRED')
          FOR UPDATE",
    )
    .bind(timer_row.node_visit_id)
    .fetch_optional(&mut **tx)
    .await?;

    let (case_id, case_status, existing_escalated_at) = match existing_case {
        Some(found) => found,
        None => {
            let req_cmd_id = Uuid::new_v4();
            let req_idem = format!("sla-req:{}:{}", timer_row.id, timer_row.generation);
            let policy_body = json!({ "source": "execution_policy" });
            mint_completed_policy_receipt_on_tx(
                tx,
                req_cmd_id,
                assignee_id,
                &req_idem,
                "REQUEST_WORKFLOW_ASSISTANCE",
                &policy_body,
            )
            .await?;

            let msg = format!(
                "节点「{}」({}) 超过 SLA 时限未完成，引擎原位开启人工介入协助单",
                snap.display_name, snap.node_key
            );
            let req_payload = json!({
                "message": msg,
                "summary": msg,
                "supportingPayload": {
                    "source": "engine_sla_timer",
                    "timerId": timer_row.id,
                    "timerKind": timer_row.timer_kind,
                    "nodeKey": snap.node_key,
                    "reason": reason,
                    "inPlace": true,
                }
            });
            let req_digest = digest::compute_json_digest(&req_payload)
                .unwrap_or_else(|_| sha256_hex(&req_payload.to_string()));
            let new_case_id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO workflow_assistance_cases
                    (assistance_case_id, workflow_instance_id, node_visit_id, status,
                     requested_by_principal_id, request_payload, request_payload_digest, request_command_id)
                 VALUES ($1, $2, $3, 'OWNER_PENDING', $4, $5, $6, $7)",
            )
            .bind(new_case_id)
            .bind(timer_row.workflow_instance_id)
            .bind(timer_row.node_visit_id)
            .bind(assignee_id)
            .bind(&req_payload)
            .bind(&req_digest)
            .bind(req_cmd_id)
            .execute(&mut **tx)
            .await?;

            let next_ver = cur_version + 1;
            sqlx::query(
                "UPDATE workflow_instances
                    SET workflow_state_version = $2, updated_at = now()
                  WHERE workflow_instance_id = $1 AND workflow_state_version = $3",
            )
            .bind(timer_row.workflow_instance_id)
            .bind(next_ver)
            .bind(cur_version)
            .execute(&mut **tx)
            .await?;

            let req_event_data = serde_json::to_value(AssistanceEventData {
                assistance_case_id: new_case_id.to_string(),
                previous_status: None,
                new_status: "OWNER_PENDING".to_string(),
                payload_digest: req_digest,
            })
            .unwrap_or_else(|_| json!({}));
            let req_event_digest = digest::compute_json_digest(&req_event_data)
                .unwrap_or_else(|_| sha256_hex(&req_event_data.to_string()));

            sqlx::query(
                "INSERT INTO workflow_events
                    (event_id, workflow_instance_id, event_sequence, event_schema_version,
                     command_id, event_type, transition_effect,
                     source_node_visit_id, target_node_visit_id,
                     context_revision_id, submission_id, event_data, event_data_digest,
                     actor_principal_id, from_node_id, to_node_id,
                     old_workflow_state_version, new_workflow_state_version)
                 VALUES ($1, $2, $3, $4, $5, $6, NULL::transition_effect, $7, $7, $8, NULL, $9, $10, $11, $12, $12, $13, $3)",
            )
            .bind(Uuid::new_v4())
            .bind(timer_row.workflow_instance_id)
            .bind(next_ver)
            .bind(EVENT_SCHEMA_VERSION)
            .bind(req_cmd_id)
            .bind(ASSISTANCE_REQUESTED_EVENT_TYPE)
            .bind(timer_row.node_visit_id)
            .bind(context_revision_id)
            .bind(&req_event_data)
            .bind(&req_event_digest)
            .bind(assignee_id)
            .bind(snap.node_id)
            .bind(cur_version)
            .execute(&mut **tx)
            .await?;

            cur_version = next_ver;
            (new_case_id, "OWNER_PENDING".to_string(), None)
        }
    };

    if case_status == "OWNER_PENDING" {
        // Respect M5 witness trigger (`m5_require_witness`) on strict opted-in cohort domains;
        // for M5-managed cases, `list_actionable_human_items` projects the fired SLA backstop directly.
        let m5_managed: Option<bool> = sqlx::query_scalar(
            "SELECT managed FROM workflow_m5_case_births WHERE assistance_case_id = $1",
        )
        .bind(case_id)
        .fetch_optional(&mut **tx)
        .await?;

        if m5_managed == Some(true) {
            return Ok(false);
        }

        let esc_cmd_id = Uuid::new_v4();
        let esc_idem = format!("sla-esc:{}:{}", timer_row.id, timer_row.generation);
        let esc_receipt_body = json!({
            "source": "engine_sla_in_place_escalation",
            "assistanceCaseId": case_id,
        });
        mint_completed_policy_receipt_on_tx(
            tx,
            esc_cmd_id,
            owner_id,
            &esc_idem,
            "ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN",
            &esc_receipt_body,
        )
        .await?;

        let esc_msg = format!(
            "节点「{}」({}) SLA 超时原位升级人工决策（实例保持活跃，拍板后可继续推进）",
            snap.display_name, snap.node_key
        );
        let esc_payload = json!({
            "message": esc_msg,
            "summary": esc_msg,
            "supportingPayload": {
                "source": "engine_sla_in_place_escalation",
                "timerId": timer_row.id,
                "timerKind": timer_row.timer_kind,
                "nodeKey": snap.node_key,
                "reason": reason,
                "inPlace": true,
            }
        });
        let esc_digest = digest::compute_json_digest(&esc_payload)
            .unwrap_or_else(|_| sha256_hex(&esc_payload.to_string()));

        let escalated_at: DateTime<Utc> = sqlx::query_scalar(
            "UPDATE workflow_assistance_cases
                SET status = 'HUMAN_REQUIRED',
                    escalated_by_principal_id = $2,
                    escalation_payload = $3,
                    escalation_payload_digest = $4,
                    escalation_command_id = $5,
                    escalated_at = clock_timestamp(),
                    updated_at = clock_timestamp()
              WHERE assistance_case_id = $1 AND status = 'OWNER_PENDING'
              RETURNING escalated_at",
        )
        .bind(case_id)
        .bind(owner_id)
        .bind(&esc_payload)
        .bind(&esc_digest)
        .bind(esc_cmd_id)
        .fetch_one(&mut **tx)
        .await?;

        let next_ver = cur_version + 1;
        sqlx::query(
            "UPDATE workflow_instances
                SET workflow_state_version = $2, updated_at = now()
              WHERE workflow_instance_id = $1 AND workflow_state_version = $3",
        )
        .bind(timer_row.workflow_instance_id)
        .bind(next_ver)
        .bind(cur_version)
        .execute(&mut **tx)
        .await?;

        let esc_event_id = Uuid::new_v4();
        let esc_event_data = serde_json::to_value(AssistanceEventData {
            assistance_case_id: case_id.to_string(),
            previous_status: Some("OWNER_PENDING".to_string()),
            new_status: "HUMAN_REQUIRED".to_string(),
            payload_digest: esc_digest,
        })
        .unwrap_or_else(|_| json!({}));
        let esc_event_digest = digest::compute_json_digest(&esc_event_data)
            .unwrap_or_else(|_| sha256_hex(&esc_event_data.to_string()));

        sqlx::query(
            "INSERT INTO workflow_events
                (event_id, workflow_instance_id, event_sequence, event_schema_version,
                 command_id, event_type, transition_effect,
                 source_node_visit_id, target_node_visit_id,
                 context_revision_id, submission_id, event_data, event_data_digest,
                 actor_principal_id, from_node_id, to_node_id,
                 old_workflow_state_version, new_workflow_state_version)
             VALUES ($1, $2, $3, $4, $5, $6, NULL::transition_effect, $7, $7, $8, NULL, $9, $10, $11, $12, $12, $13, $3)",
        )
        .bind(esc_event_id)
        .bind(timer_row.workflow_instance_id)
        .bind(next_ver)
        .bind(EVENT_SCHEMA_VERSION)
        .bind(esc_cmd_id)
        .bind(ASSISTANCE_ESCALATED_TO_HUMAN_EVENT_TYPE)
        .bind(timer_row.node_visit_id)
        .bind(context_revision_id)
        .bind(&esc_event_data)
        .bind(&esc_event_digest)
        .bind(owner_id)
        .bind(snap.node_id)
        .bind(cur_version)
        .execute(&mut **tx)
        .await?;

        if timer_row.timer_kind != TimerKind::HrEscalationSla.as_str() {
            cancel_timer_by_key(
                tx,
                TimerKind::HrEscalationSla,
                &format!("owner-assistance-sla:{case_id}"),
            )
            .await?;
        }

        ensure_fallback_decision_question_on_tx(
            tx,
            snap.domain_id,
            timer_row.workflow_instance_id,
            timer_row.node_visit_id,
            case_id,
            esc_event_id,
            escalated_at,
            snap.created_by_principal_id,
            &snap.node_key,
            &snap.display_name,
            reason,
        )
        .await?;

        return Ok(true);
    }

    // Already `HUMAN_REQUIRED`: ensure a fallback decision question exists if none was created.
    let esc_event_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT event_id
           FROM workflow_events
          WHERE workflow_instance_id = $1
            AND event_type = 'ASSISTANCE_ESCALATED_TO_HUMAN'
            AND event_data->>'assistanceCaseId' = $2
          ORDER BY event_sequence DESC
          LIMIT 1",
    )
    .bind(timer_row.workflow_instance_id)
    .bind(case_id.to_string())
    .fetch_optional(&mut **tx)
    .await?;

    if let Some(eid) = esc_event_id {
        let _ = ensure_fallback_decision_question_on_tx(
            tx,
            snap.domain_id,
            timer_row.workflow_instance_id,
            timer_row.node_visit_id,
            case_id,
            eid,
            existing_escalated_at.unwrap_or_else(Utc::now),
            snap.created_by_principal_id,
            &snap.node_key,
            &snap.display_name,
            reason,
        )
        .await?;
    }

    Ok(false)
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionableHumanItem {
    pub item_key: String,
    pub kind: String,
    pub classification: String,
    pub ball_owner: String,
    pub domain_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub workflow_state_version: i32,
    pub node_visit_id: Uuid,
    pub node_key: String,
    pub node_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignee_ref_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_metadata: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistance_case_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_revision: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fault_domain: Option<String>,
    pub title: String,
    pub prompt: String,
    pub options: Vec<ActionableOptionView>,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub escalated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionableHumanInboxPage {
    pub schema_version: String,
    pub total_items: usize,
    pub items: Vec<ActionableHumanItem>,
}

/// Query unified actionable human items across `WORKFLOW_CREATOR` `human_gate`
/// visits and `HUMAN_REQUIRED` (or SLA-expired `OWNER_PENDING`) assistance cases.
pub async fn list_actionable_human_items(
    pool: &PgPool,
    actor: Uuid,
    domain_filter: Option<Uuid>,
    limit: i64,
) -> Result<ActionableHumanInboxPage, sqlx::Error> {
    let clamped_limit = limit.clamp(1, 200);
    let mut tx = pool.begin().await?;

    let is_global_reader: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM global_role_bindings
             WHERE principal_id = $1
               AND role_key IN ('GLOBAL_WORKFLOW_COORDINATOR', 'GLOBAL_SCHEDULER_READ')
               AND enabled = TRUE
        )",
    )
    .bind(actor)
    .fetch_one(&mut *tx)
    .await?;

    // 1. Active `WORKFLOW_CREATOR` `human_gate` visits (without a shadowing open HUMAN_REQUIRED case).
    #[derive(sqlx::FromRow)]
    struct GateRow {
        domain_id: Uuid,
        workflow_instance_id: Uuid,
        workflow_state_version: i32,
        instance_metadata: Option<Value>,
        node_visit_id: Uuid,
        node_id: Uuid,
        node_key: String,
        display_name: String,
        instructions: Option<String>,
        assignee_ref_type: Option<String>,
        node_metadata: Option<Value>,
        visit_created_at: DateTime<Utc>,
    }

    let gate_rows: Vec<GateRow> = sqlx::query_as(
        "SELECT wi.domain_id,
                wi.workflow_instance_id,
                wi.workflow_state_version,
                wi.metadata AS instance_metadata,
                nv.node_visit_id,
                nd.node_id,
                nd.node_key,
                nd.display_name,
                nd.instructions,
                nd.assignee_ref_type::text AS assignee_ref_type,
                nd.metadata AS node_metadata,
                nv.created_at AS visit_created_at
           FROM workflow_instances wi
           JOIN workflow_node_visits nv
             ON nv.node_visit_id = wi.current_node_visit_id
            AND nv.workflow_instance_id = wi.workflow_instance_id
           JOIN workflow_node_definitions nd
             ON nd.node_id = nv.node_id
            AND nd.definition_version_id = wi.definition_version_id
          WHERE NOT wi.cancelled
            AND wi.archived_at IS NULL
            AND ($1::uuid IS NULL OR wi.domain_id = $1)
            AND nd.node_type <> 'TERMINAL'
            AND nd.assignee_ref_type::text = 'WORKFLOW_CREATOR'
            AND COALESCE((nd.metadata->>'human_gate')::boolean, FALSE) = TRUE
            AND NOT EXISTS (
                SELECT 1 FROM workflow_assistance_cases ac
                 WHERE ac.node_visit_id = nv.node_visit_id
                   AND ac.status = 'HUMAN_REQUIRED'
            )
            AND (
                $2::boolean = TRUE
                OR wi.created_by_principal_id = $3
                OR nv.assignee_principal_id = $3
                OR EXISTS (
                    SELECT 1 FROM domain_role_bindings drb
                     WHERE drb.domain_id = wi.domain_id
                       AND drb.principal_id = $3
                       AND drb.enabled = TRUE
                )
                OR EXISTS (
                    SELECT 1 FROM workflow_decision_human_designations hd
                     WHERE hd.domain_id = wi.domain_id
                       AND hd.human_principal_id = $3
                       AND hd.active = TRUE
                )
            )
          ORDER BY nv.created_at DESC
          LIMIT $4",
    )
    .bind(domain_filter)
    .bind(is_global_reader)
    .bind(actor)
    .bind(clamped_limit)
    .fetch_all(&mut *tx)
    .await?;

    let mut items: Vec<ActionableHumanItem> = Vec::new();
    for g in gate_rows {
        let transitions: Vec<(Uuid, String, String, String)> = sqlx::query_as(
            "SELECT transition_id, transition_key, display_name, transition_effect::text
               FROM workflow_transition_definitions
              WHERE source_node_id = $1
              ORDER BY transition_key ASC",
        )
        .bind(g.node_id)
        .fetch_all(&mut *tx)
        .await?;

        let options = transitions
            .into_iter()
            .map(|(tid, tkey, tname, teffect)| ActionableOptionView {
                option_id: tkey.clone(),
                label: tname,
                consequence: format!("执行工作流转换 `{tkey}` ({teffect})"),
                transition_definition_id: Some(tid),
                transition_effect: Some(teffect),
            })
            .collect();

        let inst_title = g
            .instance_metadata
            .as_ref()
            .and_then(|m| m.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let title = if inst_title.is_empty() {
            g.display_name.clone()
        } else {
            format!("{} — {}", inst_title, g.display_name)
        };
        let prompt = g
            .instructions
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| title.clone());
        let surface = g
            .node_metadata
            .as_ref()
            .and_then(|m| m.get("surface"))
            .and_then(Value::as_str)
            .map(ToString::to_string);

        items.push(ActionableHumanItem {
            item_key: format!("human-gate:{}", g.node_visit_id),
            kind: "HUMAN_GATE".to_string(),
            classification: "HUMAN_GATE".to_string(),
            ball_owner: "USER".to_string(),
            domain_id: g.domain_id,
            workflow_instance_id: g.workflow_instance_id,
            workflow_state_version: g.workflow_state_version,
            node_visit_id: g.node_visit_id,
            node_key: g.node_key,
            node_type: "HUMAN_GATE".to_string(),
            assignee_ref_type: g.assignee_ref_type,
            surface,
            node_metadata: g.node_metadata,
            assistance_case_id: None,
            question_id: None,
            source_revision: None,
            fault_domain: None,
            title,
            prompt,
            options,
            created_at: g.visit_created_at,
            escalated_at: None,
        });
    }

    // 2. Active `HUMAN_REQUIRED` assistance cases + SLA-expired `OWNER_PENDING` backstop.
    #[derive(sqlx::FromRow)]
    struct CaseRow {
        domain_id: Uuid,
        workflow_instance_id: Uuid,
        workflow_state_version: i32,
        instance_metadata: Option<Value>,
        node_visit_id: Uuid,
        node_key: String,
        node_display_name: String,
        assistance_case_id: Uuid,
        case_status: String,
        request_payload: Value,
        escalation_payload: Option<Value>,
        case_created_at: DateTime<Utc>,
        escalated_at: Option<DateTime<Utc>>,
        question_id: Option<Uuid>,
        source_revision: Option<i32>,
        question_prompt: Option<String>,
        question_options: Option<Value>,
    }

    let case_rows: Vec<CaseRow> = sqlx::query_as(
        "SELECT wi.domain_id,
                wi.workflow_instance_id,
                wi.workflow_state_version,
                wi.metadata AS instance_metadata,
                nv.node_visit_id,
                nd.node_key,
                nd.display_name AS node_display_name,
                ac.assistance_case_id,
                ac.status AS case_status,
                ac.request_payload,
                ac.escalation_payload,
                ac.created_at AS case_created_at,
                ac.escalated_at,
                q.question_id,
                r.source_revision,
                r.prompt AS question_prompt,
                r.options AS question_options
           FROM workflow_assistance_cases ac
           JOIN workflow_instances wi
             ON wi.workflow_instance_id = ac.workflow_instance_id
            AND wi.current_node_visit_id = ac.node_visit_id
           JOIN workflow_node_visits nv
             ON nv.node_visit_id = ac.node_visit_id
            AND nv.workflow_instance_id = wi.workflow_instance_id
           JOIN workflow_node_definitions nd
             ON nd.node_id = nv.node_id
            AND nd.definition_version_id = wi.definition_version_id
           LEFT JOIN workflow_decision_questions q
             ON q.assistance_case_id = ac.assistance_case_id
           LEFT JOIN workflow_decision_question_revisions r
             ON r.question_id = q.question_id
            AND r.source_revision = q.current_revision
            AND r.active = TRUE
          WHERE NOT wi.cancelled
            AND wi.archived_at IS NULL
            AND ($1::uuid IS NULL OR wi.domain_id = $1)
            AND (
                ac.status = 'HUMAN_REQUIRED'
                OR (
                    ac.status = 'OWNER_PENDING'
                    AND (
                        EXISTS (
                            SELECT 1 FROM workflow_timers wt
                             WHERE wt.node_visit_id = ac.node_visit_id
                               AND wt.timer_kind IN ('STEP_SLA', 'HR_ESCALATION_SLA')
                               AND wt.state IN ('FIRED', 'EXHAUSTED')
                        )
                        OR q.question_id IS NOT NULL
                        OR LOWER(COALESCE(ac.request_payload->>'immediateHumanInbox', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->>'immediate_human_inbox', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->>'requiresHumanSignoff', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->>'requires_human_signoff', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->>'humanBreakGlass', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->>'human_break_glass', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->>'targetsMetaWorkflow', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->>'targets_meta_workflow', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->>'faultClass', '')) = 'human_only_policy_or_auth'
                        OR LOWER(COALESCE(ac.request_payload->>'fault_class', '')) = 'human_only_policy_or_auth'
                        OR LOWER(COALESCE(ac.request_payload->'supportingPayload'->>'immediateHumanInbox', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->'supportingPayload'->>'immediate_human_inbox', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->'supportingPayload'->>'requiresHumanSignoff', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->'supportingPayload'->>'requires_human_signoff', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->'supportingPayload'->>'humanBreakGlass', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->'supportingPayload'->>'human_break_glass', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->'supportingPayload'->>'targetsMetaWorkflow', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->'supportingPayload'->>'targets_meta_workflow', '')) = 'true'
                        OR LOWER(COALESCE(ac.request_payload->'supportingPayload'->>'faultClass', '')) = 'human_only_policy_or_auth'
                        OR LOWER(COALESCE(ac.request_payload->'supportingPayload'->>'fault_class', '')) = 'human_only_policy_or_auth'
                    )
                )
            )
            AND (
                q.question_id IS NULL
                OR NOT EXISTS (
                    SELECT 1 FROM workflow_decision_answers a
                     WHERE a.question_id = q.question_id
                       AND a.source_revision = r.source_revision
                )
            )
            AND (
                $2::boolean = TRUE
                OR wi.created_by_principal_id = $3
                OR nv.assignee_principal_id = $3
                OR q.designated_human_principal_id = $3
                OR EXISTS (
                    SELECT 1 FROM domain_role_bindings drb
                     WHERE drb.domain_id = wi.domain_id
                       AND drb.principal_id = $3
                       AND drb.enabled = TRUE
                )
                OR EXISTS (
                    SELECT 1 FROM workflow_decision_human_designations hd
                     WHERE hd.domain_id = wi.domain_id
                       AND hd.human_principal_id = $3
                       AND hd.active = TRUE
                )
            )
          ORDER BY COALESCE(ac.escalated_at, ac.created_at) DESC
          LIMIT $4",
    )
    .bind(domain_filter)
    .bind(is_global_reader)
    .bind(actor)
    .bind(clamped_limit)
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    for c in case_rows {
        let fault_domain =
            classify_fault_domain(Some(&c.request_payload), c.escalation_payload.as_ref());
        let parsed_options: Vec<ActionableOptionView> = c
            .question_options
            .as_ref()
            .and_then(|v| serde_json::from_value::<Vec<DecisionOption>>(v.clone()).ok())
            .filter(|opts| !opts.is_empty())
            .unwrap_or_else(|| synthesize_fallback_decision_options(&c.node_key))
            .into_iter()
            .map(|o| ActionableOptionView {
                option_id: o.option_id,
                label: o.label,
                consequence: o.consequence,
                transition_definition_id: None,
                transition_effect: None,
            })
            .collect();

        let summary_fallback = c
            .escalation_payload
            .as_ref()
            .and_then(|p| p.get("message").or_else(|| p.get("summary")))
            .and_then(Value::as_str)
            .or_else(|| {
                c.request_payload
                    .get("message")
                    .or_else(|| c.request_payload.get("summary"))
                    .and_then(Value::as_str)
            })
            .unwrap_or("工作流节点受阻，等待本人拍板");

        let inst_title = c
            .instance_metadata
            .as_ref()
            .and_then(|m| m.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let title = if inst_title.is_empty() {
            format!("{} — {}", c.node_display_name, summary_fallback)
        } else {
            format!("{} · {}", inst_title, c.node_display_name)
        };
        let prompt = c
            .question_prompt
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| summary_fallback.to_string());

        let classification = if c.case_status == "HUMAN_REQUIRED" {
            "HUMAN_REQUIRED"
        } else {
            "OWNER_PENDING_ESCALATED"
        };
        let item_key = c
            .question_id
            .map(|q| format!("question:{q}"))
            .unwrap_or_else(|| format!("assistance:{}", c.assistance_case_id));

        items.push(ActionableHumanItem {
            item_key,
            kind: classification.to_string(),
            classification: classification.to_string(),
            ball_owner: "USER".to_string(),
            domain_id: c.domain_id,
            workflow_instance_id: c.workflow_instance_id,
            workflow_state_version: c.workflow_state_version,
            node_visit_id: c.node_visit_id,
            node_key: c.node_key,
            node_type: "TASK".to_string(),
            assignee_ref_type: None,
            surface: Some("personal_workbench".to_string()),
            node_metadata: None,
            assistance_case_id: Some(c.assistance_case_id),
            question_id: c.question_id,
            source_revision: c.source_revision,
            fault_domain,
            title,
            prompt,
            options: parsed_options,
            created_at: c.case_created_at,
            escalated_at: c.escalated_at,
        });
    }

    if items.len() > clamped_limit as usize {
        items.truncate(clamped_limit as usize);
    }

    Ok(ActionableHumanInboxPage {
        schema_version: "svc-workflow-actionable-items.v1".to_string(),
        total_items: items.len(),
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn fallback_decision_options_preserve_in_place_resumability() {
        let opts = synthesize_fallback_decision_options("intake");
        assert_eq!(opts.len(), 3);
        assert_eq!(opts[0].option_id, "resume_and_retry");
        assert!(opts[0].label.contains("intake"));
    }

    #[test]
    fn fault_domain_classifier_separates_shared_infra_from_business_decisions() {
        let auth_req = json!({
            "summary": "token mint failed against 127.0.0.1:4001",
            "supportingPayload": { "error": "AUTH_UNAVAILABLE" }
        });
        assert_eq!(
            classify_fault_domain(Some(&auth_req), None),
            Some("auth-4001".to_string())
        );

        let explicit_dom = json!({
            "supportingPayload": { "faultDomain": "feishu-gateway" }
        });
        assert_eq!(
            classify_fault_domain(None, Some(&explicit_dom)),
            Some("feishu-gateway".to_string())
        );

        let normal_sla = json!({
            "summary": "intake SLA exceeded",
            "supportingPayload": { "reason": "SLA_EXHAUSTED" }
        });
        assert_eq!(classify_fault_domain(Some(&normal_sla), None), None);
    }

    #[test]
    fn immediate_human_signoff_classifier_fast_tracks_explicit_signoff_only() {
        assert!(is_immediate_human_signoff_payload(&json!({
            "summary": "元工作流升级双签确认",
            "supportingPayload": { "targetsMetaWorkflow": true }
        })));
        assert!(is_immediate_human_signoff_payload(&json!({
            "requiresHumanSignoff": true
        })));
        assert!(is_immediate_human_signoff_payload(&json!({
            "supportingPayload": { "human_break_glass": true }
        })));
        assert!(is_immediate_human_signoff_payload(&json!({
            "supportingPayload": { "faultClass": "human_only_policy_or_auth" }
        })));

        // Ordinary agent-recoverable faults keep the 30-minute anti-spam buffer.
        assert!(!is_immediate_human_signoff_payload(&json!({
            "summary": "missing build artifact",
            "supportingPayload": {
                "targetsMetaWorkflow": false,
                "faultClass": "transient_infra"
            }
        })));
        assert!(!is_immediate_human_signoff_payload(&json!({
            "summary": "regular owner pending case"
        })));
    }
}
