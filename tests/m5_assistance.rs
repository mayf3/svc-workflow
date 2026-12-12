//! CTR-M5B-006..008. Dedicated, isolated PostgreSQL fixture only.
//! Frozen input: mayf3/primitives@5a389dc9aa233e8014522565d68321c200d87240
//! M5GateCases.vectors, unchanged gate.* subset of vectors.tsv SHA-256
//! 686c2f2b29127d5208e02bb0c28ff9d878d894ee1348cbed73c06282019311da.
#[path = "m5_assistance/boundaries.rs"]
mod boundaries;
mod common;
#[path = "m5_assistance/definition_order.rs"]
mod definition_order;
#[path = "owner_obligations/http_support.rs"]
mod http_support;
#[path = "m5_assistance/review.rs"]
mod review;
#[path = "m5_assistance/source.rs"]
mod source;
#[path = "m5_assistance/source_controls.rs"]
mod source_controls;
#[path = "owner_obligations/support.rs"]
#[allow(dead_code)]
mod support;
#[path = "m5_assistance/writer_order.rs"]
mod writer_order;

use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::{collections::BTreeMap, os::unix::fs::PermissionsExt, path::PathBuf};
use svc_workflow::store::postgres::decision_handoff as adh;
use tower::ServiceExt;
use uuid::Uuid;

struct Oracle(PathBuf);
impl Oracle {
    fn install() -> Self {
        // One process-local fixture, installed before worker tasks are started.
        let base = std::env::var_os("CARGO_TARGET_DIR").expect("explicit test target dir");
        let dir = PathBuf::from(base).join(format!("m5-t7-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let bin = dir.join("t7");
        std::fs::write(
            &bin,
            r#"#!/bin/sh
case "$1:$2:$3" in
  check-escalate:--node-key:external)
    echo '{"allowed":true,"effect":"external"}'
    exit 0 ;;
  check-escalate:--node-key:task)
    echo '{"allowed":false,"effect":"pureInternal","code":"t3_escalation_locked"}'
    exit 2 ;;
  *) exit 3 ;;
esac
"#,
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::env::set_var("T7_ORACLE_BIN", bin);
        Self(dir)
    }
}
impl Drop for Oracle {
    fn drop(&mut self) {
        std::env::remove_var("T7_ORACLE_BIN");
        std::fs::remove_file(self.0.join("t7")).unwrap();
        std::fs::remove_dir(&self.0).unwrap();
    }
}

type Row = BTreeMap<&'static str, &'static str>;
fn rows() -> BTreeMap<&'static str, Row> {
    let mut table = BTreeMap::<_, Row>::new();
    for line in include_str!("m5_assistance/gate.tsv").lines() {
        let mut parts = line.split('\t');
        let (name, key, value) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        assert!(parts.next().is_none());
        assert!(table.entry(name).or_default().insert(key, value).is_none());
    }
    assert_eq!(table.len(), 14);
    assert!(table.values().all(|r| r.len() == 18));
    table
}

struct Case {
    owner: Uuid,
    domain: Uuid,
    id: Uuid,
    version: i32,
}

impl Case {
    async fn new(p: &PgPool, managed: bool, t7: bool, system: bool) -> Self {
        use svc_workflow::application::workflow_instance::execution_escalation::{
            compute_escalation_request_hash, create_system_execution_escalation,
        };
        use svc_workflow::store::postgres::workflow_instance_repository::execution_escalation::SystemEscalationCommand;
        let (owner, domain) = support::seed(p).await;
        let (definition, _) = support::version(p, domain, owner, json!({"type":"object"})).await;
        if t7 {
            sqlx::query("UPDATE workflow_node_definitions SET node_key='external' WHERE definition_version_id=$1 AND node_key='task'")
                .bind(definition).execute(p).await.unwrap();
        }
        support::publish(p, owner, definition, None, "source")
            .await
            .unwrap();
        let w = support::create(p, owner, domain, definition, json!({}))
            .await
            .unwrap();
        if managed {
            adh::set_domain_cohort(p, domain, true, owner)
                .await
                .unwrap();
        }
        let (instance, visit) = (w.workflow_instance_id, w.current_node_visit_id);
        let id = if system {
            let reason = "ATTEMPTS_EXHAUSTED";
            let command = SystemEscalationCommand {
                workflow_instance_id: instance,
                node_visit_id: visit,
                principal_id: owner,
                reason: reason.into(),
                attempt_count: Some(3),
                last_attempt_id: None,
                dispatch_intent_id: None,
                request_hash: compute_escalation_request_hash(
                    &instance,
                    &visit,
                    reason,
                    Some(3),
                    None,
                    None,
                )
                .unwrap(),
                idempotency_key: Uuid::new_v4().to_string(),
            };
            let first = create_system_execution_escalation(p, command.clone())
                .await
                .unwrap();
            let again = create_system_execution_escalation(p, command)
                .await
                .unwrap();
            assert_eq!(first.assistance_case_id, again.assistance_case_id);
            first.assistance_case_id
        } else {
            support::request(p, owner, instance, visit)
                .await
                .assistance_case_id
        };
        let case = Self {
            owner,
            domain,
            id,
            version: 2,
        };
        let (birth,origin,holder):(bool,String,Uuid)=sqlx::query_as(
            "SELECT managed,source,initial_owner_id FROM workflow_m5_case_births WHERE assistance_case_id=$1"
        ).bind(id).fetch_one(p).await.unwrap();
        assert_eq!(holder, owner);
        assert_eq!(birth, managed);
        assert_eq!(
            origin,
            if system {
                "SYSTEM_EXECUTION_ESCALATION"
            } else {
                "REQUEST_WORKFLOW_ASSISTANCE"
            }
        );
        case
    }

