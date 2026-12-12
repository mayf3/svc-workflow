use super::workflow::{instance, End, Native};
use crate::{m5_host::Fixture as Host, register, setup, FixtureState};
use serde_json::{json, Value};
use uuid::Uuid;

pub(super) struct Case {
    pub s: FixtureState,
    pub host: Host,
    pub closure: Value,
    pub plan: Uuid,
}

pub(super) async fn switch(s: &FixtureState, action: &str) -> i64 {
    let approval = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO m5r_clearance SELECT $1,environment,mode_epoch,$2,m5r_inventory(),
         $3,$4,true,true,true,true,true,now()+interval '10 minutes' FROM m5r_environment",
    )
    .bind(approval)
    .bind(action)
    .bind(s.f.coordinator)
    .bind(s.f.owner)
    .execute(&s.pool)
    .await
    .unwrap();
    sqlx::query_scalar("SELECT m5r_switch($1)")
        .bind(approval)
        .fetch_one(&s.pool)
        .await
        .unwrap()
}

async fn import(s: &FixtureState, environment: Uuid, root: Uuid, source: Uuid, h: &Native) -> Uuid {
    let domain = s.f.domain;
    let p = &s.pool;
    sqlx::query("INSERT INTO m5r_environment(environment,policy_revision) VALUES($1,1)")
        .bind(environment)
        .execute(p)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO m5r_families SELECT $1,workflow_definition_id,'repair'
          FROM workflow_definition_versions WHERE definition_version_id=$2",
    )
    .bind(domain)
    .bind(h.version)
    .execute(p)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m5r_versions SELECT $1,workflow_definition_id,definition_version_id,definition_digest,
          encode(sha256(convert_to(jsonb_build_array(context_schema,submission_schema)::text,'UTF8')),'hex'),
          1,true FROM workflow_definition_versions WHERE definition_version_id=$2"
    ).bind(domain).bind(h.version).execute(p).await.unwrap();
    let mut tx = p.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO m5r_roots(domain_id,root_id,budget,baseline,inventory,spent)
        VALUES($1,$2,1,1,repeat('a',64),1)",
    )
    .bind(domain)
    .bind(root)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m5r_generations(domain_id,root_id,kind,generation,instance_id,version_id,
        active,import_proof,create_command) SELECT $1,$2,'repair',1,$3,$4,
        (SELECT active FROM m5r_liveness WHERE instance_id=$3),repeat('a',64),command_id
        FROM workflow_events WHERE workflow_instance_id=$3 AND event_sequence=1",
    )
    .bind(domain)
    .bind(root)
    .bind(h.id)
    .bind(h.version)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("INSERT INTO m5r_origins VALUES($1,$2,$3,'job',gen_random_uuid())")
        .bind(domain)
        .bind(root)
        .bind(s.f.agent)
        .execute(p)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO m5r_sources(domain_id,source_id,root_id,source_revision,proof,expires_at)
        VALUES($1,$2,$3,1,repeat('b',64),now()+interval '1 hour')",
    )
    .bind(domain)
    .bind(source)
    .bind(root)
    .execute(p)
    .await
    .unwrap();
    for op in ["result", "reconcile"] {
        register(s, root, source, "repair", h.version, s.f.owner, op).await;
    }
    let grant = register(s, root, source, "repair", h.version, s.f.owner, "closure").await;
    assert_eq!(switch(s, "cut").await, 2);
    assert_eq!(switch(s, "resumeNew").await, 3);
    grant
}

