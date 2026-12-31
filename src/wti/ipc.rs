//! Single bounded request at a time; each delivery retains the domain guard
//! until the actual socket flush. No reconnect, listener, proxy or redirects.
use super::*;
use std::os::fd::FromRawFd;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
    time::timeout,
};

pub(super) struct Call {
    pub method: String,
    pub target: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}
pub(super) struct Reply {
    pub code: u16,
    pub body: Vec<u8>,
}
impl Reply {
    pub fn error(code: u16, name: &str) -> Self {
        Self {
            code,
            body: json!({"error":name}).to_string().into_bytes(),
        }
    }
}
impl Call {
    pub fn route(&self) -> String {
        format!("{} {}", self.method, self.target)
    }
    pub fn token(&self) -> Result<&str> {
        self.header("authorization")?
            .strip_prefix("Bearer ")
            .context("token")
    }
    pub fn header(&self, name: &str) -> Result<&str> {
        self.headers
            .get(name)
            .map(String::as_str)
            .context("missing header")
    }
}
fn socket(fd: i32) -> Result<UnixStream> {
    // SAFETY: only the isolated binary owns these inherited descriptors. Reject
    // invalid descriptors before transferring their ownership into UnixStream.
    ensure!(unsafe { libc::fcntl(fd, libc::F_GETFD) } >= 0);
    ensure!(unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } == 0);
    let s = unsafe { std::os::unix::net::UnixStream::from_raw_fd(fd) };
    ensure!(s.local_addr()?.is_unnamed() && s.peer_addr()?.is_unnamed());
    s.set_nonblocking(true)?;
    let s = UnixStream::from_std(s)?;
    let peer = s.peer_cred()?;
    ensure!(
        peer.uid() == unsafe { libc::geteuid() } && peer.pid() == Some(unsafe { libc::getppid() })
    );
    Ok(s)
}
async fn line(reader: &mut BufReader<UnixStream>) -> Result<Value> {
    let mut data = vec![];
    let n = (&mut *reader)
        .take(65536)
        .read_until(b'\n', &mut data)
        .await?;
    ensure!(n > 0 && data.last() == Some(&b'\n'));
    Ok(serde_json::from_slice(&data)?)
}
async fn control(writer: &mut UnixStream, v: &Value) -> Result<()> {
    let mut data = serde_json::to_vec(v)?;
    data.push(b'\n');
    writer.write_all(&data).await?;
    Ok(())
}
async fn call(reader: &mut BufReader<UnixStream>) -> Result<Call> {
    let mut data = Vec::new();
    while !data.ends_with(b"\r\n\r\n") {
        let n = (&mut *reader)
            .take(65536 - data.len() as u64)
            .read_until(b'\n', &mut data)
            .await?;
        ensure!(n > 0 && data.len() < 65536);
    }
    let mut head = [httparse::EMPTY_HEADER; 32];
    let mut request = httparse::Request::new(&mut head);
    ensure!(request.parse(&data)?.is_complete() && request.version == Some(1));
    let mut headers = BTreeMap::new();
    for h in request.headers {
        ensure!(headers
            .insert(
                h.name.to_ascii_lowercase(),
                std::str::from_utf8(h.value)?.to_string()
            )
            .is_none());
    }
    ensure!(headers.get("host").map(String::as_str) == Some("svc.private"));
    ensure!(
        !headers.contains_key("transfer-encoding")
            && !headers.contains_key("upgrade")
            && !headers.contains_key("expect")
    );
    let method = request.method.context("method")?.to_owned();
    let target = request.path.context("path")?.to_owned();
    ensure!(target.starts_with("/internal/") && !target.contains('#'));
    let len = headers
        .get("content-length")
        .map(|s| s.parse::<usize>())
        .transpose()?
        .unwrap_or(0);
    ensure!(len <= 2_097_152);
    let mut body = vec![0; len];
    reader.read_exact(&mut body).await?;
    Ok(Call {
        method,
        target,
        headers,
        body,
    })
}
async fn send(s: &mut UnixStream, r: Reply, deadline: i64) -> Result<()> {
    let reason = axum::http::StatusCode::from_u16(r.code)?
        .canonical_reason()
        .unwrap_or("Error");
    let h=format!("HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",r.code,reason,r.body.len());
    let mut packet = h.into_bytes();
    packet.extend(r.body);
    write_before(s, &packet, deadline).await
}
async fn write_before(s: &mut UnixStream, packet: &[u8], deadline: i64) -> Result<()> {
    // Socket writes are nonblocking. Recheck wall time at each actual
    // hand-off, even after the readiness future or a partial kernel write.
    let remaining = (deadline - now()).clamp(0, 3000);
    ensure!(remaining > 0);
    timeout(Duration::from_millis(remaining as u64), async {
        let mut data = packet;
        while !data.is_empty() {
            s.writable().await?;
            ensure!(now() < deadline);
            match s.try_write(data) {
                Ok(n) => {
                    ensure!(n > 0);
                    data = &data[n..];
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e.into()),
            }
        }
        s.flush().await?;
        ensure!(now() < deadline);
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}
fn diagnostic(stage: &str, e: &anyhow::Error) {
    // Never format an opaque error, body, URI, credential, or database statement.
    if let Some(sqlx::Error::ColumnDecode { .. }) = e.downcast_ref::<sqlx::Error>() {
        eprintln!("wti {stage} column");
    } else if let Some(sqlx::Error::RowNotFound) = e.downcast_ref::<sqlx::Error>() {
        eprintln!("wti {stage} absent");
    } else if let Some(sqlx::Error::Database(db)) = e.downcast_ref::<sqlx::Error>() {
        eprintln!(
            "wti {stage} database SQLSTATE {}",
            db.code().unwrap_or_default()
        );
    } else {
        let labels = [
            "UNKNOWN",
            "native mismatch",
            "CONFLICT",
            "unresolved cause",
            "object",
            "checkpoint",
            "CUT_UNSTABLE",
        ];
        let no = labels
            .iter()
            .position(|x| *x == e.to_string())
            .unwrap_or(99);
        eprintln!("wti {stage} rejected {no}")
    }
}
pub async fn run() -> Result<()> {
    ensure!(!std::env::vars_os().any(|(k, _)| k.to_string_lossy().starts_with("PG")));
    let mut ctrl = BufReader::new(socket(3)?);
    let mut data = BufReader::new(socket(4)?);
    let startup = async {
        let cfg = serde_json::from_value(line(&mut ctrl).await?)?;
        Service::boot(cfg).await
    };
    let mut svc = match timeout(Duration::from_secs(60), startup).await? {
        Ok(v) => v,
        Err(e) => {
            diagnostic("startup", &e);
            control(ctrl.get_mut(), &json!({"op":"ready","ok":false})).await?;
            return Err(e);
        }
    };
    control(ctrl.get_mut(), &svc.ready()).await?;
    loop {
        ensure!(unsafe { libc::getppid() } == svc.cfg.parent_pid && now() < svc.expiry);
        let is_ctrl = tokio::select! {
         biased;
         r=ctrl.fill_buf()=>{ensure!(!r?.is_empty());true}
         r=data.fill_buf()=>{ensure!(!r?.is_empty());false}
         _=tokio::time::sleep(Duration::from_millis((svc.expiry-now()).max(0) as u64))=>bail!("expired"),
        };
        if is_ctrl {
            let c = timeout(Duration::from_secs(5), line(&mut ctrl)).await??;
            let op = text(&c["op"])?;
            if op == "pin" && svc.cfg.serial() {
                let ok = svc.pin_creation(&c).is_ok();
                control(ctrl.get_mut(), &json!({"op":"pin","ok":ok})).await?;
                ensure!(ok, "CONFLICT");
                continue;
            }
            fields(&c, "op")?;
            if op == "stop" {
                svc.db.checked_stop()?;
                drop(svc);
                control(ctrl.get_mut(), &json!({"ok":true,"op":"stop"})).await?;
                return Ok(());
            }
            // The observer is also a disclosure surface. Neither a control
            // summary nor an ordinary page may escape an unresolved hold.
            let mut guard = None;
            let result = if matches!(op, "verify" | "drain") {
                svc.db.verify_cluster()?;
                let mut tx = svc.db.reader.begin().await?;
                sqlx::query("SELECT pg_advisory_xact_lock_shared(471149)")
                    .execute(&mut *tx)
                    .await?;
                guard = Some(tx);
                async {
                    ensure!(svc.permitted(None).await?, "CUT_UNSTABLE");
                    let result = if op == "verify" {
                        svc.verify().await?
                    } else {
                        svc.drain().await?
                    };
                    sqlx::query(
                        "INSERT INTO wti.access(id,principal,action,decision)
                       VALUES(gen_random_uuid(),$1,$2,'CONTROL_VERIFY')",
                    )
                    .bind(svc.cfg.clients["source"].principal_id)
                    .bind(op)
                    .execute(&svc.db.reader)
                    .await?;
                    ensure!(svc.permitted(None).await?, "CUT_UNSTABLE");
                    Ok::<_, anyhow::Error>(result)
                }
                .await
            } else if op == "revoke" {
                svc.db.revoke().await
            } else {
                Err(anyhow!("control"))
            };
            let mut v = result.unwrap_or_else(|e| {
                diagnostic("control", &e);
                json!({"ok":false})
            });
            if v.get("ok").is_none() {
                v["ok"] = json!(true);
            }
            v["op"] = json!(op);
            let mut bytes = serde_json::to_vec(&v)?;
            bytes.push(b'\n');
            write_before(ctrl.get_mut(), &bytes, svc.expiry).await?;
            if let Some(tx) = guard {
                tx.commit().await?;
            }
        } else {
            let msg = timeout(Duration::from_secs(5), call(&mut data)).await??;
            if msg.target.starts_with("/internal/wti/v1/") {
                // Same physical guard as stop/revoke; the registered coordinator must
                // not publish after disconnect or lapse of this delivery's deadline.
                let mut guard = svc.db.reader.begin().await?;
                sqlx::query("SELECT pg_advisory_xact_lock_shared(471149)")
                    .execute(&mut *guard)
                    .await?;
                let mut deadline = svc.expiry;
                let r = match svc.exchange(&msg).await {
                    Ok((r, expires, settling))
                        if svc.permitted(settling).await.unwrap_or(false) && now() < expires =>
                    {
                        deadline = expires.min(svc.expiry);
                        r
                    }
                    Ok(_) => Reply::error(404, "NOT_FOUND_OR_DENIED"),
                    Err(e) => {
                        diagnostic("exchange", &e);
                        match e.to_string().as_str() {
                            "CONFLICT" => Reply::error(409, "CONFLICT"),
                            "CUT_UNSTABLE" => Reply::error(409, "CUT_UNSTABLE"),
                            "SNAPSHOT_EXPIRED" => Reply::error(410, "SNAPSHOT_EXPIRED"),
                            "RESOURCE_LIMIT" => Reply::error(413, "RESOURCE_LIMIT"),
                            "INVALID_ARGUMENT" => Reply::error(400, "INVALID_ARGUMENT"),
                            "UNKNOWN" => Reply::error(503, "UNKNOWN"),
                            _ => Reply::error(404, "NOT_FOUND_OR_DENIED"),
                        }
                    }
                };
                send(data.get_mut(), r, deadline).await?;
                guard.commit().await?;
            } else {
                let r = svc.business(&msg).await.unwrap_or_else(|e| {
                    diagnostic("admission", &e);
                    Reply::error(503, "UNAVAILABLE")
                });
                send(data.get_mut(), r, svc.expiry).await?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn refuses_expired_before_writing_any_byte() -> Result<()> {
        let (mut writer, mut receiver) = UnixStream::pair()?;
        assert!(send(&mut writer, Reply::error(404, "WITHHELD"), now())
            .await
            .is_err());
        drop(writer);
        let mut body = vec![];
        assert_eq!(receiver.read_to_end(&mut body).await?, 0);
        Ok(())
    }
}