    async fn switch(&self, p: &PgPool, value: bool) -> bool {
        adh::set_domain_cohort(p, self.domain, value, self.owner)
            .await
            .unwrap();
        adh::is_domain_cohort_enabled_pool(p, self.domain)
            .await
            .unwrap()
    }

    async fn route(
        &self,
        p: &PgPool,
        class: &str,
        count: usize,
        active: bool,
        source: bool,
        ttl: Option<i64>,
    ) -> (i32, String) {
        if class == "MISSING" {
            return (0, String::new());
        }
        let human = Uuid::new_v4();
        let personal = class == "PERSONAL_DECISION";
        let mut request = json!({
            "expectedWorkflowStateVersion":self.version,"expectedDecisionRevision":0,
            "classification":class,
            "evidenceRefs": if count==1 {json!([{"sourceType":"acceptance","id":"release"}])}else{json!([])},
            "disposition":{"kind":class,"responsiblePrincipalId":if personal{human}else{self.owner}},
            "questionDraft":null,
        });
        if personal {
            adh::set_human_designation(p, self.domain, human, true, self.owner)
                .await
                .unwrap();
            request["questionDraft"] = json!({
                "recipientDesignationRef":human,"prompt":"Approve this release?",
                "options":[{"optionId":"approve","label":"Approve","consequence":"Release"},
                            {"optionId":"DECLINE","label":"Decline","consequence":"Keep private"}]
            });
        }
        let row = adh::put_decision_routing(
            p,
            self.owner,
            self.id,
            serde_json::from_value(request).unwrap(),
        )
        .await
        .unwrap();
        if personal && source && count > 0 {
            source::attest(p, self.id, "acceptance", "release", ttl).await;
        }
        if personal && !active {
            adh::set_human_designation(p, self.domain, human, false, self.owner)
                .await
                .unwrap();
        }
        (
            row.decision_revision,
            row.question_draft_digest.unwrap_or_default(),
        )
    }

    fn payload(&self, revision: i32, digest: &str) -> Value {
        let mut payload = json!({"expectedWorkflowStateVersion":self.version,"escalation":{"message":"Owner decision"}});
        if revision != 0 {
            payload["escalation"]["supportingPayload"] = json!({
                "decisionRouting":{"decisionRevision":revision,"questionDraftDigest":digest}
            });
        }
        payload
    }
    async fn execute(
        &self,
        p: &PgPool,
        m: &common::MockJwksServer,
        actor: Uuid,
        key: &str,
        body: Value,
    ) -> (u16, Value) {
        let app = http_support::app(p, m, self.owner).await;
        http_support::http(
            app,
            actor,
            m,
            "POST",
            &format!(
                "/internal/v1/assistance-cases/{}/escalate-to-human",
                self.id
            ),
            Some(key),
            body,
        )
        .await
    }
    async fn snapshot(&self, p: &PgPool) -> Value {
        sqlx::query_scalar(
            "SELECT jsonb_build_object('case_status',c.status,'version',w.workflow_state_version,
              'escalated',c.escalated_at,'command',c.escalation_command_id,
              'events',(SELECT count(*) FROM workflow_events ev WHERE ev.workflow_instance_id=w.workflow_instance_id
                        AND ev.event_type='ASSISTANCE_ESCALATED_TO_HUMAN'),
              'questions',(SELECT count(*) FROM workflow_decision_questions q WHERE q.assistance_case_id=$1),
              'linked_deadlines',(SELECT count(*) FROM workflow_decision_questions q
                   WHERE q.assistance_case_id=$1 AND q.source_decision_revision IS NOT NULL
                   AND q.resolution_due_at=c.escalated_at+interval '24 hours'),
              'witnesses',(SELECT count(*) FROM workflow_m5_escalation_witnesses WHERE assistance_case_id=$1),
              'deadline',(SELECT resolution_due_at FROM workflow_decision_questions WHERE assistance_case_id=$1))
             FROM workflow_assistance_cases c JOIN workflow_instances w USING(workflow_instance_id)
             WHERE c.assistance_case_id=$1"
        ).bind(self.id).fetch_one(p).await.unwrap()
    }
}

