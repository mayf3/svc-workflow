//! Contract tests use the existing service fixtures, TCP, migrated PostgreSQL,
//! and independent reads. No actual candidate templates or external identities.
use super::{
    build_app, common, create_workflow_instance, make_create_command, smv3_graph_with_schemas,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use svc_workflow::application::definition::{
    return_schema::{assess, Classification},
    DefinitionRepository,
};
use svc_workflow::domain::definition::{
    digest::compute_digest, error::DefinitionError, model::SemanticModelVersion,
};
use svc_workflow::domain::enums::TransitionEffect;
use svc_workflow::store::postgres::{
    admission_gate::AdmissionGate, definition_repository::PgDefinitionRepository,
};
use uuid::Uuid;

mod publication;

fn key() -> String {
    Uuid::new_v4().to_string()
}

fn original() -> Value {
    json!({"type":"object","required":["reason"],"additionalProperties":false,
           "properties":{"reason":{"type":"string","minLength":1,"maxLength":320}}})
}

fn repaired(related: bool) -> Value {
    let mut schema = original();
    schema["properties"]["reasonCode"] = json!({"type":"string","minLength":1});
    schema["properties"]["rootCauseNodeVisitId"] = json!({"type":"string","format":"uuid"});
    schema["required"] = json!(["reason", "reasonCode", "rootCauseNodeVisitId"]);
    if related {
        schema["properties"]["relatedSubmissionIds"] =
            json!({"type":"array","items":{"type":"string","format":"uuid"}});
    }
    schema
}

fn submission(visit: Uuid) -> Value {
    json!({"rootCauseNodeVisitId":visit,"reason":"revise","reasonCode":"MISSING"})
}

struct Service {
    pool: PgPool,
    client: reqwest::Client,
    origin: String,
    owner: Uuid,
    domain: Uuid,
    token: String,
    other: String,
    server: tokio::task::JoinHandle<()>,
    _issuer: common::MockJwksServer,
}

impl Drop for Service {
    fn drop(&mut self) {
        self.server.abort();
    }
}

struct Draft {
    id: Uuid,
    base: String,
}

impl Service {
    async fn start() -> Self {
        let pool = common::create_pool().await;
        let (owner, domain) = common::seed_principal_domain_with_owner(&pool).await;
        sqlx::query(
            "INSERT INTO domain_role_bindings(binding_id,domain_id,principal_id,role_key,enabled)
            VALUES ($1,$2,$3,'DOMAIN_MEMBER',TRUE)",
        )
        .bind(Uuid::new_v4())
        .bind(domain)
        .bind(owner)
        .execute(&pool)
        .await
        .unwrap();
        let outsider = common::seed_second_principal(&pool).await;
        let issuer = common::MockJwksServer::start().await;
        let token = |uid| {
            common::v1_token(
                uid,
                "workflow.execute workflow.read",
                "test-client",
                600,
                &issuer.key_pair,
            )
        };
        let app = build_app(pool.clone(), &issuer.url);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}/internal/v1", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            pool,
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            origin,
            owner,
            domain,
            token: token(owner),
            other: token(outsider),
            server,
            _issuer: issuer,
        }
    }

    async fn send(
        &self,
        method: &str,
        path: &str,
        token: &str,
        idem: &str,
        body: Value,
    ) -> (u16, Value) {
        let mut req = self
            .client
            .request(method.parse().unwrap(), format!("{}{path}", self.origin))
            .bearer_auth(token)
            .header("idempotency-key", idem);
        if method != "GET" {
            req = req.json(&body);
        }
        let response = req.send().await.unwrap();
        (response.status().as_u16(), response.json().await.unwrap())
    }

    async fn ok(&self, method: &str, path: &str, body: Value) -> Value {
        let (status, value) = self.send(method, path, &self.token, &key(), body).await;
        assert_eq!(status, 200, "{method} {path} {value}");
        value
    }

    async fn draft(&self) -> Draft {
        self.draft_for(3).await
    }

    async fn draft_for(&self, model: i16) -> Draft {
        let root = format!("/domains/{}/definitions", self.domain);
        let def = self
            .ok(
                "POST",
                &root,
                json!({"definitionKey":key(),"displayName":"Return checks"}),
            )
            .await;
        let base = format!("{root}/{}", def["workflowDefinitionId"].as_str().unwrap());
        let version = self
            .ok(
                "POST",
                &format!("{base}/versions"),
                json!({"semanticModelVersion":model}),
            )
            .await;
        Draft {
            id: version["definitionVersionId"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap(),
            base,
        }
    }

    async fn replace(&self, draft: &Draft, name: &str, schema: Value) {
        let mut graph = smv3_graph_with_schemas(draft.id);
        graph["transitions"][2]["transition_key"] = json!(name);
        graph["transitions"][2]["submission_schema"] = schema;
        graph["transitions"].as_array_mut().unwrap().push(json!({
            "transition_key":"stop","display_name":"Stop","source_node_key":"step_1",
            "target_node_key":"done","transition_effect":"TERMINATE","submission_schema":original()
        }));
        self.ok("PUT", &format!("{}/draft", draft.base), graph)
            .await;
    }

    async fn publish(&self, draft: &Draft, idem: &str, revision: Option<&str>) -> (u16, Value) {
        self.send(
            "POST",
            &format!("{}/publish", draft.base),
            &self.token,
            idem,
            json!({"versionId":draft.id,"expectedRevision":revision}),
        )
        .await
    }

    fn repository(&self) -> PgDefinitionRepository {
        PgDefinitionRepository::new(self.pool.clone())
    }

    async fn digest(&self, id: Uuid) -> String {
        let repo = self.repository();
        let version = repo.get_version(id).await.unwrap();
        let def = repo
            .get_definition(version.workflow_definition_id.into_uuid())
            .await
            .unwrap();
        let (nodes, edges) = repo.get_complete_graph(id).await.unwrap();
        let nk = nodes
            .iter()
            .map(|n| (n.node_id, n.node_key.clone()))
            .collect();
        let ek = edges
            .iter()
            .map(|e| (e.transition_id, e.transition_key.clone()))
            .collect();
        compute_digest(
            &def.definition_key,
            version.version_number,
            version.json_schema_dialect.as_deref(),
            version.validator_version.as_deref(),
            version.context_schema.as_ref(),
            &nodes,
            &edges,
            &nk,
            &ek,
        )
        .unwrap()
    }

    async fn snapshot(&self, id: Uuid) -> Value {
        sqlx::query_scalar("SELECT jsonb_build_object('version',to_jsonb(v),
          'edges',(SELECT jsonb_agg(to_jsonb(t) ORDER BY transition_id)
                   FROM workflow_transition_definitions t WHERE t.definition_version_id=v.definition_version_id),
          'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY node_id)
                   FROM workflow_node_definitions n WHERE n.definition_version_id=v.definition_version_id),
          'approvals',(SELECT count(*) FROM workflow_owner_policy_approvals WHERE source_definition_version_id=v.definition_version_id),
          'instances',(SELECT count(*) FROM workflow_instances WHERE definition_version_id=v.definition_version_id))
          FROM workflow_definition_versions v WHERE v.definition_version_id=$1")
            .bind(id).fetch_one(&self.pool).await.unwrap()
    }
}

fn assert_blocked(response: &(u16, Value)) {
    assert_eq!(response.0, 422, "{}", response.1);
    let error = &response.1["error"];
    assert_eq!(error["code"], "graph_validation_failed");
    assert_eq!(
        error["details"],
        json!({"truncated":false,"errors":[
            {"code":"INVALID_SUBMISSION_SCHEMA","message":"Fix the transition submission schema using supported local references."}
        ]})
    );
    assert_eq!(error["message"], "graph validation failed (rule: INVALID SUBMISSION SCHEMA): Fix the transition submission schema using supported local references.");
}

mod execution;

mod offline;
