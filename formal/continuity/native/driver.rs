// Test-only code appended to the pinned graph and read helpers by build.py.
// No daemon, HTTP listener, Scheduler, Forum sender or live writer is started.
use std::env;
use std::str::FromStr;

const PLANS: [(&str, i32, &str, &str); 4] = [
    ("repair9", 9, "step_2", "done"),
    ("article9", 9, "outline_review", "approval"),
    ("distribution7", 7, "waiting_authorization", "done"),
    ("distribution7", 7, "waiting_authorization", "done"),
];

// Only per-instance test values change. Both publications use exactly the
// same immutable graph, schemas and role descriptors.
fn graph_for(graphs: &Value, slot: usize) -> Value {
    let mut graph = graphs[PLANS[slot].0].clone();
    if slot < 2 {
        return graph;
    }
    let platform = if slot == 2 { "fixture-a" } else { "fixture-b" };
    graph["fixtureContext"]["platform"] = json!(platform);
    graph["fixtureContext"]["contentVersion"] = json!("fixture-v1");
    for edge in graph["edges"].as_array_mut().unwrap() {
        let body = &mut edge["fixture"];
        for field in ["platform", "platformReadback"] {
            if body.get(field).is_some() {
                body[field] = json!(platform);
            }
        }
        if body.get("postId").is_some() {
            body["postId"] = json!(format!("{platform}-test-post"));
            body["url"] = json!(format!("https://fixture.invalid/{platform}"));
        }
    }
    graph
}

async fn second_distribution(pool: &PgPool, graph: Value) -> Task {
    let (domain, owner, dv): (Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT domain_id,owner_id,definition_version FROM oc_lab.origins WHERE slot=2",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let creator = fixture::seed_agent(pool, "second-creator").await;
    sqlx::query(
        "INSERT INTO domain_role_bindings(binding_id,domain_id,principal_id,role_key,enabled)
        VALUES($1,$2,$3,'DOMAIN_MEMBER',TRUE)",
    )
    .bind(id())
    .bind(domain)
    .bind(creator)
    .execute(pool)
    .await
    .unwrap();
    let mut context = graph["fixtureContext"].clone();
    context["publisher_principal"] = json!(owner);
    let created = create_workflow_instance(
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
            context_payload: context,
        },
    )
    .await
    .unwrap();
    assert_eq!(created.workflow_state_version, 1);
    load_task(pool, created.workflow_instance_id, owner, graph).await
}

async fn connect_private(phase: &str) -> PgPool {
    let uri = env::var("TEST_DATABASE_URL").unwrap();
    let mut opt = sqlx::postgres::PgConnectOptions::from_str(&uri).unwrap();
    assert!(common::isolated_socket(&opt));
    assert_eq!(opt.get_port(), 55439);
    assert_eq!(
        opt.get_database(),
        Some("svc_prereq_20261029_impl_unattended")
    );
    if matches!(phase, "read" | "plan" | "reentry-read") {
        opt = opt.options([("default_transaction_read_only", "on")]);
    }
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_with(opt)
        .await
        .unwrap();
    let private: bool = sqlx::query_scalar(
        "SELECT inet_server_addr() IS NULL AND current_setting('listen_addresses')=''
         AND current_setting('port')='55439' AND current_setting('is_superuser')='off'
         AND current_user='unattended_fixture'
         AND current_database()='svc_prereq_20261029_impl_unattended'
         AND current_setting('server_version_num')::int / 10000 = 16
         AND current_setting('transaction_read_only')=$1",
    )
    .bind(if matches!(phase, "read" | "plan" | "reentry-read") {
        "on"
    } else {
        "off"
    })
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(private);
    if TIP == 35 {
        assert!(
            historical() && matches!(phase, "prepare" | "plan" | "open" | "read" | "old-check")
        );
    }
    if phase.starts_with("reentry-") {
        assert!(historical() && TIP == 44);
    }
    if matches!(
        phase,
        "conflict42" | "old-check" | "migrate" | "late-control"
    ) {
        assert!(historical());
    }
    if matches!(phase, "conflict42" | "old-check") {
        return pool;
    }
    if matches!(phase, "migrate" | "prepare" | "human" | "fork" | "v10-plan") {
        let folder = if TIP == 35 {
            "migrations35"
        } else {
            "migrations"
        };
        sqlx::migrate::Migrator::new(std::path::Path::new(folder))
            .await
            .unwrap()
            .run(&pool)
            .await
            .unwrap();
    }
    let installed: bool =
        sqlx::query_scalar("SELECT count(*)=$1 AND bool_and(success) FROM _sqlx_migrations")
            .bind(TIP)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(installed);
    pool
}

