//! CTR-ADH-007. A receipt confirms responsibility, never an operation or a resolution.
use super::*;
use axum::http::StatusCode;
use serde_json::{json, Value};

#[derive(FromRow)]
struct Offer {
    decision_revision: i32,
    classification: String,
    disposition: Value,
    custody_state: String,
    created_by_principal_id: Uuid,
    assignee_principal_id: Option<Uuid>,
    actor_enabled: bool,
    owner_current: bool,
    live: bool,
    case_id: Uuid,
    request_command_id: Uuid,
    request_payload: Value,
    request_payload_digest: String,
}

pub(super) fn conflict() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "custody_conflict",
        "the offer is no longer current or its custody receipt conflicts",
    )
}

impl Offer {
    fn check(&self, actor: Uuid, state: &str) -> Result<(), ApiError> {
        let waiting = state == "WAITING";
        let owner = self.created_by_principal_id == actor;
        let target = self.disposition["responsiblePrincipalId"]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok());
        // The original holder may register a wait pending handoff. Only the
        // actual named recipient can accept. An offer itself grants no role.
        if !self.actor_enabled
            || !(owner || self.assignee_principal_id == Some(actor))
            || (waiting && !owner)
            || (!waiting && target != Some(actor))
        {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "custody_actor_mismatch",
                "caller cannot confirm this responsibility",
            ));
        }
        if !self.live || !self.owner_current || self.classification == "PERSONAL_DECISION" {
            return Err(conflict());
        }
        let kind = self.disposition["kind"].as_str();
        // Only the native work order is resolvable in this store. Text
        // supplied by one party cannot grant authority for another case.
        let source = self.disposition["sourceAuthorityRef"]
            .as_str()
            .and_then(|s| Uuid::parse_str(s.strip_prefix("case:").unwrap_or(s)).ok());
        let operation = self.disposition["originalOperationRef"]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok());
        let condition = self.disposition["releaseConditionRef"].as_str();
        let original = self.request_payload["supportingPayload"]["releaseConditionRef"].as_str();
        let bound_condition =
            condition.is_some_and(|s| !s.trim().is_empty()) && condition == original;
        let matching_kind = kind == Some(&self.classification)
            || (self.classification == "TECHNICAL" && kind == Some("REPAIR"));
        // The Case identifies the work order, not an existing decision.
        // No authoritative decision/coverage/revocation lookup is available
        // here. Leave the offer pending, including purported waiting receipts.
        if self.classification == "EXISTING_DECISION"
            || !matching_kind
            || source != Some(self.case_id)
            || compute_json_digest(&self.request_payload).ok().as_ref()
                != Some(&self.request_payload_digest)
            || ((waiting || self.classification == "THIRD_PARTY_WAIT") && !bound_condition)
            || (matches!(self.classification.as_str(), "TECHNICAL" | "EFFECT_UNKNOWN")
                && operation != Some(self.request_command_id))
            || (self.classification == "UNCLASSIFIED" && !owner)
        {
            return Err(ApiError::unprocessable(
                "custody_evidence_incomplete",
                "the original disposition lacks required responsibility or wait references",
            ));
        }
        Ok(())
    }
}

