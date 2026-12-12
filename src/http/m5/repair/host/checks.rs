use super::transport::{Config, Repository};
use super::types::Proof;
use super::{Check, HostError, Intent, Member, Result, Target};
use std::collections::BTreeSet;

fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes().any(|b| b != b'0')
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(super) fn digest(s: &str) -> bool {
    hex(s, 64)
}
pub(super) fn oid(s: &str) -> bool {
    hex(s, 40) || hex(s, 64)
}
fn number(i: i64) -> bool {
    (1..=9_007_199_254_740_991).contains(&i)
}
fn label(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && s.trim() == s && !s.contains(char::is_control)
}
fn path(s: &str) -> bool {
    label(s)
        && !s.starts_with('/')
        && !s.contains('\\')
        && s.split('/').all(|p| !matches!(p, "" | "." | ".." | ".git"))
}
fn branch(s: &str) -> bool {
    s.starts_with("refs/heads/")
        && path(s)
        && !s.ends_with('.')
        && !s.contains("..")
        && s.split('/')
            .all(|p| !p.starts_with('.') && !p.ends_with(".lock"))
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/.-_".contains(&b))
}

fn names(checks: &[Check]) -> Result<BTreeSet<&Check>> {
    let set: BTreeSet<_> = checks.iter().collect();
    if set.is_empty()
        || set.len() != checks.len()
        || checks.len() > 128
        || set.iter().any(|c| !number(c.app_id) || !label(&c.context))
    {
        return Err(HostError::Rejected("POLICY_MALFORMED"));
    }
    Ok(set)
}

impl Config {
    pub(super) fn repository(&self, m: &Member) -> Result<&Repository> {
        let repo = self
            .repositories
            .iter()
            .find(|r| r.repo == m.repo && r.repo_id == m.repo_id && r.source_repo == m.source_repo)
            .ok_or(HostError::Mismatch)?;
        if !number(m.repo_id)
            || !number(m.pr)
            || !branch(&m.head_ref)
            || m.source_repo.split('/').count() != 2
            || !path(&m.source_repo)
            || !m
                .source_repo
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
            || !oid(&m.required_base)
            || !oid(&m.candidate_head)
            || m.required_base == m.candidate_head
            || !label(&m.artifact_id)
            || !digest(&m.artifact_digest)
            || m.domain_id.is_nil()
            || m.owner.is_nil()
            || !number(m.policy_revision)
            || !digest(&m.binding_digest)
            || m.mode != "modern"
            || !number(m.mode_epoch)
            || !number(m.authority_epoch)
            || !label(&repo.executor)
            || !label(&repo.builder)
        {
            return Err(HostError::Malformed);
        }
        names(&m.required)?;
        Ok(repo)
    }

    pub(super) fn intent_repository(&self, i: &Intent) -> Result<&Repository> {
        i.target.validate()?;
        if !digest(&i.plan_digest) || i.intent_id.is_nil() {
            return Err(HostError::Malformed);
        }
        self.repository(&i.target.member)
    }
}

impl Target {
    fn validate(&self) -> Result<()> {
        if !number(self.epoch)
            || !number(self.issued_at)
            || !number(self.expires_at)
            || self.expires_at <= self.issued_at
            || !digest(&self.proof_digest)
        {
            return Err(HostError::Malformed);
        }
        Ok(())
    }

    pub(crate) fn live(&self) -> Result<()> {
        self.validate()?;
        if !(self.issued_at..self.expires_at).contains(&chrono::Utc::now().timestamp()) {
            return Err(HostError::Expired);
        }
        Ok(())
    }
}

impl Proof {
    pub(super) fn validate(&self, m: &Member, r: &Repository) -> Result<()> {
        if !(self.atomic_full_anchor
            && self.revocation_barrier
            && self.queue_barrier
            && self.single_writer)
        {
            return Err(HostError::Unsupported);
        }
        if self.authorized_domain != m.domain_id
            || self.authorized_owner != m.owner
            || self.referenced_domains != [m.domain_id]
            || self.referenced_owners != [m.owner]
            || !self.business_isolated
            || !self.delivery_only
            || !self.diff_complete
            || !digest(&self.process_baseline_digest)
            || self.process_baseline_digest != self.observed_process_digest
            || self.changed_paths.is_empty()
            || self.changed_paths.len() > 512
            || self.changed_paths.iter().any(|p| {
                !path(p)
                    || p.starts_with(".github/workflows/")
                    || p == "scripts/ops_inventory/validate.py"
            })
        {
            return Err(HostError::Rejected("DELIVERY_GUARD_FAILED"));
        }
        if self.builder != r.builder
            || self.executor != r.executor
            || !self.execution_approved
            || !self.approved
            || !label(&self.author)
            || !label(&self.reviewer)
            || self.author.eq_ignore_ascii_case(&self.reviewer)
            || self.reviewer.eq_ignore_ascii_case(&self.executor)
            || self.author.eq_ignore_ascii_case(&self.executor)
            || !digest(&self.approval_digest)
            || self.review_head != m.candidate_head
            || self.artifact_id != m.artifact_id
            || !digest(&self.tested_digest)
            || !oid(&self.tested_head)
            || self.tested_repo_id != m.repo_id
            || !number(self.build_id)
        {
            return Err(HostError::Rejected("DELIVERY_PROVENANCE_MISMATCH"));
        }
        // Let ADG decide set containment. Never copy required checks into passed.
        if !self.protection_complete
            || !self.checks_complete
            || !digest(&self.policy_digest)
            || self.policy_digest
                != jcs_canonicalize::sha256_jcs_hex(&self.provider_policy)
                    .map_err(|_| HostError::Malformed)?
            || self.runs.len() > 256
            || names(&self.provider_policy)? != names(&m.required)?
        {
            return Err(HostError::Rejected("POLICY_AUTHORITY_MISMATCH"));
        }
        let mut ids = BTreeSet::new();
        let mut checks = BTreeSet::new();
        for run in &self.runs {
            if !number(run.run_id)
                || !ids.insert(run.run_id)
                || !checks.insert(&run.check)
                || !number(run.check.app_id)
                || !label(&run.check.context)
                || run.head != m.candidate_head
                || run.repo_id != m.repo_id
                || !run.current
            {
                return Err(HostError::Rejected("CHECK_PROVENANCE_INVALID"));
            }
        }
        Ok(())
    }
}
