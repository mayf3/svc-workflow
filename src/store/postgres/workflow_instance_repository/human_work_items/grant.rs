//! CTR-HWG-001. The installer supplies the authenticated operator, target
//! and independently pinned approval on fd 3. Stdin is untrusted.
use super::super::command_receipt;
use super::{digest, sha, Tx};
use crate::store::postgres::publication;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{io::Read, time::Duration};
use uuid::Uuid;
const CMD: &str = "MANAGE_HUMAN_WORK_ITEM_GRANT";
const LIMIT: i64 = 9_007_199_254_740_991;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    domain_id: Uuid,
    principal_id: Uuid,
    client_id: String,
    idempotency_key: String,
    previous_epoch: i64,
    permission: String,
    expires_at: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Approval {
    operator_id: Uuid,
    reviewer_id: Uuid,
    database: String,
    cluster_id: String,
    role: String,
    request_sha256: String,
    not_before: i64,
    expires_at: i64,
}

fn setting(k: &str) -> Result<String> {
    std::env::var(format!("WORKFLOW_WORK_ITEM_JOB_{k}"))
        .ok()
        .filter(|s| !s.is_empty() && !s.chars().any(|c| c.is_control() || c.is_whitespace()))
        .ok_or("missing installer binding")
}

fn bounded(r: impl Read) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    r.take(8193)
        .read_to_end(&mut bytes)
        .map_err(|_| "input unavailable")?;
    if bytes.is_empty() || bytes.len() > 8192 {
        return Err("bad input length");
    }
    Ok(bytes)
}

fn inputs() -> Result<(Approval, Request)> {
    let approval =
        bounded(std::fs::File::open("/dev/fd/3").map_err(|_| "missing protected approval")?)?;
    if format!("{:x}", Sha256::digest(&approval)) != setting("APPROVAL_SHA256")? {
        return Err("wrong approval");
    }
    let a: Approval = serde_json::from_slice(&approval).map_err(|_| "bad approval")?;
    let bytes = bounded(std::io::stdin().lock())?;
    let r: Request = serde_json::from_slice(&bytes).map_err(|_| "bad request")?;
    let raw: Value = serde_json::from_slice(&bytes).map_err(|_| "bad request")?;
    if json!(r) != raw
        || r.domain_id.is_nil()
        || r.principal_id.is_nil()
        || r.client_id.is_empty()
        || r.client_id.len() > 96
        || !r
            .client_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        || r.idempotency_key.is_empty()
        || r.idempotency_key.len() > 128
        || !r.idempotency_key.bytes().all(|b| b.is_ascii_graphic())
        || !(0..LIMIT).contains(&r.previous_epoch)
        || !matches!(
            (r.permission.as_str(), r.expires_at),
            ("read" | "submit", Some(1..=LIMIT)) | ("revoke", None)
        )
        || (r.permission == "revoke" && r.previous_epoch == 0)
    {
        return Err("request out of scope");
    }
    let hash = digest(&json!([
        CMD,
        "v1",
        a.cluster_id,
        a.database,
        a.role,
        a.operator_id,
        raw
    ]))
    .map_err(|_| "non-canonical request")?;
    if a.operator_id.is_nil()
        || a.reviewer_id.is_nil()
        || a.operator_id == a.reviewer_id
        || a.reviewer_id == r.principal_id
        || a.operator_id.to_string() != setting("OPERATOR_ID")?
        || a.reviewer_id.to_string() != setting("REVIEWER_ID")?
        || a.database != setting("DATABASE")?
        || a.cluster_id != setting("CLUSTER_ID")?
        || a.role != setting("ROLE")?
        || !sha(&a.request_sha256)
        || hash != a.request_sha256
        || !(1..=LIMIT).contains(&a.not_before)
        || !(a.not_before..=LIMIT).contains(&a.expires_at)
    {
        return Err("unapproved request");
    }
    Ok((a, r))
}

async fn valid(tx: &mut Tx<'_>, a: &Approval) -> Result<()> {
    let valid: bool = sqlx::query_scalar(
        "SELECT NOT pg_is_in_recovery() AND inet_server_addr() IS NULL
           AND current_database()=$1 AND current_user=$2 AND session_user=$2
           AND current_setting('role')='none'
           AND (SELECT system_identifier::text FROM pg_control_system())=$3
           AND extract(epoch FROM clock_timestamp()) >= $4::bigint
           AND extract(epoch FROM clock_timestamp()) < $5::bigint",
    )
    .bind(&a.database)
    .bind(&a.role)
    .bind(&a.cluster_id)
    .bind(a.not_before)
    .bind(a.expires_at)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| "target unverifiable")?;
    if !valid {
        return Err("wrong primary, role or approval window");
    }
    Ok(())
}

