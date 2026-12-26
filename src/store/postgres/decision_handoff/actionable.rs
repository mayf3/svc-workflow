//! CTR-ADH-002. Discoverability is independent of retained answer receipts.
use super::*;
use sqlx::{types::Json, Row};

// Keep the live view's authorization, revision and deadline in the same
// snapshot as the Event. A missing Event must fail the page, not hide a row.
const PROJECTION: &str = "
    SELECT q.*, wi.workflow_state_version, c.status AS case_status,
           CASE WHEN q.source_revision = 1 THEN c.escalated_by_principal_id
                ELSE r.published_by_principal_id END AS domain_owner_principal_id,
           e.event_sequence AS escalation_event_sequence
    FROM workflow_live_decision_questions q
    JOIN workflow_decision_question_revisions r
      ON r.question_id = q.question_id AND r.source_revision = q.source_revision
    JOIN workflow_assistance_cases c ON c.assistance_case_id = q.assistance_case_id
    JOIN workflow_instances wi ON wi.workflow_instance_id = q.workflow_instance_id
    LEFT JOIN workflow_events e
      ON e.event_id = q.escalation_event_id AND e.workflow_instance_id = q.workflow_instance_id
     AND e.command_id = c.escalation_command_id AND e.actor_principal_id = c.escalated_by_principal_id
     AND e.source_node_visit_id = q.node_visit_id AND e.target_node_visit_id = q.node_visit_id
     AND e.event_type = 'ASSISTANCE_ESCALATED_TO_HUMAN'
     AND e.event_data->>'assistanceCaseId' = q.assistance_case_id::text
     AND e.event_data->>'newStatus' = c.status AND c.escalated_at = q.escalation_at
     AND e.event_sequence <= wi.workflow_state_version";

#[derive(FromRow)]
struct Question {
    question_id: Uuid,
    domain_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    assistance_case_id: Uuid,
    escalation_event_id: Uuid,
    domain_owner_principal_id: Uuid,
    designated_human_principal_id: Uuid,
    case_status: String,
    escalation_event_sequence: Option<i32>,
    workflow_state_version: i32,
    escalation_at: DateTime<Utc>,
    resolution_due_at: DateTime<Utc>,
    source_revision: i32,
    prompt: String,
    options: Json<Vec<DecisionOption>>,
    evidence_summary: serde_json::Value,
}

impl Question {
    fn view(self, verified_at: DateTime<Utc>) -> Result<DecisionQuestionView, ApiError> {
        Ok(DecisionQuestionView {
            question_id: self.question_id,
            source_revision: self.source_revision,
            human_gate_escalation: HumanGateEscalationSummary {
                version: 1,
                domain_id: self.domain_id,
                workflow_instance_id: self.workflow_instance_id,
                node_visit_id: self.node_visit_id,
                assistance_case_id: self.assistance_case_id,
                escalation_event_id: self.escalation_event_id,
                domain_owner_principal_id: self.domain_owner_principal_id,
                recipient_human_principal_id: self.designated_human_principal_id,
                case_status: self.case_status,
                escalation_event_sequence: self
                    .escalation_event_sequence
                    .ok_or_else(incomplete_gate)?,
                workflow_state_version: self.workflow_state_version,
                escalation_at: self.escalation_at,
                resolution_due_at: self.resolution_due_at,
            },
            classification: "PERSONAL_DECISION",
            prompt: self.prompt,
            options: self.options.0,
            evidence_summary: self.evidence_summary,
            verified_at,
        })
    }
}

pub(super) async fn published_revision(
    tx: &mut Transaction<'_, Postgres>,
    question: Uuid,
    revision: i32,
    published_at: DateTime<Utc>,
) -> Result<DecisionQuestionView, ApiError> {
    sqlx::query_as::<_, Question>(&format!(
        "{PROJECTION} WHERE q.question_id = $1 AND q.source_revision = $2 AND NOT q.answered"
    ))
    .bind(question)
    .bind(revision)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage_err)?
    .ok_or_else(publication_keys::conflict)?
    .view(published_at)
}

pub async fn list_decision_questions(
    pool: &PgPool,
    human_principal_id: Uuid,
    domain_id: Uuid,
    limit: i64,
    after_question_id: Option<Uuid>,
) -> Result<DecisionQuestionPage, ApiError> {
    if !(1..=100).contains(&limit) {
        return Err(ApiError::bad_request(
            "invalid_limit",
            "limit must be between 1 and 100",
        ));
    }
    // Single snapshot. No designation returns no rows. An authorized but
    // empty page returns a single NULL-extended row, never a dummy question.
    let rows = sqlx::query(&format!(
        "SELECT page.* FROM workflow_decision_human_designations d
         LEFT JOIN LATERAL (
             {PROJECTION}
             WHERE q.domain_id = d.domain_id
               AND q.designated_human_principal_id = d.human_principal_id
               AND NOT q.answered AND ($3::uuid IS NULL OR q.question_id > $3)
             ORDER BY q.question_id LIMIT $4
         ) page ON TRUE
         WHERE d.domain_id = $1 AND d.human_principal_id = $2 AND d.active
         ORDER BY page.question_id"
    ))
    .bind(domain_id)
    .bind(human_principal_id)
    .bind(after_question_id)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(storage_err)?;
    if rows.is_empty() {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "not_designated_human",
            "caller is not an active designated human for this domain",
        ));
    }
    let verified_at = Utc::now();
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        if row
            .try_get::<Option<Uuid>, _>("question_id")
            .map_err(storage_err)?
            .is_some()
        {
            items.push(
                Question::from_row(row)
                    .map_err(storage_err)?
                    .view(verified_at)?,
            );
        }
    }
    let next_after_question_id = items.last().map(|i| i.question_id);
    Ok(DecisionQuestionPage {
        items,
        next_after_question_id,
    })
}

pub async fn get_decision_question(
    pool: &PgPool,
    human_principal_id: Uuid,
    case_id: Uuid,
    question_id: Uuid,
) -> Result<DecisionQuestionView, ApiError> {
    sqlx::query_as::<_, Question>(&format!(
        "{PROJECTION}
         WHERE q.assistance_case_id = $1 AND q.question_id = $2
           AND q.designated_human_principal_id = $3 AND NOT q.answered"
    ))
    .bind(case_id)
    .bind(question_id)
    .bind(human_principal_id)
    .fetch_optional(pool)
    .await
    .map_err(storage_err)?
    .ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "decision_question_not_found",
            "decision question not found",
        )
    })?
    .view(Utc::now())
}
