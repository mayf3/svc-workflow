//! CTR-ADH-002. Discoverability is independent of retained answer receipts.
use super::*;
use sqlx::{types::Json, Row};

#[derive(FromRow)]
pub(super) struct Question {
    question_id: Uuid,
    domain_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    assistance_case_id: Uuid,
    escalation_event_id: Uuid,
    escalation_at: DateTime<Utc>,
    resolution_due_at: DateTime<Utc>,
    source_revision: i32,
    prompt: String,
    options: Json<Vec<DecisionOption>>,
    evidence_summary: serde_json::Value,
}

impl Question {
    pub(super) fn view(self, verified_at: DateTime<Utc>) -> DecisionQuestionView {
        DecisionQuestionView {
            question_id: self.question_id,
            source_revision: self.source_revision,
            human_gate_escalation: HumanGateEscalationSummary {
                domain_id: self.domain_id,
                workflow_instance_id: self.workflow_instance_id,
                node_visit_id: self.node_visit_id,
                assistance_case_id: self.assistance_case_id,
                escalation_event_id: self.escalation_event_id,
                escalated_at: self.escalation_at,
                resolution_due_at: self.resolution_due_at,
            },
            classification: "PERSONAL_DECISION",
            prompt: self.prompt,
            options: self.options.0,
            evidence_summary: self.evidence_summary,
            verified_at,
        }
    }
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
    let rows = sqlx::query(
        "SELECT page.* FROM workflow_decision_human_designations d
         LEFT JOIN LATERAL (
             SELECT * FROM workflow_live_decision_questions
             WHERE domain_id = d.domain_id
               AND designated_human_principal_id = d.human_principal_id
               AND NOT answered AND ($3::uuid IS NULL OR question_id > $3)
             ORDER BY question_id LIMIT $4
         ) page ON TRUE
         WHERE d.domain_id = $1 AND d.human_principal_id = $2 AND d.active
         ORDER BY page.question_id",
    )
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
                    .view(verified_at),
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
    sqlx::query_as::<_, Question>(
        "SELECT * FROM workflow_live_decision_questions
         WHERE assistance_case_id = $1 AND question_id = $2
           AND designated_human_principal_id = $3 AND NOT answered",
    )
    .bind(case_id)
    .bind(question_id)
    .bind(human_principal_id)
    .fetch_optional(pool)
    .await
    .map_err(storage_err)?
    .map(|q| q.view(Utc::now()))
    .ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "decision_question_not_found",
            "decision question not found",
        )
    })
}
