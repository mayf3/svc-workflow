//! CTR-ADH-002. Discoverability is independent of retained answer receipts.
use super::*;
use sqlx::{types::Json, Row};

// Keep the live view's authorization, revision and deadline in the same
// snapshot as the Event. A missing Event must fail the page, not hide a row.
const PROJECTION: &str = "
    SELECT q.*, wi.workflow_state_version, c.status AS case_status,
           r.question_draft_digest,
           CASE WHEN q.source_revision=1 THEN w.source_versions ELSE r.source_versions END AS source_versions,
           COALESCE(
             cmd.command_id IS NOT NULL AND route.assistance_case_id IS NOT NULL
             AND (b.assistance_case_id IS NULL OR NOT b.managed OR w.command_id IS NOT NULL)
             AND (q.source_revision<>1 OR (r.question_draft_digest=route.question_draft_digest
                                       AND r.evidence_summary=route.evidence_refs
                                       AND route.question_draft->>'recipientDesignationRef'=q.designated_human_principal_id::text))
             AND (q.source_revision=1 OR
                 (r.published_by_principal_id IS NOT NULL AND r.source_versions IS NOT NULL
                     AND r.publication_key_hash IS NOT NULL AND r.publication_request_hash IS NOT NULL)),
             FALSE) AS lawful_publication,
           CASE WHEN q.source_revision = 1 THEN c.escalated_by_principal_id
                ELSE r.published_by_principal_id END AS domain_owner_principal_id,
           e.event_sequence AS escalation_event_sequence
    FROM workflow_live_decision_questions q
    JOIN workflow_decision_questions origin ON origin.question_id=q.question_id
      AND origin.source_decision_revision IS NOT NULL
      AND NOT EXISTS (SELECT FROM principals hp WHERE hp.principal_id=q.designated_human_principal_id
                      AND (NOT hp.enabled OR hp.principal_type<>'HUMAN'))
    JOIN workflow_decision_question_revisions r
      ON r.question_id = q.question_id AND r.source_revision = q.source_revision
    JOIN workflow_assistance_cases c ON c.assistance_case_id = q.assistance_case_id
    JOIN workflow_instances wi ON wi.workflow_instance_id = q.workflow_instance_id
    LEFT JOIN workflow_command_receipts cmd
      ON cmd.command_id=c.escalation_command_id AND cmd.principal_id=c.escalated_by_principal_id
     AND cmd.command_type='ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN'
     AND cmd.receipt_status='COMPLETED' AND cmd.response_status BETWEEN 200 AND 299
    LEFT JOIN workflow_decision_routings route
      ON route.assistance_case_id=c.assistance_case_id AND route.domain_id=q.domain_id
     AND route.workflow_instance_id=q.workflow_instance_id AND route.node_visit_id=q.node_visit_id
     AND route.decision_revision=origin.source_decision_revision AND route.classification='PERSONAL_DECISION'
     AND route.created_by_principal_id=c.escalated_by_principal_id
    LEFT JOIN workflow_m5_case_births b ON b.assistance_case_id=c.assistance_case_id
    LEFT JOIN workflow_m5_escalation_witnesses w
      ON w.assistance_case_id=b.assistance_case_id AND w.question_id=q.question_id
     AND w.command_id=cmd.command_id AND w.request_hash=cmd.request_hash AND w.owner_id=cmd.principal_id
     AND w.decision_revision=route.decision_revision AND w.question_draft_digest=route.question_draft_digest
     AND w.evaluated_at=c.escalated_at AND b.request_command_id=c.request_command_id
     AND b.domain_id=q.domain_id AND b.workflow_instance_id=q.workflow_instance_id AND b.node_visit_id=q.node_visit_id
     AND (q.source_revision<>1 OR (w.human_principal_id=q.designated_human_principal_id
          AND w.designation_epoch=origin.designation_epoch))
    LEFT JOIN workflow_events e
      ON e.event_id = q.escalation_event_id AND e.workflow_instance_id = q.workflow_instance_id
     AND e.command_id = c.escalation_command_id AND e.actor_principal_id = c.escalated_by_principal_id
     AND e.source_node_visit_id = q.node_visit_id AND e.target_node_visit_id = q.node_visit_id
     AND e.event_type = 'ASSISTANCE_ESCALATED_TO_HUMAN'
     AND e.event_data->>'assistanceCaseId' = q.assistance_case_id::text
     AND e.event_data->>'newStatus' = c.status AND c.escalated_at = q.escalation_at
     AND e.event_data->>'payloadDigest'=c.escalation_payload_digest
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
    source_versions: Option<serde_json::Value>,
    question_draft_digest: String,
    lawful_publication: bool,
}