async fn transition(pool: &PgPool, t: &Task, c: &Current, op: String) -> Result<i32, E> {
    let edge = t.edge(&c.0, false);
    let command = ExecuteWorkflowTransitionCommand {
        principal_id: PrincipalId::from_uuid(c.2.unwrap()),
        idempotency_key: op,
        command_schema_version: "v1".into(),
        workflow_instance_id: WorkflowInstanceId::from_uuid(t.root),
        expected_workflow_state_version: c.3,
        transition_definition_id: TransitionId::from_uuid(t.transitions[string(edge, "key")]),
        submission_payload: Some(edge["fixture"].clone()),
    };
    execute_workflow_transition(pool, common::admitting_gate(), command)
        .await
        .map(|w| w.workflow_state_version)
}

async fn prepare(pool: &PgPool, graphs: &Value) {
    // This independent fixture registry seals each baseline *before* the
    // corresponding request. Never infer it by subtracting from a later event.
    sqlx::query("CREATE SCHEMA oc_lab")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TABLE oc_lab.origins (
        slot integer PRIMARY KEY CHECK (slot BETWEEN 0 AND 3),
        domain_id uuid NOT NULL, root uuid NOT NULL UNIQUE, owner_id uuid NOT NULL,
        scheduler uuid NOT NULL, visit uuid NOT NULL UNIQUE, actor uuid NOT NULL,
        intent uuid NOT NULL UNIQUE, baseline integer NOT NULL, attempt text NOT NULL UNIQUE,
        definition_version uuid NOT NULL, before_submissions bigint NOT NULL,
        registered_at timestamptz NOT NULL DEFAULT clock_timestamp())",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TABLE oc_lab.deliveries (
        slot integer PRIMARY KEY REFERENCES oc_lab.origins,
        digest text NOT NULL UNIQUE CHECK(digest ~ '^[a-f0-9]{64}$'),
        acknowledged_at timestamptz NOT NULL DEFAULT clock_timestamp())",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TABLE oc_lab.source_inputs (
        slot integer PRIMARY KEY REFERENCES oc_lab.origins CHECK(slot=0),
        sha text NOT NULL CHECK(sha ~ '^[0-9a-f]{40}$'),
        url text NOT NULL CHECK(url ~ '^https://github[.]com/mayf3/svc-workflow/pull/[1-9][0-9]*$'),
        test_receipt text NOT NULL CHECK(test_receipt ~ '^[0-9a-f]{64}$'))",
    )
    .execute(pool)
    .await
    .unwrap();
    let scheduler = fixture::seed_agent(pool, "local-scheduler").await;
    sqlx::query(
        "INSERT INTO global_role_bindings(binding_id,principal_id,role_key,enabled)
        VALUES($1,$2,'GLOBAL_SCHEDULER_READ',TRUE)",
    )
    .bind(id())
    .bind(scheduler)
    .execute(pool)
    .await
    .unwrap();
    let q = WorkflowQueryService::new(pool.clone());
    let split = split_domains();
    let mut scope = None;
    for (i, (_, v, cut, _)) in PLANS.iter().copied().enumerate() {
        // Start a second isolated Domain with its own Owner. Both
        // distribution roots subsequently use this same article scope.
        if split && i == 1 {
            scope = None;
        }
        let graph = graph_for(graphs, i);
        let t = if i == 3 {
            second_distribution(pool, graph).await
        } else {
            seed_local(pool, graph, v, scope).await
        };
        let (domain, definition): (Uuid, Uuid) = sqlx::query_as(
            "SELECT domain_id,definition_version_id FROM workflow_instances WHERE workflow_instance_id=$1")
            .bind(t.root).fetch_one(pool).await.unwrap();
        scope = Some((domain, t.owner));
        let c = loop {
            let c = t.current(pool).await;
            if c.0 == cut {
                break c;
            }
            assert!(c.3 < 5);
            let edge = t.edge(&c.0, false);
            t.advance(pool, &c, edge, edge["fixture"].clone()).await;
        };
        let due = q
            .list_due_dispatch_intents(scheduler, 100, None)
            .await
            .unwrap()
            .into_iter()
            .find(|x| x.workflow_instance_id == t.root)
            .unwrap();
        assert_eq!(
            (due.node_visit_id, Some(due.owner_principal_id)),
            (c.1, c.2)
        );
        let attempt = prior(c.1, 1);
        let unauthorized = q
            .get_owner_assistance_resume_evidence(t.owner, due.dispatch_intent_id, &attempt, c.3)
            .await;
        assert!(matches!(
            unauthorized,
            Err(WorkflowQueryError::SchedulerReadRoleRequired)
        ));
        let ordinary = managed(pool, c.2.unwrap(), t.root, None).await.unwrap_err();
        assert_eq!(
            (ordinary.status, ordinary.code.as_str()),
            (404, "owner_obligation_not_managed")
        );
        sqlx::query("INSERT INTO oc_lab.origins
            (slot,domain_id,root,owner_id,scheduler,visit,actor,intent,baseline,attempt,definition_version,before_submissions)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,
                (SELECT count(*) FROM workflow_submissions WHERE workflow_instance_id=$3))")
            .bind(i as i32).bind(domain).bind(t.root).bind(t.owner).bind(scheduler)
            .bind(c.1).bind(c.2.unwrap()).bind(due.dispatch_intent_id).bind(c.3).bind(attempt)
            .bind(definition).execute(pool).await.unwrap();
        if i == 0 {
            let source = source_input();
            if !source.is_null() {
                sqlx::query("INSERT INTO oc_lab.source_inputs(slot,sha,url,test_receipt) VALUES(0,$1,$2,$3)")
                    .bind(string(&source,"sha")).bind(string(&source,"url")).bind(string(&source,"test_receipt"))
                    .execute(pool).await.unwrap();
            }
        }
    }
}

