//! Versioned, closed V1 wire. Typed deserialization sees duplicate keys before
//! any map conversion. In particular, explicit null never means "absent".
use super::*;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

pub(super) const MAX_NUMBER: i64 = 9_007_199_254_740_991;

pub(super) fn parse_uuid(s: &str) -> Result<Uuid, Failure> {
    Uuid::parse_str(s)
        .ok()
        .filter(|v| !v.is_nil() && v.to_string() == s)
        .ok_or(Failure::Bad)
}

fn id<'de, D: Deserializer<'de>>(d: D) -> Result<Uuid, D::Error> {
    parse_uuid(&String::deserialize(d)?).map_err(|_| D::Error::custom("invalid UUID"))
}

// Extract only an unambiguous one-use coordinate. Malformed actions, bad
// bindings and unknown fields are still rejected by the closed parser below.
// Do not accept duplicate coordinates or positional arrays for reservation.
#[derive(Deserialize)]
pub(super) struct Coordinate {
    #[serde(deserialize_with = "id")]
    pub domain_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub correlation_id: Uuid,
}

impl Coordinate {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            return None;
        }
        serde_json::from_slice(bytes).ok()
    }
}

fn text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let s = String::deserialize(d)?;
    if s.trim().is_empty() {
        return Err(D::Error::custom("empty"));
    }
    Ok(s)
}

fn version<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let v = u64::deserialize(d)?;
    if v == 0 || v > MAX_NUMBER as u64 {
        return Err(D::Error::custom("unsafe version"));
    }
    Ok(v as i64)
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    #[serde(deserialize_with = "id")]
    pub issuer_principal_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub recipient_principal_id: Uuid,
    #[serde(deserialize_with = "text")]
    pub purpose: String,
    #[serde(deserialize_with = "text")]
    pub target_session_id: String,
    #[serde(deserialize_with = "version")]
    pub authority_epoch: i64,
    #[serde(deserialize_with = "version")]
    pub workflow_state_version: i64,
    pub issued_at: String,
    pub expires_at: String,
    pub max_hop: u8,
}

impl Binding {
    pub fn window(&self) -> Result<(DateTime<Utc>, DateTime<Utc>), Failure> {
        let parse = |s: &str| {
            if !s.ends_with('Z') || s.as_bytes().get(10) != Some(&b'T') {
                return Err(Failure::Bad);
            }
            DateTime::parse_from_rfc3339(s)
                .map(|t| t.with_timezone(&Utc))
                .map_err(|_| Failure::Bad)
        };
        Ok((parse(&self.issued_at)?, parse(&self.expires_at)?))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Precheck {
    #[serde(deserialize_with = "id")]
    pub domain_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub correlation_id: Uuid,
    pub action: Action,
    #[serde(deserialize_with = "id")]
    pub actor_principal_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub root_instance_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub instance_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub visit_id: Uuid,
}

#[derive(Clone, Copy, Deserialize)]
pub(super) enum Action {
    #[serde(rename = "workflow_instance_detail")]
    Detail,
    #[serde(rename = "fresh-read")]
    Fresh,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Consume {
    #[serde(deserialize_with = "id")]
    pub domain_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub correlation_id: Uuid,
    pub action: ConsumeAction,
    #[serde(deserialize_with = "id")]
    pub actor_principal_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub root_instance_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub instance_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub visit_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub request_id: Uuid,
    pub binding: Binding,
    pub content_digest: String,
}

#[derive(Deserialize)]
pub(super) enum ConsumeAction {
    #[serde(rename = "consume")]
    Consume,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Verify {
    #[serde(deserialize_with = "id")]
    pub domain_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub correlation_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub probe_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub request_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub decision_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub actor_principal_id: Uuid,
    #[serde(deserialize_with = "id")]
    pub instance_id: Uuid,
    pub operation: DetailOnly,
}

#[derive(Deserialize)]
pub(super) enum DetailOnly {
    #[serde(rename = "workflow_instance_detail")]
    Detail,
}

pub(super) enum Call {
    Detail {
        domain: Uuid,
        instance: Uuid,
        binding: Uuid,
        probe: bool,
    },
    Check(Precheck),
    Consume(Box<Consume>),
    Verify(Verify, bool),
}

pub(super) fn one<'a>(headers: &'a HeaderMap, key: &str) -> Result<&'a str, Failure> {
    let mut items = headers.get_all(key).iter();
    let item = items.next().ok_or(Failure::Bad)?;
    if items.next().is_some() {
        return Err(Failure::Bad);
    }
    item.to_str().map_err(|_| Failure::Bad)
}

impl Call {
    pub fn get(h: &HeaderMap, target: &str, valid: bool) -> Result<Self, Failure> {
        if !valid
            || h.keys().any(|k| {
                k.as_str().starts_with("workflow-m5-")
                    && !matches!(
                        k.as_str(),
                        "workflow-m5-mode" | "workflow-m5-domain" | "workflow-m5-binding"
                    )
            })
        {
            return Err(Failure::Bad);
        }
        Ok(Self::Detail {
            domain: parse_uuid(one(h, "workflow-m5-domain")?)?,
            instance: parse_uuid(target)?,
            binding: parse_uuid(one(h, "workflow-m5-binding")?)?,
            probe: match one(h, "workflow-m5-mode")? {
                "snapshot-v1" => false,
                "probe-v1" => true,
                _ => return Err(Failure::Bad),
            },
        })
    }

    pub fn post(h: &HeaderMap, path: &str, body: &[u8]) -> Result<Self, Failure> {
        if negotiated(h)
            || !one(h, "content-type")?
                .split(';')
                .next()
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
        {
            return Err(Failure::Bad);
        }
        // Serde's data model also permits positional structs and unit
        // variants written as one-key maps. V1 permits neither. This pass is
        // only a shape guard: typed parsing below still sees the raw bytes.
        let shape: serde_json::Value = serde_json::from_slice(body).map_err(|_| Failure::Bad)?;
        if !shape.is_object()
            || shape.get("binding").is_some_and(|v| !v.is_object())
            || ["operation", "action"]
                .iter()
                .any(|k| shape.get(*k).is_some_and(|v| !v.is_string()))
        {
            return Err(Failure::Bad);
        }
        match path {
            "/internal/v1/m5/decisions" => {
                if let Ok(check) = serde_json::from_slice::<Precheck>(body) {
                    return Ok(Self::Check(check));
                }
                let c: Consume = serde_json::from_slice(body).map_err(|_| Failure::Bad)?;
                let ConsumeAction::Consume = c.action;
                c.binding.window()?;
                if c.content_digest.len() != 64
                    || !c
                        .content_digest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return Err(Failure::Bad);
                }
                Ok(Self::Consume(Box::new(c)))
            }
            "/internal/v1/m5/denial-verifications/existence"
            | "/internal/v1/m5/denial-verifications/denial" => {
                let q: Verify = serde_json::from_slice(body).map_err(|_| Failure::Bad)?;
                let DetailOnly::Detail = q.operation;
                Ok(Self::Verify(q, path.ends_with("/existence")))
            }
            _ => Err(Failure::Bad),
        }
    }
}