async fn apply(tx: &mut Tx<'_>, a: &Approval, r: &Request) -> Result<Value> {
    valid(tx, a).await?;
    let id = Uuid::new_v4();
    let own = command_receipt::try_insert_receipt(
        tx,
        id,
        a.operator_id,
        &r.idempotency_key,
        CMD,
        &a.request_sha256,
    )
    .await
    .map_err(|_| "receipt unavailable")?;
    publication::domain(tx, r.domain_id)
        .await
        .map_err(|_| "domain unavailable")?;
    if own.is_none() {
        let (body, hash): (Value, String) = sqlx::query_as(
            "SELECT c.response_body,c.response_digest FROM workflow_command_receipts c
              JOIN workflow_human_work_item_grants g USING(command_id)
              WHERE c.principal_id=$1 AND c.idempotency_key=$2 AND c.command_type=$3
                AND c.request_hash=$4 AND c.receipt_status='COMPLETED' AND c.response_status=200",
        )
        .bind(a.operator_id)
        .bind(&r.idempotency_key)
        .bind(CMD)
        .bind(&a.request_sha256)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| "pending or conflicting receipt")?;
        if digest(&body).map_err(|_| "invalid receipt")? != hash {
            return Err("invalid receipt");
        }
        return Ok(body);
    }
    let permitted: bool = sqlx::query_scalar(
        "SELECT count(*)=2 FROM principals p WHERE principal_id IN ($1,$2)
           AND p.enabled AND NOT EXISTS (SELECT FROM workflow_identity_successor_lines
             WHERE source_principal_id=p.principal_id)",
    )
    .bind(a.operator_id)
    .bind(a.reviewer_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| "job unavailable")?;
    if !permitted {
        return Err("inactive job authority");
    }
    let epoch:i64=sqlx::query_scalar(
        "INSERT INTO workflow_human_work_item_grants
         (command_id,domain_id,principal_id,client_id,previous_epoch,eligibility_epoch,permission,expires_at)
         SELECT $1,d.domain_id,p.principal_id,$4,$5,e.eligibility_epoch,$6,$7
           FROM domains d JOIN workflow_m5_epochs e USING(domain_id)
           JOIN principals p ON p.principal_id=$3
           WHERE d.domain_id=$2 AND $5=COALESCE((
              SELECT max(grant_epoch) FROM workflow_human_work_item_grants
              WHERE domain_id=$2 AND principal_id=$3 AND client_id=$4),0)
            AND ($6='revoke' OR (d.enabled AND p.enabled AND p.principal_type='HUMAN'
                 AND NOT EXISTS (SELECT FROM workflow_identity_successor_lines WHERE source_principal_id=$3)
                 AND $7::bigint>extract(epoch FROM clock_timestamp())))
         RETURNING grant_epoch")
        .bind(id).bind(r.domain_id).bind(r.principal_id).bind(&r.client_id)
        .bind(r.previous_epoch).bind(&r.permission).bind(r.expires_at)
        .fetch_one(&mut **tx).await.map_err(|_|"inactive subject, expiry or stale predecessor")?;
    let out = json!({"commandId":id,"grantEpoch":epoch,"permission":r.permission,
        "expiresAt":r.expires_at,"requestSha256":a.request_sha256,"reviewerId":a.reviewer_id});
    let hash = digest(&out).map_err(|_| "invalid receipt")?;
    command_receipt::complete_receipt(tx, id, 200, &out, &hash)
        .await
        .map_err(|_| "receipt failed")?;
    Ok(out)
}

pub async fn run_installed_job() -> Result<Value> {
    let (a, r) = inputs()?;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(4))
        .connect(&setting("DATABASE_URL")?)
        .await
        .map_err(|_| "job database unavailable")?;
    let mut tx = pool.begin().await.map_err(|_| "database unavailable")?;
    for sql in [
        "SET LOCAL search_path=pg_catalog,public,pg_temp",
        "SET LOCAL lock_timeout='2s'",
        "SET LOCAL statement_timeout='4s'",
    ] {
        sqlx::query(sql)
            .execute(&mut *tx)
            .await
            .map_err(|_| "setup failed")?;
    }
    let result = apply(&mut tx, &a, &r).await?;
    valid(&mut tx, &a).await?;
    tx.commit()
        .await
        .map_err(|_| "commit uncertain, check original key")?;
    Ok(result)
}
