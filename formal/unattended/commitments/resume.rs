// Included only in the isolated paths test crate. Hand real serialized
// service responses to the installed Core module, with fixture identities.
use svc_workflow::application::workflow_instance::{
    authorized_actions::ActionCredential,
    query_service::WorkflowQueryService,
    query_types::{GetWorkflowInstanceDetail, WorkflowQueryError},
};
use svc_workflow::http::dto::{
    OwnerAssistanceResumeEvidenceDto, OwnerAssistanceResumeEvidenceEnvelope,
};

use sha2::{Digest, Sha256};
use svc_workflow::application::workflow_instance::assistance::adopt_stock_owner_intake;
use svc_workflow::domain::workflow_instance::assistance::{
    AdoptStockOwnerIntakeCommand, AssistanceError,
};
use svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::reads::managed;

fn prior(visit: Uuid, generation: usize) -> String {
    let mut text = visit.to_string();
    if generation > 1 {
        text.push_str(&format!("#gen{}", generation));
    }
    format!(
        "wfeat-{}",
        &format!("{:x}", Sha256::digest(text.as_bytes()))[..24]
    )
}

async fn detail(q: &WorkflowQueryService, t: &Task, actor: Uuid, execute: bool) -> Value {
    let x = q
        .get_workflow_instance_detail_with_authorized_actions(
            GetWorkflowInstanceDetail {
                actor_principal_id: actor,
                workflow_instance_id: t.root,
            },
            ActionCredential {
                execute_scope: execute,
                write_gate_open: true,
                max_returns_per_edge: 5,
            },
        )
        .await
        .unwrap();
    serde_json::to_value(x).unwrap()
}

async fn evidence(
    q: &WorkflowQueryService,
    scheduler: Uuid,
    intent: Uuid,
    prev: &str,
    baseline: i32,
) -> Value {
    let raw = q
        .get_owner_assistance_resume_evidence(scheduler, intent, prev, baseline)
        .await
        .unwrap();
    let evidence = raw
        .map(OwnerAssistanceResumeEvidenceDto::try_from)
        .transpose()
        .unwrap();
    serde_json::to_value(OwnerAssistanceResumeEvidenceEnvelope { evidence }).unwrap()
}

async fn capture(
    q: &WorkflowQueryService,
    scheduler: Uuid,
    t: &Task,
    c: &Current,
    intent: Uuid,
    prev: &str,
    second: Option<i32>,
) -> Value {
    let who = c.2.unwrap();
    let feed = q
        .list_due_dispatch_intents(scheduler, 100, None)
        .await
        .unwrap();
    let body = detail(q, t, who, true).await;
    let owner = detail(q, t, t.owner, true).await;
    let token = detail(q, t, who, false).await;
    let original = evidence(q, scheduler, intent, prev, c.3).await;
    let version = body["detail"]["instance"]["workflow_state_version"]
        .as_i64()
        .unwrap() as i32;
    let late = evidence(q, scheduler, intent, prev, version).await;
    let shifted = if let Some(b) = second {
        evidence(
            q,
            scheduler,
            intent,
            &prior(c.1, ((b - c.3) / 2 + 1) as usize),
            b,
        )
        .await
    } else {
        Value::Null
    };
    json!({"detail":body,"ownerDetail":owner,"readOnlyDetail":token,
           "feed":{"items":feed},"fromBaseline":original,"fromCurrent":late,"fromSecond":shifted})
}

