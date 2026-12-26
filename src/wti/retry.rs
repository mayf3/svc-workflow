//! One reproducible response in the isolated fixture. The authenticated
//! request is already durable. No application transaction is started until
//! the original transport makes a separately authenticated second send.
use super::ipc::Call;
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub(super) enum TransportCase {
    #[default]
    Normal,
    FirstTransition,
}

pub(super) const RESPONSE: &[u8] =
    br#"{"error":{"code":"isolated_retry","message":"one test rejection"}}"#;

#[derive(sqlx::FromRow)]
struct Entry {
    launch: Uuid,
    encrypted: Vec<u8>,
    binding_hash: String,
    code: Option<i32>,
    decision: Option<String>,
    response_hash: Option<String>,
    untouched: bool,
}

async fn entries(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    route: &str,
) -> Result<Vec<Entry>> {
    Ok(sqlx::query_as(
        "SELECT e.launch,p.encrypted,e.binding_hash,o.code,o.decision,o.response_hash,
         NOT EXISTS (SELECT FROM wti.delta d WHERE d.launch=e.launch) AND
         NOT EXISTS (SELECT FROM wti.consumption c WHERE c.launch=e.launch) AS untouched
         FROM wti.entry e LEFT JOIN wti.payload p USING(launch)
         LEFT JOIN wti.outcome o USING(launch)
         WHERE e.actor=$1 AND e.route=$2 ORDER BY e.ordinal LIMIT 3",
    )
    .bind(actor)
    .bind(route)
    .fetch_all(&mut **tx)
    .await?)
}

fn check_pair(first: &Value, next: &Value) -> Result<()> {
    for body in [first, next] {
        for key in ["invocationId", "launchId"] {
            uuid(text(&body[key])?)?;
        }
        ensure!(body["senderKey"].is_array());
    }
    ensure!(
        first["attemptOrdinal"] == "1"
            && first.get("retryOf").is_some()
            && first["retryOf"].is_null()
            && next["attemptOrdinal"] == "2"
            && next["retryOf"] == first["invocationId"]
    );
    for name in [
        "routeId",
        "operationId",
        "actorPrincipalId",
        "inputDigest",
        "sender",
        "recipient",
        "producerEpoch",
        "rootSet",
        "tenantId",
        "environmentId",
    ] {
        ensure!(!first[name].is_null() && first[name] == next[name]);
    }
    ensure!(
        first["launchId"] != next["launchId"]
            && first["invocationId"] != next["invocationId"]
            && first["senderKey"] != next["senderKey"]
    );
    Ok(())
}

impl Entry {
    fn packet(&self, vault: &Vault, client: &Client, key: &str) -> Result<Value> {
        let data =
            canonical(&vault.unlock(&format!("entry:{}", self.launch), self.encrypted.clone())?)?;
        let packet = &data["packet"];
        let b = &packet["body"];
        let digest = bytes(&un64(text(&data["body"])?)?);
        ensure!(
            !key.is_empty()
                && b["inputDigest"] == digest
                && b["launchId"] == self.launch.to_string()
                && b["actorPrincipalId"] == client.principal_id.to_string()
        );
        // Reconstruct the original ingress commitment without exporting
        // the idempotency key into a source object or a receipt.
        ensure!(
            hash(&json!([
                hash(packet)?,
                digest,
                client.principal_id,
                client.client_id,
                b["routeId"],
                key,
                "application/json"
            ]))? == self.binding_hash
        );
        Ok(b.clone())
    }
    fn rejected(&self) -> Result<()> {
        ensure!(
            self.untouched
                && self.code == Some(401)
                && self.decision.as_deref() == Some("REJECTED")
                && self.response_hash.as_deref() == Some(bytes(RESPONSE).as_str())
        );
        Ok(())
    }
}

impl Service {
    pub(super) async fn reject_initial(
        &self,
        call: &Call,
        b: &Value,
        launch: Uuid,
    ) -> Result<bool> {
        let key = call.header("idempotency-key")?;
        ensure!(!key.is_empty() && call.header("content-type")? == "application/json");
        let mut tx = self.db.append.begin().await?;
        let history = entries(
            &mut tx,
            self.cfg.clients["assignee"].principal_id,
            &call.route(),
        )
        .await?;
        tx.commit().await?;
        let current = history.last().context("UNKNOWN")?;
        ensure!(
            current.launch == launch
                && current.code.is_none()
                && current.untouched
                && current.packet(&self.vault, &self.cfg.clients["assignee"], key)? == *b
        );
        match history.as_slice() {
            [_] => {
                ensure!(b["attemptOrdinal"] == "1" && b["retryOf"].is_null());
                Ok(true)
            }
            [first, _] => {
                first.rejected()?;
                check_pair(
                    &first.packet(&self.vault, &self.cfg.clients["assignee"], key)?,
                    b,
                )?;
                Ok(false)
            }
            _ => bail!("UNKNOWN"),
        }
    }

    // Independently repeat the comparison under the verifier's transaction,
    // using the immutable native receipt key of the sole applied command.
    pub(super) async fn verify_retry(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        root: Uuid,
        terminal: bool,
    ) -> Result<()> {
        let actor = self.cfg.clients["assignee"].principal_id;
        let route = format!("POST /internal/v1/workflow-instances/{root}/transitions");
        let history = entries(tx, actor, &route).await?;
        if !terminal && history.is_empty() {
            return Ok(());
        }
        let [first, next] = history.as_slice() else {
            bail!("UNKNOWN")
        };
        first.rejected()?;
        ensure!(
            !next.untouched
                && next.code == Some(200)
                && next.decision.as_deref() == Some("APPLIED")
        );
        let keys: Vec<String> = sqlx::query_scalar(
            "SELECT r.idempotency_key FROM wti.delta d
             JOIN wti.consumption c ON c.launch=d.launch AND c.tx=d.tx
             JOIN workflow_command_receipts r ON d.native_key=r.command_id
             WHERE d.native_table='workflow_command_receipts' AND d.operation='INSERT'
             AND d.launch=$1 AND r.principal_id=$2 AND r.receipt_status='COMPLETED'
             AND r.command_type='EXECUTE_WORKFLOW_TRANSITION'",
        )
        .bind(next.launch)
        .bind(actor)
        .fetch_all(&mut **tx)
        .await?;
        let [key] = keys.as_slice() else {
            bail!("UNKNOWN")
        };
        let client = &self.cfg.clients["assignee"];
        check_pair(
            &first.packet(&self.vault, client, key)?,
            &next.packet(&self.vault, client, key)?,
        )
    }
}

#[cfg(test)]
#[path = "retry_tests.rs"]
mod tests;