impl Question {
    fn view(self, verified_at: DateTime<Utc>) -> Result<DecisionQuestionView, ApiError> {
        // Do not re-run temporal eligibility at read time. Verify the
        // immutable publication link, the actual revision and minimal
        // evidence. A valid historical choice need not include DECLINE.
        let draft = QuestionDraft {
            prompt: self.prompt.clone(),
            options: self.options.0.clone(),
            recipient_designation_ref: self.designated_human_principal_id,
        };
        if !self.lawful_publication
            || self.prompt.trim().is_empty()
            || validate_options(&draft.options).is_err()
            || compute_question_draft_digest(&draft).map_err(|_| incomplete_gate())?
                != self.question_draft_digest
            || !valid_evidence(&self.evidence_summary, self.source_versions.as_ref())
        {
            return Err(incomplete_gate());
        }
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
           AND EXISTS (SELECT FROM domains dm WHERE dm.domain_id=d.domain_id AND dm.enabled)
           AND NOT EXISTS (SELECT FROM principals hp WHERE hp.principal_id=d.human_principal_id
                           AND (NOT hp.enabled OR hp.principal_type<>'HUMAN'))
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

// Every reference must match its published version in order. Pre-M5
// questions have no M5 versions and keep their original routing evidence.
fn valid_evidence(summary: &serde_json::Value, versions: Option<&serde_json::Value>) -> bool {
    let Some(refs) = summary.as_array().filter(|refs| !refs.is_empty()) else {
        return false;
    };
    if versions.is_some_and(|v| v.as_array().map(Vec::len) != Some(refs.len())) {
        return false;
    }
    let mut seen = std::collections::HashSet::new();
    refs.iter().enumerate().all(|(i, entry)| {
        let Some(kind) = entry["sourceType"].as_str() else {
            return false;
        };
        let Some(id) = entry["id"].as_str() else {
            return false;
        };
        !kind.trim().is_empty()
            && !id.trim().is_empty()
            && seen.insert((kind, id))
            && versions.is_none_or(|v| v[i]["sourceType"] == kind && v[i]["id"] == id)
    })
}

pub(crate) async fn inbox_questions(
    tx: &mut Transaction<'_, Postgres>,
    human: Uuid,
    domain: Uuid,
) -> Result<Vec<DecisionQuestionView>, ApiError> {
    let rows = sqlx::query_as::<_, Question>(&format!(
        "{PROJECTION} WHERE q.domain_id=$1 AND q.designated_human_principal_id=$2 AND NOT q.answered"
    )).bind(domain).bind(human).fetch_all(&mut **tx).await.map_err(storage_err)?;
    let now = Utc::now();
    rows.into_iter().map(|q| q.view(now)).collect()
}

pub(super) async fn answer_options(
    tx: &mut Transaction<'_, Postgres>,
    question: Uuid,
    revision: i32,
) -> Result<Option<Vec<DecisionOption>>, ApiError> {
    let row = sqlx::query_as::<_, Question>(&format!(
        "{PROJECTION} WHERE q.question_id=$1 AND q.source_revision=$2"
    ))
    .bind(question)
    .bind(revision)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage_err)?;
    row.map(|q| q.view(Utc::now()).map(|v| v.options))
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::valid_evidence;
    use serde_json::json;

    #[test]
    fn read_evidence_matches_exactly_the_frozen_refs() {
        let summary = json!([{"sourceType":"case","id":"one"}]);
        let versions = json!([{"sourceType":"case","id":"one","version":1}]);
        assert!(valid_evidence(&summary, Some(&versions)));
        assert!(valid_evidence(&summary, None));
        assert!(!valid_evidence(&json!([]), None));
        assert!(!valid_evidence(
            &json!([{"sourceType":"case","id":"two"}]),
            Some(&versions)
        ));
        assert!(!valid_evidence(&json!([summary[0], summary[0]]), None));
        assert!(!valid_evidence(
            &json!({"source":"engine_sla_in_place_escalation"}),
            None
        ));
    }
}