#[tokio::test]
async fn resume_contract() {
    let pool = common::create_pool().await;
    let private:bool=sqlx::query_scalar("SELECT inet_server_addr() IS NULL AND current_setting('listen_addresses')='' AND current_setting('port')='55439' AND current_setting('is_superuser')='off' AND current_user='unattended_fixture' AND (SELECT count(*)=44 FROM _sqlx_migrations WHERE success)").fetch_one(&pool).await.unwrap();
    assert!(private);
    let scheduler = fixture::seed_agent(&pool, "scheduler").await;
    sqlx::query("INSERT INTO global_role_bindings(binding_id,principal_id,role_key,enabled) VALUES($1,$2,'GLOBAL_SCHEDULER_READ',TRUE)")
         .bind(id()).bind(scheduler).execute(&pool).await.unwrap();
    let q = WorkflowQueryService::new(pool.clone());
    let graphs: Value = serde_json::from_str(include_str!("all.json")).unwrap();
    for (g, v, cut) in [
        ("repair9", 9, "step_2"),
        ("article9", 9, "outline_review"),
        ("distribution7", 7, "waiting_authorization"),
        ("distribution7", 7, "waiting_authorization"),
    ] {
        let t = seed(&pool, graphs[g].clone(), v).await;
        loop {
            let c = t.current(&pool).await;
            if c.0 == cut {
                break;
            }
            assert!(c.3 < 5);
            let e = t.edge(&c.0, false);
            t.advance(&pool, &c, e, e["fixture"].clone()).await;
        }
        let c = t.current(&pool).await;
        let dispatch = q
            .list_due_dispatch_intents(scheduler, 100, None)
            .await
            .unwrap()
            .into_iter()
            .find(|i| i.workflow_instance_id == t.root)
            .unwrap();
        let identity = serde_json::to_value(dispatch).unwrap();
        let intent: Uuid = serde_json::from_value(identity["dispatchIntentId"].clone()).unwrap();
        let prev = prior(c.1, 1);
        let policy = managed(&pool, c.2.unwrap(), t.root, None)
            .await
            .unwrap_err();
        assert_eq!(
            (policy.status, policy.code.as_str()),
            (404, "owner_obligation_not_managed")
        );
        let unauthorized = q
            .get_owner_assistance_resume_evidence(t.owner, intent, &prev, c.3)
            .await;
        assert!(matches!(
            unauthorized,
            Err(WorkflowQueryError::SchedulerReadRoleRequired)
        ));
        let before = capture(&q, scheduler, &t, &c, intent, &prev, None).await;
        let first = t.request(&pool, &c).await;
        let held = t.current(&pool).await;
        let adoption = adopt_stock_owner_intake(
            &pool,
            AdoptStockOwnerIntakeCommand {
                principal_id: PrincipalId::from_uuid(t.owner),
                idempotency_key: key(),
                command_schema_version: "v1".into(),
                assistance_case_id: AssistanceCaseId::from_uuid(first),
                current_node_visit_id: NodeVisitId::from_uuid(c.1),
                expected_workflow_state_version: held.3,
            },
        )
        .await;
        assert!(matches!(
            adoption,
            Err(AssistanceError::AssistanceStatusConflict)
        ));
        assert_eq!(t.current(&pool).await, held);
        let open = capture(&q, scheduler, &t, &c, intent, &prev, None).await;
        t.resolve_control(&pool, &held, first).await;
        let restored = t.current(&pool).await;
        let once = capture(&q, scheduler, &t, &c, intent, &prev, None).await;
        let second = t.request(&pool, &restored).await;
        let again = capture(&q, scheduler, &t, &c, intent, &prev, Some(restored.3)).await;
        t.resolve_control(&pool, &t.current(&pool).await, second)
            .await;
        let twice = capture(&q, scheduler, &t, &c, intent, &prev, Some(restored.3)).await;
        assert_ne!(first, second);
        let current = t.current(&pool).await;
        let e = t.edge(&current.0, false);
        t.advance(&pool, &current, e, e["fixture"].clone()).await;
        let advanced = capture(&q, scheduler, &t, &c, intent, &prev, Some(restored.3)).await;
        println!(
            "RESUME {}",
            json!({"family":g,"management":policy.code,"stock":adoption.unwrap_err().code(),"baseline":c.3,"intent":identity,"prev":prev,"ids":[first,second],
                                  "views":[before,open,once,again,twice,advanced]})
        );
    }
    // Repeated ordinary assistance, one visit, no business transition.
    let t = seed(&pool, graphs["repair9"].clone(), 9).await;
    let c = t.current(&pool).await;
    let e = t.edge(&c.0, false);
    t.advance(&pool, &c, e, e["fixture"].clone()).await;
    let c = t.current(&pool).await;
    assert_eq!(c.0, "step_2");
    let policy = managed(&pool, c.2.unwrap(), t.root, None)
        .await
        .unwrap_err();
    assert_eq!(policy.code, "owner_obligation_not_managed");
    let dispatch = q
        .list_due_dispatch_intents(scheduler, 100, None)
        .await
        .unwrap()
        .into_iter()
        .find(|d| d.workflow_instance_id == t.root)
        .unwrap();
    let identity = serde_json::to_value(dispatch).unwrap();
    let intent: Uuid = serde_json::from_value(identity["dispatchIntentId"].clone()).unwrap();
    let prev = prior(c.1, 1);
    let mut views = vec![capture(&q, scheduler, &t, &c, intent, &prev, None).await];
    let mut ids = vec![];
    for index in 0..5 {
        let current = t.current(&pool).await;
        assert_eq!(current.3, c.3 + 2 * index);
        let x = t.request(&pool, &current).await;
        assert!(!ids.contains(&x));
        ids.push(x);
        views.push(capture(&q, scheduler, &t, &c, intent, &prev, Some(current.3)).await);
        t.resolve_control(&pool, &t.current(&pool).await, x).await;
        views.push(capture(&q, scheduler, &t, &c, intent, &prev, Some(current.3)).await);
    }
    let current = t.current(&pool).await;
    let sixth = request_assistance(
        &pool,
        RequestAssistanceCommand {
            principal_id: PrincipalId::from_uuid(c.2.unwrap()),
            idempotency_key: key(),
            command_schema_version: "v1".into(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(t.root),
            current_node_visit_id: NodeVisitId::from_uuid(c.1),
            expected_workflow_state_version: current.3,
            request: fixture::payload("synthetic blocked precondition"),
        },
        5,
    )
    .await;
    assert!(matches!(
        sixth,
        Err(AssistanceError::AssistanceLimitExceeded { limit: 5 })
    ));
    assert_eq!(t.current(&pool).await, current);
    assert_eq!(current.1, c.1);
    assert_eq!(current.3, c.3 + 10);
    println!(
        "CAP {}",
        json!({"management":policy.code,"baseline":c.3,"intent":identity,"prev":prev,
                              "ids":ids,"views":views,"rejection":sixth.unwrap_err().code()})
    );
    pool.close().await;
}
