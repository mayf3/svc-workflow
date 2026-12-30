//! Only the original workbench can acquire/release a material lock. This
//! read-only adapter checks a fresh version or an existing durable lock through
//! a deployment-pinned local socket. Request data cannot choose the peer.
use super::{digest, sha};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Material {
    pub entity_id: String,
    pub revision: String,
    pub sha256: String,
}

impl Material {
    pub fn valid(&self) -> bool {
        let id = &self.entity_id;
        !id.is_empty()
            && id.len() <= 512
            && id != "."
            && id != ".."
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            && !self.revision.is_empty()
            && self.revision.len() <= 512
            && (self.revision == "0" || !self.revision.starts_with('0'))
            && self.revision.bytes().all(|b| b.is_ascii_digit())
            && sha(&self.sha256)
    }
}

#[derive(Clone, Default)]
pub(crate) struct MaterialAuthority {
    client: Option<reqwest::Client>,
    submit_client: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Verification {
    request_sha256: String,
    state: String,
}

impl MaterialAuthority {
    pub(crate) fn paired(
        submit_client: Option<String>,
        socket: Option<std::path::PathBuf>,
    ) -> Self {
        #[cfg(unix)]
        let client = socket.filter(|p| p.is_absolute()).and_then(|path| {
            reqwest::Client::builder()
                .unix_socket(path)
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(2))
                .build()
                .ok()
        });
        #[cfg(not(unix))]
        let client = {
            let _ = socket;
            None
        };
        Self {
            client,
            submit_client,
        }
    }

    // Removing this deployment pin stops new decisions while preserving lookup,
    // including reconciliation against an original lock held by the workbench.
    pub(super) fn permits_new(&self, client: &str) -> bool {
        self.submit_client.as_deref() == Some(client)
    }

    /// "held_until_reconciled" explicitly excludes lease/TTL-based locks.
    /// No proof is reusable, and no bearer or confirmation token is forwarded.
    pub(super) async fn verify(
        &self,
        material: &Material,
        domain: Uuid,
        activation: Uuid,
        hold: Option<(&str, &str, Uuid)>,
    ) -> bool {
        let Some(client) = &self.client else {
            return false;
        };
        let challenge = json!({"schema":"work-item-material/1","nonce":Uuid::new_v4(),
            "domainId":domain,"activationId":activation,"material":material,
            "hold":hold.map(|(action,key,lock)|json!({"action_digest":action,
                "idempotencyKey":key,"lockId":lock}))});
        let Ok(hash) = digest(&challenge) else {
            return false;
        };
        let Ok(mut response) = client
            .post("http://work-item.internal/verify")
            .json(&challenge)
            .send()
            .await
        else {
            return false;
        };
        if response.status() != reqwest::StatusCode::OK {
            return false;
        }
        let mut body = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) if body.len() + chunk.len() <= 1024 => {
                    body.extend_from_slice(&chunk)
                }
                Ok(None) => break,
                _ => return false,
            }
        }
        let Ok(reply) = serde_json::from_slice::<Verification>(&body) else {
            return false;
        };
        reply.request_sha256 == hash
            && reply.state
                == if hold.is_some() {
                    "held_until_reconciled"
                } else {
                    "current"
                }
    }
}
