//! Full graph projection in disposable PostgreSQL. Terminal paths are schema
//! controls only. No operations are delivered to a provider or a person.
#![allow(dead_code)]
mod common;
#[path = "fixture/mod.rs"]
mod fixture;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::HashMap;
use svc_workflow::application::workflow_instance::{
    assistance::{request_assistance, resolve_assistance},
    create::create_workflow_instance,
    execute_transition::execute_workflow_transition,
};
use svc_workflow::domain::{
    enums::WorkflowExecutionClass,
    ids::*,
    workflow_instance::{
        assistance::{AssistancePayload, RequestAssistanceCommand, ResolveAssistanceCommand},
        commands::{CreateWorkflowInstanceCommand, ExecuteWorkflowTransitionCommand},
        errors::ExecuteWorkflowTransitionError as E,
    },
};
use uuid::Uuid;

fn string<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap()
}
fn id() -> Uuid {
    Uuid::new_v4()
}
fn key() -> String {
    id().to_string()
}

struct Task {
    root: Uuid,
    owner: Uuid,
    graph: Value,
    transitions: HashMap<String, Uuid>,
}
type Current = (String, Uuid, Option<Uuid>, i32);
async fn seed(pool: &PgPool, g: Value, version: i32) -> Task {
    let creator = fixture::seed_agent(pool, "creator").await;
    let owner = fixture::seed_agent(pool, "owner").await;
    let domain = id();
    sqlx::query("INSERT INTO domains(domain_id,domain_key,display_name,enabled) VALUES($1,$2,'Isolated',TRUE)")
        .bind(domain).bind(format!("local-{}",key())).execute(pool).await.unwrap();
    let count = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["actor"].as_u64().unwrap())
        .max()
        .unwrap();
    let mut actors = vec![creator];
    for i in 1..=count {
        actors.push(fixture::seed_agent(pool, &format!("role-{i}")).await);
    }
    for &who in actors.iter().chain([&owner]) {
        let role = if who == owner {
            "DOMAIN_OWNER"
        } else {
            "DOMAIN_MEMBER"
        };
        sqlx::query(
            "INSERT INTO domain_role_bindings(binding_id,domain_id,principal_id,role_key,enabled)
               VALUES($1,$2,$3,$4,TRUE)",
        )
        .bind(id())
        .bind(domain)
        .bind(who)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    }
    let def = id();
    let dv = id();
    sqlx::query("INSERT INTO workflow_definitions(workflow_definition_id,domain_id,definition_key,display_name)
        VALUES($1,$2,$3,'Fixture')").bind(def).bind(domain).bind(format!("fixture-{}",key())).execute(pool).await.unwrap();
    let context = (!g["context"].is_null()).then(|| g["context"].clone());
    sqlx::query("INSERT INTO workflow_definition_versions(definition_version_id,workflow_definition_id,
       version_number,version_status,semantic_model_version,context_schema) VALUES($1,$2,$3,'DRAFT',3,$4)")
       .bind(dv).bind(def).bind(version).bind(context).execute(pool).await.unwrap();
    let mut nodes = HashMap::new();
    let mut ts = HashMap::new();
    for n in g["nodes"].as_array().unwrap() {
        let k = string(n, "key");
        let node = id();
        let i = n["actor"].as_u64().unwrap() as usize;
        let fixed = (i > 0).then_some(actors[i]);
        sqlx::query("INSERT INTO workflow_node_definitions(node_id,definition_version_id,node_key,display_name,order_index,
            node_type,assignee_ref_type,fixed_principal_id) VALUES($1,$2,$3,$3,$4,$5::text::node_type,$6::text::assignee_ref_type,$7)")
            .bind(node).bind(dv).bind(k).bind(n["order"].as_i64().unwrap() as i32).bind(string(n,"type"))
            .bind(n["by"].as_str()).bind(fixed).execute(pool).await.unwrap();
        nodes.insert(k, node);
    }
    for e in g["edges"].as_array().unwrap() {
        let k = string(e, "key");
        let mid = id();
        let allowed = e["permittedOrdinals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| actors[i.as_u64().unwrap() as usize])
            .collect::<Vec<_>>();
        let meta = (!allowed.is_empty()).then(|| json!({"allowedActors":allowed}));
        let schema = (!e["schema"].is_null()).then(|| e["schema"].clone());
        sqlx::query("INSERT INTO workflow_transition_definitions(transition_id,definition_version_id,transition_key,
          display_name,source_node_id,target_node_id,transition_effect,submission_schema,metadata)
          VALUES($1,$2,$3,$3,$4,$5,$6::text::transition_effect,$7,$8)")
          .bind(mid).bind(dv).bind(k).bind(nodes[string(e,"from")]).bind(nodes[string(e,"to")])
          .bind(string(e,"effect")).bind(schema).bind(meta).execute(pool).await.unwrap();
        ts.insert(k.to_owned(), mid);
    }
    for n in g["nodes"].as_array().unwrap() {
        if let Some(p) = n["primary"].as_str() {
            sqlx::query("UPDATE workflow_node_definitions SET primary_advance_transition_id=$1 WHERE node_id=$2")
               .bind(ts[p]).bind(nodes[string(n,"key")]).execute(pool).await.unwrap();
        }
    }
    sqlx::query("UPDATE workflow_definition_versions SET version_status='PUBLISHED' WHERE definition_version_id=$1")
       .bind(dv).execute(pool).await.unwrap();
    let mut ctx = g["fixtureContext"].clone();
    if ctx.get("publisher_principal").is_some() {
        ctx["publisher_principal"] = json!(owner);
    }
    let w = create_workflow_instance(
        pool,
        common::admitting_gate(),
        CreateWorkflowInstanceCommand {
            principal_id: PrincipalId::from_uuid(creator),
            idempotency_key: key(),
            command_schema_version: "v1".into(),
            execution_class: WorkflowExecutionClass::Business,
            domain_id: DomainId::from_uuid(domain),
            definition_version_id: DefinitionVersionId::from_uuid(dv),
            external_reference: None,
            external_url: None,
            metadata: json!({}),
            context_payload: ctx,
        },
    )
    .await
    .unwrap();
    assert_eq!(w.workflow_state_version, 1);
    Task {
        root: w.workflow_instance_id,
        owner,
        graph: g,
        transitions: ts,
    }
}

impl Task {
    async fn current(&self, pool: &PgPool) -> Current {
        sqlx::query_as("SELECT n.node_key,v.node_visit_id,v.assignee_principal_id,w.workflow_state_version
          FROM workflow_instances w JOIN workflow_node_visits v ON v.node_visit_id=w.current_node_visit_id
          JOIN workflow_node_definitions n ON n.node_id=v.node_id WHERE w.workflow_instance_id=$1")
          .bind(self.root).fetch_one(pool).await.unwrap()
    }
    fn edge(&self, node: &str, fail: bool) -> &Value {
        let k = if fail && node == "publishing" {
            "publish_failure"
        } else {
            string(
                self.graph["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|n| n["key"] == node)
                    .unwrap(),
                "primary",
            )
        };
        self.graph["edges"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["key"] == k)
            .unwrap()
    }
    async fn submit(&self, pool: &PgPool, c: &Current, e: &Value, body: Value) -> Result<i32, E> {
        let cmd = ExecuteWorkflowTransitionCommand {
            principal_id: PrincipalId::from_uuid(c.2.unwrap()),
            idempotency_key: key(),
            command_schema_version: "v1".into(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(self.root),
            expected_workflow_state_version: c.3,
            transition_definition_id: TransitionId::from_uuid(self.transitions[string(e, "key")]),
            submission_payload: Some(body),
        };
        execute_workflow_transition(pool, common::admitting_gate(), cmd)
            .await
            .map(|r| r.workflow_state_version)
    }
    async fn advance(&self, pool: &PgPool, c: &Current, e: &Value, body: Value) {
        let next = self
            .submit(pool, c, e, body.clone())
            .await
            .unwrap_or_else(|err| panic!("{} {err:?}", c.0));
        let after = self.current(pool).await;
        assert_eq!(after.0, e["to"]);
        assert_eq!(next, c.3 + 1);
        assert_eq!(after.3, next);
        let rows:Vec<Value>=sqlx::query_scalar("SELECT payload FROM workflow_submissions WHERE workflow_instance_id=$1 AND source_node_visit_id=$2")
          .bind(self.root).bind(c.1).fetch_all(pool).await.unwrap();
        assert_eq!(rows, vec![body]);
    }
    async fn request(&self, pool: &PgPool, c: &Current) -> Uuid {
        let r = request_assistance(
            pool,
            RequestAssistanceCommand {
                principal_id: PrincipalId::from_uuid(c.2.unwrap()),
                idempotency_key: key(),
                command_schema_version: "v1".into(),
                workflow_instance_id: WorkflowInstanceId::from_uuid(self.root),
                current_node_visit_id: NodeVisitId::from_uuid(c.1),
                expected_workflow_state_version: c.3,
                request: fixture::payload("synthetic blocked precondition"),
            },
            5,
        )
        .await
        .unwrap();
        assert_eq!(r.workflow_state_version, c.3 + 1);
        r.assistance_case_id
    }
    async fn resolve_control(&self, pool: &PgPool, c: &Current, case: Uuid) {
        let r = resolve_assistance(
            pool,
            ResolveAssistanceCommand {
                principal_id: PrincipalId::from_uuid(self.owner),
                idempotency_key: key(),
                command_schema_version: "v1".into(),
                assistance_case_id: AssistanceCaseId::from_uuid(case),
                expected_workflow_state_version: c.3,
                resolution: AssistancePayload {
                    message: "Test environment only. No real external effect or human permission."
                        .into(),
                    supporting_payload: None,
                },
            },
        )
        .await
        .unwrap();
        assert_eq!(r.node_visit_id, c.1);
        assert_eq!(r.workflow_state_version, c.3 + 1);
    }
}

async fn demonstrate(pool: &PgPool, g: Value, version: i32, cut: &str, mode: &str) {
    let task = seed(pool, g, version).await;
    loop {
        let c = task.current(pool).await;
        if c.0 == cut {
            break;
        }
        assert!(c.3 < 5);
        let e = task.edge(&c.0, false);
        if mode == "candidate" && c.0 == "outlining" {
            let mut bad = e["fixture"].clone();
            let reference: Value =
                serde_json::from_str(include_str!("fixture/reference.json")).unwrap();
            assert_eq!(bad["outlineSha256"], reference["sha256"]);
            bad["artifactTransport"] = reference;
            let r = task.submit(pool, &c, e, bad).await;
            assert!(
                matches!(r, Err(E::SubmissionValidationFailed(_))),
                "unexpected thin reference result {r:?}"
            );
            assert_eq!(task.current(pool).await, c);
            println!("CROSS thin_reference_rejected");
        }
        task.advance(pool, &c, e, e["fixture"].clone()).await;
    }
    let origin = task.current(pool).await;
    let case = task.request(pool, &origin).await;
    let blocked = task.current(pool).await;
    let edge = task.edge(&blocked.0, false);
    let rejected = task
        .submit(pool, &blocked, edge, edge["fixture"].clone())
        .await;
    assert!(
        matches!(rejected, Err(E::AssistanceOpen)),
        "{mode} got {rejected:?}"
    );
    assert_eq!(blocked, task.current(pool).await);
    let open:(String,i64,i64)=sqlx::query_as("SELECT status::text,
        (SELECT count(*) FROM workflow_owner_obligation_intents i WHERE i.case_id=c.assistance_case_id),
        (SELECT count(*) FROM workflow_submissions s WHERE s.source_node_visit_id=c.node_visit_id)
        FROM workflow_assistance_cases c WHERE c.assistance_case_id=$1").bind(case).fetch_one(pool).await.unwrap();
    assert_eq!(open, ("OWNER_PENDING".to_owned(), 0, 0));
    // Counterfactual success path, only in the fixture. This is deliberately
    // separate from the empirical guard result and from acceptance.
    task.resolve_control(pool, &blocked, case).await;
    let mut trail = vec![cut.to_owned()];
    let mut negatives = Vec::new();
    loop {
        let c = task.current(pool).await;
        if c.2.is_none() || (mode == "review" && c.0 == "approval") {
            break;
        }
        assert!(trail.len() < 13);
        let e = task.edge(&c.0, mode == "failed-terminal");
        let mut body = e["fixture"].clone();
        if c.0 == "step_2" {
            let missing = json!({"implementationSummary":"fixture config only","testExitCodeZero":true,"evidenceRefs":body["evidenceRefs"]});
            let r = task.submit(pool, &c, e, missing).await;
            assert!(matches!(r, Err(E::SubmissionValidationFailed(_))));
            assert_eq!(task.current(pool).await, c);
            negatives.push("config-without-git");
        }
        if c.0 == "verification" {
            if mode == "old-negative" {
                body["verificationResult"] = json!("failed");
            }
            if mode == "candidate" {
                let mut no = body.clone();
                no["verificationResult"] = json!("failed");
                let r = task.submit(pool, &c, e, no).await;
                assert!(matches!(r, Err(E::SubmissionValidationFailed(_))));
                assert_eq!(task.current(pool).await, c);
                negatives.push("candidate-failed");
            }
        }
        if mode == "candidate" && c.0 == "outline_review" {
            let mut no = body.clone();
            no.as_object_mut().unwrap().remove("artifactTransport");
            let r = task.submit(pool, &c, e, no).await;
            assert!(matches!(r, Err(E::SubmissionValidationFailed(_))));
            assert_eq!(task.current(pool).await, c);
            negatives.push("old-payload");
        }
        task.advance(pool, &c, e, body).await;
        trail.push(string(e, "to").to_owned());
    }
    let end = task.current(pool).await;
    let terminal:bool=sqlx::query_scalar("SELECT n.node_type='TERMINAL' FROM workflow_node_visits v JOIN workflow_node_definitions n ON n.node_id=v.node_id WHERE v.node_visit_id=$1")
        .bind(end.1).fetch_one(pool).await.unwrap();
    let resolved: bool = sqlx::query_scalar(
        "SELECT status='RESOLVED' FROM workflow_assistance_cases WHERE assistance_case_id=$1",
    )
    .bind(case)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(resolved);
    assert_eq!(end.3, blocked.3 + trail.len() as i32);
    assert_eq!(terminal, mode != "review");
    println!(
        "PATH {}",
        json!({"mode":mode,"version":version,"cut":cut,"blockedAt":blocked.3,
        "blockedGuard":"assistance_open","intakes":open.1,"sameActor":blocked.2==Some(task.owner),
        "resolvedControl":resolved,"trail":trail,"delta":end.3-blocked.3,"terminal":terminal,
        "rejected":negatives,"externalEvidence":false})
    );
}
#[tokio::test]
async fn run_paths() {
    let pool = common::create_pool().await;
    let private:bool=sqlx::query_scalar("SELECT inet_server_addr() IS NULL AND current_setting('listen_addresses')='' AND current_setting('port')='55439' AND current_setting('is_superuser')='off' AND current_user='unattended_fixture' AND (SELECT count(*)=44 FROM _sqlx_migrations WHERE success)").fetch_one(&pool).await.unwrap();
    assert!(private);
    let graphs: Value = serde_json::from_str(include_str!("fixture/all.json")).unwrap();
    for (family, v, node, mode) in [
        ("repair9", 9, "step_2", "config"),
        ("article9", 9, "outline_review", "review"),
        ("article9", 9, "outline_review", "full"),
        ("article9", 9, "outline_review", "old-negative"),
        ("article10", 10, "outline_review", "candidate"),
        ("distribution7", 7, "waiting_authorization", "platform-one"),
        ("distribution7", 7, "waiting_authorization", "platform-two"),
        (
            "distribution7",
            7,
            "waiting_authorization",
            "failed-terminal",
        ),
    ] {
        demonstrate(&pool, graphs[family].clone(), v, node, mode).await;
    }
    pool.close().await;
}
