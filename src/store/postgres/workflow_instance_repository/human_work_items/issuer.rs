//! CTR-HWG-003. Neither a public endpoint nor a way to mint an Actor.
use super::{current, missing, projection, sha, view_tx, ApiError, MaterialAuthority, Tx};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Query {
    challenge: String,
    sub: Uuid,
    client_id: String,
    domain_id: Uuid,
    login_ref: Uuid,
    purpose: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    activation_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transition_id: Option<Uuid>,
}

pub(crate) struct Proof {
    pub tx: Tx<'static>,
    pub value: Value,
    pub challenge: String,
    pub expires: i64,
}

/// The caller keeps the publication locks until the paired issuer confirms
/// that its own issuance transaction has durably committed.
pub(crate) async fn begin_proof(
    pool: &PgPool,
    request: &[u8],
    client: &str,
    domain: Uuid,
    limit: i64,
    max: u32,
    authority: &MaterialAuthority,
) -> Result<Proof, ApiError> {
    let q: Query = serde_json::from_slice(request).map_err(|_| missing())?;
    let mut value = json!(q);
    if value != serde_json::from_slice::<Value>(request).map_err(|_| missing())?
        || !sha(&q.challenge)
        || q.sub.is_nil()
        || q.login_ref.is_nil()
        || q.domain_id != domain
        || q.client_id != client
        || domain.is_nil()
    {
        return Err(missing());
    }
    let mut tx = view_tx(pool, domain).await?;
    let (epoch, until, submit) = current(&mut tx, q.sub, domain, client).await?;
    let expires = until.min(limit);
    match (q.purpose.as_str(), q.activation_id, q.transition_id) {
        ("read", None, None) => {}
        ("submit", Some(id), Some(edge))
            if submit && !id.is_nil() && !edge.is_nil() && authority.permits_new(client) =>
        {
            let subject = projection::Subject {
                domain,
                principal: q.sub,
                epoch,
            };
            let task = projection::tasks(&mut tx, &subject, Some(id))
                .await?
                .pop()
                .ok_or_else(missing)?;
            value["option"] = task
                .grant_option(&mut tx, &subject, edge, max, authority)
                .await?;
        }
        _ => return Err(missing()),
    }
    if expires <= chrono::Utc::now().timestamp() {
        return Err(missing());
    }
    value["allowed"] = json!(true);
    value["grant_epoch"] = json!(epoch);
    value["expiresAt"] = json!(expires);
    Ok(Proof {
        tx,
        value,
        challenge: q.challenge,
        expires,
    })
}