async fn compare(p: &PgPool, m: &common::MockJwksServer, name: &str, row: &Row) {
    use svc_workflow::t7_oracle::{
        check_escalate, node_context_for_case, T7OracleConfig, T7Verdict,
    };
    let flag = |field: &str| row[field].parse::<bool>().unwrap();
    let c = Case::new(p, flag("input_birth"), flag("input_t7"), false).await;
    let actor = if flag("input_lawful") {
        c.owner
    } else {
        common::seed_domain_member(p, c.domain, true).await
    };
    let first = c.switch(p, flag("input_first")).await;
    let (revision, digest) = c
        .route(
            p,
            row["input_classification"],
            row["input_evidence_count"].parse().unwrap(),
            flag("input_active"),
            true,
            None,
        )
        .await;
    let requested = if revision == 0 || flag("input_revision_ok") {
        revision
    } else {
        revision + 1
    };
    let sent = if flag("input_digest_ok") {
        digest
    } else {
        "0".repeat(64)
    };
    // For both flip vectors the second setting owns the exclusive fence
    // while the HTTP request starts. Observe the actual lock wait, then release.
    // No read of the current switch takes part in the business decision.
    let mut flip = None;
    let second =
        if name.starts_with("gate.flip_") {
            let mut tx = p.begin().await.unwrap();
            let result: bool = sqlx::query_scalar(
            "UPDATE workflow_decision_cohorts SET enabled=$2 WHERE domain_id=$1 RETURNING enabled",
        ).bind(c.domain).bind(flag("input_second")).fetch_one(&mut *tx).await.unwrap();
            flip = Some(tx);
            result
        } else {
            c.switch(p, flag("input_second")).await
        };
    let birth: bool = sqlx::query_scalar(
        "SELECT managed FROM workflow_m5_case_births WHERE assistance_case_id=$1",
    )
    .bind(c.id)
    .fetch_one(p)
    .await
    .unwrap();
    let (node, rounds) = node_context_for_case(p, c.id).await.unwrap().unwrap();
    let t7 = match check_escalate(&T7OracleConfig::from_env().unwrap(), &node, rounds).await {
        T7Verdict::Allow { .. } => true,
        T7Verdict::Locked { .. } => false,
        other => panic!("bad T7 fixture: {other:?}"),
    };
    let (classification,n,active,rev_ok,hash_ok,sources):(String,i32,bool,bool,bool,i64)=sqlx::query_as(
        "SELECT COALESCE(r.classification,'MISSING'),COALESCE(jsonb_array_length(r.evidence_refs),0),
            COALESCE(d.active,false),COALESCE(r.decision_revision=$2,false),
            COALESCE(r.question_draft_digest=$3,false),
            (SELECT count(*) FROM workflow_m5_escalation_sources s WHERE s.assistance_case_id=$1 AND NOT s.revoked)
         FROM workflow_m5_case_births b LEFT JOIN workflow_decision_routings r USING(assistance_case_id)
         LEFT JOIN workflow_decision_human_designations d ON d.domain_id=b.domain_id AND
              d.human_principal_id::text=r.question_draft->>'recipientDesignationRef'
         WHERE b.assistance_case_id=$1 ORDER BY r.decision_revision DESC LIMIT 1"
    ).bind(c.id).bind(requested).bind(&sent).fetch_one(p).await.unwrap();
    let lawful:bool=sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM domain_role_bindings WHERE domain_id=$1 AND principal_id=$2 AND enabled AND role_key='DOMAIN_OWNER')"
    ).bind(c.domain).bind(actor).fetch_one(p).await.unwrap();
    let personal = classification == "PERSONAL_DECISION"
        && active
        && rev_ok
        && hash_ok
        && n > 0
        && sources == i64::from(n);
    let before = c.snapshot(p).await;
    let body = c.payload(requested, &sent);
    let execute = c.execute(p, m, actor, name, body.clone());
    tokio::pin!(execute);
    if let Some(mut tx) = flip {
        tokio::select! {
            r = &mut execute => panic!("execution escaped cohort fence: {r:?}"),
            () = boundaries::wait_for_writer(&mut tx) => {}
        }
        tx.commit().await.unwrap();
    }
    let (status, reply) = execute.await;
    let after = c.snapshot(p).await;
    let rejected = if lawful && birth && status == 422 {
        boundaries::assert_guard_http(status, &reply);
        Some(boundaries::guard_receipt(p, &c, actor, name, &body).await)
    } else {
        None
    };
    let (again, readback) = c.execute(p, m, actor, name, body.clone()).await;
    if let Some(original) = rejected {
        boundaries::assert_guard_http(again, &readback);
        assert_eq!(
            boundaries::guard_receipt(p, &c, actor, name, &body).await,
            original,
            "{name}"
        );
    }
    let replay = c.snapshot(p).await;
    let delta = |key: &str| after[key].as_i64().unwrap() - before[key].as_i64().unwrap();
    let actual = [
        ("input_birth", birth.to_string()),
        ("input_first", first.to_string()),
        ("input_second", second.to_string()),
        ("input_t7", t7.to_string()),
        ("input_lawful", lawful.to_string()),
        ("input_classification", classification),
        ("input_evidence_count", n.to_string()),
        ("input_active", active.to_string()),
        ("input_revision_ok", rev_ok.to_string()),
        ("input_digest_ok", hash_ok.to_string()),
        ("input_personal", personal.to_string()),
        ("accepted", (status == 200).to_string()),
        (
            "case_status",
            after["case_status"].as_str().unwrap().to_string(),
        ),
        ("questions", delta("questions").to_string()),
        ("linked_deadlines", delta("linked_deadlines").to_string()),
        ("events", delta("events").to_string()),
        ("version_delta", delta("version").to_string()),
        ("replay_changes", (replay != after).to_string()),
    ];
    assert_eq!(actual.len(), row.len());
    for (key, value) in &actual {
        assert_eq!(row[*key], value, "{name}.{key} HTTP {status} {reply}");
    }
    assert_eq!(after["witnesses"], after["questions"]);
    if lawful {
        assert_eq!(status, again, "{name} {readback}");
        assert_eq!(reply, readback);
        if status == 422 && !birth {
            // Legacy T7 uses its own handler-specific message.
            assert_eq!(reply["error"]["code"], "t3_escalation_locked");
        }
    } else {
        assert_eq!(status, 403);
    }
    if status != 200 {
        assert_eq!(before, after);
    }
    if name == "gate.managed_ok" {
        boundaries::internal_replay(p, &c, name, &body).await;
        let mut changed = body;
        changed["escalation"]["message"] = json!("different");
        let (code, error) = c.execute(p, m, actor, name, changed).await;
        assert_eq!(code, 409);
        assert_eq!(error["error"]["code"], "idempotency_conflict");
        assert_eq!(c.snapshot(p).await, after);
    }
    let inputs = actual
        .iter()
        .filter(|(key, _)| key.starts_with("input_"))
        .count();
    assert_eq!((inputs, actual.len() - inputs), (11, 7));
    println!("{name} inputs 11/11, outputs MATCH 7/7, HTTP {status} replay {again}");
}

