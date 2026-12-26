//! CTR-HIA-002/003/004. Real PG and original business commands.
//! Settlement is durable and idempotent. Only an actual assignee can open
//! the pending case, only an authorized Owner handles it. A creator can see
//! real outgoing transitions. Self-declared faults never acquire an audience.

#![allow(clippy::needless_borrow)]

#[path = "common/mod.rs"]
mod common;

use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use svc_workflow::application::workflow_instance::assistance::{
    request_assistance, resolve_assistance,
};
use svc_workflow::application::workflow_instance::create::create_workflow_instance;
use svc_workflow::application::workflow_instance::execute_transition::execute_workflow_transition;
use svc_workflow::domain::enums::WorkflowExecutionClass;
use svc_workflow::domain::ids::*;
use svc_workflow::domain::workflow_instance::assistance::{
    AssistancePayload, RequestAssistanceCommand, ResolveAssistanceCommand,
};
use svc_workflow::domain::workflow_instance::commands::{
    CreateWorkflowInstanceCommand, ExecuteWorkflowTransitionCommand,
};
use svc_workflow::store::postgres::human_inbox::{list_actionable_human_items, Reader};
use svc_workflow::timer_reconciler::{run_once, TimerReconcilerConfig};

struct EphemeralDb {
    pool: PgPool,
    base_url: String,
    db_name: String,
}

impl EphemeralDb {
    async fn create() -> Self {
        let url = common::test_database_url();
        let base_url = url
            .rsplit_once('/')
            .expect("TEST_DATABASE_URL must include db name")
            .0
            .to_string();
        let db_name = format!("svc_phase0_{}", Uuid::new_v4().simple());
        let admin = PgPool::connect(&format!("{base_url}/postgres"))
            .await
            .expect("connect postgres admin");
        sqlx::query(&format!("CREATE DATABASE {db_name}"))
            .execute(&admin)
            .await
            .expect("create ephemeral test database");
        admin.close().await;

        let pool = PgPool::connect(&format!("{base_url}/{db_name}"))
            .await
            .expect("connect ephemeral test database");
        let migrator = sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
            .await
            .expect("load migrations");
        migrator.run(&pool).await.expect("run migrations");

        Self {
            pool,
            base_url,
            db_name,
        }
    }

    async fn cleanup(self) {
        self.pool.close().await;
        if let Ok(admin) = PgPool::connect(&format!("{}/postgres", self.base_url)).await {
            let _ = sqlx::query(&format!(
                "DROP DATABASE IF EXISTS {} WITH (FORCE)",
                self.db_name
            ))
            .execute(&admin)
            .await;
            admin.close().await;
        }
    }
}

async fn seed_agent(pool: &PgPool, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO principals (principal_id, principal_type, display_name, email, enabled)
         VALUES ($1, 'AGENT', $2, NULL, TRUE)",
    )
    .bind(id)
    .bind(name)
    .execute(pool)
    .await
    .expect("seed agent");
    id
}

async fn bind_role(pool: &PgPool, domain_id: Uuid, principal_id: Uuid, role_key: &str) {
    sqlx::query(
        "INSERT INTO domain_role_bindings (binding_id, domain_id, principal_id, role_key, enabled)
         VALUES ($1, $2, $3, $4, TRUE)",
    )
    .bind(Uuid::new_v4())
    .bind(domain_id)
    .bind(principal_id)
    .bind(role_key)
    .execute(pool)
    .await
    .expect("bind domain role");
}