impl Case {
    pub async fn new() -> Self {
        Self::variant(End::Completed, End::Completed, Self::urls()).await
    }
    pub fn urls() -> Value {
        json!({"urls":[
            "https://github.com/mayf3/mayf3-hybrid-workbench/pull/6",
            "https://github.com/mayf3/it-ops-control-plane/pull/2"
        ]})
    }
    pub async fn with_payload(payload: Value) -> Self {
        Self::variant(End::Completed, End::Completed, payload).await
    }
    pub async fn variant(repair: End, delivery: End, payload: Value) -> Self {
        let s = setup().await;
        let domain = s.f.domain;
        let h = instance(
            &s,
            "global-stall-governance-recovery-v1",
            json!({"completed":true}),
            repair,
        )
        .await;
        let w = instance(&s, "cto-workflow-development-v1", payload, delivery).await;
        let (environment, root, source, plan) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let grant = import(&s, environment, root, source, &h).await;
        // Test-only login provisioned by the disposable cluster owner.
        // It has no direct access to the ledger or service credentials.
        sqlx::query("GRANT EXECUTE ON FUNCTION public.m5r_host_enter(uuid,jsonb,text,text) TO m5_host_executor")
            .execute(&s.pool).await.unwrap();
        sqlx::query(
            "INSERT INTO m5r_host_principals(role_id,environment,domain_id,repo_id)
             SELECT 'm5_host_executor'::regrole::oid,$1,$2,id FROM (VALUES(101),(102)) f(id)",
        )
        .bind(environment)
        .bind(domain)
        .execute(&s.pool)
        .await
        .unwrap();
        assert!(!sqlx::query_scalar::<_, bool>(
            "SELECT has_table_privilege('m5_host_executor','m5r_delivery_intents','SELECT')
                  OR has_schema_privilege('m5_host_executor','public','CREATE')"
        )
        .fetch_one(&s.pool)
        .await
        .unwrap());
        let (mode_epoch,epoch):(i64,i64)=sqlx::query_as(
           "SELECT mode_epoch,authority_epoch+1 FROM m5r_environment WHERE sealed AND mode='modern'"
        ).fetch_one(&s.pool).await.unwrap();
        let mut record = json!({
            "plan_id":plan,"domain_id":domain,"root_id":root,"kind":"repair","generation":1,
            "source_id":source,"source_revision":1,"grant_id":grant,"approval_id":Uuid::new_v4(),
            "environment":environment,"repair_id":h.id,"repair_visit":h.visit,"repair_state":h.state,
            "repair_version":h.version,"workflow_id":w.id,"workflow_visit":w.visit,"workflow_state":w.state,
            "workflow_version":w.version,"submission_digest":w.digest,
            "expires_at":chrono::Utc::now().timestamp()+600,
        });
        let binding = jcs_canonicalize::sha256_jcs_hex(&record).unwrap();
        let host = Host::new();
        host.configure();
        record["members"] = json!(host.members(domain, s.f.owner, &binding, mode_epoch, epoch));
        record["revoked"] = json!(false);
        host.set_plan_digest(&jcs_canonicalize::sha256_jcs_hex(&host.targets()).unwrap());
        sqlx::query("INSERT INTO m5r_delivery_plans SELECT * FROM jsonb_populate_record(NULL::m5r_delivery_plans,$1)")
            .bind(record).execute(&s.pool).await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT authority_epoch FROM m5r_environment")
                .fetch_one(&s.pool)
                .await
                .unwrap(),
            epoch
        );
        let closure = json!({
            "protocol":"M5RepairV1","operation":"closure","domain_id":domain,"source_id":source,
            "request_id":Uuid::new_v4(),"kind":"repair","target_version":h.version,
            "expected_generation":1,"expected_revision":0,"expected_mode_epoch":mode_epoch,
            "idempotency_key":Uuid::new_v4(),"plan_id":plan,"workflow_id":w.id,"state_version":w.state
        });
        Self {
            s,
            host,
            closure,
            plan,
        }
    }

    pub async fn send(&self, body: Value, expected: u16) -> Value {
        let token = self
            .s
            .http
            .token(self.s.f.owner, "workflow.execute workflow.read");
        let path = "/internal/v1/m5/repair";
        let builder = if body["operation"] == "closure" {
            self.s.http.request("POST", path, &token)
        } else {
            self.s.http.replica_request("POST", path, &token)
        };
        let reply = builder.json(&body).send().await.unwrap();
        let status = reply.status().as_u16();
        let value = reply.json::<Value>().await.unwrap();
        assert_eq!(status, expected, "{}: {value}", body["operation"]);
        assert_eq!(value["request_id"], body["request_id"]);
        value
    }

    pub async fn call(&self, operation: &str, expected: u16) -> Value {
        let mut body = json!({"protocol":"M5RepairV1","operation":operation,
            "domain_id":self.s.f.domain,"source_id":self.closure["source_id"]});
        match operation {
            "closure" => body = self.closure.clone(),
            "reconcile" => body["ticket"] = json!(self.plan),
            "result" => body["idempotency_key"] = self.closure["idempotency_key"].clone(),
            _ => panic!("unknown operation"),
        }
        body["request_id"] = json!(Uuid::new_v4());
        self.send(body, expected).await
    }

    pub async fn pending(&self) -> bool {
        sqlx::query_scalar("SELECT EXISTS(SELECT FROM m5r_delivery_pending WHERE plan_id=$1)")
            .bind(self.plan)
            .fetch_one(&self.s.pool)
            .await
            .unwrap()
    }

    pub async fn recorded(&self, slot: &str) -> bool {
        sqlx::query_scalar("SELECT EXISTS(SELECT FROM m5r_delivery_intents WHERE plan_id=$1 AND slot=$2
             AND phase='CONFIRMED' AND oid IS NOT NULL AND proof IS NOT NULL AND claim IS NOT NULL)")
            .bind(self.plan).bind(slot).fetch_one(&self.s.pool).await.unwrap()
    }

    pub async fn receipt(&self) -> Option<Value> {
        let row: Option<(Value, String)> = sqlx::query_as(
            "SELECT receipt,digest::text FROM m5r_delivery_receipts WHERE plan_id=$1",
        )
        .bind(self.plan)
        .fetch_optional(&self.s.pool)
        .await
        .unwrap();
        row.map(|(receipt, digest)| {
            assert_eq!(digest, jcs_canonicalize::sha256_jcs_hex(&receipt).unwrap());
            assert_eq!(receipt["plan_id"], json!(self.plan));
            assert_eq!(receipt["workflow_id"], self.closure["workflow_id"]);
            assert_eq!(receipt["state_version"], self.closure["state_version"]);
            assert_eq!(receipt["prs"].as_array().unwrap().len(), 2);
            receipt
        })
    }
}