#[tokio::test(flavor = "current_thread")]
async fn m5_assistance_contract() {
    let url =
        std::env::var("TEST_DATABASE_URL").expect("use a dedicated isolated PostgreSQL fixture");
    let socket = PathBuf::from(std::env::var_os("PGHOST").expect("private PostgreSQL socket"));
    assert!(socket.is_absolute());
    let options: sqlx::postgres::PgConnectOptions = url.parse().unwrap();
    assert_eq!(options.get_socket(), Some(&socket));
    assert!(std::env::var("M503B_TLS_DIR").is_ok());
    assert_eq!(std::env::var("DATABASE_URL").unwrap(), url);
    assert!(std::env::var("M503B_STUB_PORT_3").is_ok());
    let _oracle = Oracle::install();
    let p = common::create_pool().await;
    let m = common::MockJwksServer::start().await;
    for (name, row) in rows() {
        compare(&p, &m, name, &row).await;
    }
    definition_order::run(&p).await;
    writer_order::run(&p, &m).await;
    source_controls::run(&p, &m).await;
    boundaries::first_enrollment(&p).await;
    boundaries::temporal(&p, &m).await;
    boundaries::system_and_processing(&p, &m).await;
    boundaries::all_dispositions(&p, &m).await;
    boundaries::history(&p, &url, &m).await;
    println!("temporal, system, command and historical controls PASS");
    for mode in ["denied", "success", "unknown", "rollback"] {
        review::run(&p, &m, mode).await;
        println!("managed {mode} PASS");
    }
}
