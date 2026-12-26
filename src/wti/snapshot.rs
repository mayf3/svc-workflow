//! Authenticated private source operations. A frozen encrypted snapshot is
//! separate from disclosure receipts and from the native writer checkpoint.
use super::ipc::{Call, Reply};
use super::verify::Cut;
use super::*;
type Tx<'a> = Transaction<'a, Postgres>;
type Pages = BTreeMap<String, Value>;
const LIMIT: usize = 1_048_576;
pub(super) async fn previous(tx: &mut Tx<'_>) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT digest FROM wti.seal a WHERE NOT EXISTS(SELECT FROM wti.seal b WHERE b.prior=a.digest)").fetch_optional(&mut **tx).await?)
}
// One domain and root per cluster. Each full cut advances all producers,
// including empty producers. A stale cut may never fork the seal chain.
fn same_predecessor(partitions: &[Value], previous: &Option<String>) -> Result<()> {
    ensure!(
        !partitions.is_empty()
            && partitions
                .iter()
                .all(|p| p.get("previousSealDigest") == Some(&json!(previous))),
        "CONFLICT"
    );
    Ok(())
}
fn page(
    sid: Uuid,
    partition: &Value,
    first: usize,
    items: &[Value],
    next: &Value,
) -> Result<Value> {
    let mut r = json!({"sourceSnapshotId":sid,"partition":partition,"firstOrdinal":first.to_string(),"itemCount":items.len().to_string(),"items":items,"nextCursor":next});
    ensure!(encode(&r)?.len() <= LIMIT - 4096, "RESOURCE_LIMIT");
    r["pageDigest"] = json!(hash(&r)?);
    Ok(r)
}
fn pages(
    sid: Uuid,
    events: &mut [Value],
    stream: &str,
    previous: &Option<String>,
    all: &mut Pages,
) -> Result<Value> {
    // Preserve wire-value metadata in the event. Large objects are paged
    // independently, with the first cursor exactly the committed object ID.
    for event in events.iter_mut() {
        if encode(event)?.len() < census::DETACH_AT {
            continue;
        }
        for object in event["objects"].as_array_mut().context("objects")? {
            let partition = json!(["object", object["objectId"], object["sourceVersion"]]);
            let mut cursor = text(&object["objectId"])?.to_string();
            let chunks = object["chunkMap"].as_array_mut().context("chunks")?;
            let len = chunks.len();
            for (i, c) in chunks.iter_mut().enumerate() {
                let next = if i + 1 < len {
                    json!(id())
                } else {
                    Value::Null
                };
                let r = page(sid, &partition, i, std::slice::from_ref(c), &next)?;
                ensure!(all.insert(cursor, r).is_none());
                cursor = next.as_str().unwrap_or_default().into();
                c["data"] = Value::Null;
            }
        }
    }
    let members = events
        .iter()
        .map(|e| Ok(json!([e["eventKey"], hash(e)?])))
        .collect::<Result<Vec<_>>>()?;
    let first = id();
    let mut cur = first.clone();
    let mut start = 0;
    loop {
        let mut size = 0;
        let mut end = start;
        while end < events.len() {
            size += encode(&events[end])?.len() + 1;
            if size > LIMIT - 8192 || end - start == 8 {
                break;
            }
            end += 1;
        }
        ensure!(end > start || events.is_empty(), "RESOURCE_LIMIT");
        let next = if end < events.len() {
            json!(id())
        } else {
            Value::Null
        };
        let value = page(
            sid,
            &json!([stream, "1"]),
            start,
            &events[start..end],
            &next,
        )?;
        ensure!(all.insert(cur, value).is_none());
        if next.is_null() {
            break;
        }
        cur = text(&next)?.into();
        start = end;
    }
    Ok(
        json!({"streamId":stream,"writerEpoch":"1","firstSeq":"1","lastSeq":events.len().to_string(),"count":events.len().to_string(),
  "membersDigest":hash(&json!(members))?,"previousSealDigest":previous,"cursor":first}),
    )
}
fn page_range(p: &Value) -> Result<Value> {
    let mut partition = vec![json!("source"), json!("svc")];
    partition.extend_from_slice(p["partition"].as_array().context("partition")?);
    Ok(
        json!({"partition":partition,"firstOrdinal":p["firstOrdinal"],"itemCount":p["itemCount"],"pageDigest":p["pageDigest"]}),
    )
}
fn vector(v: &Value, barrier: Uuid, candidate: &Value) -> Result<()> {
    ensure!(
        v.as_array().is_some_and(|a| a.len() == 4)
            && v[0] == "WTI/1"
            && v[1] == barrier.to_string()
            && v[2] == candidate["body"]["roots"]
    );
    let rows = v[3].as_array().context("candidates")?;
    let mut last = Vec::new();
    let mut seen = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for row in rows {
        let bytes = encode(row)?;
        ensure!(last < bytes && row.as_array().is_some_and(|a| a.len() == 3));
        last = bytes;
        let source = text(&row[0])?;
        let token = text(&row[1])?;
        digest(&row[2])?;
        ensure!(matches!(source, "core" | "harness" | "svc") && ids.insert(token));
        seen.insert(source);
        if source == "svc" {
            ensure!(row[1] == candidate["body"]["sourceSnapshotId"] && row[2] == hash(candidate)?);
        }
    }
    ensure!(seen.len() == 3);
    Ok(())
}
struct Bound {
    barrier: Uuid,
    sid: Uuid,
    scope: String,
    expires: i64,
    result: Value,
    pages: Pages,
}
impl Bound {
    fn candidate(&self) -> &Value {
        &self.result["candidate"]
    }
    async fn read(&self, tx: &mut Tx<'_>, a: &Value) -> Result<Value> {
        fields(a, "sourceSnapshotId partition cursor")?;
        let cursor = text(&a["cursor"])?;
        let p = self.pages.get(cursor).context("CONFLICT")?;
        ensure!(p["partition"] == a["partition"], "CONFLICT");
        let roots = self.result["manifest"]["partitions"]
            .as_array()
            .context("partitions")?;
        let mut allowed = roots.iter().any(|row| row["cursor"] == cursor);
        if !allowed {
            let seen: Vec<Uuid> =
                sqlx::query_scalar("SELECT cursor FROM wti.pages_seen WHERE barrier=$1")
                    .bind(self.barrier)
                    .fetch_all(&mut **tx)
                    .await?;
            allowed = seen.iter().any(|id| {
                self.pages.get(&id.to_string()).is_some_and(|page| {
                    page["nextCursor"] == cursor
                        || page["items"].as_array().is_some_and(|items| {
                            items.iter().any(|e| {
                                e["objects"]
                                    .as_array()
                                    .is_some_and(|a| a.iter().any(|o| o["objectId"] == cursor))
                            })
                        })
                })
            });
        }
        ensure!(allowed, "CONFLICT");
        sqlx::query("INSERT INTO wti.pages_seen VALUES($1,$2) ON CONFLICT DO NOTHING")
            .bind(self.barrier)
            .bind(uuid(cursor)?)
            .execute(&mut **tx)
            .await?;
        sqlx::query("INSERT INTO wti.disclosure VALUES($1,$2) ON CONFLICT DO NOTHING")
            .bind(self.barrier)
            .bind(hash(&page_range(p)?)?)
            .execute(&mut **tx)
            .await?;
        Ok(p.clone())
    }
    async fn seal(&self, svc: &Service, tx: &mut Tx<'_>, a: &Value) -> Result<Value> {
        fields(a,"sourceSnapshotId mode catalogDigest manifestDigest vector barrierVectorDigest closureDigest")?;
        let candidate = self.candidate();
        let b = &candidate["body"];
        for field in ["mode", "catalogDigest", "manifestDigest"] {
            ensure!(a[field] == b[field], "CONFLICT");
        }
        let d = digest(&a["closureDigest"])?;
        let v = hash(&a["vector"])?;
        ensure!(
            a["barrierVectorDigest"] == v && vector(&a["vector"], self.barrier, candidate).is_ok(),
            "CONFLICT"
        );
        let row: Option<(String, String, Vec<u8>)> =
            sqlx::query_as("SELECT vector,closure,data FROM wti.seal WHERE barrier=$1")
                .bind(self.barrier)
                .fetch_optional(&mut **tx)
                .await?;
        let label = format!("seal:{}", self.sid);
        if let Some((old, closure, data)) = row {
            ensure!(v == old && d == closure, "CONFLICT");
            return canonical(&svc.vault.unlock(&label, data)?);
        }
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM wti.pages_seen WHERE barrier=$1")
            .bind(self.barrier)
            .fetch_one(&mut **tx)
            .await?;
        ensure!(
            count as usize == self.pages.len() && self.result["manifest"]["gaps"] == json!([]),
            "UNKNOWN"
        );
        let prev = previous(tx).await?;
        let partitions = self.result["manifest"]["partitions"]
            .as_array()
            .context("UNKNOWN")?;
        ensure!(partitions.len() == database::PRODUCERS.len(), "UNKNOWN");
        same_predecessor(partitions, &prev)?;
        let result = json!({"seal":svc.seal.issue(&json!({"candidate":candidate,"localProofDigest":hash(candidate)?,"barrierVectorDigest":v,"closureDigest":d}))?});
        sqlx::query("INSERT INTO wti.seal(barrier,vector,digest,closure,data,prior) VALUES($1,$2,$3,$4,$5,$6)")
   .bind(self.barrier).bind(&v).bind(hash(&result["seal"])?).bind(d).bind(svc.vault.lock(&label,&encode(&result)?)?).bind(prev)
   .execute(&mut **tx).await?;
        Ok(result)
    }
    async fn hold(&self, tx: &mut Tx<'_>, a: &Value, token_expiry: i64) -> Result<Value> {
        fields(a, "sourceSnapshotId snapshotId manifestDigest range")?;
        let snapshot = digest(&a["snapshotId"])?;
        let manifest = digest(&a["manifestDigest"])?;
        let range = &a["range"];
        fields(range, "partition firstOrdinal itemCount pageDigest")?;
        digest(&range["pageDigest"])?;
        number(&range["firstOrdinal"])?;
        number(&range["itemCount"])?;
        let p = &range["partition"];
        match p.as_str() {
            Some("manifest" | "finished") => {
                ensure!(range["firstOrdinal"] == "0" && range["itemCount"] == "1")
            }
            _ => {
                let keys = p.as_array().context("range")?;
                ensure!(p[0] == "source" && matches!(text(&p[1])?, "svc" | "core" | "harness"));
                if keys.len() == 4 {
                    ensure!(number(&p[3])? > 0);
                    text(&p[2])?;
                } else {
                    ensure!(keys.len() == 5 && p[2] == "object");
                    text(&p[3])?;
                    text(&p[4])?;
                }
                if p[1] == "svc" {
                    let actual:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM wti.disclosure WHERE barrier=$1 AND range_hash=$2)")
       .bind(self.barrier).bind(hash(range)?).fetch_one(&mut **tx).await?;
                    ensure!(actual, "CONFLICT")
                }
            }
        }
        let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM wti.hold h LEFT JOIN wti.release r USING(id) WHERE r.id IS NULL OR r.outcome='UNKNOWN')").fetch_one(&mut **tx).await?;
        ensure!(!active, "CUT_UNSTABLE");
        sqlx::query("INSERT INTO wti.binding VALUES($1,$2,$3) ON CONFLICT DO NOTHING")
            .bind(self.barrier)
            .bind(snapshot)
            .bind(manifest)
            .execute(&mut **tx)
            .await?;
        let bound:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM wti.binding WHERE barrier=$1 AND snapshot=$2 AND manifest=$3)")
   .bind(self.barrier).bind(snapshot).bind(manifest).fetch_one(&mut **tx).await?;
        ensure!(bound, "CONFLICT");
        let id = Uuid::new_v4();
        let end = self.expires.min(token_expiry).min(now() + 15_000);
        sqlx::query("INSERT INTO wti.hold VALUES($1,$2,$3,$4,$5,$6)")
            .bind(id)
            .bind(self.barrier)
            .bind(snapshot)
            .bind(&self.scope)
            .bind(hash(range)?)
            .bind(end)
            .execute(&mut **tx)
            .await?;
        Ok(json!({"holdId":id,"expiresAt":end.to_string()}))
    }
    async fn release(&self, tx: &mut Tx<'_>, a: &Value) -> Result<Value> {
        fields(a, "sourceSnapshotId holdId outcome")?;
        let outcome = text(&a["outcome"])?;
        ensure!(matches!(outcome, "DELIVERED" | "ABORTED" | "UNKNOWN"));
        let id = uuid(text(&a["holdId"])?)?;
        let (end,old):(i64,Option<String>)=sqlx::query_as("SELECT h.expires,r.outcome FROM wti.hold h LEFT JOIN wti.release r USING(id) WHERE h.id=$1 AND h.barrier=$2 AND h.scope=$3")
   .bind(id).bind(self.barrier).bind(&self.scope).fetch_one(&mut **tx).await?;
        if let Some(old) = old {
            ensure!(old == outcome, "CONFLICT")
        } else {
            ensure!(now() < end || outcome == "UNKNOWN", "CUT_UNSTABLE");
            sqlx::query("INSERT INTO wti.release VALUES($1,$2)")
                .bind(id)
                .bind(outcome)
                .execute(&mut **tx)
                .await?;
        }
        Ok(json!({"released":true}))
    }
}
impl Service {
    pub async fn permitted(&self, settling: Option<Uuid>) -> Result<bool> {
        let ok:bool=sqlx::query_scalar("SELECT EXISTS(
   SELECT FROM wti.authorized($5,$8) p JOIN principals a ON a.principal_id=p.actor JOIN domains d ON d.domain_id=p.domain_id
    JOIN domain_role_bindings b ON b.principal_id=a.principal_id AND b.domain_id=d.domain_id
    JOIN workflow_instances i ON i.workflow_instance_id=p.instance AND i.domain_id=d.domain_id AND i.definition_version_id=p.version_id
    JOIN workflow_definition_versions v ON v.definition_version_id=i.definition_version_id
   WHERE p.principal_scope=$6 AND p.valid_until=$7
    AND a.enabled AND d.enabled AND b.enabled AND b.role_key='DOMAIN_OWNER' AND a.principal_type='AGENT'
    AND p.actor=$1 AND p.domain_id=$2 AND p.version_id=$3 AND p.scope_digest=$4 AND p.valid_until>$5 AND v.version_status='PUBLISHED')")
    .bind(self.cfg.clients["source"].principal_id).bind(self.db.domain).bind(self.db.version).bind(hash(&self.cfg.scope())?).bind(now()).bind(self.cfg.scope()).bind(self.expiry).bind(settling)
    .fetch_one(&self.db.reader).await?;
        Ok(ok)
    }
    async fn open(&self, b: &Value, barrier: Uuid, scope: &str) -> Result<Value> {
        let a = &b["args"];
        fields(a, "workflowInstanceId rootRevision mode upstream")?;
        ensure!(a["workflowInstanceId"] == self.db.instance().await?.to_string());
        ensure!(
            a["rootRevision"] == "CURRENT" || a["rootRevision"] == "1",
            "CONFLICT"
        );
        ensure!(
            matches!(text(&a["mode"])?, "LIVE" | "FINAL"),
            "INVALID_ARGUMENT"
        );
        let prior: Option<(String, i64, Uuid, Vec<u8>)> =
            sqlx::query_as("SELECT scope,expires,token,data FROM wti.snapshot WHERE barrier=$1")
                .bind(barrier)
                .fetch_optional(&self.db.reader)
                .await?;
        if let Some((s, expires, sid, data)) = prior {
            ensure!(s == scope, "CONFLICT");
            ensure!(expires > now(), "SNAPSHOT_EXPIRED");
            let saved = canonical(&self.vault.unlock(&format!("cut:{sid}"), data)?)?;
            ensure!(saved["input"] == hash(a)?, "CONFLICT");
            return Ok(saved["result"].clone());
        }
        let mut tx = self.db.verify.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
            .execute(&mut *tx)
            .await?;
        let mut cut = self.cut(&mut tx, barrier).await?;
        ensure!(a["mode"] == "LIVE" || cut.closed, "CUT_UNSTABLE");
        let known: BTreeSet<String> = cut
            .members
            .values()
            .flatten()
            .filter(|e| e["kind"] == "SVC_INGRESS")
            .map(|e| hash(&e["handoff"]))
            .collect::<Result<_>>()?;
        let mut upstream = BTreeSet::new();
        for d in a["upstream"].as_array().context("upstream")? {
            ensure!(
                known.contains(digest(d)?) && upstream.insert(text(d)?),
                "CUT_UNSTABLE"
            );
        }
        let prev = previous(&mut tx).await?;
        let sid = Uuid::new_v4();
        let mut all = Pages::new();
        let mut parts = vec![];
        for producer in self.db.catalog["producers"].as_array().context("catalog")? {
            let stream = text(&producer["streamId"])?;
            parts.push(pages(
                sid,
                cut.members.get_mut(stream).context("stream")?,
                stream,
                &prev,
                &mut all,
            )?);
        }
        census::compare(&cut.summary["census"], &parts)?;
        same_predecessor(&parts, &prev)?;
        let closed = cut.closed;
        let closure = json!({"protectedFromStart":true,"admissionClosed":closed,"drained":closed,"fenced":closed,"checkpointDigest":cut.checkpoint});
        let manifest = json!({"catalog":self.db.catalog,"partitions":parts,"obligations":cut.obligations,"closure":closure,"gaps":cut.gaps});
        let end = self.expiry.min(now() + 1_800_000);
        let md = hash(&manifest)?;
        let candidate=self.candidate.issue(&json!({"wireProfile":"WTI/1","sourceId":"svc","sourceSnapshotId":sid,"barrierId":barrier,"roots":[cut.root],
    "domainId":self.db.domain,"mode":a["mode"],"view":"FULL","purpose":self.cfg.purpose,"catalogDigest":hash(&self.db.catalog)?,
    "cutDigest":hash(&json!([parts,cut.obligations,closure]))?,"manifestDigest":md,"policyVersion":"1","scopeDigest":scope,
    "closed":closed,"issuedAt":now().to_string(),"expiresAt":end.to_string()}))?;
        let result = json!({"candidate":candidate,"manifest":manifest});
        let data = self.vault.lock(
            &format!("cut:{sid}"),
            &encode(&json!({"result":result,"pages":all,"input":hash(a)?}))?,
        )?;
        sqlx::query("INSERT INTO wti.snapshot VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(barrier)
            .bind(sid)
            .bind(scope)
            .bind(end)
            .bind(md)
            .bind(&prev)
            .bind(data)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(result)
    }
    async fn dispatch(&self, b: &Value, expiry: i64) -> Result<(Value, i64)> {
        fields(
            b,
            "wireProfile action sourceId barrierId requestId context issuedAt expiresAt args",
        )?;
        let ctx = &b["context"];
        let mut scope = ctx.clone();
        let barrier = uuid(text(&b["barrierId"])?)?;
        let request = uuid(text(&b["requestId"])?)?;
        let release = uuid(text(&ctx["releaseId"])?)?;
        let delivery = uuid(text(&ctx["deliveryId"])?)?;
        ensure!(BTreeSet::from([barrier, request, release, delivery]).len() == 4);
        let names = scope.as_object_mut().context("context")?;
        names.remove("releaseId");
        let d = hash(&scope)?;
        scope.as_object_mut().unwrap().remove("deliveryId");
        let settling = if b["action"] == "release" {
            Some(uuid(text(&b["args"]["holdId"])?)?)
        } else {
            None
        };
        ensure!(
            scope == self.cfg.scope() && b["sourceId"] == "svc" && self.permitted(settling).await?
        );
        sqlx::query("INSERT INTO wti.request VALUES($1,$2)")
            .bind(request)
            .bind(release)
            .execute(&self.db.reader)
            .await
            .map_err(|_| anyhow!("CONFLICT"))?;
        let action = text(&b["action"])?;
        if action == "openInstanceSnapshot" {
            let r = self.open(b, barrier, &d).await?;
            let end = number(&r["candidate"]["body"]["expiresAt"])?;
            return Ok((r, end.min(expiry)));
        }
        let args = &b["args"];
        let sid = uuid(text(&args["sourceSnapshotId"])?)?;
        let mut tx = self.db.reader.begin().await?;
        let (expires, data): (i64, Vec<u8>) = sqlx::query_as(
            "SELECT expires,data FROM wti.snapshot WHERE barrier=$1 AND token=$2 AND scope=$3",
        )
        .bind(barrier)
        .bind(sid)
        .bind(&d)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(expires > now(), "SNAPSHOT_EXPIRED");
        let v = canonical(&self.vault.unlock(&format!("cut:{sid}"), data)?)?;
        let mut saved: serde_json::Map<String, Value> = serde_json::from_value(v)?;
        let cut = Bound {
            barrier,
            sid,
            expires,
            scope: d,
            result: saved.remove("result").context("result")?,
            pages: serde_json::from_value(saved.remove("pages").context("pages")?)?,
        };
        let result = match action {
            "readPartition" => cut.read(&mut tx, args).await?,
            "seal" => cut.seal(self, &mut tx, args).await?,
            "hold" => cut.hold(&mut tx, args, expiry).await?,
            "release" => cut.release(&mut tx, args).await?,
            _ => bail!("INVALID_ARGUMENT"),
        };
        let until = if action == "hold" {
            number(&result["expiresAt"])?
        } else {
            expiry.min(expires)
        };
        tx.commit().await?;
        Ok((result, until))
    }
    pub async fn exchange(&self, msg: &Call) -> Result<(Reply, i64, Option<Uuid>)> {
        ensure!(
            msg.method == "POST"
                && msg.body.len() <= LIMIT
                && !msg.headers.contains_key("x-wti-handoff"),
            "INVALID_ARGUMENT"
        );
        let packet = canonical(&msg.body).map_err(|_| anyhow!("INVALID_ARGUMENT"))?;
        let b = self.cfg.core_keys["REQUEST"].verify("REQUEST", &packet)?;
        let action = text(&b["action"])?;
        ensure!(
            msg.target == format!("/internal/wti/v1/{action}")
                && matches!(
                    action,
                    "openInstanceSnapshot" | "readPartition" | "seal" | "hold" | "release"
                ),
            "INVALID_ARGUMENT"
        );
        let outcome=async{
   let end=authenticate(&self.jwks,msg.token()?,&self.cfg.clients["source"],"workflow.read").await?;
   let (result,until)=self.dispatch(b,end.min(number(&b["expiresAt"])?)).await?;
   let settling=match action{
    "hold"=>Some(uuid(text(&result["holdId"])?)?),
    "release"=>Some(uuid(text(&b["args"]["holdId"])?)?),
    _=>None
   };
   let body=json!({"wireProfile":"WTI/1","action":action,"sourceId":"svc","barrierId":b["barrierId"],"requestId":b["requestId"],"requestDigest":hash(&packet)?,"result":result});
   let body=encode(&self.response.issue(&body)?)?;
   ensure!(body.len()<=LIMIT,"RESOURCE_LIMIT");
   Ok((Reply{body,code:200},until,settling))
  }.await;
        sqlx::query("INSERT INTO wti.access(id,request,principal,action,decision) VALUES(gen_random_uuid(),$1,$2,$3,$4)")
   .bind(b["requestId"].as_str().and_then(|s|uuid(s).ok())).bind(self.cfg.clients["source"].principal_id).bind(action)
   .bind(if outcome.is_ok(){"ALLOW"}else{"DENY"}).execute(&self.db.reader).await?;
        outcome
    }
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
