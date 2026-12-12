//! Test-only isolated host. No conventional HOME, PG, gh or network fallback.
#[allow(dead_code)]
#[path = "../../src/http/m5/repair/host/mod.rs"]
mod host;
mod verifier;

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
        assert!(parent.is_absolute());
        assert_eq!(parent.canonicalize().unwrap(), parent);
        let dir = parent.join(&Uuid::new_v4().simple().to_string()[..12]);
        assert!(dir.join("control").as_os_str().len() < 103);
        private(&dir);
        let tools = dir.join("tools");
        private(&tools);
        let git = PathBuf::from(env::var_os("M5_TEST_GIT").expect("approved isolated Git"));
        assert!(git.is_absolute());
        symlink(&git, tools.join("git")).unwrap();
        symlink(
            git.with_file_name("git-upload-pack"),
            tools.join("git-upload-pack"),
        )
        .unwrap();
        fs::write(tools.join("gh"), include_bytes!("gh.py")).unwrap();
        fs::set_permissions(tools.join("gh"), fs::Permissions::from_mode(0o700)).unwrap();
        let daemon = Self::launch(&dir, false);
        let mut fixture = Self { dir, daemon };
        fixture.ready();
        fixture
    }

    fn launch(dir: &Path, restore: bool) -> Child {
        let adg = PathBuf::from(env::var_os("M5_ADG_REPO").expect("pinned ADG archive"));
        let adg_git =
            PathBuf::from(env::var_os("M5_ADG_GIT_DIR").expect("pinned ADG Git authority"));
        assert!(adg.is_absolute() && adg_git.is_absolute());
        Command::new("/opt/homebrew/bin/python3")
            .args(["-I", "-B"])
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/m5_host/authority.py"
            ))
            .arg(adg)
            .arg(adg_git)
            .args(restore.then_some("--restore"))
            .current_dir(dir)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env(
                "PGHOST",
                env::var_os("PGHOST").expect("isolated PostgreSQL socket"),
            )
            .env(
                "PGPORT",
                env::var_os("PGPORT").expect("isolated PostgreSQL port"),
            )
            .env(
                "PGDATABASE",
                env::var_os("PGDATABASE").expect("isolated PostgreSQL database"),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    }

    fn ready(&mut self) {
        let expiry = Instant::now() + Duration::from_secs(8);
        while !self.dir.join("ready").exists() {
            assert!(
                Instant::now() < expiry && self.daemon.try_wait().unwrap().is_none(),
                "fixture startup failed"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            fs::read_to_string(self.dir.join("ready")).unwrap(),
            self.daemon.id().to_string()
        );
    }

    pub(crate) fn restart(&mut self) {
        let old = self.daemon.id();
        self.daemon.kill().unwrap();
        self.daemon.wait().unwrap();
        for file in ["control", "reader", "writer", "ready"] {
            fs::remove_file(self.dir.join(file)).unwrap();
        }
        self.daemon = Self::launch(&self.dir, true);
        self.ready();
        assert_ne!(old, self.daemon.id());
    }

    pub(crate) fn inspect(&self, repo: &str) -> Value {
        self.admin(json!({"action":"inspect","repo":slot(repo)}))
    }
    pub(crate) fn change(&self, repo: &str, change: &str) -> Value {
        self.admin(json!({"action":"change","repo":slot(repo),"change":change}))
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
    pub(crate) fn entries(&self, repo: &str) -> Vec<(String, bool)> {
        self.admin(json!({"action":"entries","repo":slot(repo)}))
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
            "weakerBase" => Some("REQUIRED_BASE_MISMATCH"),
            "digestSubstitution" => Some("ARTIFACT_SUBSTITUTION"),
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
async fn unknown_intents_cannot_execute_and_fences_require_agreement() {
    use host::Effect;
    let s = super::setup().await;
    sqlx::query(
        "GRANT EXECUTE ON FUNCTION public.m5r_host_enter(uuid,jsonb,text,text) TO m5_host_executor",
    )
    .execute(&s.pool)
    .await
    .unwrap();
    let (mut fx, client, [a, b]) = sample();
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
    for (repo, intent, stage) in [("A", &a, "execute"), ("B", &b, "admit_queued")] {
        // These are structurally valid plans with no original durable send.
        // Require an actual denial, not a missing role or dead psql process.
        assert_eq!(
            client.compare_and_merge(intent).await,
            Err(host::HostError::Mismatch)
        );
        assert_eq!(fx.entries(repo), vec![(stage.to_owned(), false)]);
        assert_eq!(fx.stats(repo), (1, 0));
        assert!(!fx.complete(repo));
    }
    assert_eq!(client.read_effect(&a).await.unwrap(), Effect::Unknown);
    assert_eq!(client.read_effect(&b).await.unwrap(), Effect::Unknown);
    fx.control("B", "fence_conflict");
    assert_eq!(
        client.fence_and_read(&b).await,
        Err(host::HostError::Mismatch)
    );
    fx.control("B", "confirmed");
    assert_eq!(
        client.fence_and_read(&b).await.unwrap(),
        Effect::FencedAbsent
    );
    assert!(!fx.complete("B"));
    let sealed = fx.inspect("B");
    assert!(sealed["fence"].is_string());
    fx.restart();
    assert_eq!(fx.inspect("B"), sealed);
    assert_eq!(client.read_effect(&b).await.unwrap(), Effect::FencedAbsent);
    assert!(!fx.complete("B"));
    assert_eq!(fx.stats("A"), (1, 0));
    assert_eq!(fx.stats("B"), (1, 0));
}

#[tokio::test]
async fn separated_channels_authenticate_before_use_and_allow_read_only_recovery() {
    use host::{Effect, HostError};
    let (fx, client, [a, _]) = sample();
    fx.control("A", "writer_offline");
    assert_eq!(fx.adapter().read_effect(&a).await, Ok(Effect::Unknown));
    assert!(client.fence_and_read(&a).await.is_err());
    fx.control("A", "bad_read_mac");
    assert_eq!(client.read_effect(&a).await, Err(HostError::Config));
    fx.control("A", "confirmed");
    let config = fx.dir.join("config.json");
    let original: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    let mut changed = original.clone();
    changed["reader"]["auth_key"] = original["writer"]["auth_key"].clone();
    fs::write(&config, serde_json::to_vec(&changed).unwrap()).unwrap();
    assert!(host::Adapter::from_file(&config).is_err());
    changed["writer"]["auth_key"] = original["reader"]["auth_key"].clone();
    fs::write(&config, serde_json::to_vec(&changed).unwrap()).unwrap();
    let swapped = fx.adapter();
    assert_eq!(swapped.read_effect(&a).await, Err(HostError::Config));
    assert_eq!(swapped.fence_and_read(&a).await, Err(HostError::Config));
    assert_eq!(client.read_effect(&a).await, Ok(Effect::Unknown));
    assert!(client.preflight(&a.target).await.is_ok());
    changed = original;
    changed["adg_git_dir"] = json!(fx.dir.join("A"));
    fs::write(&config, serde_json::to_vec(&changed).unwrap()).unwrap();
    assert_eq!(
        fx.adapter().preflight(&a.target).await,
        Err(HostError::Unavailable)
    );
    assert_eq!(fx.stats("A"), (0, 0));
}

#[tokio::test]
async fn delivery_uses_the_complete_target_blob_and_an_independent_path_profile() {
    for (profile, reason) in [
        ("unchanged", None),
        ("deleted", Some("DELIVERY_DATA_INVALID")),
        ("context", Some("DELIVERY_DATA_INVALID")),
        ("rules", Some("DELIVERY_DATA_INVALID")),
        ("foreign", Some("DELIVERY_REFERENCE_MISMATCH")),
        ("duplicate", Some("DELIVERY_DATA_INVALID")),
        ("unexpected", Some("DELIVERY_DATA_INVALID")),
        ("governance", Some("UNAPPROVED_DELIVERY_PATH")),
    ] {
        let fx = Fixture::new();
        let [member, _]: [host::Member; 2] = fx.admin(json!({"action":"init","profile":profile,
           "args":{"domain_id":Uuid::new_v4(),"owner":Uuid::new_v4(),
           "binding_digest":"1".repeat(64),"mode_epoch":1,"authority_epoch":1}}));
        let result = fx.adapter().snapshot(&member).await;
        assert_eq!(result.err().map(|e| e.code()), reason, "{profile}");
        assert_eq!(fx.stats("A"), (0, 0));
    }
}