pub async fn put_custody(
    pool: &PgPool,
    actor: Uuid,
    case_id: Uuid,
    decision_revision: i32,
    request_id: Uuid,
    req: PutCustodyRequest,
) -> Result<Value, ApiError> {
    let state = req.custody_state.as_str();
    if !matches!(state, "ACCEPTED" | "WAITING") {
        return Err(ApiError::unprocessable(
            "invalid_custody_state",
            "custodyState must be ACCEPTED or WAITING",
        ));
    }
    // Self-confirmation can use the server's original key as its local reference.
    // Caller-supplied labels are never used as proof of an external acceptance.
    let receipt = req
        .receipt_ref
        .unwrap_or_else(|| format!("custody:{request_id}"));
    if receipt.trim().is_empty() {
        return Err(ApiError::unprocessable(
            "invalid_custody_receipt",
            "receiptRef cannot be empty",
        ));
    }

    let mut tx = pool.begin().await.map_err(storage_err)?;
    super::super::publication::case(&mut tx, case_id)
        .await
        .map_err(storage_err)?;
    // Lock the same Case as the revision appender. Select latest first, never
    // the last revision that matched a particular actor, state or work type.
    let offer = sqlx::query_as::<_, Offer>(
        "SELECT r.decision_revision, r.classification, r.disposition, r.custody_state,
                r.created_by_principal_id, v.assignee_principal_id,
                c.assistance_case_id AS case_id, c.request_command_id, c.request_payload, c.request_payload_digest,
                EXISTS (SELECT FROM principals p
                        JOIN domain_role_bindings m ON m.principal_id=p.principal_id AND m.enabled
                        WHERE p.principal_id=$2 AND p.enabled AND m.domain_id=r.domain_id
                          AND m.role_key IN ('DOMAIN_OWNER','DOMAIN_MEMBER')) AS actor_enabled,
                EXISTS (SELECT FROM domain_role_bindings rb
                        JOIN principals p ON p.principal_id = rb.principal_id AND p.enabled
                        WHERE rb.principal_id = r.created_by_principal_id AND rb.domain_id = r.domain_id
                          AND rb.role_key = 'DOMAIN_OWNER' AND rb.enabled) AS owner_current,
                (b.managed AND c.status = 'OWNER_PENDING' AND d.enabled
                 AND b.request_command_id=c.request_command_id
                 AND EXISTS (
                   SELECT FROM workflow_command_receipts rc
                   JOIN workflow_events ev ON ev.command_id=rc.command_id
                   WHERE rc.command_id=c.request_command_id AND rc.principal_id=c.requested_by_principal_id
                     AND rc.command_type='REQUEST_WORKFLOW_ASSISTANCE'
                     AND rc.receipt_status='COMPLETED' AND rc.response_status BETWEEN 200 AND 299
                     AND ev.event_type='ASSISTANCE_REQUESTED' AND ev.workflow_instance_id=c.workflow_instance_id
                     AND ev.source_node_visit_id=c.node_visit_id AND ev.target_node_visit_id=c.node_visit_id
                     AND ev.actor_principal_id=c.requested_by_principal_id
                     AND ev.event_data->>'assistanceCaseId'=c.assistance_case_id::text
                     AND ev.event_data->>'payloadDigest'=c.request_payload_digest)
                 AND NOT wi.cancelled AND wi.archived_at IS NULL
                 AND wi.current_node_visit_id IS NOT DISTINCT FROM r.node_visit_id) AS live
         FROM workflow_decision_routings r
         JOIN workflow_assistance_cases c USING (assistance_case_id, workflow_instance_id, node_visit_id)
         JOIN workflow_m5_case_births b USING (assistance_case_id, domain_id, workflow_instance_id, node_visit_id)
         JOIN workflow_instances wi USING (workflow_instance_id, domain_id)
         JOIN workflow_node_visits v USING (workflow_instance_id, node_visit_id)
         JOIN domains d USING (domain_id)
         WHERE r.assistance_case_id = $1
           AND r.decision_revision = (SELECT max(decision_revision) FROM workflow_decision_routings
                                      WHERE assistance_case_id = $1)
         FOR UPDATE OF c, wi, r FOR SHARE OF v",
    )
    .bind(case_id)
    .bind(actor)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?
    .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "decision_routing_not_found", "decision routing not found"))?;
    if decision_revision != offer.decision_revision {
        return Err(conflict());
    }
    offer.check(actor, state)?;

    let replay: Option<bool> = sqlx::query_scalar(
        "SELECT state = $4 AND responsible_principal_id = $5 AND receipt_ref = $6
         FROM workflow_decision_custody_commits
         WHERE assistance_case_id = $1 AND decision_revision = $2 AND request_id = $3",
    )
    .bind(case_id)
    .bind(decision_revision)
    .bind(request_id)
    .bind(state)
    .bind(actor)
    .bind(&receipt)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;

    match replay {
        Some(true) if offer.custody_state == state => {}
        Some(_) => return Err(conflict()),
        None => {
            if offer.custody_state == "ACCEPTED"
                || (offer.custody_state == "WAITING" && state != "ACCEPTED")
            {
                return Err(conflict());
            }
            sqlx::query(
                "INSERT INTO workflow_decision_custody_commits
                    (assistance_case_id, decision_revision, request_id, state, responsible_principal_id, receipt_ref)
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(case_id).bind(decision_revision).bind(request_id)
            .bind(state).bind(actor).bind(&receipt)
            .execute(&mut *tx).await.map_err(storage_err)?;
            let n = sqlx::query(
                "UPDATE workflow_decision_routings
                 SET custody_state = $3, custody_responsible_principal_id = $4, custody_receipt_ref = $5
                 WHERE assistance_case_id = $1 AND decision_revision = $2 AND custody_state = $6",
            )
            .bind(case_id).bind(decision_revision).bind(state)
            .bind(actor).bind(&receipt).bind(&offer.custody_state)
            .execute(&mut *tx).await.map_err(storage_err)?.rows_affected();
            if n != 1 {
                return Err(conflict());
            }
        }
    }
    tx.commit().await.map_err(storage_err)?;
    Ok(json!({
        "assistanceCaseId": case_id,
        "decisionRevision": decision_revision,
        "custodyState": state,
        "responsiblePrincipalId": actor,
        "receiptRef": receipt
    }))
}