fn source_input() -> Value {
    serde_json::from_str(&env::var("OC_SOURCE").unwrap()).unwrap()
}

// This is an independently registered test input. The graph, transition
// IDs, validators and the native approval/authorization semantics stay fixed.
async fn apply_source(pool: &PgPool, root: Uuid, graph: &mut Value) {
    let Some((visit, source)) = sqlx::query_as::<_, (Uuid, Value)>(
        "SELECT o.visit,coalesce(to_jsonb(s)-'slot','null'::jsonb)
         FROM oc_lab.origins o LEFT JOIN oc_lab.source_inputs s USING(slot)
         WHERE o.root=$1 AND o.slot=0",
    )
    .bind(root)
    .fetch_optional(pool)
    .await
    .unwrap() else {
        return;
    };
    assert_eq!(source, source_input());
    if source.is_null() {
        return;
    }
    let test = string(&source, "test_receipt");
    let reference = json!({"artifactId":format!("sha256:{test}"),"sha256":test,
        "mediaType":"application/json","rootInstanceId":root,"rootVisitId":visit,"version":source["sha"]});
    let mut updated = 0;
    for edge in graph["edges"].as_array_mut().unwrap() {
        let label = match string(edge, "key") {
            "advance_2" => "implementationSummary",
            "advance_3" => "readbackSummary",
            _ => continue,
        };
        let body = &mut edge["fixture"];
        body[label] = json!("Isolated source and test receipt check for mayf3/svc-workflow.");
        body["gitCommitSha"] = source["sha"].clone();
        body["gitBranchOrPrUrl"] = source["url"].clone();
        body["testExitCodeZero"] = json!(true);
        body["evidenceRefs"] = json!([reference]);
        updated += 1;
    }
    assert_eq!(updated, 2);
}

