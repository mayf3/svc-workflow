//! Authenticated admission, exact application bytes, and the original Axum
//! command/query path. This layer does not implement business effects.
use super::facts::{obj, raw, Writer};
use super::ipc::{Call, Reply};
use super::*;
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use tower::ServiceExt;

const CREATE: &str = "POST /internal/v1/workflow-instances";
const DISPATCH: [&str; 2] = [
    "GET /internal/v1/dispatch-intents?limit=100",
    "GET /internal/v1/dispatch-intents/ready?limit=100",
];
pub(super) fn safe(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.iter().all(|(k, v)| {
            let name = k.to_ascii_lowercase();
            ![
                "admissionobservation",
                "prerequisitereadiness",
                "authorization",
                "jwt",
                "accesstoken",
                "password",
                "secret",
                "privatekey",
                "client_secret",
                "access_token",
                "decisionproof",
                "cookie",
                "bearer",
                "x-wti-handoff",
            ]
            .contains(&name.as_str())
                && safe(v)
        }),
        Value::Array(a) => a.iter().all(safe),
        Value::String(s) => !s.contains("Bearer ") && !s.contains("PRIVATE KEY-----"),
        _ => true,
    }
}
fn valid_key(k: &Value) -> Result<()> {
    ensure!(
        k.as_array().context("key")?.len() == 5
            && k[0] == "core"
            && number(&k[2])? > 0
            && number(&k[3])? > 0
    );
    text(&k[1])?;
    number(&k[4])?;
    Ok(())
}
impl Service {
    pub(super) async fn business(&self, call: &Call) -> Result<Reply> {
        let route = call.route();
        let dispatch = DISPATCH.contains(&route.as_str());
        let create = route == CREATE;
        let packet = canonical(&un64(call.header("x-wti-handoff")?)?)?;
        let b = self.cfg.core_keys["HANDOFF"].verify("HANDOFF", &packet)?;
        fields(b,"wireProfile schemaVersion tenantId environmentId rootSet parentEventIds senderKey launchId operationId invocationId attemptOrdinal producerEpoch retryOf sender recipient routeId actorPrincipalId inputDigest issuedAt expiresAt")?;
        ensure!(
            b["schemaVersion"] == "1"
                && b["tenantId"] == self.cfg.tenant_id
                && b["environmentId"] == self.cfg.environment_id
                && b["sender"] == "core"
                && b["recipient"] == "svc"
                && b["routeId"] == route
        );
        valid_key(&b["senderKey"])?;
        ensure!(b["producerEpoch"] == b["senderKey"][2] && b["producerEpoch"] == "1");
        let launch = uuid(text(&b["launchId"])?)?;
        let invocation = uuid(text(&b["invocationId"])?)?;
        ensure!(invocation != launch);
        text(&b["operationId"])?;
        match number(&b["attemptOrdinal"])? {
            0 => bail!("attempt"),
            1 => ensure!(b["retryOf"].is_null()),
            _ => {
                uuid(text(&b["retryOf"])?)?;
            }
        }
        let mut tx = self.db.append.begin().await?;
        let known:Option<Uuid>=sqlx::query_scalar("SELECT instance FROM wti.policy WHERE NOT closed AND NOT stopped AND valid_until>extract(epoch from clock_timestamp())*1000 FOR UPDATE")
   .fetch_one(&mut *tx).await?;
        let transition = known.is_some_and(|i| {
            route == format!("POST /internal/v1/workflow-instances/{i}/transitions")
        });
        let detail =
            known.is_some_and(|i| route == format!("GET /internal/v1/workflow-instances/{i}"));
        let owner = known.is_some_and(|i| {
            route == format!("GET /internal/v1/workflow-instances/{i}/owner-obligation")
        });
        ensure!(create || dispatch || transition || detail || owner);
        let roots = &b["rootSet"];
        if !create || roots != &json!([]) {
            ensure!(*roots == json!([self.root(known.context("root")?)]))
        }
        for node in b["parentEventIds"].as_array().context("parents")? {
            ensure!(
                node.as_array().context("node")?.len() == 2
                    && node[0] == roots[0]
                    && !node[0].is_null()
            );
            valid_key(&node[1])?;
        }
        let actor = uuid(text(&b["actorPrincipalId"])?)?;
        let role = if create {
            "creator"
        } else if dispatch {
            "scheduler"
        } else {
            self.cfg
                .assignees()
                .iter()
                .copied()
                .find(|name| self.cfg.clients[*name].principal_id == actor)
                .context("actor")?
        };
        let client = self.cfg.clients.get(role).context("actor")?;
        ensure!(actor == client.principal_id);
        let token_until = authenticate(
            &self.jwks,
            call.token()?,
            client,
            if call.method == "POST" {
                "workflow.execute"
            } else {
                "workflow.read"
            },
        )
        .await?;
        let input_hash = bytes(&call.body);
        let handoff_hash = hash(&packet)?;
        let sender = hash(&b["senderKey"])?;
        let binding = hash(&json!([
            handoff_hash,
            input_hash,
            actor,
            client.client_id,
            route,
            call.headers.get("idempotency-key"),
            call.headers.get("content-type")
        ]))?;
        if self.cfg.serial() && create {
            match self
                .authorize_create(&mut tx, call, &packet, &binding, token_until)
                .await
            {
                Ok(false) => {}
                Ok(true) => {
                    audit(&mut tx, launch, actor, "ingress", "RECEIVED_REPLAY").await?;
                    tx.commit().await?;
                    return Ok(Reply {
                        code: 202,
                        body: br#"{"status":"RECEIVED"}"#.to_vec(),
                    });
                }
                Err(e) if e.to_string() == "CONFLICT" => {
                    audit(&mut tx, launch, actor, "ingress", "CONFLICT_QUARANTINE").await?;
                    tx.commit().await?;
                    return Ok(Reply::error(409, "CONFLICT"));
                }
                Err(e) => return Err(e),
            }
        }
        let inserted=sqlx::query("INSERT INTO wti.entry(launch,invocation,actor,route,handoff_hash,sender_hash,binding_hash,input_hash,ordinal)
   SELECT $1,$2,$3,$4,$5,$6,$7,$8,coalesce(max(ordinal),0)+1 FROM wti.entry ON CONFLICT DO NOTHING")
   .bind(launch).bind(invocation).bind(actor).bind(&route).bind(&handoff_hash).bind(sender).bind(&binding).bind(&input_hash).execute(&mut *tx).await?.rows_affected();
        if inserted != 1 {
            let same: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM wti.entry WHERE launch=$1 AND binding_hash=$2)",
            )
            .bind(launch)
            .bind(&binding)
            .fetch_one(&mut *tx)
            .await?;
            let decision = if same {
                "RECEIVED_REPLAY"
            } else {
                "CONFLICT_QUARANTINE"
            };
            audit(&mut tx, launch, actor, "ingress", decision).await?;
            tx.commit().await?;
            return Ok(if same {
                Reply {
                    code: 202,
                    body: br#"{"status":"RECEIVED"}"#.to_vec(),
                }
            } else {
                Reply::error(409, "CONFLICT")
            });
        }
        let unresolved:i64=sqlx::query_scalar("SELECT count(*) FROM wti.entry e LEFT JOIN wti.outcome o USING(launch) WHERE o.launch IS NULL").fetch_one(&mut *tx).await?;
        ensure!(unresolved == 1);
        audit(&mut tx, launch, actor, "ingress", "RECEIVED").await?;
        tx.commit().await?;

