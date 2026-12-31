//! Only published definition facts appear in creator and notice copy.
//! Deliberately do not select request bodies, instance metadata or error text.
use super::*;
use crate::store::postgres::decision_handoff;

const VISIT: &str = "
  FROM workflow_instances w
  JOIN domains d ON d.domain_id=w.domain_id AND d.enabled
  JOIN workflow_definition_versions dv ON dv.definition_version_id=w.definition_version_id
       AND dv.version_status IN ('PUBLISHED','DEPRECATED') AND dv.revoked_at IS NULL
  JOIN workflow_definitions f ON f.workflow_definition_id=dv.workflow_definition_id AND f.domain_id=w.domain_id
  JOIN workflow_node_visits v ON v.node_visit_id=w.current_node_visit_id
       AND v.workflow_instance_id=w.workflow_instance_id
  JOIN workflow_node_definitions n ON n.node_id=v.node_id AND n.definition_version_id=w.definition_version_id
       AND n.node_type <> 'TERMINAL' AND NOT w.cancelled AND w.archived_at IS NULL";

#[derive(sqlx::FromRow)]
pub(super) struct Gate {
    domain_id: Uuid,
    workflow_instance_id: Uuid,
    workflow_state_version: i32,
    node_visit_id: Uuid,
    display_name: String,
    instructions: Option<String>,
    options: sqlx::types::Json<Vec<ActionableOptionView>>,
}

// The inbox and recovery worker resolve exactly the same published obligation.
// The reader still supplies its authenticated actor and optional domain.
pub(super) fn creator_select() -> String {
    format!(
        "SELECT w.domain_id, w.definition_version_id, w.workflow_instance_id, w.workflow_state_version,
                v.node_visit_id, n.display_name, n.instructions,
                COALESCE((SELECT jsonb_agg(jsonb_build_object(
                     'option_id', t.transition_key, 'label', t.display_name,
                     'consequence', format('执行工作流转换 %s (%s)', t.transition_key, t.transition_effect),
                     'transition_definition_id', t.transition_id, 'transition_effect', t.transition_effect)
                     ORDER BY t.transition_key COLLATE \"C\")
                   FROM workflow_transition_definitions t
                   JOIN workflow_node_definitions dest ON dest.node_id=t.target_node_id
                        AND dest.definition_version_id=t.definition_version_id
                  WHERE t.source_node_id=n.node_id AND t.definition_version_id=w.definition_version_id),
                  '[]'::jsonb) AS options
         {VISIT}
         JOIN principals creator ON creator.principal_id=w.created_by_principal_id
           AND creator.principal_type='AGENT' AND creator.enabled
         WHERE w.created_by_principal_id=v.assignee_principal_id
           AND n.assignee_ref_type='WORKFLOW_CREATOR'
           AND n.metadata->'human_gate'='true'::jsonb
           AND n.metadata->>'surface'='personal_workbench'"
    )
}

impl Gate {
    pub(super) fn key(&self) -> Result<String, ApiError> {
        if self.display_name.trim().is_empty()
            || self.options.is_empty()
            || self
                .options
                .iter()
                .any(|o| o.label.trim().is_empty() || o.option_id.trim().is_empty())
        {
            return Err(incomplete());
        }
        Ok(format!("human-gate:{}", self.node_visit_id))
    }
}

pub(super) async fn creator(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    domain: Option<Uuid>,
) -> Result<(Value, Vec<ActionableHumanItem>), ApiError> {
    let generation: Value = sqlx::query_scalar(
        "SELECT to_jsonb(p.updated_at) FROM principals p
         WHERE principal_id=$1 AND principal_type='AGENT' AND enabled",
    )
    .bind(actor)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?
    .ok_or_else(ApiError::forbidden)?;
    let gates = sqlx::query_as::<_, Gate>(&format!(
        "{} AND w.created_by_principal_id=$1 AND ($2::uuid IS NULL OR w.domain_id=$2)",
        creator_select()
    ))
    .bind(actor)
    .bind(domain)
    .fetch_all(&mut **tx)
    .await
    .map_err(storage)?;
    let mut items = Vec::with_capacity(gates.len());
    for gate in gates {
        items.push(ActionableHumanItem {
            item_key: gate.key()?,
            admission: "creator",
            kind: "HUMAN_GATE",
            domain_id: gate.domain_id,
            workflow_instance_id: gate.workflow_instance_id,
            workflow_state_version: gate.workflow_state_version,
            node_visit_id: gate.node_visit_id,
            prompt: gate
                .instructions
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| gate.display_name.clone()),
            title: gate.display_name,
            options: gate.options.0,
            assistance_case_id: None,
            question_id: None,
            source_revision: None,
            evidence_summary: None,
            fault_domain: None,
        });
    }
    Ok((generation, items))
}

