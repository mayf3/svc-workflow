//! CTR-HWI-001/003. Dedicated, non-delegable credentials. These types are
//! deliberately not convertible into an ordinary execution principal.
use super::{AuthV1CanaryConfig, JwksVerifier};
use crate::http::error::ApiError;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Attestation {
    iss: String,
    aud: String,
    sub: String,
    client_id: String,
    principal_type: String,
    token_use: String,
    r#type: String,
    version: String,
    scope: String,
    jti: String,
    domain_id: Uuid,
    grant_epoch: i64,
    iat: i64,
    nbf: i64,
    exp: i64,
}

pub(crate) struct Actor {
    pub principal: Uuid,
    pub client: String,
    pub domain: Uuid,
    pub epoch: i64,
    pub submit: bool,
    pub expires: i64,
    issued: i64,
    attestation_id: String,
    issuer: String,
    audience: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Confirmation {
    pub iss: String,
    aud: String,
    sub: String,
    client_id: String,
    principal_type: String,
    token_use: String,
    r#type: String,
    version: String,
    pub jti: String,
    domain_id: Uuid,
    grant_epoch: i64,
    pub activation_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub definition_version_id: Uuid,
    pub node_visit_id: Uuid,
    pub transition_id: Uuid,
    pub expected_state_version: i32,
    pub idempotency_key: String,
    pub action_digest: String,
    pub material_lock_id: Option<Uuid>,
    pub entity_id: Option<String>,
    pub revision: Option<String>,
    pub sha256: Option<String>,
    pub submission_digest: Option<String>,
    iat: i64,
    nbf: i64,
    pub exp: i64,
}

fn invalid() -> ApiError {
    ApiError::unauthorized(
        "invalid_work_item_credential",
        "invalid work item credential",
    )
}

fn valid_id(s: &str) -> bool {
    (16..=128).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_graphic())
}

fn valid_times(iat: i64, nbf: i64, exp: i64) -> bool {
    let now = Utc::now().timestamp();
    0 < iat && iat == nbf && iat <= now && now < exp && exp.saturating_sub(iat) <= 60
}

impl JwksVerifier {
    pub(crate) async fn work_item_actor(
        &self,
        token: &str,
        config: &AuthV1CanaryConfig,
    ) -> Result<Actor, ApiError> {
        let c: Attestation =
            serde_json::from_value(self.verify_rs256_value(token).await?).map_err(|_| invalid())?;
        let principal = Uuid::parse_str(&c.sub).map_err(|_| invalid())?;
        if c.token_use != "workflow_work_item_human"
            || c.principal_type != "human"
            || c.r#type != "work_item_attestation"
            || c.version != "hwi/1"
            || !valid_id(&c.jti)
            || c.client_id.is_empty()
            || c.client_id.len() > 96
            || !c.client_id.bytes().all(|c| c.is_ascii_graphic())
            || c.iss.is_empty()
            || c.iss.len() > 256
            || c.aud.is_empty()
            || c.sub != principal.to_string()
            || principal.is_nil()
            || c.domain_id.is_nil()
            || !(1..=9_007_199_254_740_991).contains(&c.grant_epoch)
            || !valid_times(c.iat, c.nbf, c.exp)
        {
            return Err(invalid());
        }
        if (!config.allowed_client_id.is_empty() && config.allowed_client_id != c.client_id)
            || (!config.allowed_sub.is_empty() && config.allowed_sub != c.sub)
        {
            return Err(ApiError::forbidden());
        }
        let submit = match c.scope.as_str() {
            "workflow.work_item.read" => false,
            "workflow.work_item.read workflow.work_item.submit" => true,
            _ => return Err(ApiError::forbidden()),
        };
        Ok(Actor {
            principal,
            client: c.client_id,
            domain: c.domain_id,
            epoch: c.grant_epoch,
            issuer: c.iss,
            audience: c.aud,
            submit,
            expires: c.exp,
            issued: c.iat,
            attestation_id: c.jti,
        })
    }

    pub(crate) async fn work_item_confirmation(
        &self,
        token: &str,
        actor: &Actor,
    ) -> Result<Confirmation, ApiError> {
        let c: Confirmation =
            serde_json::from_value(self.verify_rs256_value(token).await?).map_err(|_| invalid())?;
        if c.iss != actor.issuer
            || c.aud != actor.audience
            || c.sub != actor.principal.to_string()
            || c.client_id != actor.client
            || c.domain_id != actor.domain
            || c.grant_epoch != actor.epoch
            || c.iat != actor.issued
            || c.exp != actor.expires
            || c.jti == actor.attestation_id
            || c.token_use != "work_item_confirmation"
            || c.r#type != "work_item_confirmation"
            || c.version != "hwi/1"
            || c.principal_type != "human"
            || !valid_id(&c.jti)
            || !valid_times(c.iat, c.nbf, c.exp)
        {
            return Err(invalid());
        }
        Ok(c)
    }
}
