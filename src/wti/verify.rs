//! Reconstruct the denominator from the authoritative database. No lookups
//! start from a search hit, current work queue, or a broker-supplied count.
use super::*;
type Tx<'a> = Transaction<'a, Postgres>;
pub(super) struct Cut {
    pub members: BTreeMap<String, Vec<Value>>,
    pub proof: Value,
    pub closed: bool,
    pub root: Value,
    pub summary: Value,
    pub obligations: Vec<Value>,
    pub gaps: Vec<Value>,
    pub checkpoint: String,
}
fn event_objects(event: &Value, birth: bool) -> Result<()> {
    let mut required = BTreeSet::from(["EVENT", "INSTANCE", "DEFINITION", "CONTEXT"]);
    if birth {
        required.insert("CUSTODY_BIRTH");
    }
    for item in event["objects"].as_array().context("objects")? {
        ensure!(
            item["sourceVersion"] == "1" && required.remove(text(&item["stage"])?),
            "unexpected event object"
        );
    }
    ensure!(required.is_empty(), "missing event object");
    Ok(())
}

fn verify_birth(event: &Value, root: Uuid, row: &Value) -> Result<()> {
    ensure!(
        *row == json!({
            "workflow_instance_id": root,
            "remaining": 2,
            "human_reset_at": null,
            "resumed_visit_id": null,
            "resumed_at": null
        }),
        "invalid custody birth"
    );
    only(event, "CUSTODY_BIRTH", row)
}

