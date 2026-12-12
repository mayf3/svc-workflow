//! CTR-ADH-002 / 007: the key proves which request was committed.
//! It is never authority to republish, answer, or roll back newer custody.
use super::*;
use serde_json::json;

pub(super) struct Publication {
    pub key: String,
    pub request: String,
}

fn invalid(_: String) -> ApiError {
    ApiError::unprocessable("publication_digest", "cannot bind publication request")
}

pub(super) fn conflict() -> ApiError {
    ApiError::new(
        axum::http::StatusCode::CONFLICT,
        "publication_conflict",
        "the key binds another request or the publication is no longer current",
    )
}

impl Publication {
    // In-process callers predating the HTTP endpoint pass no header. Their
    // deterministic key is disjoint from caller-supplied HTTP keys.
    pub fn bind(key: Option<&str>, data: &impl Serialize) -> Result<Self, ApiError> {
        let body = serde_json::to_value(data).map_err(|e| invalid(e.to_string()))?;
        let request = compute_json_digest(&body).map_err(invalid)?;
        let key = match key {
            Some("") => {
                return Err(ApiError::bad_request(
                    "missing_idempotency_key",
                    "empty key",
                ))
            }
            Some(k) => json!(["http", k]),
            None => json!(["in-process", request]),
        };
        Ok(Self {
            key: compute_json_digest(&key).map_err(invalid)?,
            request,
        })
    }

    pub async fn routing(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        case: Uuid,
        actor: Uuid,
        current: i32,
    ) -> Result<Option<DecisionRoutingView>, ApiError> {
        let committed: Option<(i32, String)> = sqlx::query_as(
            "SELECT decision_revision, publication_request_hash
             FROM workflow_decision_routings WHERE assistance_case_id = $1
               AND created_by_principal_id = $2 AND publication_key_hash = $3",
        )
        .bind(case)
        .bind(actor)
        .bind(&self.key)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage_err)?;
        match committed {
            None => Ok(None),
            Some((rev, hash)) if rev == current && hash == self.request => {
                current_route(tx, case).await.map(Some)
            }
            _ => Err(conflict()),
        }
    }

    pub async fn revision(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        question: Uuid,
        actor: Uuid,
        current: i32,
    ) -> Result<Option<DecisionQuestionView>, ApiError> {
        let committed: Option<(i32, String, DateTime<Utc>)> = sqlx::query_as(
            "SELECT source_revision, publication_request_hash, created_at
             FROM workflow_decision_question_revisions WHERE question_id = $1
               AND published_by_principal_id = $2 AND publication_key_hash = $3",
        )
        .bind(question)
        .bind(actor)
        .bind(&self.key)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage_err)?;
        match committed {
            None => Ok(None),
            Some((rev, hash, at)) if rev == current && hash == self.request => {
                // A stale/answered question cannot become actionable on ACK loss.
                let row = sqlx::query_as::<_, actionable::Question>(
                    "SELECT * FROM workflow_live_decision_questions
                     WHERE question_id = $1 AND source_revision = $2 AND NOT answered",
                )
                .bind(question)
                .bind(rev)
                .fetch_optional(&mut **tx)
                .await
                .map_err(storage_err)?
                .ok_or_else(conflict)?;
                Ok(Some(row.view(at)))
            }
            _ => Err(conflict()),
        }
    }
}