#[derive(sqlx::FromRow)]
struct Notice {
    workflow_instance_id: Uuid,
    workflow_state_version: i32,
    node_visit_id: Uuid,
    assistance_case_id: Uuid,
    status: String,
    rule: Value,
    overdue: bool,
    lawful_request: bool,
}

#[derive(Deserialize)]
#[serde(tag = "admission", rename_all = "snake_case", deny_unknown_fields)]
enum NoticeRule {
    Signoff {
        human_principal_id: String,
        designation_epoch: i64,
        title: String,
        prompt: String,
    },
    Emergency {
        human_principal_id: String,
        designation_epoch: i64,
        fault_domain: String,
    },
}

impl Notice {
    fn project(
        self,
        actor: Uuid,
        domain: Uuid,
        epoch: i64,
    ) -> Result<Option<ActionableHumanItem>, ApiError> {
        let target = actor.to_string();
        // Invalid or missing audiences are never guessed. Only defects in
        // obligations addressed to this reader can invalidate their cut.
        if self.rule.get("human_principal_id").and_then(Value::as_str) != Some(target.as_str())
            || self.rule.get("designation_epoch").and_then(Value::as_i64) != Some(epoch)
        {
            return Ok(None);
        }
        let (admission, title, prompt, fault_domain) =
            match serde_json::from_value(self.rule).map_err(|_| incomplete())? {
                NoticeRule::Signoff {
                    human_principal_id,
                    designation_epoch,
                    title,
                    prompt,
                } => {
                    if human_principal_id != target
                        || designation_epoch != epoch
                        || title.trim().is_empty()
                        || prompt.trim().is_empty()
                    {
                        return Err(incomplete());
                    }
                    ("signoff", title, prompt, None)
                }
                NoticeRule::Emergency {
                    human_principal_id,
                    designation_epoch,
                    fault_domain,
                } => {
                    if self.status != "OWNER_PENDING" || !self.overdue {
                        return Ok(None);
                    }
                    if human_principal_id != target
                        || designation_epoch != epoch
                        || !matches!(
                            fault_domain.as_str(),
                            "auth"
                                | "identity"
                                | "delivery"
                                | "scheduler"
                                | "storage"
                                | "network"
                                | "workflow"
                        )
                    {
                        return Err(incomplete());
                    }
                    (
                        "emergency",
                        "紧急故障".into(),
                        "此案已超过处理期限，请在原流程核对故障。".into(),
                        Some(fault_domain),
                    )
                }
            };
        if !self.lawful_request {
            return Err(incomplete());
        }
        Ok(Some(ActionableHumanItem {
            item_key: format!("{admission}:{}", self.assistance_case_id),
            admission,
            kind: if self.status == "HUMAN_REQUIRED" {
                "HUMAN_REQUIRED"
            } else {
                "OWNER_PENDING_ESCALATED"
            },
            domain_id: domain,
            workflow_instance_id: self.workflow_instance_id,
            workflow_state_version: self.workflow_state_version,
            node_visit_id: self.node_visit_id,
            title,
            prompt,
            options: vec![],
            assistance_case_id: Some(self.assistance_case_id),
            question_id: None,
            source_revision: None,
            evidence_summary: None,
            fault_domain,
        }))
    }
}