/// Seed a CTO-order-shaped v3 definition (`intake [intake_sla_hours=2] -> build -> completed`).
async fn seed_cto_order_definition(
    pool: &PgPool,
    domain_id: Uuid,
    cto_agent_id: Uuid,
) -> (Uuid, Uuid, Uuid, Uuid) {
    let def_id = Uuid::new_v4();
    let ver_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workflow_definitions (workflow_definition_id, domain_id, definition_key, display_name)
         VALUES ($1, $2, 'cto_workbench_build_order_v2', 'CTO Build Order v2')",
    )
    .bind(def_id)
    .bind(domain_id)
    .execute(pool)
    .await
    .expect("insert definition");

    sqlx::query(
        "INSERT INTO workflow_definition_versions
            (definition_version_id, workflow_definition_id, version_number, version_status,
             semantic_model_version, metadata)
         VALUES ($1, $2, 1, 'DRAFT', 3, $3)",
    )
    .bind(ver_id)
    .bind(def_id)
    .bind(json!({ "intake_sla_hours": 2 }))
    .execute(pool)
    .await
    .expect("insert version");

    let intake_id = Uuid::new_v4();
    let build_id = Uuid::new_v4();
    let completed_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO workflow_node_definitions
            (node_id, definition_version_id, node_key, display_name, order_index,
             node_type, assignee_ref_type, metadata)
         VALUES ($1, $2, 'intake', 'HR 建台受理', 0, 'TASK', 'DOMAIN_OWNER', $3)",
    )
    .bind(intake_id)
    .bind(ver_id)
    .bind(json!({ "role_slot": "hr", "intake_sla_hours": 2 }))
    .execute(pool)
    .await
    .expect("insert intake node");

    sqlx::query(
        "INSERT INTO workflow_node_definitions
            (node_id, definition_version_id, node_key, display_name, order_index,
             node_type, assignee_ref_type, fixed_principal_id, metadata)
         VALUES ($1, $2, 'build', 'CTO 实施交付', 1, 'TASK', 'FIXED_PRINCIPAL', $3, $4)",
    )
    .bind(build_id)
    .bind(ver_id)
    .bind(cto_agent_id)
    .bind(json!({ "role_slot": "cto" }))
    .execute(pool)
    .await
    .expect("insert build node");

    sqlx::query(
        "INSERT INTO workflow_node_definitions
            (node_id, definition_version_id, node_key, display_name, order_index,
             node_type, assignee_ref_type, metadata)
         VALUES ($1, $2, 'completed', '上线完成', 2, 'TERMINAL', NULL, '{}'::jsonb)",
    )
    .bind(completed_id)
    .bind(ver_id)
    .execute(pool)
    .await
    .expect("insert completed node");

    let dispatch_to_cto = Uuid::new_v4();
    let finish_build = Uuid::new_v4();
    for (tid, key, src, dst) in [
        (dispatch_to_cto, "dispatch_to_cto", intake_id, build_id),
        (finish_build, "finish_build", build_id, completed_id),
    ] {
        sqlx::query(
            "INSERT INTO workflow_transition_definitions
                (transition_id, definition_version_id, transition_key, display_name,
                 source_node_id, target_node_id, transition_effect)
             VALUES ($1, $2, $3, $3, $4, $5, 'ADVANCE'::transition_effect)",
        )
        .bind(tid)
        .bind(ver_id)
        .bind(key)
        .bind(src)
        .bind(dst)
        .execute(pool)
        .await
        .expect("insert transition");
    }

    for (nid, tid) in [(intake_id, dispatch_to_cto), (build_id, finish_build)] {
        sqlx::query(
            "UPDATE workflow_node_definitions SET primary_advance_transition_id = $1 WHERE node_id = $2",
        )
        .bind(tid)
        .bind(nid)
        .execute(pool)
        .await
        .expect("set primary advance");
    }

    sqlx::query(
        "UPDATE workflow_definition_versions SET version_status = 'PUBLISHED' WHERE definition_version_id = $1",
    )
    .bind(ver_id)
    .execute(pool)
    .await
    .expect("publish version");

    (ver_id, intake_id, build_id, dispatch_to_cto)
}

