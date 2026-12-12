//! A fixed, private Unix service boundary. Reads and mutations use separate
//! endpoints. Both peers must present the configured OS identity.
use super::{types::VERSION, HostError, Result};
use hmac::{Hmac, Mac};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::Sha256;
use std::fs::{self, Metadata};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::timeout;
use uuid::Uuid;

const FRAME: usize = 256 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Repository {
    pub repo: String,
    pub repo_id: i64,
    pub source_repo: String,
    pub source_remote: String,
    pub delivery_paths: Vec<String>,
    pub delivery_kinds: Vec<String>,
    pub base_remote: String,
    pub authority: PathBuf,
    pub executor: String,
    pub builder: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    pub schema: String,
    pub reader: Endpoint,
    pub writer: Endpoint,
    pub tools: PathBuf,
    pub private_dir: PathBuf,
    pub python: PathBuf,
    pub adg: PathBuf,
    pub adg_git_dir: PathBuf,
    pub adg_revision: String,
    pub repositories: [Repository; 2],
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Endpoint {
    pub socket: PathBuf,
    pub uid: u32,
    // Only read from the owner's private, fixed configuration. Never logged
    // or included in the wire, the PG ledger, or any subprocess environment.
    auth_key: String,
}

// A private owner-controlled directory may live below the sticky system /tmp.
// The socket's path and immediate directory must not be symlinks or shared.
fn parents(path: &Path, uid: u32) -> Result<()> {
    if !path.is_absolute() || fs::canonicalize(path).ok().as_deref() != Some(path) {
        return Err(HostError::Config);
    }
    for parent in path.ancestors().skip(1) {
        let meta = fs::symlink_metadata(parent).map_err(|_| HostError::Config)?;
        let sticky_root = meta.uid() == 0 && meta.mode() & 0o1000 != 0;
        if !meta.is_dir()
            || (meta.uid() != uid && meta.uid() != 0)
            || (meta.mode() & 0o022 != 0 && !sticky_root)
        {
            return Err(HostError::Config);
        }
    }
    Ok(())
}

pub(super) fn private_dir(path: &Path, uid: u32) -> Result<()> {
    parents(path, uid)?;
    let meta = fs::symlink_metadata(path).map_err(|_| HostError::Config)?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(HostError::Config);
    }
    Ok(())
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let meta = fs::symlink_metadata(path).map_err(|_| HostError::Config)?;
        if !meta.is_file() || meta.mode() & 0o077 != 0 || meta.len() > 32768 {
            return Err(HostError::Config);
        }
        private_dir(path.parent().ok_or(HostError::Config)?, meta.uid())?;
        let c: Config = closed_json(&fs::read(path).map_err(|_| HostError::Config)?)
            .map_err(|_| HostError::Config)?;
        if c.schema != VERSION
            || c.reader.socket == c.writer.socket
            || !c.reader.socket.is_absolute()
            || !c.writer.socket.is_absolute()
            || !super::checks::digest(&c.reader.auth_key)
            || !super::checks::digest(&c.writer.auth_key)
            || c.reader.auth_key == c.writer.auth_key
            || c.adg_revision != "ad0f3ab658755496fb425c1f0878ad15a693e5a5"
            || !c.adg.ends_with("tools/validate_anchored_delivery.py")
            || !c.adg.is_absolute()
            || !c.adg_git_dir.is_absolute()
            || !c.python.is_absolute()
            || !c.tools.is_absolute()
            || c.tools.as_os_str().to_str().is_none_or(|s| s.contains(':'))
            || c.repositories[0].repo != super::A
            || c.repositories[1].repo != super::B
            || c.repositories[0].repo_id == c.repositories[1].repo_id
        {
            return Err(HostError::Config);
        }
        private_dir(&c.private_dir, meta.uid())?;
        private_dir(&c.tools, meta.uid())?;
        for repo in &c.repositories {
            for (remote, name) in [
                (&repo.source_remote, &repo.source_repo),
                (&repo.base_remote, &repo.repo),
            ] {
                if !Path::new(remote).is_absolute()
                    && remote != &format!("https://github.com/{name}.git")
                {
                    return Err(HostError::Config);
                }
            }
            if !repo.authority.is_absolute() || !repo.authority.is_dir() {
                return Err(HostError::Config);
            }
        }
        Ok(c)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    Snapshot,
    CompareAndMerge,
    ReadEffect,
    FenceAndRead,
}
impl Op {
    fn name(self) -> &'static str {
        match self {
            Self::Snapshot => "Snapshot",
            Self::CompareAndMerge => "CompareAndMerge",
            Self::ReadEffect => "ReadEffect",
            Self::FenceAndRead => "FenceAndRead",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    schema: String,
    request_id: Uuid,
    operation: String,
    body: T,
}

// Deserialize the closed typed wire before any map conversion. Comparing to
// its canonical shape also rejects positional arrays and UUID aliases.
pub(super) fn closed_json<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> Result<T> {
    let v: T = serde_json::from_slice(bytes).map_err(|_| HostError::Malformed)?;
    if serde_json::to_value(&v).map_err(|_| HostError::Malformed)?
        != serde_json::from_slice::<serde_json::Value>(bytes).map_err(|_| HostError::Malformed)?
    {
        return Err(HostError::Malformed);
    }
    Ok(v)
}

impl Endpoint {
    fn mac(&self, purpose: &[u8], parts: &[&[u8]]) -> Result<Hmac<Sha256>> {
        let key = hex::decode(&self.auth_key).map_err(|_| HostError::Config)?;
        let mut mac = Hmac::<Sha256>::new_from_slice(&key).map_err(|_| HostError::Config)?;
        mac.update(purpose);
        for part in parts {
            mac.update(part);
        }
        Ok(mac)
    }

