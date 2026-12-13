// Isolated negative control. No predecessor delivery, production actor or
// replacement of the original activation. The active cohort has exactly one
// unproven, just-resolved repair case when this test starts.
async fn request_again(pool: &PgPool, graphs: &Value, phase: &str) -> Value {
    let o = Origin::load(pool, 0).await;
    let t = load_task(pool, o.root, o.owner_id, graph_for(graphs, 0)).await;
    let c = t.current(pool).await;
    assert!(!o.pending && c == ("step_2".to_owned(), o.visit, Some(o.actor), o.baseline + 2));
    let guard: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT FROM oc_lab.deliveries)
        AND NOT EXISTS (SELECT FROM workflow_submissions WHERE source_node_visit_id=$1)
        AND EXISTS (SELECT FROM workflow_assistance_cases WHERE assistance_case_id=$2 AND status='RESOLVED'
         AND resolved_by_principal_id=$3 AND resolution_command_id IS NOT NULL)")
        .bind(o.visit).bind(o.case_id).bind(t.owner).fetch_one(pool).await.unwrap();
    assert!(guard);
    if phase == "reentry-missing" {
        let edge = t.edge(&c.0, false);
        let transition = t.transitions[string(edge, "key")];
        let missing = execute_workflow_transition(
            pool,
            common::admitting_gate(),
            ExecuteWorkflowTransitionCommand {
                principal_id: PrincipalId::from_uuid(o.actor),
                idempotency_key: format!("reentry-missing:{}", o.case_id),
                command_schema_version: "v1".into(),
                workflow_instance_id: WorkflowInstanceId::from_uuid(o.root),
                expected_workflow_state_version: c.3,
                transition_definition_id: TransitionId::from_uuid(transition),
                submission_payload: None,
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(missing, E::SubmissionRequired));
        assert_eq!(c, t.current(pool).await);
        return json!({"actor":o.actor,"root":o.root,"visit":o.visit,"version":c.3,"transition":transition,
          "error":svc_workflow::domain::workflow_instance::errors::transition_error_label(&missing)});
    }
    let refused: Uuid = sqlx::query_scalar(
        "SELECT command_id FROM workflow_command_receipts WHERE principal_id=$1
        AND command_type='EXECUTE_WORKFLOW_TRANSITION' AND idempotency_key=$2
        AND receipt_status='COMPLETED' AND response_body->>'error'='submission_required'",
    )
    .bind(o.actor)
    .bind(format!("reentry-missing:{}", o.case_id))
    .fetch_one(pool)
    .await
    .unwrap();
    let cmd = RequestAssistanceCommand {
        principal_id: PrincipalId::from_uuid(o.actor),
        idempotency_key: format!("reentry-request:{}", o.case_id),
        command_schema_version: "v1".into(),
        workflow_instance_id: WorkflowInstanceId::from_uuid(o.root),
        current_node_visit_id: NodeVisitId::from_uuid(o.visit),
        expected_workflow_state_version: c.3,
        request: AssistancePayload {
            message: "Isolated repair still requires a submission.".into(),
            supporting_payload: Some(json!({"previousCase":o.case_id,"refusedCommand":refused})),
        },
    };
    let opened = request_assistance(pool, cmd.clone(), 5).await.unwrap();
    let repeated = request_assistance(pool, cmd, 5).await.unwrap();
    assert!(!opened.replayed && repeated.replayed && opened.assistance_case_id != o.case_id);
    assert_eq!(json!(opened), json!(repeated));
    assert_eq!(t.current(pool).await, (c.0, c.1, c.2, c.3 + 1));
    json!({"first":opened,"retry":repeated,"first_replayed":opened.replayed,"retry_replayed":repeated.replayed})
}

fn assistance_denial(err: AssistanceError) -> Value {
    json!([err.code(), err.status_code()])
}

