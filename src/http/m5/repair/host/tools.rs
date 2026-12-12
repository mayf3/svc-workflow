//! Private, bounded read-only subprocesses. Never inherit Git, gh, shell,
//! proxy or credential settings. The configured gh executable is the trusted
//! read-only provider, distinct from the conditional execution channel.
use super::transport::{closed_json, Config, Repository};
use super::types::Proof;
use super::{checks, Check, HostError, Member, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time::timeout;
use uuid::Uuid;

const ADG_HASH: &str = "f43b9d0bd3be67f256a18c186df40c8b5de584c45d23d65b3466ee07dbf85688";
const LIMIT: u64 = 2 * 1024 * 1024;
const GATES: [(&str, &str); 6] = [
    ("ANCESTOR", "ANCESTOR_OK"),
    ("REMOTE_HEAD_BINDING", "REMOTE_HEAD_OK"),
    ("PR_PRESENCE", "PR_OK"),
    ("GATE_POLICY_ADMISSION", "GATE_POLICY_OK"),
    ("TESTED_HEAD_BINDING", "TESTED_HEAD_OK"),
    ("DIGEST_BINDING", "DIGEST_OK"),
];

struct Evidence(PathBuf);
impl Drop for Evidence {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Echo {
    required_base: String,
    candidate_head: String,
    pr_id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Detail {
    Remote(Remote),
    Pr(PullRequest),
    Policy(Policy),
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Remote {
    target_ref: String,
    observed_remote_head: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PullRequest {
    pr_state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pr_head: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    relation: String,
    required: Vec<String>,
    candidate: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    missing: Option<Vec<String>>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gate {
    gate: String,
    ok: bool,
    reason_code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<Detail>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Verdict {
    can_advance: bool,
    verdict: String,
    gates: [Gate; 6],
    claimed_chain_ignored: bool,
    policy_relation: String,
    evidence_echo: Echo,
}

fn key(c: &Check) -> String {
    // A tuple encoding is injective even when the check name contains punctuation.
    json!([c.context, c.app_id]).to_string()
}

// Supported delivery profile: one ordinary, non-executable UTF-8 JSON data
// object per approved path. No edits to governance, permissions, CI or code.
// Inspect the *whole target blob*, never removed lines or context in a patch.
// Struct deserialization rejects duplicate or unknown fields (including
// escaped spellings) before map conversion.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeliveryRecord {
    #[serde(rename = "domainId")]
    domain: String,
    #[serde(alias = "domainOwnerAgentId")]
    owner: String,
    kind: String,
}

fn verify_references(blob: &[u8], m: &Member, r: &Repository) -> Result<()> {
    let invalid = HostError::Rejected("DELIVERY_DATA_INVALID");
    if blob.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(invalid);
    }
    let record: DeliveryRecord = serde_json::from_slice(blob).map_err(|_| invalid)?;
    if record.domain != m.domain_id.to_string() || record.owner != m.owner.to_string() {
        return Err(HostError::Rejected("DELIVERY_REFERENCE_MISMATCH"));
    }
    if record.kind.is_empty() || !r.delivery_kinds.contains(&record.kind) {
        return Err(invalid);
    }
    Ok(())
}

fn admitted_path(r: &Repository, path: &str) -> bool {
    r.delivery_paths.iter().any(|p| p == path)
        && (path == "delivery.json"
            || path
                .strip_prefix("deliveries/")
                .and_then(|name| name.strip_suffix(".json"))
                .is_some_and(|stem| {
                    !stem.is_empty()
                        && stem
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                }))
}

fn rejection(reason: &str) -> HostError {
    let code = match reason {
        "ANCESTOR_MISSING" => "ANCESTOR_MISSING",
        "OBJECT_MISSING_FROM_AUTHORITY" => "OBJECT_MISSING_FROM_AUTHORITY",
        "GIT_AUTHORITY_UNAVAILABLE" => "GIT_AUTHORITY_UNAVAILABLE",
        "REMOTE_REF_MISSING" => "REMOTE_REF_MISSING",
        "REMOTE_AUTHORITY_UNAVAILABLE" => "REMOTE_AUTHORITY_UNAVAILABLE",
        "REMOTE_HEAD_MISMATCH" => "REMOTE_HEAD_MISMATCH",
        "PR_MISSING" => "PR_MISSING",
        "PR_AUTHORITY_UNAVAILABLE" => "PR_AUTHORITY_UNAVAILABLE",
        "PR_STATE_INVALID" => "PR_STATE_INVALID",
        "PR_HEAD_MISMATCH" => "PR_HEAD_MISMATCH",
        "GATE_POLICY_NOT_ADMITTED" => "GATE_POLICY_NOT_ADMITTED",
        "TESTED_HEAD_MISMATCH" => "TESTED_HEAD_MISMATCH",
        "DIGEST_MISMATCH" => "DIGEST_MISMATCH",
        _ => return HostError::Malformed,
    };
    HostError::Rejected(code)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    url: String,
    number: i64,
    state: String,
    base: String,
    base_oid: String,
    source: String,
    branch: String,
    head: String,
    draft: bool,
    mergeable: String,
    status: String,
    author: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Merged {
    url: String,
    number: i64,
    state: String,
    base: String,
    base_oid: String,
    head: String,
    oid: String,
    merged_at: String,
    executor: String,
}

impl Config {
    async fn run(&self, tool: &Path, args: &[&str], seconds: u64) -> Result<(i32, Vec<u8>)> {
        let mut child = Command::new(tool);
        child
            .args(args)
            .current_dir(&self.private_dir)
            .env_clear()
            .env("PATH", &self.tools)
            .env("LC_ALL", "C")
            .env("PYTHONUTF8", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ALLOW_PROTOCOL", "file:https")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("GH_CONFIG_DIR", &self.private_dir)
            .env("HOME", &self.private_dir)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        let mut child = child.spawn()?;
        timeout(Duration::from_secs(seconds), async {
            let mut out = Vec::new();
            child
                .stdout
                .take()
                .ok_or(HostError::Unavailable)?
                .take(LIMIT + 1)
                .read_to_end(&mut out)
                .await?;
            if out.len() as u64 > LIMIT {
                return Err(HostError::Malformed);
            }
            let status = child.wait().await?.code().ok_or(HostError::Unavailable)?;
            Ok((status, out))
        })
        .await
        .map_err(|_| HostError::Unavailable)?
    }

    async fn query(&self, name: &str, args: &[&str]) -> Result<Vec<u8>> {
        let (exit, bytes) = self.run(&self.tools.join(name), args, 8).await?;
        if exit != 0 {
            return Err(HostError::Unavailable);
        }
        Ok(bytes)
    }

    async fn tip(&self, r: &Repository) -> Result<String> {
        let out = self
            .query(
                "git",
                &[
                    "ls-remote",
                    "--exit-code",
                    "--refs",
                    "--",
                    &r.base_remote,
                    "refs/heads/main",
                ],
            )
            .await?;
        let line = std::str::from_utf8(&out).map_err(|_| HostError::Malformed)?;
        let oid = line
            .strip_suffix("\trefs/heads/main\n")
            .ok_or(HostError::Malformed)?;
        if !checks::oid(oid) {
            return Err(HostError::Malformed);
        }
        Ok(oid.into())
    }

    async fn validate_adg(
        &self,
        r: &Repository,
        m: &Member,
        p: &Proof,
        delivered: &str,
    ) -> Result<()> {
        // A configuration string cannot attest to the origin of an export.
        // Check the exact blob in the separately pinned read-only object DB.
        let pinned = self
            .query(
                "git",
                &[
                    "--no-replace-objects",
                    "--git-dir",
                    self.adg_git_dir.to_str().ok_or(HostError::Config)?,
                    "show",
                    &format!("{}:tools/validate_anchored_delivery.py", self.adg_revision),
                ],
            )
            .await?;
        let meta = fs::symlink_metadata(&self.adg)?;
        if !meta.is_file()
            || meta.len() > 128 * 1024
            || hex::encode(Sha256::digest(&pinned)) != ADG_HASH
            || fs::read(&self.adg)? != pinned
        {
            return Err(HostError::Config);
        }
        let required: Vec<_> = m.required.iter().map(key).collect();
        let candidate: Vec<_> = p
            .runs
            .iter()
            .filter(|run| run.conclusion == "SUCCESS")
            .map(|run| key(&run.check))
            .collect();
        let pr = m.pr.to_string();
        let input = json!({
            "required_base":m.required_base,"candidate_head":m.candidate_head,
            "pr_id":pr,"tested_head":p.tested_head,"gate_checks_required":required,
            "gate_checks_candidate":candidate,"tested_artifact_digest":p.tested_digest,
            "delivered_artifact_digest":delivered
        });
        let path = self.private_dir.join(Uuid::new_v4().to_string());
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        let evidence = Evidence(path);
        file.write_all(input.to_string().as_bytes())?;
        drop(file);
        let (exit, out) = self
            .run(
                &self.python,
                &[
                    "-I",
                    "-B",
                    self.adg.to_str().ok_or(HostError::Config)?,
                    "--evidence-file",
                    evidence.0.to_str().ok_or(HostError::Config)?,
                    "--authority",
                    r.authority.to_str().ok_or(HostError::Config)?,
                    "--authoritative-remote",
                    &r.source_remote,
                    "--target-ref",
                    &m.head_ref,
                    "--pr-repository",
                    &m.repo,
                ],
                45,
            )
            .await?;
        if !matches!(exit, 0 | 1) {
            return Err(HostError::Unavailable);
        }
        let v: Verdict = closed_json(&out)?;
        if !v.claimed_chain_ignored
            || v.policy_relation != "set_containment"
            || v.evidence_echo.required_base != m.required_base
            || v.evidence_echo.candidate_head != m.candidate_head
            || v.evidence_echo.pr_id != pr
            || v.gates
                .iter()
                .zip(GATES)
                .any(|(g, (name, _))| g.gate != name)
        {
            return Err(HostError::Malformed);
        }
        if exit == 1 && !v.can_advance && v.verdict == "ADVANCE_REJECTED" {
            if let Some(g) = v.gates.iter().find(|g| !g.ok) {
                return Err(rejection(&g.reason_code));
            }
        }
        if exit != 0
            || !v.can_advance
            || v.verdict != "CAN_ADVANCE"
            || v.gates
                .iter()
                .zip(GATES)
                .any(|(g, (_, reason))| !g.ok || g.reason_code != reason)
            || !matches!(&v.gates[1].detail, Some(Detail::Remote(d)) if d.target_ref==m.head_ref && d.observed_remote_head==m.candidate_head)
            || !matches!(&v.gates[2].detail, Some(Detail::Pr(d)) if d.pr_state=="OPEN" && d.pr_head.as_ref()==Some(&m.candidate_head))
            || !matches!(&v.gates[3].detail, Some(Detail::Policy(d)) if d.relation=="set_containment" && d.required==required && d.candidate==candidate && d.missing.is_none())
            || [0, 4, 5].iter().any(|&i| v.gates[i].detail.is_some())
        {
            return Err(HostError::Malformed);
        }
        Ok(())
    }

    pub(super) async fn verify_open(&self, r: &Repository, m: &Member, p: &Proof) -> Result<()> {
        // Artifact identity never becomes a path. The immutable store is addressed by digest.
        let artifact = self.private_dir.join("artifacts").join(&m.artifact_digest);
        let meta = fs::symlink_metadata(&artifact)?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > 64 * 1024 * 1024 {
            return Err(HostError::Rejected("ARTIFACT_SUBSTITUTION"));
        }
        let delivered = hex::encode(Sha256::digest(tokio::fs::read(artifact).await?));
        self.validate_adg(r, m, p, &delivered).await?;
        // Equal digests in a substituted build still cannot replace the
        // independently approved plan. This is stricter than ADG gate 6.
        if delivered != m.artifact_digest {
            return Err(HostError::Rejected("ARTIFACT_SUBSTITUTION"));
        }
        if !p.runs.iter().any(|run| run.run_id == p.build_id)
            || p.runs.iter().any(|run| run.conclusion != "SUCCESS")
        {
            return Err(HostError::Rejected("ROLLUP_NOT_GREEN"));
        }
        let row:Open=closed_json(&self.query("gh",&["pr","view","--repo",&m.repo,"--json",
            "url,number,state,baseRefName,baseRefOid,headRefName,headRefOid,headRepositoryOwner,headRepository,isDraft,mergeable,mergeStateStatus,author",
            "--jq","{url,number,state,base:.baseRefName,base_oid:.baseRefOid,source:(.headRepositoryOwner.login+\"/\"+.headRepository.name),branch:.headRefName,head:.headRefOid,draft:.isDraft,mergeable,status:.mergeStateStatus,author:.author.login}","--",&m.pr.to_string()]).await?)?;
        if row.base != "main"
            || row.base_oid != m.required_base
            || self.tip(r).await? != m.required_base
            || m.required_base == m.candidate_head
        {
            return Err(HostError::Rejected("REQUIRED_BASE_MISMATCH"));
        }
        if row.head != m.candidate_head
            || row.source != m.source_repo
            || format!("refs/heads/{}", row.branch) != m.head_ref
        {
            return Err(HostError::Rejected("PR_HEAD_MISMATCH"));
        }
        if row.number != m.pr
            || row.url != format!("https://github.com/{}/pull/{}", m.repo, m.pr)
            || row.state != "OPEN"
            || row.draft
            || row.status != "CLEAN"
            || row.mergeable != "MERGEABLE"
            || row.author != p.author
        {
            return Err(HostError::Rejected("PR_STATE_INVALID"));
        }
        let db = r.authority.to_str().ok_or(HostError::Config)?;
        let names = self
            .query(
                "git",
                &[
                    "--no-replace-objects",
                    "-C",
                    db,
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-renames",
                    "--raw",
                    "--no-abbrev",
                    "-z",
                    &m.required_base,
                    &m.candidate_head,
                    "--",
                ],
            )
            .await?;
        let mut fields = std::str::from_utf8(&names)
            .map_err(|_| HostError::Malformed)?
            .split_terminator('\0');
        let mut actual = BTreeSet::new();
        while let Some(header) = fields.next() {
            let path = fields.next().ok_or(HostError::Malformed)?;
            let parts: Vec<_> = header.split(' ').collect();
            if !admitted_path(r, path)
                || !actual.insert(path)
                || actual.len() > 32
                || parts.len() != 5
                || parts[1] != "100644"
                || !checks::oid(parts[3])
                || !matches!((parts[0], parts[4]), (":000000", "A") | (":100644", "M"))
            {
                return Err(HostError::Rejected("UNAPPROVED_DELIVERY_PATH"));
            }
            let blob = self
                .query(
                    "git",
                    &[
                        "--no-replace-objects",
                        "-C",
                        db,
                        "cat-file",
                        "blob",
                        parts[3],
                    ],
                )
                .await?;
            verify_references(&blob, m, r)?;
        }
        let expected = p
            .changed_paths
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        if actual != expected || expected.len() != p.changed_paths.len() {
            return Err(HostError::Mismatch);
        }
        let patch = self
            .query(
                "git",
                &[
                    "--no-replace-objects",
                    "-C",
                    db,
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-renames",
                    "--full-index",
                    "--binary",
                    &m.required_base,
                    &m.candidate_head,
                    "--",
                ],
            )
            .await?;
        if hex::encode(Sha256::digest(&patch)) != p.diff_digest {
            return Err(HostError::Mismatch);
        }
        Ok(())
    }

    pub(super) async fn verify_merge(
        &self,
        r: &Repository,
        m: &Member,
        oid: &str,
        merged_at: &str,
    ) -> Result<()> {
        let row:Merged=closed_json(&self.query("gh",&["pr","view","--repo",&m.repo,"--json",
            "url,number,state,baseRefName,baseRefOid,headRefOid,mergeCommit,mergedAt,mergedBy","--jq",
            "{url,number,state,base:.baseRefName,base_oid:.baseRefOid,head:.headRefOid,oid:.mergeCommit.oid,merged_at:.mergedAt,executor:.mergedBy.login}",
            "--",&m.pr.to_string()]).await?)?;
        if row.number != m.pr
            || row.url != format!("https://github.com/{}/pull/{}", m.repo, m.pr)
            || row.state != "MERGED"
            || row.base != "main"
            || row.base_oid != m.required_base
            || row.head != m.candidate_head
            || row.oid != oid
            || row.merged_at != merged_at
            || row.executor != r.executor
        {
            return Err(HostError::Mismatch);
        }
        let tip = self.tip(r).await?;
        let db = r.authority.to_str().ok_or(HostError::Config)?;
        // The required base was an ancestor of the tested head. Squashing
        // may change commit identity but must preserve the tested tree.
        let trees = self
            .query(
                "git",
                &[
                    "--no-replace-objects",
                    "-C",
                    db,
                    "rev-parse",
                    &format!("{oid}^{{tree}}"),
                    &format!("{}^{{tree}}", m.candidate_head),
                ],
            )
            .await?;
        let mut rows = std::str::from_utf8(&trees)
            .map_err(|_| HostError::Malformed)?
            .lines();
        let merged_tree = rows
            .next()
            .filter(|s| checks::oid(s))
            .ok_or(HostError::Malformed)?;
        if rows.next() != Some(merged_tree) || rows.next().is_some() {
            return Err(HostError::Mismatch);
        }
        if self
            .query(
                "git",
                &["--no-replace-objects", "-C", db, "cat-file", "-t", oid],
            )
            .await?
            != b"commit\n"
            || self
                .query(
                    "git",
                    &[
                        "--no-replace-objects",
                        "-C",
                        db,
                        "rev-parse",
                        "--verify",
                        &format!("{oid}^1"),
                    ],
                )
                .await?
                != format!("{}\n", m.required_base).as_bytes()
        {
            return Err(HostError::Mismatch);
        }
        self.query(
            "git",
            &[
                "--no-replace-objects",
                "-C",
                db,
                "merge-base",
                "--is-ancestor",
                oid,
                &tip,
            ],
        )
        .await?;
        Ok(())
    }
}