    fn identity(&self) -> Result<(u64, u64)> {
        let meta: Metadata =
            fs::symlink_metadata(&self.socket).map_err(|_| HostError::Unavailable)?;
        if !meta.file_type().is_socket() || meta.uid() != self.uid {
            return Err(HostError::Config);
        }
        private_dir(self.socket.parent().ok_or(HostError::Config)?, self.uid)?;
        Ok((meta.dev(), meta.ino()))
    }

    async fn exchange<I: Serialize, O: DeserializeOwned + Serialize>(
        &self,
        op: Op,
        input: &I,
    ) -> Result<O> {
        let identity = self.identity()?;
        let mut stream = UnixStream::connect(&self.socket).await?;
        if stream.peer_cred()?.uid() != self.uid || self.identity()? != identity {
            return Err(HostError::Config);
        }
        // Authenticate this endpoint *before* disclosing the request. Both
        // parties contribute fresh challenges, and each direction has a
        // different MAC domain. Only probe the endpoint in use so a disabled
        // writer cannot make independent readback unavailable.
        let id = Uuid::new_v4();
        stream.write_all(id.as_bytes()).await?;
        let mut challenge = [0u8; 64];
        stream.read_exact(&mut challenge).await?;
        let (nonce, server_mac) = challenge.split_at(32);
        self.mac(b"M5-SERVER-V1\0", &[id.as_bytes(), nonce])?
            .verify_slice(server_mac)
            .map_err(|_| HostError::Config)?;
        let data = serde_json::to_vec(&Envelope {
            schema: VERSION.into(),
            request_id: id,
            operation: op.name().into(),
            body: input,
        })
        .map_err(|_| HostError::Malformed)?;
        if data.len() > FRAME {
            return Err(HostError::Malformed);
        }
        let request_mac = self
            .mac(b"M5-REQUEST-V1\0", &[server_mac, &data])?
            .finalize()
            .into_bytes();
        stream.write_all(&request_mac).await?;
        stream.write_all(&data).await?;
        stream.shutdown().await?;
        let mut reply = Vec::new();
        stream
            .take(FRAME as u64 + 33)
            .read_to_end(&mut reply)
            .await?;
        if reply.len() <= 32 || reply.len() > FRAME + 32 {
            return Err(HostError::Malformed);
        }
        let (response_mac, body) = reply.split_at(32);
        self.mac(b"M5-RESPONSE-V1\0", &[&request_mac, body])?
            .verify_slice(response_mac)
            .map_err(|_| HostError::Config)?;
        let parsed: Envelope<O> = closed_json(body)?;
        if parsed.request_id != id || parsed.schema != VERSION || parsed.operation != op.name() {
            return Err(HostError::Malformed);
        }
        Ok(parsed.body)
    }
}

impl Config {
    pub async fn request<I: Serialize, O: DeserializeOwned + Serialize>(
        &self,
        op: Op,
        input: &I,
    ) -> Result<O> {
        let endpoint = match op {
            Op::Snapshot | Op::ReadEffect => &self.reader,
            Op::CompareAndMerge | Op::FenceAndRead => &self.writer,
        };
        timeout(Duration::from_secs(4), endpoint.exchange(op, input))
            .await
            .map_err(|_| HostError::Unavailable)?
    }
}
