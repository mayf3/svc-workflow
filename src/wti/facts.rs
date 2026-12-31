//! Append immutable, encrypted transport records while the operation still
//! owns the admission slot. The PG witness is independent of this projection.
use super::*;
type Tx<'a> = Transaction<'a, Postgres>;
pub(super) fn raw(stage: &str, data: &[u8], expiry: i64) -> Value {
    let mut chunks = vec![];
    for (i, chunk) in data.chunks(256 * 1024).enumerate() {
        chunks.push(json!({"offset":(i*256*1024).to_string(),"byteLength":chunk.len().to_string(),"sha256":bytes(chunk),"data":b64(chunk)}));
    }
    json!({"objectId":id(),"sourceVersion":"1","stage":stage,"mediaType":"application/json","encoding":"base64url","byteLength":data.len().to_string(),
 "sha256":bytes(data),"chunkMap":chunks,"classification":"CONTROLLED","expiresAt":expiry.to_string()})
}
pub(super) fn obj(stage: &str, v: &Value, expiry: i64) -> Result<Value> {
    Ok(raw(stage, &serde_json::to_vec(v)?, expiry))
}
fn copy(v: &mut Value, name: &str, row: &Value, k: &str) {
    if !row[k].is_null() {
        v[name] = row[k].clone();
    }
}
pub(super) struct Writer<'a> {
    svc: &'a Service,
    root: Value,
    edges: BTreeMap<String, u64>,
    pub keys: BTreeMap<(String, String, String), Value>,
}
impl<'a> Writer<'a> {
    pub async fn new(svc: &'a Service, tx: &mut Tx<'_>, instance: Uuid) -> Result<Self> {
        let mut w = Self {
            svc,
            root: svc.root(instance),
            edges: Default::default(),
            keys: Default::default(),
        };
        let values: Vec<(String, i64, Vec<u8>)> =
            sqlx::query_as("SELECT stream,seq,content FROM wti.member ORDER BY stream,seq")
                .fetch_all(&mut **tx)
                .await?;
        for (s, n, c) in values {
            let v: Value = serde_json::from_slice(&svc.vault.unlock(&format!("{s}:{n}"), c)?)?;
            w.keys.insert(
                (
                    text(&v["kind"])?.into(),
                    text(&v["stage"])?.into(),
                    text(&v["native"]["recordId"])?.into(),
                ),
                v["eventKey"].clone(),
            );
            for edge in v["parents"].as_array().context("edges")? {
                *w.edges
                    .entry(hash(&json!([edge[1], edge[4]]))?)
                    .or_default() += 1;
            }
        }
        Ok(w)
    }
    pub fn key(&self, kind: &str, stage: &str, record: &str) -> Result<Value> {
        self.keys
            .get(&(kind.into(), stage.into(), record.into()))
            .cloned()
            .context("unresolved cause")
    }
    pub async fn add(
        &mut self,
        tx: &mut Tx<'_>,
        kind: &str,
        stage: &str,
        record: Uuid,
        mut native: Value,
        causes: &[Value],
        objects: Vec<Value>,
        packet: Option<&Value>,
    ) -> Result<Value> {
        let family = database::PRODUCERS
            .iter()
            .find(|(_, kinds)| kinds.contains(&kind))
            .context("unknown fact")?
            .0;
        let stream = self.svc.db.stream(family);
        let seq:i64=sqlx::query_scalar("UPDATE wti.head SET n=n+1 WHERE stream=$1 AND EXISTS(SELECT FROM wti.policy WHERE NOT fenced AND NOT stopped) RETURNING n")
    .bind(&stream).fetch_one(&mut **tx).await?;
        let key = json!(["svc", stream, "1", seq.to_string(), "0"]);
        let mut parents = vec![];
        if let Some(signed) = packet {
            let b = &signed["body"];
            parents.push(json!([
                self.root,
                b["senderKey"],
                self.root,
                key,
                "HANDOFF",
                b["launchId"],
                b["invocationId"],
                "0"
            ]));
        }
        for cause in causes {
            let seq = self
                .edges
                .entry(hash(&json!([cause, "CAUSE"]))?)
                .or_default();
            parents.push(json!([
                self.root,
                cause,
                self.root,
                key,
                "CAUSE",
                null,
                null,
                seq.to_string()
            ]));
            *seq += 1;
        }
        native["recordId"] = json!(record);
        native["recordVersion"] = json!("1");
        let v = json!({"eventKey":key,"root":self.root,"kind":kind,"stage":stage,"native":native,"parents":parents,"handoff":packet,"objects":objects});
        let data = encode(&v)?;
        let c = self.svc.vault.lock(&format!("{stream}:{seq}"), &data)?;
        sqlx::query("INSERT INTO wti.member(stream,seq,kind,stage,record,content,digest) VALUES($1,$2,$3,$4,$5,$6,$7)")
   .bind(&stream).bind(seq).bind(kind).bind(stage).bind(record).bind(c).bind(bytes(&data)).execute(&mut **tx).await?;
        self.keys
            .insert((kind.into(), stage.into(), record.to_string()), key.clone());
        Ok(key)
    }
    pub async fn applied(
        &mut self,
        tx: &mut Tx<'_>,
        launch: Uuid,
        decision: &Value,
        event: &Value,
    ) -> Result<()> {
        let expiry = self.svc.expiry;
        let event_id = uuid(text(&event["event_id"])?)?;
        let instance = uuid(text(&event["workflow_instance_id"])?)?;
        let context = uuid(text(&event["context_revision_id"])?)?;
        let ver = self.svc.db.version;
        let mut native = json!({"commandId":event["command_id"],"eventId":event_id,"eventSequence":event["event_sequence"].to_string(),
   "eventType":event["event_type"],"definitionVersionId":ver,"workflowStateVersion":event["new_workflow_state_version"].to_string(),
   "contextRevisionId":context});
        copy(&mut native, "nodeVisitId", event, "target_node_visit_id");
        copy(&mut native, "submissionId", event, "submission_id");
        let instance_row: Value = sqlx::query_scalar(
            "SELECT to_jsonb(i) FROM workflow_instances i WHERE workflow_instance_id=$1",
        )
        .bind(instance)
        .fetch_one(&mut **tx)
        .await?;
        ensure!(instance_row["workflow_state_version"] == event["new_workflow_state_version"]);
        let graph:Value=sqlx::query_scalar("SELECT jsonb_build_object('version',to_jsonb(v),'nodes',(SELECT jsonb_agg(n ORDER BY order_index) FROM workflow_node_definitions n WHERE definition_version_id=$1),
    'transitions',(SELECT jsonb_agg(t ORDER BY transition_key) FROM workflow_transition_definitions t WHERE definition_version_id=$1))
    FROM workflow_definition_versions v WHERE definition_version_id=$1").bind(ver).fetch_one(&mut **tx).await?;
        let ctx:Value=sqlx::query_scalar("SELECT to_jsonb(c) FROM workflow_context_revisions c WHERE context_revision_id=$1 AND workflow_instance_id=$2")
      .bind(context).bind(instance).fetch_one(&mut **tx).await?;
        let mut objects = vec![
            obj("EVENT", event, expiry)?,
            obj("INSTANCE", &instance_row, expiry)?,
            obj("DEFINITION", &graph, expiry)?,
            obj("CONTEXT", &ctx, expiry)?,
        ];
        if event["event_type"] == "INSTANCE_CREATED" {
            ensure!(event["event_sequence"] == 1);
            let row: Value = sqlx::query_scalar(
                "SELECT to_jsonb(c) FROM workflow_custody_credit c WHERE workflow_instance_id=$1",
            )
            .bind(instance)
            .fetch_one(&mut **tx)
            .await?;
            objects.push(obj("CUSTODY_BIRTH", &row, expiry)?);
        }
        let e = self
            .add(
                tx,
                "SVC_EVENT",
                "COMMITTED",
                event_id,
                native,
                std::slice::from_ref(decision),
                objects,
                None,
            )
            .await?;
        if let Some(s) = event["submission_id"].as_str() {
            let sid = uuid(s)?;
            let row:Value=sqlx::query_scalar("SELECT to_jsonb(s) FROM workflow_submissions s WHERE submission_id=$1 AND workflow_instance_id=$2").bind(sid).bind(instance).fetch_one(&mut **tx).await?;
            ensure!(row["source_node_visit_id"] == event["source_node_visit_id"]);
            let native = json!({"submissionId":sid,"nodeVisitId":row["source_node_visit_id"],"eventId":event_id,"commandId":event["command_id"],"contextRevisionId":row["context_revision_id"]});
            self.add(
                tx,
                "SVC_SUBMISSION",
                "COMMITTED",
                sid,
                native,
                std::slice::from_ref(&e),
                vec![obj("SUBMISSION", &row, expiry)?],
                None,
            )
            .await?;
        }
        for (column, stage) in [
            ("source_node_visit_id", "CLOSED"),
            ("target_node_visit_id", "OPENED"),
        ] {
            let Some(id) = event[column].as_str() else {
                continue;
            };
            let visit = uuid(id)?;
            let row:Value=sqlx::query_scalar("SELECT to_jsonb(v) FROM workflow_node_visits v WHERE node_visit_id=$1 AND workflow_instance_id=$2")
      .bind(visit).bind(instance).fetch_one(&mut **tx).await?;
            let mut native = json!({"nodeVisitId":visit,"definitionVersionId":ver,"contextRevisionId":context,"eventId":event_id});
            copy(
                &mut native,
                "assigneePrincipalId",
                &row,
                "assignee_principal_id",
            );
            let mut parents = vec![e.clone()];
            if stage == "CLOSED" {
                parents.push(self.key("SVC_VISIT", "OPENED", id)?)
            }
            let v = self
                .add(
                    tx,
                    "SVC_VISIT",
                    stage,
                    visit,
                    native,
                    &parents,
                    vec![obj("VISIT", &row, expiry)?],
                    None,
                )
                .await?;
            let activation:Option<Value>=sqlx::query_scalar("SELECT to_jsonb(a) FROM workflow_activations a WHERE node_visit_id=$1 AND workflow_instance_id=$2")
     .bind(visit).bind(instance).fetch_optional(&mut **tx).await?;
            if let Some(mut a) = activation {
                let aid = uuid(text(&a["activation_id"])?)?;
                let native = json!({"activationId":aid,"nodeVisitId":visit,"assigneePrincipalId":a["owner_principal_id"],"eventId":event_id});
                let mut parents = vec![v];
                if stage == "CLOSED" {
                    let closure:Value=sqlx::query_scalar("SELECT to_jsonb(c) FROM workflow_activation_closures c WHERE activation_id=$1").bind(aid).fetch_one(&mut **tx).await?;
                    ensure!(closure["command_id"] == event["command_id"]);
                    a["closure"] = closure;
                    parents.push(self.key("SVC_ACTIVATION", "OPENED", &aid.to_string())?);
                }
                self.add(
                    tx,
                    "SVC_ACTIVATION",
                    stage,
                    aid,
                    native,
                    &parents,
                    vec![obj("ACTIVATION", &a, expiry)?],
                    None,
                )
                .await?;
            }
        }
        let out:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(o) FROM workflow_outbox o JOIN wti.delta d ON d.native_key=o.outbox_id WHERE d.launch=$1 AND d.native_table='workflow_outbox' AND d.operation='INSERT' ORDER BY d.n")
   .bind(launch).fetch_all(&mut **tx).await?;
        if event["event_sequence"] == 1 {
            let binding: Value = sqlx::query_scalar(
                "SELECT to_jsonb(b) FROM workflow_forum_bindings b WHERE workflow_instance_id=$1",
            )
            .bind(instance)
            .fetch_one(&mut **tx)
            .await?;
            self.add(tx,"SVC_OUTBOX","QUEUED",instance,json!({"outboxKind":"FORUM_BINDING","eventId":event_id,"commandId":event["command_id"]}),std::slice::from_ref(&e),vec![obj("OUTBOX",&binding,expiry)?],None).await?;
        }
        for row in out {
            let mut n = json!({"outboxId":row["outbox_id"],"outboxKind":row["outbox_kind"],"eventId":event_id,"commandId":event["command_id"]});
            let mut parents = vec![e.clone()];
            let p = &row["payload"];
            if let Some(act) = p["dispatchIntentId"].as_str() {
                parents.push(self.key("SVC_ACTIVATION", "OPENED", act)?);
                n["activationId"] = json!(act);
                n["nodeVisitId"] = p["nodeVisitId"].clone();
            }
            self.add(
                tx,
                "SVC_OUTBOX",
                "QUEUED",
                uuid(text(&row["outbox_id"])?)?,
                n,
                &parents,
                vec![obj("OUTBOX", &row, expiry)?],
                None,
            )
            .await?;
        }
        Ok(())
    }
    pub async fn deliveries(&mut self, tx: &mut Tx<'_>) -> Result<()> {
        let sends:Vec<(Uuid,Uuid,Uuid,i32,String,Vec<u8>,Option<Value>)>=sqlx::query_as(
   "SELECT s.launch,s.invocation,s.mother,s.ordinal,s.route,s.input,to_jsonb(o) FROM wti.send s LEFT JOIN workflow_outbox o ON o.outbox_id=s.mother ORDER BY s.mother,s.ordinal")
   .fetch_all(&mut **tx).await?;
        let mut prior = BTreeMap::new();
        for (launch, invocation, mother, order, route, input, out) in sends {
            let mut n = json!({"outboxKind":"FORUM_BINDING","routeId":route,"sendOrdinal":order.to_string(),"invocationId":invocation,"launchId":launch});
            if let Some(row) = out {
                n["outboxKind"] = row["outbox_kind"].clone();
                n["outboxId"] = json!(mother);
                copy(&mut n, "activationId", &row["payload"], "dispatchIntentId");
                copy(&mut n, "nodeVisitId", &row["payload"], "nodeVisitId");
            }
            let mut parents = vec![self.key("SVC_OUTBOX", "QUEUED", &mother.to_string())?];
            if let Some(v) = prior.get(&mother) {
                parents.push(Value::clone(v))
            }
            let r = match self.key("SVC_OUTBOX", "RESERVED", &launch.to_string()) {
                Ok(v) => v,
                Err(_) => {
                    self.add(
                        tx,
                        "SVC_OUTBOX",
                        "RESERVED",
                        launch,
                        n.clone(),
                        &parents,
                        vec![raw(
                            "REQUEST",
                            &self.svc.vault.unlock(&launch.to_string(), input)?,
                            self.svc.expiry,
                        )],
                        None,
                    )
                    .await?
                }
            };
            prior.insert(mother, r.clone());
            if self
                .key("SVC_OUTBOX", "SETTLED", &launch.to_string())
                .is_ok()
            {
                continue;
            }
            let reply:Option<(i32,Vec<u8>,Value)>=sqlx::query_as("SELECT a.status,a.body,to_jsonb(r) FROM wti.answer a JOIN wti.received r USING(launch) JOIN wti.send s USING(launch)
     WHERE a.launch=$1 AND a.status=r.status AND r.status BETWEEN 200 AND 299 AND s.input_hash=r.input_hash AND r.route=s.route AND a.output_hash=r.output_hash
     AND (EXISTS(SELECT FROM workflow_outbox WHERE outbox_id=s.mother AND delivered_at IS NOT NULL) OR EXISTS(SELECT FROM workflow_forum_bindings WHERE workflow_instance_id=s.mother AND binding_state='BOUND'))")
      .bind(launch).fetch_optional(&mut **tx).await?;
            if let Some((status, body, ack)) = reply {
                n["statusCode"] = json!(status.to_string());
                n["outcome"] = json!("DELIVERED");
                let response = self.svc.vault.unlock(&format!("reply:{launch}"), body)?;
                self.add(
                    tx,
                    "SVC_OUTBOX",
                    "SETTLED",
                    launch,
                    n,
                    &[r],
                    vec![
                        raw("RESPONSE", &response, self.svc.expiry),
                        obj("ACK", &ack, self.svc.expiry)?,
                    ],
                    None,
                )
                .await?;
            }
        }
        Ok(())
    }
}
