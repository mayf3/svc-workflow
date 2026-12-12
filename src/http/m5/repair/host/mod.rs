//! M5-04B outbound client. No DB handle and no implicit retries. Callers own
//! the durable send CAS and must release all PG locks before entering here.
mod checks;
mod tools;
mod transport;
mod types;

use std::path::Path;
use transport::{Config, Op};
pub(crate) use types::{Check, Effect, Intent, Member, Target, A, B};
use types::{Observation, Report, Snapshot, Submitted};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostError {
    Config,
    Unavailable,
    Malformed,
    Mismatch,
    Expired,
    Unsupported,
    Rejected(&'static str),
}

impl HostError {
    pub(crate) fn unavailable(self) -> bool {
        matches!(self, Self::Config | Self::Unavailable | Self::Unsupported)
            || self.code().ends_with("_AUTHORITY_UNAVAILABLE")
    }

    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Config => "DELIVERY_HOST_UNCONFIGURED",
            Self::Unavailable => "DELIVERY_AUTHORITY_UNAVAILABLE",
            Self::Malformed => "DELIVERY_EVIDENCE_INVALID",
            Self::Mismatch => "DELIVERY_ANCHOR_MISMATCH",
            Self::Expired => "DELIVERY_ANCHOR_EXPIRED",
            Self::Unsupported => "CONDITIONAL_HOST_UNSUPPORTED",
            Self::Rejected(reason) => reason,
        }
    }
}

impl From<std::io::Error> for HostError {
    fn from(_: std::io::Error) -> Self {
        Self::Unavailable
    }
}

type Result<T> = std::result::Result<T, HostError>;

pub(crate) struct Adapter {
    cfg: Config,
}

impl Adapter {
    pub(crate) fn configured() -> Result<Self> {
        let path = std::env::var_os("WORKFLOW_M5_REPAIR_HOST_CONFIG").ok_or(HostError::Config)?;
        Self::from_file(Path::new(&path))
    }

    pub(crate) fn from_file(path: &Path) -> Result<Self> {
        Ok(Self {
            cfg: Config::load(path)?,
        })
    }

    pub(crate) async fn snapshot(&self, member: &Member) -> Result<Target> {
        let repo = self.cfg.repository(member)?;
        let reply: Snapshot = self.cfg.request(Op::Snapshot, member).await?;
        let target = &reply.target;
        if target.member != *member
            || !checks::digest(&target.proof_digest)
            || jcs_canonicalize::sha256_jcs_hex(&reply.proof).map_err(|_| HostError::Malformed)?
                != target.proof_digest
        {
            return Err(HostError::Mismatch);
        }
        target.live()?;
        reply.proof.validate(member, repo)?;
        self.cfg.verify_open(repo, member, &reply.proof).await?;
        target.live()?;
        Ok(reply.target)
    }

    pub(crate) async fn preflight(&self, target: &Target) -> Result<()> {
        target.live()?;
        if &self.snapshot(&target.member).await? != target {
            return Err(HostError::Mismatch);
        }
        Ok(())
    }

    /// The caller has already committed the one-use send permit. An error
    /// here, even a timeout or parse failure, grants NO new send permission.
    pub(crate) async fn compare_and_merge(&self, intent: &Intent) -> Result<()> {
        self.cfg.intent_repository(intent)?;
        self.preflight(&intent.target).await?;
        let ack: Submitted = self.cfg.request(Op::CompareAndMerge, intent).await?;
        if ack.intent != *intent || !ack.accepted {
            return Err(HostError::Mismatch);
        }
        Ok(())
    }

    async fn observe(&self, intent: &Intent, op: Op) -> Result<Effect> {
        let repo = self.cfg.intent_repository(intent)?;
        let reply: Observation = self.cfg.request(op, intent).await?;
        if reply.intent != *intent {
            return Err(HostError::Mismatch);
        }
        match reply.report {
            Report::Unknown {} => Ok(Effect::Unknown),
            Report::Queued { queue_id } if !queue_id.is_nil() && op == Op::ReadEffect => {
                self.preflight(&intent.target).await?;
                Ok(Effect::Queued)
            }
            Report::Absent {
                fence_id,
                permanent: true,
                effects: 0,
            } if !fence_id.is_nil() => Ok(Effect::FencedAbsent),
            Report::Merged {
                oid,
                merged_at,
                executor,
                execution_epoch,
            } => {
                let t = &intent.target;
                let ts = chrono::DateTime::parse_from_rfc3339(&merged_at)
                    .map_err(|_| HostError::Malformed)?
                    .timestamp();
                if !checks::oid(&oid)
                    || execution_epoch != t.epoch
                    || repo.executor != executor
                    || ts < t.issued_at
                    || ts >= t.expires_at
                    || ts > chrono::Utc::now().timestamp()
                {
                    return Err(HostError::Mismatch);
                }
                self.cfg
                    .verify_merge(repo, &t.member, &oid, &merged_at)
                    .await?;
                Ok(Effect::Confirmed { oid })
            }
            _ => Err(HostError::Malformed),
        }
    }

    pub(crate) async fn read_effect(&self, intent: &Intent) -> Result<Effect> {
        self.observe(intent, Op::ReadEffect).await
    }

    pub(crate) async fn fence_and_read(&self, intent: &Intent) -> Result<Effect> {
        // Never mint a fact solely from the response to a mutation.
        self.observe(intent, Op::FenceAndRead).await?;
        self.read_effect(intent).await
    }
}
