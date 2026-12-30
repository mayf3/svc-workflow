//! CTR-HWI-001. Only a dedicated, pinned transport establishes the client.
//! Ordinary HTTP and other protected listeners cannot supply this extension.
use super::m5_channel::TlsConfig;
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
    response::IntoResponse,
    Router,
};
use hyper::{body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use std::{io, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    time::timeout,
};
use tower::ServiceExt;
use uuid::Uuid;

#[derive(Clone)]
pub struct ClientBinding {
    pub client: String,
    pub domain: Uuid,
    pub expires: i64,
}

pub struct Listener {
    socket: TcpListener,
    tls: TlsConfig,
    leaf_sha256: String,
    binding: ClientBinding,
}

fn permitted(method: &Method, path: &str) -> bool {
    const ROOT: &str = "/internal/v1/human-work-items";
    if path == ROOT {
        return method == Method::GET;
    }
    let Some(rest) = path.strip_prefix(ROOT).and_then(|s| s.strip_prefix('/')) else {
        return false;
    };
    let (id, suffix) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    if !Uuid::parse_str(id).is_ok_and(|v| v.to_string() == id && !v.is_nil()) {
        return false;
    }
    match suffix {
        "" | "/submissions/receipt" => method == Method::GET,
        "/submissions" => method == Method::POST,
        _ => false,
    }
}

impl Listener {
    async fn connection(&self, socket: TcpStream, app: Router) -> io::Result<()> {
        let (stream, fingerprint, _) = self.tls.accept_peer(socket).await?;
        if fingerprint != self.leaf_sha256 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let service = service_fn(|mut request: Request<Incoming>| {
            let app = app.clone();
            let binding = self.binding.clone();
            async move {
                if chrono::Utc::now().timestamp() >= binding.expires
                    || request.uri().authority().is_some()
                    || !permitted(request.method(), request.uri().path())
                {
                    return Ok(StatusCode::NOT_FOUND.into_response());
                }
                request.extensions_mut().insert(binding);
                app.oneshot(request.map(Body::new)).await
            }
        });
        http1::Builder::new()
            .keep_alive(false)
            .serve_connection(TokioIo::new(stream), service)
            .await
            .map_err(io::Error::other)
    }
}

pub async fn serve(listener: Option<Listener>, app: Router) -> io::Result<()> {
    let Some(listener) = listener else {
        return std::future::pending().await;
    };
    let listener = Arc::new(listener);
    let slots = Arc::new(Semaphore::new(4));
    loop {
        let (socket, _) = listener.socket.accept().await?;
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let server = listener.clone();
        let app = app.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = timeout(Duration::from_secs(10), server.connection(socket, app)).await;
        });
    }
}

pub async fn configured() -> io::Result<Option<Listener>> {
    pinned_listener("WORKFLOW_WORK_ITEM_MTLS").await
}

async fn pinned_listener(prefix: &str) -> io::Result<Option<Listener>> {
    if std::env::var_os(format!("{prefix}_BIND")).is_none() {
        return Ok(None);
    }
    let setting = |key: &str| std::env::var(format!("{prefix}_{key}")).map_err(io::Error::other);
    let address: SocketAddr = setting("BIND")?.parse().map_err(io::Error::other)?;
    let client = setting("CLIENT_ID")?;
    let domain = setting("DOMAIN_ID")?;
    let expires: i64 = setting("EXPIRES_AT")?.parse().map_err(io::Error::other)?;
    let leaf_sha256 = setting("CLIENT_SHA256")?;
    let id = Uuid::parse_str(&domain).map_err(io::Error::other)?;
    if !address.ip().is_loopback()
        || address.port() == 0
        || client.is_empty()
        || client.len() > 96
        || !client.bytes().all(|c| c.is_ascii_graphic())
        || id.is_nil()
        || id.to_string() != domain
        || expires <= chrono::Utc::now().timestamp()
        || leaf_sha256.len() != 64
        || !leaf_sha256
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid work item channel binding",
        ));
    }
    let tls = TlsConfig::tls13_from_pem(
        &std::fs::read(setting("CERT")?)?,
        &std::fs::read(setting("KEY")?)?,
        &std::fs::read(setting("CLIENT_CA")?)?,
    )?;
    Ok(Some(Listener {
        socket: TcpListener::bind(address).await?,
        tls,
        leaf_sha256,
        binding: ClientBinding {
            client,
            domain: id,
            expires,
        },
    }))
}

mod issuer;
pub use issuer::{configured_issuer, serve_issuer, IssuerListener};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_resource_transport() {
        let root = "/internal/v1/human-work-items";
        let item = format!("{root}/{}", Uuid::new_v4());
        for path in [
            root.to_string(),
            item.clone(),
            format!("{item}/submissions/receipt"),
        ] {
            assert!(permitted(&Method::GET, &path));
            assert!(!permitted(&Method::POST, &path));
        }
        assert!(permitted(&Method::POST, &format!("{item}/submissions")));
        for path in [
            "/healthz",
            "/internal/v1/workflow-instances",
            &format!("{root}/../workflow-instances"),
            &format!("{item}//submissions"),
            &format!("{item}%2fsubmissions"),
        ] {
            for method in [Method::POST, Method::GET, Method::HEAD] {
                assert!(!permitted(&method, path));
            }
        }
    }
}
