use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub(crate) const A: &str = "mayf3/mayf3-hybrid-workbench";
pub(crate) const B: &str = "mayf3/it-ops-control-plane";
pub(super) const VERSION: &str = "m5-conditional-delivery-v1";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Check {
    pub context: String,
    pub app_id: i64,
}

/// Only assembled from an approved Svc plan. No command or path comes from the caller.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Member {
    pub repo: String,
    pub repo_id: i64,
    pub pr: i64,
    pub source_repo: String,
    pub head_ref: String,
    pub required_base: String,
    pub candidate_head: String,
    pub artifact_id: String,
    pub artifact_digest: String,
    pub domain_id: Uuid,
    pub owner: Uuid,
    pub policy_revision: i64,
    pub required: Vec<Check>,
    pub binding_digest: String,
    pub mode: String,
    pub mode_epoch: i64,
    pub authority_epoch: i64,
}

/// The proof is independently fetched. Only its JCS digest crosses into the intent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    pub member: Member,
    pub epoch: i64,
    pub issued_at: i64,
    pub expires_at: i64,
    pub proof_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Intent {
    pub intent_id: Uuid,
    pub target: Target,
    pub plan_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    Unknown,
    Queued,
    FencedAbsent,
    Confirmed { oid: String },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    pub check: Check,
    pub run_id: i64,
    pub repo_id: i64,
    pub head: String,
    pub current: bool,
    pub conclusion: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Proof {
    pub provider_policy: Vec<Check>,
    pub protection_complete: bool,
    pub policy_digest: String,
    pub checks_complete: bool,
    pub runs: Vec<Run>,
    pub builder: String,
    pub build_id: i64,
    pub artifact_id: String,
    pub tested_digest: String,
    pub tested_head: String,
    pub tested_repo_id: i64,
    pub review_head: String,
    pub author: String,
    pub reviewer: String,
    pub approved: bool,
    pub approval_digest: String,
    pub executor: String,
    pub execution_approved: bool,
    pub atomic_full_anchor: bool,
    pub revocation_barrier: bool,
    pub queue_barrier: bool,
    pub single_writer: bool,
    pub process_baseline_digest: String,
    pub observed_process_digest: String,
    pub business_isolated: bool,
    pub authorized_domain: Uuid,
    pub authorized_owner: Uuid,
    pub referenced_domains: Vec<Uuid>,
    pub referenced_owners: Vec<Uuid>,
    pub diff_complete: bool,
    pub diff_digest: String,
    pub changed_paths: Vec<String>,
    pub delivery_only: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    pub target: Target,
    pub proof: Proof,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "state", deny_unknown_fields)]
pub(super) enum Report {
    #[serde(rename = "UNKNOWN")]
    Unknown {},
    #[serde(rename = "QUEUED")]
    Queued { queue_id: Uuid },
    #[serde(rename = "FENCED_ABSENT")]
    Absent {
        fence_id: Uuid,
        permanent: bool,
        effects: i64,
    },
    #[serde(rename = "MERGED")]
    Merged {
        oid: String,
        merged_at: String,
        executor: String,
        execution_epoch: i64,
    },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Observation {
    pub intent: Intent,
    pub report: Report,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Submitted {
    pub intent: Intent,
    pub accepted: bool,
}