fn object(e: &Value, stage: &str) -> Result<Vec<u8>> {
    let o = e["objects"]
        .as_array()
        .context("objects")?
        .iter()
        .find(|o| o["stage"] == stage)
        .context("object")?;
    ensure!(number(&o["expiresAt"])? > now(), "SNAPSHOT_EXPIRED");
    let mut data = vec![];
    for chunk in o["chunkMap"].as_array().context("chunks")? {
        let part = un64(text(&chunk["data"])?)?;
        ensure!(
            part.len() <= 262144
                && part.len() as i64 == number(&chunk["byteLength"])?
                && number(&chunk["offset"])? == data.len() as i64
                && bytes(&part) == chunk["sha256"]
        );
        data.extend(part);
    }
    ensure!(number(&o["byteLength"])? == data.len() as i64 && bytes(&data) == o["sha256"]);
    Ok(data)
}
fn only(event: &Value, stage: &str, row: &Value) -> Result<()> {
    ensure!(
        serde_json::from_slice::<Value>(&object(event, stage)?)? == *row,
        "native mismatch"
    );
    Ok(())
}
// Check the archived version, not merely the current mutable row.
async fn original(
    tx: &mut Tx<'_>,
    table: &str,
    key: Uuid,
    launch: Option<Uuid>,
    value: &Value,
) -> Result<()> {
    let ok: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM wti.delta d
   WHERE d.native_table=$1 AND d.native_key=$2 AND d.row_hash=wti.fingerprint($4)
    AND (($3::uuid IS NOT NULL AND d.launch=$3) OR ($3 IS NULL AND d.operation='INSERT')))",
    )
    .bind(table)
    .bind(key)
    .bind(launch)
    .bind(value)
    .fetch_one(&mut **tx)
    .await?;
    ensure!(ok, "native mismatch");
    Ok(())
}
impl Service {
    pub(super) async fn cut(&self, tx: &mut Tx<'_>, barrier: Uuid) -> Result<Cut> {
        self.scan(tx, true, barrier).await
    }
    async fn scan(&self, tx: &mut Tx<'_>, require_proof: bool, barrier: Uuid) -> Result<Cut> {
        let authorized:Uuid=sqlx::query_scalar("INSERT INTO wti.inspection
    SELECT gen_random_uuid(),domain_id,instance,$1,current_user,rule_version,valid_until
    FROM wti.policy WHERE domain_id=$2 AND version_id=$3 AND instance IS NOT NULL
    AND current_user=verifier AND verifier='wti_verify' AND verifier_permissions=ARRAY['verify']
    AND field_classes=ARRAY['CONTROLLED'] AND rule_version=1 AND policy_version=1
    AND revoked_at IS NULL AND NOT stopped AND valid_from<=$4 AND valid_until>$4 AND valid_until=$5 RETURNING root")
    .bind(barrier).bind(self.db.domain).bind(self.db.version).bind(now()).bind(self.expiry)
    .fetch_one(&mut **tx).await?;
        let (root_id,closed,fenced,catalog):(Uuid,bool,bool,Value)=sqlx::query_as("SELECT instance,closed,fenced,catalog FROM wti.policy WHERE NOT stopped AND valid_until>extract(epoch from clock_timestamp())*1000")
    .fetch_one(&mut **tx).await?;
        ensure!(
            root_id == authorized
                && catalog == self.db.catalog
                && catalog["sourceVersion"] == storage::SOURCE_VERSION,
            "CONFLICT"
        );
        if self.cfg.serial() {
            self.verify_pin(tx).await?;
        }
        storage::applied(tx).await?;
        ensure!(
            storage::inspect(tx).await? == self.db.trigger_digest,
            "storage drift"
        );
        let ledger: String = sqlx::query_scalar(include_str!("ledger.sql"))
            .fetch_optional(&mut **tx)
            .await?
            .context("UNKNOWN")?;
        let root = self.root(root_id);
        let mut members = BTreeMap::new();
        let mut events = BTreeMap::new();
        let mut keys = BTreeSet::new();
        let mut ordinals: BTreeMap<String, Vec<i64>> = BTreeMap::new();
        let heads: BTreeMap<String, i64> =
            sqlx::query_as::<_, (String, i64)>("SELECT stream,n FROM wti.head")
                .fetch_all(&mut **tx)
                .await?
                .into_iter()
                .collect();
        ensure!(heads.len() == database::PRODUCERS.len(), "UNKNOWN");
        for (family, kinds) in database::PRODUCERS {
            let stream = self.db.stream(family);
            let rows:Vec<(i64,String,String,Uuid,Vec<u8>,String)>=sqlx::query_as("SELECT seq,kind,stage,record,content,digest FROM wti.member WHERE stream=$1 ORDER BY seq").bind(&stream).fetch_all(&mut **tx).await?;
            ensure!(heads.get(&stream) == Some(&(rows.len() as i64)), "UNKNOWN");
            let mut batch = vec![];
            for (i, (n, kind, stage, record, content, digest)) in rows.into_iter().enumerate() {
                let plain = self.vault.unlock(&format!("{stream}:{n}"), content)?;
                let e = canonical(&plain)?;
                ensure!(
                    n == i as i64 + 1
                        && bytes(&plain) == digest
                        && e["root"] == root
                        && kinds.contains(&kind.as_str())
                        && e["kind"] == kind
                        && e["stage"] == stage
                );
                ensure!(
                    e["eventKey"] == json!(["svc", stream, "1", n.to_string(), "0"])
                        && e["native"]["recordId"] == record.to_string()
                );
                for item in e["objects"].as_array().context("objects")? {
                    ensure!(
                        (item["stage"] != "CUSTODY_BIRTH" || kind == "SVC_EVENT")
                            && item["classification"] == "CONTROLLED"
                            && number(&item["expiresAt"])? == self.expiry
                    );
                }
                ensure!(keys.insert(hash(&e["eventKey"])?));
                ensure!(
                    events.insert((kind, stage, record), e.clone()).is_none(),
                    "duplicate source coordinate"
                );
                batch.push(e);
            }
            members.insert(stream, batch);
        }
        let get = |kind: &str, stage: &str, k: Uuid| {
            events
                .get(&(kind.to_owned(), stage.to_owned(), k))
                .context("UNKNOWN")
        };
        for e in events.values() {
            for edge in e["parents"].as_array().context("parents")? {
                ensure!(edge[0] == root && edge[2] == root && edge[3] == e["eventKey"]);
                if edge[4] == "CAUSE" {
                    ensure!(
                        keys.contains(&hash(&edge[1])?) && edge[5].is_null() && edge[6].is_null()
                    )
                } else {
                    ensure!(
                        edge[4] == "HANDOFF"
                            && edge[1] == e["handoff"]["body"]["senderKey"]
                            && edge[5] == e["handoff"]["body"]["launchId"]
                            && edge[6] == e["handoff"]["body"]["invocationId"]
                    )
                }
                ordinals
                    .entry(hash(&json!([edge[1], edge[4]]))?)
                    .or_default()
                    .push(number(&edge[7])?);
            }
            for o in e["objects"].as_array().context("objects")? {
                object(e, text(&o["stage"])?)?;
            }
        }
        for v in ordinals.values_mut() {
            v.sort();
            ensure!(v.iter().copied().eq(0..v.len() as i64), "CONFLICT");
        }
        let entries:Vec<(Uuid,Uuid,Uuid,String,Vec<u8>,String,i32,String,String,String,String)>=sqlx::query_as("SELECT e.launch,e.actor,e.invocation,e.route,p.encrypted,e.handoff_hash,o.code,o.decision,o.response_hash,e.input_hash,e.sender_hash FROM wti.entry e LEFT JOIN wti.payload p USING(launch) LEFT JOIN wti.outcome o USING(launch) ORDER BY e.ordinal")
   .fetch_all(&mut **tx).await?;
        let mut expected = 0usize;
        let mut receipts = vec![];
        let mut obligations = vec![];
        let mut gaps = vec![];
        for (l, a, inv, route, data, packet, code, result, out, input_hash, sender_hash) in entries
        {
            let input = get("SVC_INGRESS", "RECEIVED", l)?;
            let response = get("SVC_RESPONSE", "GENERATED", l)?;
            let decision = get(
                if route.starts_with("GET /internal/v1/dispatch-intents") {
                    "SVC_DISPATCH_READ"
                } else {
                    "SVC_DECISION"
                },
                "RESULT",
                l,
            )?;
            let original = canonical(&self.vault.unlock(&format!("entry:{l}"), data)?)?;
            ensure!(
                bytes(&object(response, "RESPONSE")?) == out
                    && input["handoff"] == original["packet"]
                    && hash(&input["handoff"])? == packet
            );
            let request = object(input, "REQUEST")?;
            ensure!(
                hash(&input["handoff"]["body"]["senderKey"])? == sender_hash
                    && bytes(&request) == input_hash
            );
            ensure!(
                input["handoff"]["body"]["launchId"] == l.to_string()
                    && input["handoff"]["body"]["actorPrincipalId"] == a.to_string()
            );
            ensure!(
                request == un64(original["body"].as_str().context("input")?)?
                    && bytes(&request) == input["handoff"]["body"]["inputDigest"]
            );
            let response_doc: Value = serde_json::from_slice(&object(response, "RESPONSE")?)?;
            if response_doc["error"]["code"] == "idempotency_conflict" {
                let command = uuid(text(&decision["native"]["commandId"])?)?;
                let attempts:i64=sqlx::query_scalar("SELECT count(*) FROM workflow_command_attempt_audits a
        JOIN wti.delta d ON d.native_table='workflow_command_attempt_audits' AND d.native_key=a.audit_id
        WHERE d.launch=$1 AND a.command_id=$2 AND a.attempt_type='IDEMPOTENCY_CONFLICT' AND a.principal_id=$3")
        .bind(l).bind(command).bind(a).fetch_one(&mut **tx).await?;
                ensure!(attempts == 1 && result == "CONFLICT", "UNKNOWN");
            }
            ensure!(
                input["native"]["actorPrincipalId"] == a.to_string()
                    && input["handoff"]["body"]["invocationId"] == inv.to_string()
                    && input["native"]["routeId"] == route
            );
            ensure!(
                response["native"]["statusCode"] == code.to_string()
                    && decision["native"]["outcome"] == result
            );
            if result == "UNKNOWN" {
                gaps.push(json!("OUTCOME_UNKNOWN"));
            }
            obligations.push(json!({"launchId":l,"from":[root,input["handoff"]["body"]["senderKey"]],"to":[root,input["eventKey"]],"status":"SETTLED"}));
            receipts.push(json!({"launchId":l,"requestDigest":input["handoff"]["body"]["inputDigest"],"responseDigest":out,"statusCode":code.to_string()}));
            expected += 3;
        }
        if self.cfg.transport_case == retry::TransportCase::FirstTransition {
            self.verify_retry(tx, root_id, fenced || closed).await?;
        }
        let instance: Value = sqlx::query_scalar(
            "SELECT to_jsonb(i) FROM workflow_instances i WHERE workflow_instance_id=$1",
        )
        .bind(root_id)
        .fetch_one(&mut **tx)
        .await?;
        ensure!(
            instance["domain_id"] == self.db.domain.to_string()
                && instance["definition_version_id"] == self.db.version.to_string()
                && instance["execution_class"] == "BUSINESS"
        );
        let native: Vec<Value> =
            sqlx::query_scalar("SELECT to_jsonb(e) FROM workflow_events e ORDER BY event_sequence")
                .fetch_all(&mut **tx)
                .await?;
        ensure!(
            !native.is_empty()
                && native.len() as i64
                    == instance["workflow_state_version"]
                        .as_i64()
                        .context("version")?,
            "UNKNOWN"
        );
        let graph:Value=sqlx::query_scalar("SELECT jsonb_build_object('version',to_jsonb(v),
     'nodes',(SELECT jsonb_agg(n ORDER BY order_index) FROM workflow_node_definitions n),
     'transitions',(SELECT jsonb_agg(t ORDER BY transition_key) FROM workflow_transition_definitions t))
     FROM workflow_definition_versions v WHERE definition_version_id=$1 AND version_status='PUBLISHED'
     AND (SELECT count(*) FROM workflow_definition_versions)=1").bind(self.db.version).fetch_one(&mut **tx).await?;
        let mut event_ids = vec![];
        let mut commands = vec![];
        for (i, row) in native.iter().enumerate() {
            let e = uuid(text(&row["event_id"])?)?;
            let command = uuid(text(&row["command_id"])?)?;
            ensure!(
                row["event_sequence"] == i + 1
                    && row["new_workflow_state_version"] == i + 1
                    && row["workflow_instance_id"] == root_id.to_string()
            );
            let event = get("SVC_EVENT", "COMMITTED", e)?;
            ensure!((row["event_type"] == "INSTANCE_CREATED") == (i == 0));
            event_objects(event, i == 0)?;
            only(event, "EVENT", row)?;
            if i + 1 == native.len() {
                only(event, "INSTANCE", &instance)?;
            }
            let (launch,receipt):(Uuid,Value)=sqlx::query_as("SELECT d.launch,to_jsonb(r)-'idempotency_key' FROM wti.delta d JOIN wti.consumption c ON c.launch=d.launch AND c.tx=d.tx JOIN workflow_command_receipts r ON r.command_id=$1
    JOIN wti.delta receipt ON receipt.tx=d.tx AND receipt.native_key=r.command_id AND receipt.native_table='workflow_command_receipts' AND receipt.operation='INSERT'
    WHERE d.native_table='workflow_events' AND d.native_key=$2 AND r.receipt_status='COMPLETED' AND r.principal_id=$3")
    .bind(command).bind(e).bind(uuid(text(&row["actor_principal_id"])?)?).fetch_one(&mut **tx).await?;
            if i == 0 {
                let credit: Value = sqlx::query_scalar(
                    "SELECT to_jsonb(c) FROM workflow_custody_credit c WHERE workflow_instance_id=$1",
                )
                .bind(root_id)
                .fetch_one(&mut **tx)
                .await?;
                verify_birth(event, root_id, &credit)?;
                original(
                    tx,
                    "workflow_custody_credit",
                    root_id,
                    Some(launch),
                    &credit,
                )
                .await?;
            }
            only(get("SVC_DECISION", "RESULT", launch)?, "RECEIPT", &receipt)?;
            only(event, "DEFINITION", &graph)?;
            let then: Value = serde_json::from_slice(&object(event, "INSTANCE")?)?;
            ensure!(
                then["workflow_state_version"] == row["new_workflow_state_version"],
                "native mismatch"
            );
            original(tx, "workflow_instances", root_id, Some(launch), &then).await?;
            let ctx:Value=sqlx::query_scalar("SELECT to_jsonb(c) FROM workflow_context_revisions c WHERE context_revision_id=$1 AND workflow_instance_id=$2")
    .bind(uuid(text(&row["context_revision_id"])?)?).bind(root_id).fetch_one(&mut **tx).await?;
            only(event, "CONTEXT", &ctx)?;
            commands.push(command);
            event_ids.push(e);
            expected += 1;
        }
        let visits:Vec<(Uuid,Value,bool)>=sqlx::query_as("SELECT v.node_visit_id,to_jsonb(v),v.node_visit_id<>i.current_node_visit_id FROM workflow_node_visits v JOIN workflow_instances i USING(workflow_instance_id) ORDER BY v.created_at,v.node_visit_id").fetch_all(&mut **tx).await?;
        let mut visit_ids = vec![];
        for (v, row, done) in visits {
            only(get("SVC_VISIT", "OPENED", v)?, "VISIT", &row)?;
            expected += 1;
            if done {
                only(get("SVC_VISIT", "CLOSED", v)?, "VISIT", &row)?;
                expected += 1
            }
            visit_ids.push(v);
        }
        let activations:Vec<(Uuid,Value,Option<Value>)>=sqlx::query_as("SELECT a.activation_id,to_jsonb(a),to_jsonb(c) FROM workflow_activations a LEFT JOIN workflow_activation_closures c USING(activation_id) ORDER BY a.created_at,a.activation_id").fetch_all(&mut **tx).await?;
        let mut activation_ids = vec![];
        for (a, mut row, c) in activations {
            only(get("SVC_ACTIVATION", "OPENED", a)?, "ACTIVATION", &row)?;
            expected += 1;
            if let Some(c) = c {
                row["closure"] = c;
                only(get("SVC_ACTIVATION", "CLOSED", a)?, "ACTIVATION", &row)?;
                expected += 1
            } else {
                ensure!(!closed, "UNKNOWN")
            }
            activation_ids.push(a);
        }
        let submissions:Vec<(Uuid,Value)>=sqlx::query_as("SELECT submission_id,to_jsonb(s) FROM workflow_submissions s ORDER BY created_at,submission_id").fetch_all(&mut **tx).await?;
        let mut submission_ids = vec![];
        for (s, row) in submissions {
            only(get("SVC_SUBMISSION", "COMMITTED", s)?, "SUBMISSION", &row)?;
            expected += 1;
            submission_ids.push(s);
        }
        let q:Vec<(Uuid,String,Value,bool)>=sqlx::query_as("SELECT outbox_id,outbox_kind,payload,delivered_at IS NOT NULL FROM workflow_outbox ORDER BY outbox_id").fetch_all(&mut **tx).await?;
        let mut outbox = vec![];
        let binding = get("SVC_OUTBOX", "QUEUED", root_id)?;
        original(
            tx,
            "workflow_forum_bindings",
            root_id,
            None,
            &serde_json::from_slice(&object(binding, "OUTBOX")?)?,
        )
        .await?;
        expected += 1;
        for (k, kind, p, delivered) in q {
            let e = get("SVC_OUTBOX", "QUEUED", k)?;
            let row: Value = serde_json::from_slice(&object(e, "OUTBOX")?)?;
            original(tx, "workflow_outbox", k, None, &row).await?;
            ensure!(
                row["payload"] == p
                    && row["outbox_kind"] == kind
                    && row["outbox_id"] == k.to_string()
            );
            if !delivered {
                ensure!(!closed, "UNKNOWN");
                gaps.push(json!("PENDING_OUTBOX"))
            }
            outbox.push(json!({"outboxId":k,"outboxKind":kind,"delivered":delivered}));
            expected += 1;
        }
        let settled:Vec<(Uuid,Uuid,String,String,String,i32)>=sqlx::query_as("SELECT s.launch,s.mother,s.route,r.input_hash,r.output_hash,r.status
    FROM wti.send s LEFT JOIN wti.received r ON s.launch=r.launch AND s.route=r.route AND s.input_hash=r.input_hash
    JOIN wti.answer a ON r.launch=a.launch AND a.status=r.status AND a.output_hash=r.output_hash ORDER BY s.mother,s.ordinal")
    .fetch_all(&mut **tx).await?;
        let complete:bool=sqlx::query_scalar("SELECT (SELECT count(*) FROM wti.received)=$1 AND (SELECT count(*) FROM wti.send)=$1 AND (SELECT count(*) FROM wti.answer)=$1
    AND NOT EXISTS(SELECT FROM workflow_outbox o WHERE delivered_at IS NOT NULL AND NOT EXISTS(SELECT FROM wti.send s JOIN wti.delta d ON d.launch=s.launch AND d.native_key=o.outbox_id AND d.operation='UPDATE' WHERE s.mother=o.outbox_id))
    AND NOT EXISTS(SELECT FROM wti.entry e LEFT JOIN wti.outcome o USING(launch) WHERE o.launch IS NULL)
    AND NOT EXISTS(SELECT FROM workflow_dispatch_eligibility_events)
    AND NOT EXISTS(SELECT FROM workflow_timers)
    AND NOT EXISTS(SELECT FROM workflow_responsibility_records)
    AND NOT EXISTS(SELECT FROM workflow_command_receipts r WHERE NOT EXISTS(SELECT FROM wti.delta d WHERE d.native_table='workflow_command_receipts' AND d.native_key=r.command_id AND d.operation='INSERT'))
    AND NOT EXISTS(SELECT FROM wti.delta d LEFT JOIN wti.entry e USING(launch) LEFT JOIN wti.send s USING(launch) WHERE s.launch IS NULL AND e.launch IS NULL)")
    .bind(settled.len() as i64).fetch_one(&mut **tx).await?;
        ensure!(complete, "UNKNOWN");
        let mut transfers = vec![];
        for (l, m, route, input, output, code) in settled {
            let reserved = get("SVC_OUTBOX", "RESERVED", l)?;
            let resolved = get("SVC_OUTBOX", "SETTLED", l)?;
            ensure!(
                input == bytes(&object(reserved, "REQUEST")?)
                    && output == bytes(&object(resolved, "RESPONSE")?)
            );
            let (ack,invocation,attempt,body,reply):(Value,Uuid,i32,Vec<u8>,Vec<u8>)=sqlx::query_as(
     "SELECT to_jsonb(r),s.invocation,s.ordinal,s.input,a.body FROM wti.send s JOIN wti.received r USING(launch)
      JOIN wti.answer a USING(launch) WHERE s.launch=$1").bind(l).fetch_one(&mut **tx).await?;
            only(resolved, "ACK", &ack)?;
            ensure!(
                bytes(&self.vault.unlock(&l.to_string(), body)?) == input
                    && bytes(&self.vault.unlock(&format!("reply:{l}"), reply)?) == output
            );
            for e in [reserved, resolved] {
                let n = &e["native"];
                ensure!(
                    n["launchId"] == l.to_string()
                        && n["invocationId"] == invocation.to_string()
                        && n["sendOrdinal"] == attempt.to_string()
                );
                if m == root_id {
                    ensure!(n["outboxKind"] == "FORUM_BINDING")
                } else {
                    ensure!(n["outboxId"] == m.to_string())
                }
            }
            transfers.push(json!({"launchId":l,"motherId":m,"routeId":route,"inputDigest":input,"outputDigest":output,"statusCode":code.to_string()}));
            expected += 2;
        }
        if fenced {
            get("SVC_CHECKPOINT", "FENCED", root_id)?;
            expected += 1
        }
        ensure!(events.len() == expected, "UNKNOWN");
        let census = census::from_verified(&catalog, &members)?;
        let summary = json!({"census":census,"workflowInstanceId":root_id,"eventIds":event_ids,"commandIds":commands,"nodeVisitIds":visit_ids,"activationIds":activation_ids,
    "submissionIds":submission_ids,"outbox":outbox,"deliveries":transfers,"calls":receipts,"fenced":fenced});
        let digests: Vec<_> = members
            .values()
            .flatten()
            .map(hash)
            .collect::<Result<_>>()?;
        let proof = json!({"root":root,"ledgerCommitment":ledger,"heads":heads,"catalogDigest":hash(&catalog)?,"summaryDigest":hash(&summary)?,"recordsDigest":hash(&json!(digests))?});
        let checkpoint = if fenced && require_proof {
            let saved: Value = sqlx::query_scalar("SELECT proof FROM wti.checkpoint")
                .fetch_one(&mut **tx)
                .await?;
            ensure!(saved == self.custodian.issue(&proof)?, "CONFLICT");
            hash(&saved)?
        } else {
            hash(&proof)?
        };
        Ok(Cut {
            root,
            members,
            proof,
            summary,
            obligations,
            gaps,
            checkpoint,
            closed: fenced && closed,
        })
    }
    pub async fn verify(&self) -> Result<Value> {
        let mut tx = self.db.verify.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
            .execute(&mut *tx)
            .await?;
        let cut = self.cut(&mut tx, Uuid::new_v4()).await?;
        let previous = super::snapshot::previous(&mut tx).await?;
        tx.commit().await?;
        let mut result = cut.summary;
        result["checkpointDigest"] = json!(cut.checkpoint);
        result["previousSealDigest"] = json!(previous);
        Ok(result)
    }
    pub async fn drain(&self) -> Result<Value> {
        let instance = self.db.instance().await?;
        let closed: bool = sqlx::query_scalar("SELECT closed FROM wti.policy")
            .fetch_one(&self.db.verify)
            .await?;
        if closed {
            return self.verify().await;
        }
        for _ in 0..64 {
            let sent = crate::forum_sync::run_once(&self.db.worker, &self.worker).await;
            let mut tx = self.db.append.begin().await?;
            facts::Writer::new(self, &mut tx, instance)
                .await?
                .deliveries(&mut tx)
                .await?;
            tx.commit().await?;
            if sent == 0 {
                break;
            }
        }
        let current = self.verify().await?;
        let version:Option<i32>=sqlx::query_scalar("SELECT i.workflow_state_version FROM workflow_instances i JOIN workflow_node_visits v ON v.node_visit_id=i.current_node_visit_id JOIN workflow_node_definitions n ON n.node_id=v.node_id WHERE n.node_type='TERMINAL'")
    .fetch_optional(&self.db.verify).await?;
        let Some(version) = version else {
            return Ok(current);
        };
        ensure!(current["deliveries"]
            .as_array()
            .is_some_and(|a| !a.is_empty()));
        let mut tx = self.db.append.begin().await?;
        let can_close:bool=sqlx::query_scalar("SELECT NOT EXISTS(SELECT FROM workflow_outbox WHERE delivered_at IS NULL)
    AND EXISTS(SELECT FROM workflow_forum_bindings WHERE binding_state='BOUND')
    AND NOT EXISTS(SELECT FROM wti.entry e LEFT JOIN wti.outcome o USING(launch) WHERE o.launch IS NULL OR o.decision='UNKNOWN')
    FROM wti.policy WHERE NOT closed AND NOT stopped FOR UPDATE").fetch_one(&mut *tx).await?;
        ensure!(can_close, "CUT_UNSTABLE");
        sqlx::query("UPDATE wti.policy SET closed=true")
            .execute(&mut *tx)
            .await?;
        let mut writer = facts::Writer::new(self, &mut tx, instance).await?;
        let causes: Vec<Value> = writer
            .keys
            .iter()
            .filter(|((_, stage, _), _)| matches!(stage.as_str(), "SETTLED" | "GENERATED"))
            .map(|(_, k)| k.clone())
            .collect();
        writer
            .add(
                &mut tx,
                "SVC_CHECKPOINT",
                "FENCED",
                instance,
                json!({"workflowStateVersion":version.to_string()}),
                &causes,
                vec![],
                None,
            )
            .await?;
        sqlx::query("UPDATE wti.policy SET fenced=true")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        let mut tx = self.db.verify.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
            .execute(&mut *tx)
            .await?;
        let cut = self.scan(&mut tx, false, Uuid::new_v4()).await?;
        ensure!(cut.gaps.is_empty() && cut.closed);
        let proof = self.custodian.issue(&cut.proof)?;
        sqlx::query("INSERT INTO wti.checkpoint VALUES(true,$1)")
            .bind(proof)
            .execute(&self.db.custody)
            .await?;
        tx.commit().await?;
        self.verify().await
    }
}

#[cfg(test)]
#[path = "birth_tests.rs"]
mod birth_tests;