        // No business bytes or decoded document before the independent slot commit.
        if b["inputDigest"] != input_hash
            || !classify::input(
                &call.body,
                call.method == "GET",
                create,
                self.db.domain,
                self.db.version,
                &self.db.transitions,
            )
        {
            return self.gap(launch, actor, "UNCLASSIFIED").await;
        }
        let request = self.vault.lock(
            &format!("entry:{launch}"),
            &encode(&json!({"packet":packet,"body":b64(&call.body)}))?,
        )?;
        sqlx::query("INSERT INTO wti.payload(launch,encrypted) VALUES($1,$2)")
            .bind(launch)
            .bind(request)
            .execute(&self.db.append)
            .await?;
        let mut req = Request::builder()
            .method(call.method.as_str())
            .uri(&call.target)
            .header("authorization", call.header("authorization")?);
        if let Some(value) = call.headers.get("content-type") {
            req = req.header("content-type", value);
        }
        if let Some(value) = call.headers.get("idempotency-key") {
            req = req.header("idempotency-key", value);
        }
        let injected = transition
            && role == "assignee"
            && self.cfg.transport_case == retry::TransportCase::FirstTransition
            && self.reject_initial(call, b, launch).await?;
        let (code, body) = if injected {
            (401, retry::RESPONSE.to_vec())
        } else {
            let response = self
                .app
                .clone()
                .oneshot(req.body(Body::from(call.body.clone()))?)
                .await?;
            let code = response.status().as_u16();
            let body = to_bytes(response.into_body(), 4 * 1024 * 1024)
                .await?
                .to_vec();
            (code, body)
        };
        let Ok(payload) = classify::response(&body, code, create, transition, dispatch, detail)
        else {
            return self.gap(launch, actor, "UNCLASSIFIED").await;
        };
        if injected {
            eprintln!("wti isolated test response {code}");
        } else if code >= 400 {
            eprintln!("wti native status {code}");
        }