async fn inspect_reentry(pool: &PgPool, graphs: &Value, phase: &str) -> Value {
    use axum::response::IntoResponse;
    use svc_workflow::application::workflow_instance::assistance::{
        escalate_assistance_to_human, get_assistance_case,
    };
    use svc_workflow::domain::workflow_instance::assistance::EscalateAssistanceCommand;
    let (root,visit,actor,owner,scheduler,intent,baseline,attempt,old,new,proof,foreign):
        (Uuid,Uuid,Uuid,Uuid,Uuid,Uuid,i32,String,Uuid,Uuid,String,Uuid)=sqlx::query_as(
        "SELECT o.root,o.visit,o.actor,o.owner_id,o.scheduler,o.intent,o.baseline,o.attempt,
          c.assistance_case_id,z.assistance_case_id,c.resolution_payload#>>'{supportingPayload,isolatedReceiptSha256}',other.owner_id
        FROM oc_lab.origins o JOIN oc_lab.origins other ON other.slot=1 AND other.domain_id<>o.domain_id
        JOIN workflow_assistance_cases c ON c.workflow_instance_id=o.root AND c.node_visit_id=o.visit
          AND c.status='RESOLVED' AND c.resolved_by_principal_id=o.owner_id
        JOIN workflow_assistance_cases z ON z.workflow_instance_id=o.root AND z.node_visit_id=o.visit
          AND z.status='OWNER_PENDING' AND z.requested_by_principal_id=o.actor
        WHERE o.slot=0 AND NOT EXISTS (SELECT FROM oc_lab.deliveries)")
        .fetch_one(pool).await.unwrap();
    let t = load_task(pool, root, owner, graph_for(graphs, 0)).await;
    let c = t.current(pool).await;
    assert_eq!(c, ("step_2".to_owned(), visit, Some(actor), baseline + 3));
    if phase == "reentry-control" {
        let resolution = ResolveAssistanceCommand {
            principal_id: PrincipalId::from_uuid(owner),
            idempotency_key: format!("oc-resolve:{old}:{proof}"),
            command_schema_version: "v1".into(),
            assistance_case_id: AssistanceCaseId::from_uuid(old),
            expected_workflow_state_version: baseline + 1,
            resolution: AssistancePayload {
                message: "Isolated exercise only. No external publication or human approval."
                    .into(),
                supporting_payload: Some(json!({"isolatedReceiptSha256":proof})),
            },
        };
        let replay = resolve_assistance(pool, resolution.clone()).await.unwrap();
        assert!(replay.replayed && replay.assistance_case_id == old);
        let mut mismatch = ResolveAssistanceCommand {
            assistance_case_id: AssistanceCaseId::from_uuid(new),
            expected_workflow_state_version: c.3,
            ..resolution
        };
        let conflict = resolve_assistance(pool, mismatch.clone())
            .await
            .unwrap_err();
        assert!(matches!(conflict, AssistanceError::IdempotencyConflict));
        mismatch.idempotency_key = format!("reentry-stale:{new}");
        mismatch.expected_workflow_state_version = c.3 - 1;
        let stale = resolve_assistance(pool, mismatch.clone())
            .await
            .unwrap_err();
        assert!(matches!(
            stale,
            AssistanceError::WorkflowStateVersionConflict { .. }
        ));
        mismatch.idempotency_key = format!("reentry-foreign:{new}");
        mismatch.expected_workflow_state_version = c.3;
        mismatch.principal_id = PrincipalId::from_uuid(foreign);
        mismatch.resolution = fixture::payload("Isolated foreign Owner refusal.");
        let denied = resolve_assistance(pool, mismatch).await.unwrap_err();
        assert!(matches!(denied, AssistanceError::NotDomainOwner));
        let escalation = escalate_assistance_to_human(
            pool,
            EscalateAssistanceCommand {
                principal_id: PrincipalId::from_uuid(owner),
                idempotency_key: format!("reentry-ask:{new}"),
                command_schema_version: "v1".into(),
                assistance_case_id: AssistanceCaseId::from_uuid(new),
                expected_workflow_state_version: c.3,
                escalation: fixture::payload("Isolated missing routing refusal."),
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(
            escalation,
            AssistanceError::DecisionRoutingGuardFailed(_)
        ));
        assert_eq!(c, t.current(pool).await);
        return json!({"old_reply":replay,"replayed":replay.replayed,"target":new,"actor":owner,
          "conflict":assistance_denial(conflict),"stale":assistance_denial(stale),
          "foreign":assistance_denial(denied),"foreign_actor":foreign,"escalation":assistance_denial(escalation)});
    }
    let q = WorkflowQueryService::new(pool.clone());
    let owner_detail = actor_view(&q, &t, &c, owner).await;
    let actor_detail = actor_view(&q, &t, &c, actor).await;
    let readonly = detail(&q, &t, owner, false).await;
    let unseen = get_assistance_case(pool, foreign, new).await.unwrap_err();
    let mut views = vec![];
    for case in [old, new] {
        let v = get_assistance_case(pool, owner, case).await.unwrap();
        views.push(json!({"case":v.assistance_case_id,"root":v.workflow_instance_id,
            "domain":v.domain_id,"visit":v.node_visit_id,"current":v.current_node_visit_id,
            "node":v.node.node_key,"status":v.status,"version":v.workflow_state_version,
            "requester":v.requested_by_principal_id,"resolver":v.resolved_by_principal_id,
            "obligation":v.owner_obligation,"binding":v.governance_binding,"escalator":v.escalated_by_principal_id}));
    }
    let routing =
        svc_workflow::store::postgres::decision_handoff::get_decision_routing(pool, owner, new)
            .await
            .unwrap_err();
    let code = routing.code();
    let status = routing.into_response().status().as_u16();
    let unmanaged = managed(pool, owner, root, None).await.unwrap_err();
    let feed = q
        .list_due_dispatch_intents(scheduler, 100, None)
        .await
        .unwrap();
    let previous = evidence(&q, scheduler, intent, &attempt, baseline).await;
    let current = evidence(&q, scheduler, intent, &prior(visit, 2), baseline + 2).await;
    json!({"owner":owner,"actor":actor,"owner_detail":owner_detail,"actor_detail":actor_detail,"cases":views,
        "readonly":readonly["detail"]["authorized_actions_status"],"readonly_actions":readonly["detail"]["authorized_actions"],
        "foreign":assistance_denial(unseen),"route":[code,status],"managed":[unmanaged.code,unmanaged.status],
        "old_resume":previous,"next_resume":current,"due":feed})
}
