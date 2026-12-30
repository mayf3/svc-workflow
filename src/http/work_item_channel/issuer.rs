//! A distinct local mTLS channel for one issuer. No bearer, URL, router,
//! user-selected endpoint or alternate way to submit an action.
use super::{pinned_listener, Listener};
use crate::http::AppState;
use crate::store::postgres::workflow_instance_repository::human_work_items::begin_proof;
use serde::Deserialize;
use std::{io, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    sync::Semaphore,
    time::timeout,
};

pub struct IssuerListener(Listener);

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

pub async fn configured_issuer(resource: Option<&Listener>) -> io::Result<Option<IssuerListener>> {
    let Some(private) = pinned_listener("WORKFLOW_WORK_ITEM_ISSUER").await? else {
        return Ok(None);
    };
    let public = resource.ok_or_else(denied)?;
    if private.leaf_sha256 == public.leaf_sha256
        || private.binding.domain != public.binding.domain
        || private.binding.client != public.binding.client
        || private.binding.expires > public.binding.expires
    {
        return Err(denied());
    }
    Ok(Some(IssuerListener(private)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Commit {
    challenge: String,
    committed: bool,
}

async fn line<T: tokio::io::AsyncRead + Unpin>(r: &mut BufReader<T>) -> io::Result<Vec<u8>> {
    let mut frame = Vec::new();
    (&mut *r).take(4097).read_until(b'\n', &mut frame).await?;
    if frame.len() > 4096 || frame.pop() != Some(b'\n') || !r.buffer().is_empty() {
        return Err(denied());
    }
    Ok(frame)
}

impl IssuerListener {
    async fn prove(&self, socket: TcpStream, state: &AppState) -> io::Result<()> {
        let (stream, leaf, _) = self.0.tls.accept_peer(socket).await?;
        let b = &self.0.binding;
        let now = || chrono::Utc::now().timestamp();
        if leaf != self.0.leaf_sha256 || now() >= b.expires {
            return Err(denied());
        }
        let mut io = BufReader::new(stream);
        let request = line(&mut io).await?;
        let proof = begin_proof(
            &state.pool,
            &request,
            &b.client,
            b.domain,
            b.expires,
            state.execution_control.max_returns_per_edge,
            &state.work_item_authority,
        )
        .await
        .map_err(|_| denied())?;
        let mut frame = serde_json::to_vec(&proof.value).map_err(|_| denied())?;
        if frame.len() >= 8192 || now() >= proof.expires {
            return Err(denied());
        }
        frame.push(b'\n');
        io.get_mut().write_all(&frame).await?;
        io.get_mut().flush().await?;
        // Keep the transaction alive across the Auth audit commit. Auth must
        // discard the signed response unless this final acknowledgment arrives.
        let ack: Commit = serde_json::from_slice(&line(&mut io).await?).map_err(|_| denied())?;
        if !ack.committed || ack.challenge != proof.challenge || now() >= proof.expires {
            return Err(denied());
        }
        proof.tx.commit().await.map_err(|_| denied())?;
        if now() >= proof.expires {
            return Err(denied());
        }
        let end = format!(
            "{{\"challenge\":\"{}\",\"complete\":true}}\n",
            proof.challenge
        );
        io.get_mut().write_all(end.as_bytes()).await?;
        io.get_mut().shutdown().await
    }
}

pub async fn serve_issuer(listener: Option<IssuerListener>, state: AppState) -> io::Result<()> {
    let Some(listener) = listener else {
        return std::future::pending().await;
    };
    let listener = Arc::new(listener);
    let slots = Arc::new(Semaphore::new(4));
    loop {
        let (socket, peer) = listener.0.socket.accept().await?;
        if !peer.ip().is_loopback() {
            continue;
        }
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let server = listener.clone();
        let state = state.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = timeout(Duration::from_secs(8), server.prove(socket, &state)).await;
        });
    }
}
