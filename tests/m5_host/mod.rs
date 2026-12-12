//! Test-only isolated host. No conventional HOME, PG, gh or network fallback.
#[allow(dead_code)]
#[path = "../../src/http/m5/repair/host/mod.rs"]
mod host;

use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    net::Shutdown,
    os::unix::{
        fs::{symlink, DirBuilderExt, PermissionsExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(crate) struct Fixture {
    dir: PathBuf,
    daemon: Child,
}

fn private(dir: &Path) {
    fs::DirBuilder::new().mode(0o700).create(dir).unwrap();
}

fn slot(repo: &str) -> &'static str {
    match repo {
        "A" | host::A => "A",
        "B" | host::B => "B",
        _ => panic!("not a fixture repository"),
    }
}

impl Fixture {
    pub(crate) fn new() -> Self {
        let parent =
            PathBuf::from(env::var_os("M5_HOST_TEST_DIR").expect("isolated host directory"));
        let adg = PathBuf::from(env::var_os("M5_ADG_REPO").expect("pinned ADG archive"));
        assert!(parent.is_absolute() && adg.is_absolute());
        assert_eq!(parent.canonicalize().unwrap(), parent);
        let dir = parent.join(&Uuid::new_v4().simple().to_string()[..12]);
        assert!(dir.join("control").as_os_str().len() < 103);
        private(&dir);
        let tools = dir.join("tools");
        private(&tools);
        let git = PathBuf::from(env::var_os("M5_TEST_GIT").expect("approved isolated Git"));
        assert!(git.is_absolute());
        symlink(&git, tools.join("git")).unwrap();
        symlink(git.with_file_name("git-upload-pack"), tools.join("git-upload-pack")).unwrap();
        fs::write(tools.join("gh"), include_bytes!("gh.py")).unwrap();
        fs::set_permissions(tools.join("gh"), fs::Permissions::from_mode(0o700)).unwrap();
        let daemon = Command::new("/opt/homebrew/bin/python3")
            .args(["-I", "-B"])
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/m5_host/authority.py"
            ))
            .arg(adg)
            .current_dir(&dir)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut fixture = Self { dir, daemon };
        let expiry = Instant::now() + Duration::from_secs(8);
        while !fixture.dir.join("config.json").exists() {
            assert!(
                Instant::now() < expiry && fixture.daemon.try_wait().unwrap().is_none(),
                "fixture startup failed"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        fixture
    }

    pub(crate) fn configure(&self) {
        env::set_var(
            "WORKFLOW_M5_REPAIR_HOST_CONFIG",
            self.dir.join("config.json"),
        );
    }

    fn admin<T: DeserializeOwned>(&self, cmd: Value) -> T {
        let mut io = UnixStream::connect(self.dir.join("control")).unwrap();
        io.set_write_timeout(Some(Duration::from_secs(3))).unwrap();
        io.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        io.write_all(cmd.to_string().as_bytes()).unwrap();
        io.shutdown(Shutdown::Write).unwrap();
        let mut data = Vec::new();
        io.take(262145).read_to_end(&mut data).unwrap();
        serde_json::from_slice(&data).expect("fixture refused control request")
    }

    pub(crate) fn members(
        &self,
        domain_id: Uuid,
        owner: Uuid,
        binding_digest: &str,
        mode_epoch: i64,
        authority_epoch: i64,
    ) -> [Value; 2] {
        self.admin(json!({"action":"init","args":{"domain_id":domain_id,"owner":owner,
            "binding_digest":binding_digest,"mode_epoch":mode_epoch,"authority_epoch":authority_epoch}}))
    }
    pub(crate) fn targets(&self) -> [Value; 2] {
        self.admin(json!({"action":"targets"}))
    }
    pub(crate) fn set_plan_digest(&self, digest: &str) {
        assert!(self.admin::<bool>(json!({"action":"plan","digest":digest})));
    }
    pub(crate) fn stats(&self, repo: &str) -> (i64, i64) {
        self.admin(json!({"action":"stats","repo":slot(repo)}))
    }
    pub(crate) fn complete(&self, repo: &str) -> bool {
        self.admin(json!({"action":"complete","repo":slot(repo)}))
    }
    pub(crate) fn control(&self, repo: &str, mode: &str) {
        assert!(self.admin::<bool>(json!({"action":"control","repo":slot(repo),"mode":mode})));
    }
    fn adapter(&self) -> host::Adapter {
        host::Adapter::from_file(&self.dir.join("config.json")).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if env::var_os("WORKFLOW_M5_REPAIR_HOST_CONFIG").as_deref()
            == Some(self.dir.join("config.json").as_os_str())
        {
            env::remove_var("WORKFLOW_M5_REPAIR_HOST_CONFIG");
        }
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn sample() -> (Fixture, host::Adapter, [host::Intent; 2]) {
    let fx = Fixture::new();
    fx.members(Uuid::new_v4(), Uuid::new_v4(), &"1".repeat(64), 1, 1);
    let targets = fx.targets();
    let digest = jcs_canonicalize::sha256_jcs_hex(&targets).unwrap();
    fx.set_plan_digest(&digest);
    let intents = targets.map(|value| host::Intent {
        intent_id: Uuid::new_v4(),
        target: serde_json::from_value(value).unwrap(),
        plan_digest: digest.clone(),
    });
    let client = fx.adapter();
    (fx, client, intents)
}

#[tokio::test]
async fn policy_vectors_through_trusted_host_and_frozen_verifier() {
    let vectors = fs::read_to_string(env::var_os("M5_VECTORS").expect("frozen Lean TSV")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(vectors.as_bytes())),
        "686c2f2b29127d5208e02bb0c28ff9d878d894ee1348cbed73c06282019311da"
    );
    let (fx, client, [a, _]) = sample();
    let mut observed = std::collections::BTreeMap::new();
    for input in [
        "good",
        "nonAncestor",
        "weakerBase",
        "remoteMoved",
        "prMoved",
        "staleTests",
        "missingCheck",
        "weakerRequired",
        "emptyPolicy",
        "selfReportedChecks",
        "digestMismatch",
        "digestSubstitution",
    ] {
        let mut m = a.target.member.clone();
        match input {
            "nonAncestor" => m.required_base = fs::read_to_string(fx.dir.join("otherA")).unwrap(),
            "weakerBase" => m.required_base = m.candidate_head.clone(),
            "weakerRequired" => m.required.truncate(1),
            "emptyPolicy" => m.required.clear(),
            "digestSubstitution" => m.artifact_digest = "2".repeat(64),
            _ => {}
        }
        fx.control("A", input);
        let out = client.snapshot(&m).await;
        eprintln!(
            "policy.{input}\tcanAdvance\t{}\t{:?}",
            out.is_ok(),
            out.as_ref().err().map(|e| e.code())
        );
        if let Some(reason) = match input {
            "nonAncestor" => Some("ANCESTOR_MISSING"),
            "remoteMoved" => Some("REMOTE_HEAD_MISMATCH"),
            "prMoved" => Some("PR_HEAD_MISMATCH"),
            "missingCheck" | "selfReportedChecks" => Some("GATE_POLICY_NOT_ADMITTED"),
            "digestMismatch" => Some("DIGEST_MISMATCH"),
            _ => None,
        } {
            assert_eq!(out.as_ref().unwrap_err().code(), reason, "{input}");
        }
        observed.insert(
            format!("policy.{input}\tcanAdvance"),
            out.is_ok().to_string(),
        );
    }
    let expected: std::collections::BTreeMap<String, String> = vectors
        .lines()
        .filter(|l| l.starts_with("policy."))
        .map(|l| {
            let (k, v) = l.rsplit_once('\t').unwrap();
            (k.into(), v.into())
        })
        .collect();
    assert_eq!(observed.len(), 12);
    assert_eq!(observed, expected);
    assert_eq!(fx.stats("A"), (0, 0));
}

#[tokio::test]
async fn readback_is_independent_and_fence_prevents_late_effect() {
    use host::Effect;
    let (fx, client, [a, b]) = sample();
    for control in [
        "missingRef",
        "forbidden",
        "wrongProvider",
        "badProcess",
        "selfReview",
        "unsupported",
        "stale",
        "expired",
    ] {
        fx.control("A", control);
        assert!(client.preflight(&a.target).await.is_err(), "{control}");
    }
    fx.control("A", "late");
    client.compare_and_merge(&a).await.unwrap();
    assert_eq!(client.read_effect(&a).await.unwrap(), Effect::Queued);
    fx.control("B", "late_unproven");
    assert!(client.compare_and_merge(&b).await.is_err());
    assert_eq!(client.read_effect(&b).await.unwrap(), Effect::Unknown);
    assert_eq!(
        client.fence_and_read(&b).await.unwrap(),
        Effect::FencedAbsent
    );
    assert!(!fx.complete("B"));
    assert!(fx.complete("A"));
    assert!(matches!(
        client.read_effect(&a).await,
        Ok(Effect::Confirmed { .. })
    ));
    for control in ["wrong_oid", "missing_oid", "unreachable", "wrong_intent"] {
        fx.control("A", control);
        assert!(client.read_effect(&a).await.is_err(), "{control}");
    }
    assert_eq!(fx.stats("A"), (1, 1));
    assert_eq!(fx.stats("B"), (1, 0));
}