pub(super) async fn human(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    domain: Uuid,
) -> Result<(Value, Vec<ActionableHumanItem>), ApiError> {
    let (epoch,generation): (i64,Value) = sqlx::query_as(
        "SELECT h.designation_epoch, jsonb_build_array(h.designation_epoch,p.updated_at,d.updated_at)
         FROM workflow_decision_human_designations h
         JOIN domains d ON d.domain_id=h.domain_id AND d.enabled
         JOIN principals p ON p.principal_id=h.human_principal_id AND p.principal_type='HUMAN' AND p.enabled
         WHERE h.domain_id=$1 AND h.human_principal_id=$2 AND h.active",
    ).bind(domain).bind(actor).fetch_optional(&mut **tx).await.map_err(storage)?
        .ok_or_else(ApiError::forbidden)?;
    let mut items = Vec::new();
    for q in decision_handoff::inbox_questions(tx, actor, domain).await? {
        let gate = q.human_gate_escalation;
        items.push(ActionableHumanItem {
            item_key: format!("question:{}", q.question_id),
            admission: "decision",
            kind: "HUMAN_REQUIRED",
            domain_id: domain,
            workflow_instance_id: gate.workflow_instance_id,
            workflow_state_version: gate.workflow_state_version,
            node_visit_id: gate.node_visit_id,
            title: "需要本人决定".into(),
            prompt: q.prompt,
            options: q
                .options
                .into_iter()
                .map(|o| ActionableOptionView {
                    option_id: o.option_id,
                    label: o.label,
                    consequence: o.consequence,
                    transition_definition_id: None,
                    transition_effect: None,
                })
                .collect(),
            assistance_case_id: Some(gate.assistance_case_id),
            question_id: Some(q.question_id),
            source_revision: Some(q.source_revision),
            evidence_summary: Some(Value::Array(
                q.evidence_summary
                    .as_array()
                    .ok_or_else(incomplete)?
                    .iter()
                    .map(|r| serde_json::json!({"sourceType":r["sourceType"],"id":r["id"]}))
                    .collect(),
            )),
            fault_domain: None,
        });
    }
    // A retained question, even one already answered or re-designated, is
    // never relabeled as a hint. HR timers are immutable per case, registered
    // at generation 1. Neither a visit clock nor another case is evidence.
    let notices=sqlx::query_as::<_,Notice>(&format!(
        "SELECT w.workflow_instance_id,w.workflow_state_version,v.node_visit_id,
                c.assistance_case_id,c.status,n.metadata->'human_inbox' AS rule,
                EXISTS (
                  SELECT FROM workflow_timers t
                  WHERE t.timer_kind='HR_ESCALATION_SLA'
                    AND t.target_key='owner-assistance-sla:'||c.assistance_case_id::text
                    AND t.workflow_instance_id=w.workflow_instance_id AND t.node_visit_id=v.node_visit_id
                    AND t.execution_class=w.execution_class::text AND t.generation=1
                    AND t.escalation_reason='SLA_EXHAUSTED' AND t.state IN ('FIRED','EXHAUSTED')
                    AND t.hard_deadline_at <= transaction_timestamp()
                ) AS overdue,
                EXISTS (
                  SELECT FROM workflow_command_receipts r JOIN workflow_events e USING(command_id)
                  WHERE r.command_id=c.request_command_id
                    AND r.command_type='REQUEST_WORKFLOW_ASSISTANCE'
                    AND r.receipt_status='COMPLETED' AND r.response_status BETWEEN 200 AND 299
                    AND r.principal_id=c.requested_by_principal_id
                    AND e.actor_principal_id=r.principal_id AND e.event_type='ASSISTANCE_REQUESTED'
                    AND e.workflow_instance_id=w.workflow_instance_id
                    AND e.source_node_visit_id=v.node_visit_id AND e.target_node_visit_id=v.node_visit_id
                    AND e.from_node_id=n.node_id AND e.to_node_id=n.node_id
                    AND e.event_data->>'assistanceCaseId'=c.assistance_case_id::text
                    AND e.event_data->>'newStatus'='OWNER_PENDING'
                    AND e.event_data->>'payloadDigest'=c.request_payload_digest
                    AND e.event_sequence <= w.workflow_state_version
                    AND (r.response_body->>'source' IS DISTINCT FROM 'execution_policy'
                         OR r.idempotency_key LIKE 'policy-req:%')
                ) AS lawful_request
         {VISIT}
         JOIN workflow_assistance_cases c ON c.workflow_instance_id=w.workflow_instance_id
           AND c.node_visit_id=v.node_visit_id AND c.status IN ('OWNER_PENDING','HUMAN_REQUIRED')
         WHERE w.domain_id=$1 AND n.metadata->'human_inbox'->>'admission' IN ('signoff','emergency')
           AND NOT EXISTS (SELECT FROM workflow_decision_questions q WHERE q.assistance_case_id=c.assistance_case_id)"
    )).bind(domain).fetch_all(&mut **tx).await.map_err(storage)?;
    for notice in notices {
        if let Some(item) = notice.project(actor, domain, epoch)? {
            items.push(item);
        }
    }
    Ok((generation, items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn notice(rule: Value) -> Notice {
        Notice {
            workflow_instance_id: Uuid::from_u128(10),
            workflow_state_version: 3,
            node_visit_id: Uuid::from_u128(11),
            assistance_case_id: Uuid::from_u128(12),
            status: "OWNER_PENDING".into(),
            rule,
            overdue: true,
            lawful_request: true,
        }
    }

    #[test]
    fn same_domain_is_not_consent_and_an_old_epoch_is_not_a_regrant() {
        let actor = Uuid::from_u128(1);
        let domain = Uuid::from_u128(2);
        let other = Uuid::from_u128(3);
        let rule = json!({"admission":"signoff", "human_principal_id":actor,
            "designation_epoch":1, "title":"Release", "prompt":"Confirm the release"});
        assert!(notice(rule.clone())
            .project(other, domain, 1)
            .unwrap()
            .is_none());
        assert!(notice(rule.clone())
            .project(actor, domain, 2)
            .unwrap()
            .is_none());
        let item = notice(rule.clone())
            .project(actor, domain, 1)
            .unwrap()
            .unwrap();
        assert_eq!(item.title, "Release");
        assert_eq!(item.prompt, "Confirm the release");
        assert!(item.options.is_empty() && item.question_id.is_none());
        assert!(item.fault_domain.is_none());
        let mut illegal = notice(rule);
        illegal.lawful_request = false;
        assert!(illegal.project(actor, domain, 1).is_err());
        let flags =
            json!({"requiresHumanSignoff":true,"faultDomain":"auth","human_break_glass":true});
        assert!(notice(flags).project(actor, domain, 1).unwrap().is_none());
    }

    fn emergency(actor: Uuid, fault: &str) -> Notice {
        notice(json!({"admission":"emergency", "human_principal_id":actor,
            "designation_epoch":1,"fault_domain":fault}))
    }

    #[test]
    fn emergency_requires_current_obligation_and_only_publishes_safe_copy() {
        let actor = Uuid::from_u128(1);
        let domain = Uuid::from_u128(2);
        let mut early = emergency(actor, "auth");
        early.overdue = false;
        assert!(early.project(actor, domain, 1).unwrap().is_none());
        let mut handled = emergency(actor, "auth");
        handled.status = "HUMAN_REQUIRED".into();
        assert!(handled.project(actor, domain, 1).unwrap().is_none());
        assert!(emergency(actor, "other").project(actor, domain, 1).is_err());
        let item = emergency(actor, "auth")
            .project(actor, domain, 1)
            .unwrap()
            .unwrap();
        let public = serde_json::to_value(item).unwrap();
        assert_eq!(public["fault_domain"], "auth");
        assert_eq!(public["options"], json!([]));
        for name in [
            "human_principal_id",
            "question_id",
            "source_revision",
            "designation_epoch",
            "rule",
            "evidence_summary",
        ] {
            assert!(public.get(name).is_none());
        }
    }

    #[test]
    fn pagination_preserves_cases_and_rejects_changed_cuts() {
        let actor = Uuid::from_u128(1);
        let domain = Uuid::from_u128(2);
        let reader = Reader::Human { actor, domain };
        let item = |id| {
            let mut case = emergency(actor, "auth");
            case.assistance_case_id = Uuid::from_u128(id);
            case.project(actor, domain, 1).unwrap().unwrap()
        };
        let read = |rows: Vec<ActionableHumanItem>, offset: usize, snapshot: Option<&str>| {
            page(reader, &json!(1), rows, 1, offset, snapshot)
        };
        let first = read(vec![item(6), item(5)], 0, None).unwrap();
        assert_eq!(first.total_items, 2);
        assert_eq!(first.next_offset, Some(1));
        assert_eq!(first.items[0].item_key, item(5).item_key);
        let cursor = Some(first.snapshot_id.as_str());
        let last = read(vec![item(5), item(6)], 1, cursor).unwrap();
        assert_eq!(last.next_offset, None);
        assert_eq!(last.items[0].item_key, item(6).item_key);
        assert_eq!(
            read(vec![item(6), item(7)], 1, cursor).unwrap_err().code(),
            "inbox_snapshot_changed"
        );
        assert_eq!(
            read(vec![item(6), item(6)], 0, None).unwrap_err().code(),
            "inbox_incomplete"
        );
        assert_eq!(
            read(vec![item(6)], 1, None).unwrap_err().code(),
            "inbox_snapshot_changed"
        );
        assert!(page(reader, &json!(2), vec![item(5), item(6)], 1, 1, cursor).is_err());
        assert!(page(
            Reader::Agent {
                actor,
                domain: Some(domain)
            },
            &json!(1),
            vec![item(5), item(6)],
            1,
            1,
            cursor
        )
        .is_err());
    }
}