        let mut tx = self.db.append.begin().await?;
        let instance: Option<Uuid> = sqlx::query_scalar(
            "SELECT instance FROM wti.policy WHERE NOT closed AND NOT stopped FOR UPDATE",
        )
        .fetch_one(&mut *tx)
        .await?;
        let Some(instance) = instance else {
            audit(&mut tx, launch, actor, "outcome", "UNRESOLVED").await?;
            tx.commit().await?;
            return Ok(Reply { code, body });
        };
        let event:Option<Value>=sqlx::query_scalar("SELECT to_jsonb(e) FROM workflow_events e JOIN wti.delta d ON d.native_table='workflow_events' AND d.native_key=e.event_id WHERE d.launch=$1")
    .bind(launch).fetch_optional(&mut *tx).await?;
        let receipt: Option<Value> = if let Some(key) = call.headers.get("idempotency-key") {
            sqlx::query_scalar("SELECT to_jsonb(r)-'idempotency_key' FROM workflow_command_receipts r WHERE principal_id=$1 AND idempotency_key=$2 AND receipt_status='COMPLETED'")
      .bind(actor).bind(key).fetch_optional(&mut *tx).await?
        } else {
            None
        };
        let mut w = Writer::new(self, &mut tx, instance).await?;
        let ingress = w
            .add(
                &mut tx,
                "SVC_INGRESS",
                "RECEIVED",
                launch,
                json!({"entryId":launch,"routeId":route,"actorPrincipalId":actor}),
                &[],
                vec![raw("REQUEST", &call.body, self.expiry)],
                Some(&packet),
            )
            .await?;
        let success = (200..300).contains(&code);
        let outcome = if code >= 500 {
            "UNKNOWN"
        } else if code == 409 {
            "CONFLICT"
        } else if !success {
            "REJECTED"
        } else if event.is_some()
            || dispatch && payload["items"].as_array().is_some_and(|a| !a.is_empty())
        {
            "APPLIED"
        } else if call.method == "POST" && receipt.is_some() {
            "REPLAYED"
        } else {
            "NOOP"
        };
        let mut native = json!({"entryId":launch,"outcome":outcome});
        let mut objects = vec![];
        let mut parents = vec![ingress];
        let mut resp = json!({"entryId":launch,"statusCode":code.to_string()});
        if dispatch && success {
            let items = payload["items"].as_array().context("dispatch")?;
            ensure!(items.len() <= 1);
            if let Some(item) = items.first() {
                ensure!(item["workflowInstanceId"] == instance.to_string());
                let a = text(&item["dispatchIntentId"])?;
                parents.push(w.key("SVC_ACTIVATION", "OPENED", a)?);
                native["nodeVisitId"] = item["nodeVisitId"].clone();
                native["assigneePrincipalId"] = item["ownerPrincipalId"].clone();
                native["activationId"] = json!(a);
            }
        } else if let Some(receipt) = receipt {
            let command = uuid(text(&receipt["command_id"])?)?;
            native["commandId"] = json!(command);
            native["commandType"] = receipt["command_type"].clone();
            resp["commandId"] = json!(command);
            if let Some(version) = payload["workflowStateVersion"].as_i64() {
                native["workflowStateVersion"] = json!(version.to_string());
            }
            if let Some(e) = &event {
                ensure!(
                    e["command_id"] == receipt["command_id"]
                        && e["workflow_instance_id"] == instance.to_string()
                        && e["actor_principal_id"] == actor.to_string()
                );
            }
            if outcome == "REPLAYED" {
                let original:Uuid=sqlx::query_scalar("SELECT launch FROM wti.delta WHERE native_table='workflow_command_receipts' AND native_key=$1 AND operation='INSERT'").bind(command).fetch_one(&mut *tx).await?;
                parents.push(w.key("SVC_DECISION", "RESULT", &original.to_string())?);
            }
            if outcome != "CONFLICT" {
                objects.push(obj("RECEIPT", &receipt, self.expiry)?);
            }
        } else {
            ensure!(event.is_none());
        }
        let result = w
            .add(
                &mut tx,
                if dispatch {
                    "SVC_DISPATCH_READ"
                } else {
                    "SVC_DECISION"
                },
                "RESULT",
                launch,
                native,
                &parents,
                objects,
                None,
            )
            .await?;
        let mut response_causes = vec![result.clone()];
        if let Some(event) = event {
            w.applied(&mut tx, launch, &result, &event).await?;
            response_causes.push(w.key("SVC_EVENT", "COMMITTED", text(&event["event_id"])?)?);
        }
        w.add(
            &mut tx,
            "SVC_RESPONSE",
            "GENERATED",
            launch,
            resp,
            &response_causes,
            vec![raw("RESPONSE", &body, self.expiry)],
            None,
        )
        .await?;
        sqlx::query(
            "INSERT INTO wti.outcome(launch,code,decision,response_hash) VALUES($1,$2,$3,$4)",
        )
        .bind(launch)
        .bind(i32::from(code))
        .bind(outcome)
        .bind(bytes(&body))
        .execute(&mut *tx)
        .await?;
        audit(&mut tx, launch, actor, "outcome", outcome).await?;
        tx.commit().await?;
        Ok(Reply { code, body })
    }
    async fn gap(&self, launch: Uuid, actor: Uuid, reason: &str) -> Result<Reply> {
        let mut tx = self.db.append.begin().await?;
        audit(&mut tx, launch, actor, "gap", reason).await?;
        tx.commit().await?;
        Ok(Reply::error(503, "UNAVAILABLE"))
    }
}
async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    launch: Uuid,
    actor: Uuid,
    action: &str,
    decision: &str,
) -> Result<()> {
    sqlx::query("INSERT INTO wti.access(id,principal,action,decision,request) VALUES(gen_random_uuid(),$1,$2,$3,$4)").bind(actor).bind(action).bind(decision).bind(launch).execute(&mut **tx).await?;
    Ok(())
}