async fn load_task(pool: &PgPool, root: Uuid, owner: Uuid, mut graph: Value) -> Task {
    apply_source(pool, root, &mut graph).await;
    let edges:Vec<(String,Uuid)>=sqlx::query_as(
            "SELECT transition_key,transition_id FROM workflow_transition_definitions t
             JOIN workflow_instances w USING(definition_version_id) WHERE w.workflow_instance_id=$1")
             .bind(root).fetch_all(pool).await.unwrap();
    assert_eq!(edges.len(), graph["edges"].as_array().unwrap().len());
    Task {
        root,
        owner,
        graph,
        transitions: edges.into_iter().collect(),
    }
}

async fn actor_view(q: &WorkflowQueryService, t: &Task, c: &Current, actor: Uuid) -> Value {
    let body = detail(q, t, actor, true).await;
    let d = &body["detail"];
    let inst = &d["instance"];
    let visit = &d["current_visit"];
    assert_eq!(inst["workflow_instance_id"], json!(t.root));
    assert_eq!(inst["workflow_state_version"], c.3);
    assert_eq!(inst["is_terminal"], c.2.is_none());
    assert_eq!(inst["current_node"]["node_key"], c.0);
    let instance = json!({"workflow_instance_id":inst["workflow_instance_id"],
       "workflow_state_version":inst["workflow_state_version"], "is_terminal":inst["is_terminal"],
       "current_node":{"node_key":inst["current_node"]["node_key"],"node_type":inst["current_node"]["node_type"]}});
    if body["visibility"] == "historical_participant" {
        assert_ne!(Some(actor), c.2);
        assert!(d.get("authorized_actions").is_none() && d.get("current_node_visit_id").is_none());
        return json!({"visibility":body["visibility"],"detail":{"instance":instance}});
    }
    assert_eq!(body["visibility"], "full");
    assert_eq!(d["current_node_visit_id"], json!(c.1));
    assert_eq!(visit["node_visit_id"], json!(c.1));
    assert_eq!(visit["workflow_instance_id"], json!(t.root));
    assert_eq!(visit["assignee_principal_id"], json!(c.2));
    json!({"visibility":body["visibility"],"detail":{
        "instance":instance,
        "current_node_visit_id":d["current_node_visit_id"],
        "current_visit":{"node_visit_id":visit["node_visit_id"],"workflow_instance_id":visit["workflow_instance_id"],
            "assignee_principal_id":visit["assignee_principal_id"],"eligibility":visit["eligibility"]},
        "authorized_actions":d["authorized_actions"],"authorized_actions_status":d["authorized_actions_status"]
    }})
}

async fn plan(pool: &PgPool, graphs: &Value) -> Vec<Value> {
    let q = WorkflowQueryService::new(pool.clone());
    let mut rows = Vec::new();
    for (i, (family, version, cut, goal)) in PLANS.iter().copied().enumerate() {
        let (domain,root,visit,actor,owner,scheduler,intent,baseline,attempt,def,dv):
            (Uuid,Uuid,Uuid,Uuid,Uuid,Uuid,Uuid,i32,String,Uuid,Uuid)=sqlx::query_as(
            "SELECT o.domain_id,o.root,o.visit,o.actor,o.owner_id,o.scheduler,o.intent,o.baseline,o.attempt,
                    v.workflow_definition_id,o.definition_version
             FROM oc_lab.origins o JOIN workflow_instances w ON w.workflow_instance_id=o.root
                AND w.domain_id=o.domain_id AND w.current_node_visit_id=o.visit
                AND w.workflow_state_version=o.baseline AND w.definition_version_id=o.definition_version
             JOIN workflow_definition_versions v ON v.definition_version_id=o.definition_version
                AND v.version_number=$2 AND v.version_status='PUBLISHED'
             WHERE o.slot=$1 AND NOT EXISTS (SELECT 1 FROM workflow_assistance_cases)
                AND NOT EXISTS (SELECT 1 FROM oc_lab.deliveries)")
            .bind(i as i32).bind(version).fetch_one(pool).await.unwrap();
        let t = load_task(pool, root, owner, graph_for(graphs, i)).await;
        let (creator,platform,context_sha256):(Uuid,Option<String>,String)=sqlx::query_as(
            "SELECT w.created_by_principal_id,c.payload->>'platform',c.payload_digest
             FROM workflow_instances w JOIN workflow_context_revisions c
              ON c.workflow_instance_id=w.workflow_instance_id AND c.context_revision_id=w.current_context_revision_id
             WHERE w.workflow_instance_id=$1").bind(root).fetch_one(pool).await.unwrap();
        assert_eq!(json!(platform), t.graph["fixtureContext"]["platform"]);
        let c = t.current(pool).await;
        assert_eq!(c, (cut.to_owned(), visit, Some(actor), baseline));
        let due = q
            .list_due_dispatch_intents(scheduler, 100, None)
            .await
            .unwrap()
            .into_iter()
            .find(|a| {
                a.dispatch_intent_id == intent
                    && a.workflow_instance_id == root
                    && a.node_visit_id == visit
                    && a.owner_principal_id == actor
            })
            .unwrap();
        let view = actor_view(&q, &t, &c, actor).await;
        assert!(view["detail"]["authorized_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["operation"] == "request_assistance"));
        rows.push(
            json!({"slot":i,"family":family,"graph_version":version,"goal":goal,
             "domain":domain,"root":root,"visit":visit,"current_visit":visit,"owner":owner,
             "creator":creator,"platform":platform,"context_sha256":context_sha256,
             "source_binding":if i==0 {source_input()} else {Value::Null},
             "assignee":actor,"current_assignee":actor,"definition":def,"definition_version":dv,
             "intent":intent,"attempt":attempt,"baseline":baseline,"version":baseline,"node":cut,
             "due":due,"current_due":due,"detail":view,"current_detail":view,"delivery_sha256":null}),
        );
    }
    rows
}

async fn open_cases(pool: &PgPool, graphs: &Value) {
    let planned = plan(pool, graphs).await;
    let receipts: Vec<Value> = serde_json::from_str(&env::var("OC_RECEIPTS").unwrap()).unwrap();
    if !receipts.is_empty() {
        assert_eq!(receipts.len(), PLANS.len());
        let mut tx = pool.begin().await.unwrap();
        for (i, (a, r)) in planned.iter().zip(receipts).enumerate() {
            assert_eq!(
                r["bound"],
                json!([
                    a["root"],
                    a["intent"],
                    a["visit"],
                    a["baseline"],
                    a["attempt"]
                ])
            );
            sqlx::query("INSERT INTO oc_lab.deliveries(slot,digest) VALUES($1,$2)")
                .bind(i as i32)
                .bind(string(&r, "sha256"))
                .execute(&mut *tx)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
    }
    for row in planned {
        let root = Uuid::parse_str(string(&row, "root")).unwrap();
        let owner = Uuid::parse_str(string(&row, "owner")).unwrap();
        let t = load_task(
            pool,
            root,
            owner,
            graph_for(graphs, row["slot"].as_u64().unwrap() as usize),
        )
        .await;
        let c = t.current(pool).await;
        assert_eq!(
            json!([c.1, c.2, c.3]),
            json!([row["visit"], row["assignee"], row["baseline"]])
        );
        let case = t.request(pool, &c).await;
        let blocked = t.current(pool).await;
        assert_eq!((blocked.1, blocked.2, blocked.3), (c.1, c.2, c.3 + 1));
        let adoption = adopt_stock_owner_intake(
            pool,
            AdoptStockOwnerIntakeCommand {
                principal_id: PrincipalId::from_uuid(t.owner),
                idempotency_key: format!("oc-stock:{case}"),
                command_schema_version: "v1".into(),
                assistance_case_id: AssistanceCaseId::from_uuid(case),
                current_node_visit_id: NodeVisitId::from_uuid(c.1),
                expected_workflow_state_version: blocked.3,
            },
        )
        .await;
        assert!(matches!(
            adoption,
            Err(AssistanceError::AssistanceStatusConflict)
        ));
        let guard = transition(pool, &t, &blocked, format!("oc-block:{case}")).await;
        assert!(matches!(guard, Err(E::AssistanceOpen)));
        assert_eq!(blocked, t.current(pool).await);
    }
}

#[derive(sqlx::FromRow)]
struct Origin {
    root: Uuid,
    owner_id: Uuid,
    actor: Uuid,
    scheduler: Uuid,
    visit: Uuid,
    intent: Uuid,
    attempt: String,
    baseline: i32,
    case_id: Uuid,
    pending: bool,
}

fn historical() -> bool {
    env::var("OC_HISTORICAL").as_deref() == Ok("1") && env::var("OC_SPLIT").as_deref() == Ok("1")
}

impl Origin {
    async fn load(pool: &PgPool, slot: usize) -> Self {
        let rows:Vec<Self> = sqlx::query_as(
            "SELECT o.root,o.owner_id,o.actor,o.scheduler,o.visit,o.intent,o.attempt,o.baseline,
                c.assistance_case_id AS case_id,c.status='OWNER_PENDING' AS pending
             FROM oc_lab.origins o
             JOIN workflow_instances w ON w.workflow_instance_id=o.root AND w.domain_id=o.domain_id
                AND w.definition_version_id=o.definition_version AND NOT w.cancelled AND w.archived_at IS NULL
             JOIN domains d ON d.domain_id=o.domain_id AND d.enabled
             JOIN domain_role_bindings b ON b.domain_id=o.domain_id AND b.role_key='DOMAIN_OWNER'
                AND b.principal_id=o.owner_id AND b.enabled
             JOIN principals p ON p.principal_id=o.owner_id AND p.enabled
             JOIN workflow_assistance_cases c ON c.workflow_instance_id=o.root AND c.node_visit_id=o.visit
                AND c.requested_by_principal_id=o.actor AND c.status IN ('OWNER_PENDING','RESOLVED')
             WHERE o.slot=$1 AND NOT EXISTS(SELECT FROM workflow_owner_managed_instances m
                WHERE m.workflow_instance_id=o.root) AND NOT EXISTS (SELECT 1 FROM workflow_owner_obligation_intents i
                WHERE i.case_id=c.assistance_case_id) AND NOT EXISTS (
                SELECT 1 FROM workflow_governance_child_bindings g WHERE g.assistance_case_id=c.assistance_case_id)")
            .bind(slot as i32).fetch_all(pool).await.unwrap();
        assert_eq!(rows.len(), 1);
        let o = rows.into_iter().next().unwrap();
        let valid: bool = if TIP == 35 {
            sqlx::query_scalar("SELECT to_regclass('workflow_m5_case_births') IS NULL")
                .fetch_one(pool)
                .await
                .unwrap()
        } else if historical() {
            sqlx::query_scalar("SELECT NOT EXISTS(SELECT FROM workflow_m5_case_births WHERE assistance_case_id=$1)")
                .bind(o.case_id).fetch_one(pool).await.unwrap()
        } else {
            sqlx::query_scalar("SELECT EXISTS(SELECT FROM workflow_m5_case_births f WHERE f.assistance_case_id=$1
                AND f.initial_owner_id=$2 AND NOT f.managed AND f.source='REQUEST_WORKFLOW_ASSISTANCE')")
                .bind(o.case_id).bind(o.owner_id).fetch_one(pool).await.unwrap()
        };
        assert!(valid);
        o
    }
}

async fn observe(q: &WorkflowQueryService, t: &Task, o: &Origin, c: &Current) -> Value {
    let scoped = detail(q, t, o.owner_id, true).await;
    let owner_actions = scoped["detail"]["authorized_actions"].as_array().unwrap();
    let resolve = owner_actions.iter().any(|a| {
        a["operation"] == "resolve_assistance" && a["assistance_case_id"] == json!(o.case_id)
    });
    assert_eq!(resolve, o.pending);
    let readonly = detail(q, t, o.owner_id, false).await;
    assert_eq!(
        readonly["detail"]["authorized_actions_status"],
        "MISSING_EXECUTE_SCOPE"
    );
    assert_eq!(readonly["detail"]["authorized_actions"], json!([]));
    let due = q
        .list_due_dispatch_intents(o.scheduler, 100, None)
        .await
        .unwrap();
    let original_due = due.iter().any(|a| a.dispatch_intent_id == o.intent);
    let eligible = !o.pending && c.1 == o.visit;
    assert_eq!(original_due, eligible);
    let dto = evidence(q, o.scheduler, o.intent, &o.attempt, o.baseline).await;
    let now = evidence(q, o.scheduler, o.intent, &o.attempt, c.3).await;
    assert_eq!(now, json!({"evidence":null}));
    assert_eq!(!dto["evidence"].is_null(), eligible);
    let own = actor_view(q, t, c, o.actor).await;
    let current = match c.2 {
        Some(a) if a == o.actor => own.clone(),
        Some(a) => actor_view(q, t, c, a).await,
        None => Value::Null,
    };
    if o.pending {
        let actions = own["detail"]["authorized_actions"].as_array().unwrap();
        assert!(!actions.iter().any(|a| a["operation"] == "transition"));
        assert_eq!(
            actions
                .iter()
                .any(|a| a["operation"] == "resolve_assistance"),
            o.owner_id == o.actor
        );
    }
    json!({"root":o.root,"case":o.case_id,"version":c.3,"current_visit":c.1,
        "owner_resolve":resolve,"owner_actions":owner_actions,
        "readonly":readonly["detail"]["authorized_actions_status"],
        "readonly_actions":readonly["detail"]["authorized_actions"],"original_due":original_due,"resume":dto["evidence"],
        "detail":own,"current_detail":current,"due":due.iter().find(|a|a.dispatch_intent_id==o.intent),
        "current_due":due.iter().find(|a|a.node_visit_id==c.1 && a.workflow_instance_id==o.root)})
}

async fn act(pool: &PgPool, graphs: &Value, phase: &str) {
    let i: usize = env::var("OC_SLOT").unwrap().parse().unwrap();
    let (_, _, cut, goal) = PLANS[i];
    let o = Origin::load(pool, i).await;
    let t = load_task(pool, o.root, o.owner_id, graph_for(graphs, i)).await;
    let mut c = t.current(pool).await;
    let expected: Value = serde_json::from_str(&env::var("OC_EXPECTED").unwrap()).unwrap();
    assert_eq!(expected, json!([o.root, o.case_id, c.1, c.3]));
    let proof = env::var("OC_TEST_RECEIPT").unwrap();
    assert_eq!(proof.len(), 64);
    assert!(proof
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')));
    let q = WorkflowQueryService::new(pool.clone());
    let state = observe(&q, &t, &o, &c).await;
    if phase == "resolve" {
        assert!(o.pending && c.0 == cut && c.1 == o.visit && c.3 == o.baseline + 1);
        let result = resolve_assistance(
            pool,
            ResolveAssistanceCommand {
                principal_id: PrincipalId::from_uuid(o.owner_id),
                idempotency_key: format!("oc-resolve:{}:{proof}", o.case_id),
                command_schema_version: "v1".into(),
                assistance_case_id: AssistanceCaseId::from_uuid(o.case_id),
                expected_workflow_state_version: c.3,
                resolution: AssistancePayload {
                    message: "Isolated exercise only. No external publication or human approval."
                        .into(),
                    supporting_payload: Some(json!({"isolatedReceiptSha256":proof})),
                },
            },
        )
        .await
        .unwrap();
        assert_eq!(
            (result.node_visit_id, result.workflow_state_version),
            (o.visit, c.3 + 1)
        );
        return;
    }
    assert_eq!(phase, "advance");
    assert!(!o.pending && c.0 != goal);
    let delivered:bool=sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM oc_lab.deliveries d JOIN oc_lab.origins o USING(slot)
         JOIN workflow_assistance_cases c ON c.workflow_instance_id=o.root AND c.node_visit_id=o.visit
         WHERE o.root=$1 AND c.assistance_case_id=$2 AND d.acknowledged_at<=c.created_at)")
        .bind(t.root).bind(o.case_id).fetch_one(pool).await.unwrap();
    assert!(delivered);
    if c.1 == o.visit {
        assert_eq!(c.3, o.baseline + 2);
        assert_eq!(state["resume"]["assistanceCaseId"], json!(o.case_id));
    }
    for _ in 0..4 {
        assert!(c.2.is_some() && c.0 != "approval");
        let edge = t.edge(&c.0, false);
        assert_eq!(edge["effect"], "ADVANCE");
        let d = detail(&q, &t, c.2.unwrap(), true).await;
        assert!(d["detail"]["authorized_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["operation"] == "transition"
                && a["transition_id"] == json!(t.transitions[string(edge, "key")])));
        if c.0 == "step_3" && !source_input().is_null() {
            let producer = &t.edge("step_2", false)["fixture"];
            let bound:bool=sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM workflow_submissions s
                 JOIN workflow_events e ON e.submission_id=s.submission_id AND e.workflow_instance_id=s.workflow_instance_id
                  AND e.actor_principal_id=s.author_principal_id AND e.source_node_visit_id=s.source_node_visit_id
                 JOIN workflow_command_receipts r ON r.command_id=e.command_id AND r.principal_id=e.actor_principal_id
                 WHERE s.workflow_instance_id=$1 AND s.source_node_visit_id=$2 AND e.target_node_visit_id=$3
                  AND s.author_principal_id=$4 AND s.payload=$5 AND e.event_sequence=$6
                  AND r.command_type='EXECUTE_WORKFLOW_TRANSITION' AND r.receipt_status='COMPLETED'
                  AND r.response_status=200 AND e.event_type='WORKFLOW_TRANSITION_COMMITTED')")
                .bind(t.root).bind(o.visit).bind(c.1).bind(o.actor).bind(producer).bind(c.3)
                .fetch_one(pool).await.unwrap();
            assert!(bound);
        }
        let op = format!("oc-advance:{}:{}:{proof}", o.root, c.1);
        let next = transition(pool, &t, &c, op).await.unwrap();
        assert_eq!(next, c.3 + 1);
        let actual_digest: String = sqlx::query_scalar(
            "SELECT payload_digest FROM workflow_submissions WHERE workflow_instance_id=$1
             AND source_node_visit_id=$2 AND author_principal_id=$3 AND payload=$4",
        )
        .bind(t.root)
        .bind(c.1)
        .bind(c.2.unwrap())
        .bind(&edge["fixture"])
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            actual_digest,
            svc_workflow::domain::definition::digest::compute_json_digest(&edge["fixture"])
                .unwrap()
        );
        c = t.current(pool).await;
        assert_eq!(c.3, next);
        assert_eq!(c.0, edge["to"]);
        if c.0 == goal {
            return;
        }
    }
    panic!("goal outside frozen graph bound")
}

fn split_domains() -> bool {
    match env::var("OC_SPLIT").unwrap().as_str() {
        "1" => true,
        "0" => false,
        _ => panic!("invalid fixture scope"),
    }
}

// Fixed two-way control. No caller-supplied actor, case, role or payload.
async fn split_denials(pool: &PgPool) -> Vec<Value> {
    use svc_workflow::application::workflow_instance::assistance::get_assistance_case;
    assert!(split_domains());
    let q = WorkflowQueryService::new(pool.clone());
    let mut checks = Vec::new();
    for slot in 0..4 {
        let o = Origin::load(pool, slot).await;
        let actor = Origin::load(pool, usize::from(slot == 0)).await.owner_id;
        assert!(o.pending && o.owner_id != actor && o.actor != actor);
        let detail = q
            .get_workflow_instance_detail_with_authorized_actions(
                GetWorkflowInstanceDetail {
                    actor_principal_id: actor,
                    workflow_instance_id: o.root,
                },
                ActionCredential {
                    execute_scope: true,
                    write_gate_open: true,
                    max_returns_per_edge: 5,
                },
            )
            .await;
        assert!(matches!(
            detail,
            Err(WorkflowQueryError::WorkflowInstanceNotFoundOrNotVisible)
        ));
        get_assistance_case(pool, o.owner_id, o.case_id)
            .await
            .unwrap();
        let hidden = get_assistance_case(pool, actor, o.case_id)
            .await
            .unwrap_err();
        assert!(matches!(
            hidden,
            AssistanceError::AssistanceCaseNotFoundOrNotVisible
        ));
        let command = ResolveAssistanceCommand {
            principal_id: PrincipalId::from_uuid(actor),
            idempotency_key: format!("oc-foreign:{}", o.case_id),
            command_schema_version: "v1".into(),
            assistance_case_id: AssistanceCaseId::from_uuid(o.case_id),
            expected_workflow_state_version: o.baseline + 1,
            resolution: AssistancePayload {
                message: "Isolated foreign Owner refusal control.".into(),
                supporting_payload: None,
            },
        };
        let denied = resolve_assistance(pool, command.clone()).await.unwrap_err();
        assert!(matches!(denied, AssistanceError::NotDomainOwner));
        assert!(matches!(
            resolve_assistance(pool, command).await,
            Err(AssistanceError::NotDomainOwner)
        ));
        checks.push(
            json!({"slot":slot, "actor":actor, "case":o.case_id, "root":o.root,
            "detail_visible":false, "case_response":hidden.status_code(),"case_error":hidden.code(),
            "response":denied.status_code(),"error":denied.code()}),
        );
    }
    checks
}

#[tokio::test]
async fn native_session() {
    let phase = env::var("OC_PHASE").unwrap();
    let pool = connect_private(&phase).await;
    let graphs: Value = serde_json::from_str(include_str!("fixture/all.json")).unwrap();
    let mut rows = Vec::new();
    match phase.as_str() {
        "prepare" => prepare(&pool, &graphs).await,
        "plan" => rows = plan(&pool, &graphs).await,
        "open" => open_cases(&pool, &graphs).await,
        "human" | "old-check" | "conflict42" | "migrate" | "late-control" | "reentry-missing"
        | "reentry-request" | "reentry-read" | "reentry-control" => {
            rows = migration_control(&pool, &graphs, &phase).await;
        }
        "upgrade" => rows.push(publish_upgrade(&pool, &graphs).await),
        "v10-plan" => rows.push(plan_canary(&pool, &graphs).await),
        "v10-apply" => rows.push(apply_canary(&pool).await),
        "split-check" => rows = split_denials(&pool).await,
        "read" => {
            let q = WorkflowQueryService::new(pool.clone());
            for i in 0..PLANS.len() {
                let o = Origin::load(&pool, i).await;
                let t = load_task(&pool, o.root, o.owner_id, graph_for(&graphs, i)).await;
                rows.push(observe(&q, &t, &o, &t.current(&pool).await).await);
            }
        }
        "resolve" | "advance" => act(&pool, &graphs, &phase).await,
        _ => panic!("unknown private exercise"),
    }
    pool.close().await;
    println!("OC_NATIVE {}", json!(rows));
}