#[tokio::test]
async fn intake_sla_does_not_impersonate_either_actor_and_assignee_can_resume() {
    let db = EphemeralDb::create().await;
    let pool = &db.pool;

    // Seed domain with an AGENT domain owner (HR) and a HUMAN creator (Owner).
    let (human_creator, domain_id) = common::seed_principal_and_domain(pool).await;
    let hr_owner_agent = seed_agent(pool, "agt_hr-agent").await;
    let cto_agent = seed_agent(pool, "agt_cto-agent").await;
    // Switch DOMAIN_OWNER from human_creator to hr_owner_agent, keep human_creator as DOMAIN_MEMBER + designated human.
    sqlx::query("UPDATE domain_role_bindings SET enabled = FALSE WHERE domain_id = $1 AND role_key = 'DOMAIN_OWNER'")
        .bind(domain_id)
        .execute(pool)
        .await
        .unwrap();
    bind_role(pool, domain_id, hr_owner_agent, "DOMAIN_OWNER").await;
    bind_role(pool, domain_id, human_creator, "DOMAIN_MEMBER").await;
    bind_role(pool, domain_id, cto_agent, "DOMAIN_MEMBER").await;

    sqlx::query(
        "INSERT INTO workflow_decision_human_designations
            (domain_id, human_principal_id, designation_epoch, active, designated_by_principal_id)
         VALUES ($1, $2, 1, TRUE, $3)",
    )
    .bind(domain_id)
    .bind(human_creator)
    .bind(hr_owner_agent)
    .execute(pool)
    .await
    .expect("designate human");

    let (ver_id, _intake_id, build_id, dispatch_to_cto) =
        seed_cto_order_definition(pool, domain_id, cto_agent).await;

    let created = create_workflow_instance(
        pool,
        common::admitting_gate(),
        CreateWorkflowInstanceCommand {
            principal_id: PrincipalId::from_uuid(human_creator),
            idempotency_key: "m25-sla-order-1".to_string(),
            command_schema_version: "v1".to_string(),
            execution_class: WorkflowExecutionClass::Business,
            domain_id: DomainId::from_uuid(domain_id),
            definition_version_id: DefinitionVersionId::from_uuid(ver_id),
            external_reference: None,
            external_url: None,
            metadata: json!({ "title": "Module 23 Thin Shell Order" }),
            context_payload: json!({ "workbench_name": "personal-thin-shell" }),
        },
    )
    .await
    .expect("create CTO order instance");

    let instance_id = created.workflow_instance_id;
    let intake_visit_id = created.current_node_visit_id;

    // 1. Verify STEP_SLA timer was armed atomically in the create transaction!
    let (timer_count, timer_state): (i64, String) = sqlx::query_as(
        "SELECT count(*), max(state) FROM workflow_timers
          WHERE workflow_instance_id = $1 AND node_visit_id = $2 AND timer_kind = 'STEP_SLA'",
    )
    .bind(instance_id)
    .bind(intake_visit_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(timer_count, 1);
    assert_eq!(timer_state, "ARMED");

    // 2. Theorem 1 (`sla_never_fires_early`): before deadline, reconciler claims 0 rows and inbox has 0 cards.
    let mut cfg = TimerReconcilerConfig::from_env();
    cfg.enabled = true;
    let early_stats = run_once(pool, &cfg).await;
    assert_eq!(early_stats.claimed, 0);
    let early_inbox = list_actionable_human_items(
        pool,
        Reader::Human {
            actor: human_creator,
            domain: domain_id,
        },
        50,
        0,
        None,
    )
    .await
    .unwrap();
    assert_eq!(early_inbox.total_items, 0);

    // 3. Advance timer past deadline and run the reconciler.
    sqlx::query(
        "UPDATE workflow_timers
            SET next_fire_at = clock_timestamp() - interval '5 minutes',
                hard_deadline_at = clock_timestamp() - interval '5 minutes'
          WHERE workflow_instance_id = $1 AND node_visit_id = $2",
    )
    .bind(instance_id)
    .bind(intake_visit_id)
    .execute(pool)
    .await
    .unwrap();

    let fired_stats = run_once(pool, &cfg).await;
    assert_eq!(fired_stats.claimed, 1);
    assert_eq!(fired_stats.fired, 1);
    assert_eq!(fired_stats.failures, 0);

    // Instance MUST still be alive on `intake_visit_id` (NOT killed into a TERMINAL node!).
    let (cur_visit, cancelled, state_ver): (Option<Uuid>, bool, i32) = sqlx::query_as(
        "SELECT current_node_visit_id, cancelled, workflow_state_version
           FROM workflow_instances WHERE workflow_instance_id = $1",
    )
    .bind(instance_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(cur_visit, Some(intake_visit_id));
    assert!(!cancelled);
    assert_eq!(state_ver, 1);
    assert_eq!(run_once(pool, &cfg).await.claimed, 0);
    let counts:(i64,i64,i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM workflow_assistance_cases WHERE workflow_instance_id=$1),
                (SELECT COUNT(*) FROM workflow_decision_questions WHERE workflow_instance_id=$1),
                (SELECT COUNT(*) FROM workflow_timers WHERE workflow_instance_id=$1 AND state='FIRED')"
    ).bind(instance_id).fetch_one(pool).await.unwrap();
    assert_eq!(counts, (0, 0, 1));
    let inbox = list_actionable_human_items(
        pool,
        Reader::Human {
            actor: human_creator,
            domain: domain_id,
        },
        50,
        0,
        None,
    )
    .await
    .unwrap();
    assert_eq!(inbox.total_items, 0);

    // A genuine request is still actionable on the same visit. Replay
    // recovers its own case without fabricating another obligation.
    let request = RequestAssistanceCommand {
        principal_id: PrincipalId::from_uuid(hr_owner_agent),
        idempotency_key: "intake-request".into(),
        command_schema_version: "v1".into(),
        workflow_instance_id: WorkflowInstanceId::from_uuid(instance_id),
        expected_workflow_state_version: state_ver,
        current_node_visit_id: NodeVisitId::from_uuid(intake_visit_id),
        request: AssistancePayload {
            message: "Check build prerequisites".into(),
            supporting_payload: None,
        },
    };
    let opened = request_assistance(pool, request.clone(), 3).await.unwrap();
    let replay = request_assistance(pool, request, 3).await.unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.assistance_case_id, opened.assistance_case_id);
    let case_id = opened.assistance_case_id;
    let resolved = resolve_assistance(
        pool,
        ResolveAssistanceCommand {
            principal_id: PrincipalId::from_uuid(hr_owner_agent),
            idempotency_key: "resolve-m25-sla-1".to_string(),
            command_schema_version: "v1".to_string(),
            assistance_case_id: AssistanceCaseId::from_uuid(case_id),
            expected_workflow_state_version: opened.workflow_state_version,
            resolution: AssistancePayload {
                message: "Owner approved continuation to CTO build".to_string(),
                supporting_payload: None,
            },
        },
    )
    .await
    .expect("resolve OWNER_PENDING case");

    let post_resolve_inbox = list_actionable_human_items(
        pool,
        Reader::Human {
            actor: human_creator,
            domain: domain_id,
        },
        50,
        0,
        None,
    )
    .await
    .unwrap();
    assert_eq!(post_resolve_inbox.total_items, 0);

    let transitioned = execute_workflow_transition(
        pool,
        common::admitting_gate(),
        ExecuteWorkflowTransitionCommand {
            principal_id: PrincipalId::from_uuid(hr_owner_agent),
            idempotency_key: "advance-intake-to-build-1".to_string(),
            command_schema_version: "v1".to_string(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(instance_id),
            expected_workflow_state_version: resolved.workflow_state_version,
            transition_definition_id: TransitionId::from_uuid(dispatch_to_cto),
            submission_payload: None,
        },
    )
    .await
    .expect("original instance transitions from intake to build after resolution");

    let current_node_id: Uuid =
        sqlx::query_scalar("SELECT node_id FROM workflow_node_visits WHERE node_visit_id = $1")
            .bind(transitioned.current_node_visit_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(current_node_id, build_id);

    db.cleanup().await;
}

#[tokio::test]
async fn personal_lite_null_sla_creator_only_and_no_self_declared_fault() {
    let db = EphemeralDb::create().await;
    let pool = &db.pool;

    let (_, domain_id) = common::seed_principal_and_domain(pool).await;
    let creator_agent = seed_agent(pool, "creator").await;
    let worker_agent = seed_agent(pool, "agt_personal-foreman").await;
    let scheduler_agent = seed_agent(pool, "agt_scheduler").await;
    sqlx::query("UPDATE domain_role_bindings SET enabled = FALSE WHERE domain_id = $1 AND role_key = 'DOMAIN_OWNER'")
        .bind(domain_id)
        .execute(pool)
        .await
        .unwrap();
    bind_role(pool, domain_id, worker_agent, "DOMAIN_OWNER").await;
    bind_role(pool, domain_id, creator_agent, "DOMAIN_MEMBER").await;
    sqlx::query(
        "INSERT INTO global_role_bindings (binding_id, principal_id, role_key, enabled)
         VALUES ($1, $2, 'GLOBAL_SCHEDULER_READ', TRUE)",
    )
    .bind(Uuid::new_v4())
    .bind(scheduler_agent)
    .execute(pool)
    .await
    .unwrap();

    // Seed `personal_lite_v1`: `open_work` (DOMAIN_OWNER, sla_hours=null) -> `owner_decision` (WORKFLOW_CREATOR, human_gate=true, surface=personal_workbench) -> `done` (TERMINAL)
    let def_id = Uuid::new_v4();
    let ver_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workflow_definitions (workflow_definition_id, domain_id, definition_key, display_name)
         VALUES ($1, $2, 'personal_lite_v1', '轻量个人事项闭环')",
    )
    .bind(def_id)
    .bind(domain_id)
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO workflow_definition_versions
            (definition_version_id, workflow_definition_id, version_number, version_status,
             semantic_model_version, metadata)
         VALUES ($1, $2, 1, 'DRAFT', 3, $3)",
    )
    .bind(ver_id)
    .bind(def_id)
    .bind(json!({ "intake_sla_hours": null }))
    .execute(pool)
    .await
    .unwrap();

    let open_work = Uuid::new_v4();
    let owner_decision = Uuid::new_v4();
    let done = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO workflow_node_definitions
            (node_id, definition_version_id, node_key, display_name, order_index,
             node_type, assignee_ref_type, metadata)
         VALUES ($1, $2, 'open_work', '推进个人事项', 0, 'TASK', 'DOMAIN_OWNER', $3)",
    )
    .bind(open_work)
    .bind(ver_id)
    .bind(json!({ "sla_hours": null, "surface": "personal_workbench" }))
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO workflow_node_definitions
            (node_id, definition_version_id, node_key, display_name, order_index,
             node_type, assignee_ref_type, instructions, metadata)
         VALUES ($1, $2, 'owner_decision', '本人拍板与验收', 1, 'TASK', 'WORKFLOW_CREATOR',
                 '请确认合成硬件样机清单并拍板', $3)",
    )
    .bind(owner_decision)
    .bind(ver_id)
    .bind(json!({ "human_gate": true, "surface": "personal_workbench" }))
    .execute(pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO workflow_node_definitions
            (node_id, definition_version_id, node_key, display_name, order_index,
             node_type, assignee_ref_type, metadata)
         VALUES ($1, $2, 'done', '已完成', 2, 'TERMINAL', NULL, '{}'::jsonb)",
    )
    .bind(done)
    .bind(ver_id)
    .execute(pool)
    .await
    .unwrap();

    let t_ask_owner = Uuid::new_v4();
    let t_mark_done = Uuid::new_v4();
    let t_resume = Uuid::new_v4();
    for (tid, key, name, src, dst, eff) in [
        (
            t_ask_owner,
            "request_owner_decision",
            "提请本人拍板",
            open_work,
            owner_decision,
            "ADVANCE",
        ),
        (
            t_mark_done,
            "mark_done",
            "确认完成",
            owner_decision,
            done,
            "ADVANCE",
        ),
        (
            t_resume,
            "resume_work",
            "继续推进",
            owner_decision,
            open_work,
            "RETURN",
        ),
    ] {
        sqlx::query(
            "INSERT INTO workflow_transition_definitions
                (transition_id, definition_version_id, transition_key, display_name,
                 source_node_id, target_node_id, transition_effect)
             VALUES ($1, $2, $3, $4, $5, $6, $7::transition_effect)",
        )
        .bind(tid)
        .bind(ver_id)
        .bind(key)
        .bind(name)
        .bind(src)
        .bind(dst)
        .bind(eff)
        .execute(pool)
        .await
        .unwrap();
    }
    for (nid, tid) in [(open_work, t_ask_owner), (owner_decision, t_mark_done)] {
        sqlx::query("UPDATE workflow_node_definitions SET primary_advance_transition_id = $1 WHERE node_id = $2")
            .bind(tid)
            .bind(nid)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE workflow_definition_versions SET version_status = 'PUBLISHED' WHERE definition_version_id = $1")
        .bind(ver_id)
        .execute(pool)
        .await
        .unwrap();

    // Instance A: enters `open_work` (sla_hours=null -> 0 timers!), then advances to `owner_decision` (WORKFLOW_CREATOR human_gate).
    let inst_a = create_workflow_instance(
        pool,
        common::admitting_gate(),
        CreateWorkflowInstanceCommand {
            principal_id: PrincipalId::from_uuid(creator_agent),
            idempotency_key: "lite-create-a".to_string(),
            command_schema_version: "v1".to_string(),
            execution_class: WorkflowExecutionClass::Business,
            domain_id: DomainId::from_uuid(domain_id),
            definition_version_id: DefinitionVersionId::from_uuid(ver_id),
            external_reference: None,
            external_url: None,
            metadata: json!({ "title": "Synthetic Hardware Kit" }),
            context_payload: json!({ "title": "Synthetic Hardware Kit", "opt_in_sla_hours": null }),
        },
    )
    .await
    .unwrap();

    let timers_on_lite: i64 =
        sqlx::query_scalar("SELECT count(*) FROM workflow_timers WHERE workflow_instance_id = $1")
            .bind(inst_a.workflow_instance_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(
        timers_on_lite, 0,
        "personal_lite_v1 with null SLA must arm zero timers"
    );

    let gate_visit = execute_workflow_transition(
        pool,
        common::admitting_gate(),
        ExecuteWorkflowTransitionCommand {
            principal_id: PrincipalId::from_uuid(worker_agent),
            idempotency_key: "lite-to-owner-gate".to_string(),
            command_schema_version: "v1".to_string(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(inst_a.workflow_instance_id),
            expected_workflow_state_version: inst_a.workflow_state_version,
            transition_definition_id: TransitionId::from_uuid(t_ask_owner),
            submission_payload: None,
        },
    )
    .await
    .unwrap();

    // Instance B claims a fault and mandatory signoff without any published rule.
    let inst_b = create_workflow_instance(
        pool,
        common::admitting_gate(),
        CreateWorkflowInstanceCommand {
            principal_id: PrincipalId::from_uuid(creator_agent),
            idempotency_key: "lite-create-b".to_string(),
            command_schema_version: "v1".to_string(),
            execution_class: WorkflowExecutionClass::Business,
            domain_id: DomainId::from_uuid(domain_id),
            definition_version_id: DefinitionVersionId::from_uuid(ver_id),
            external_reference: None,
            external_url: None,
            metadata: json!({ "title": "Synthetic Media Archive" }),
            context_payload: json!({ "title": "Synthetic Media Archive", "opt_in_sla_hours": null }),
        },
    )
    .await
    .unwrap();

    request_assistance(
        pool,
        RequestAssistanceCommand {
            principal_id: PrincipalId::from_uuid(worker_agent),
            idempotency_key: "esc-4001-b".to_string(),
            command_schema_version: "v1".to_string(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(inst_b.workflow_instance_id),
            expected_workflow_state_version: inst_b.workflow_state_version,
            current_node_visit_id: NodeVisitId::from_uuid(inst_b.current_node_visit_id),
            request: AssistancePayload {
                message: "AUTH_UNAVAILABLE: token mint failed against 127.0.0.1:4001".to_string(),
                supporting_payload: Some(json!({ "error": "AUTH_UNAVAILABLE", "requiresHumanSignoff": true, "faultDomain": "auth" })),
            },
        },
        3,
    )
    .await
    .unwrap();

    // Expire the HR_ESCALATION_SLA timer armed on the OWNER_PENDING case and reconcile.
    sqlx::query(
        "UPDATE workflow_timers
            SET next_fire_at = clock_timestamp() - interval '1 minute',
                hard_deadline_at = clock_timestamp() - interval '1 minute'
          WHERE workflow_instance_id = $1",
    )
    .bind(inst_b.workflow_instance_id)
    .execute(pool)
    .await
    .unwrap();

    let mut cfg = TimerReconcilerConfig::from_env();
    cfg.enabled = true;
    let stats = run_once(pool, &cfg).await;
    assert_eq!(stats.fired, 1);

    let inbox = list_actionable_human_items(
        pool,
        Reader::Agent {
            actor: creator_agent,
            domain: Some(domain_id),
        },
        50,
        0,
        None,
    )
    .await
    .unwrap();
    assert_eq!(inbox.total_items, 1);

    let gate_card = inbox
        .items
        .iter()
        .find(|i| i.workflow_instance_id == inst_a.workflow_instance_id)
        .expect("human_gate card projected");
    assert_eq!(gate_card.kind, "HUMAN_GATE");
    assert_eq!(gate_card.node_visit_id, gate_visit.current_node_visit_id);
    assert_eq!(gate_card.admission, "creator");
    assert!(gate_card
        .options
        .iter()
        .all(|o| o.transition_definition_id.is_some()));
    assert!(gate_card.fault_domain.is_none());
    assert_eq!(gate_card.options.len(), 2); // mark_done + resume_work

    let status: String = sqlx::query_scalar(
        "SELECT status FROM workflow_assistance_cases WHERE workflow_instance_id=$1",
    )
    .bind(inst_b.workflow_instance_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(status, "OWNER_PENDING");
    let other = list_actionable_human_items(
        pool,
        Reader::Agent {
            actor: scheduler_agent,
            domain: None,
        },
        50,
        0,
        None,
    )
    .await
    .unwrap();
    assert_eq!(other.total_items, 0);
    db.cleanup().await;
}
