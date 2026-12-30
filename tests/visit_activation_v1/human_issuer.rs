//! Exercise the installed proof listener with real, disposable mTLS peers.
use super::*;
use sha2::{Digest, Sha256};
use std::{env, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};
use svc_workflow::http::work_item_channel as channel;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{
    client::TlsStream,
    rustls::{
        pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer},
        ClientConfig, RootCertStore,
    },
    TlsConnector,
};

fn pem(file: &str) -> PathBuf {
    PathBuf::from(env::var_os("M503B_TLS_DIR").unwrap()).join(file)
}
fn cert(name: &str) -> CertificateDer<'static> {
    CertificateDer::from_pem_file(pem(&format!("{name}.pem"))).unwrap()
}
fn endpoint(name: &str, domain: Uuid, peer: &str, expires: i64) -> SocketAddr {
    let socket = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = socket.local_addr().unwrap();
    for (suffix, value) in [
        ("BIND", addr.to_string()),
        ("CLIENT_ID", "test-client".into()),
        ("DOMAIN_ID", domain.to_string()),
        ("EXPIRES_AT", expires.to_string()),
        (
            "CLIENT_SHA256",
            hex::encode(Sha256::digest(cert(peer).as_ref())),
        ),
        ("CERT", pem("server.pem").display().to_string()),
        ("KEY", pem("server.key").display().to_string()),
        ("CLIENT_CA", pem("ca.pem").display().to_string()),
    ] {
        env::set_var(format!("WORKFLOW_WORK_ITEM_{name}_{suffix}"), value);
    }
    addr
}

type Peer = BufReader<TlsStream<TcpStream>>;

async fn request(addr: SocketAddr, peer: &str, query: &Value) -> Peer {
    let mut roots = RootCertStore::empty();
    roots.add(cert("ca")).unwrap();
    let key = PrivateKeyDer::from_pem_file(pem(&format!("{peer}.key"))).unwrap();
    let cfg = ClientConfig::builder_with_provider(Arc::new(
        tokio_rustls::rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&tokio_rustls::rustls::version::TLS13])
    .unwrap()
    .with_root_certificates(roots)
    .with_client_auth_cert(vec![cert(peer)], key)
    .unwrap();
    let client = TlsConnector::from(Arc::new(cfg));
    let mut conn = client
        .connect(
            "localhost".try_into().unwrap(),
            TcpStream::connect(addr).await.unwrap(),
        )
        .await
        .unwrap();
    conn.write_all(format!("{query}\n").as_bytes())
        .await
        .unwrap();
    conn.flush().await.unwrap();
    BufReader::new(conn)
}

async fn receive(conn: &mut Peer) -> Option<Value> {
    let mut out = String::new();
    match timeout(Duration::from_secs(4), conn.read_line(&mut out))
        .await
        .expect("proof timeout")
    {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(serde_json::from_str(&out).unwrap()),
    }
}

#[tokio::test]
#[ignore = "requires isolated primary, independent process and ephemeral M5 TLS fixture"]
async fn pinned_proof_peer_holds_grant_until_durable_ack() {
    assert!(common::isolated_socket(
        &common::test_database_url().parse().unwrap()
    ));
    let c = Case::new().await;
    let (_, id) = c.start().await;
    let item = c.item(id).await;
    let edge = uuid(&item["options"][0]["transition_id"]);
    let until = chrono::Utc::now().timestamp() + 300;
    let cfg = app_config(&c.jwks.url, vec![], true);
    let state = AppState::with_work_item_pairing(
        c.pool.clone(),
        &cfg,
        Some("test-client".to_string()),
        None,
    );
    endpoint("MTLS", c.domain, "client", until);
    let access = channel::configured().await.unwrap().unwrap();
    endpoint("ISSUER", c.domain, "client", until);
    assert!(channel::configured_issuer(Some(&access)).await.is_err());
    let addr = endpoint("ISSUER", c.domain, "other", until);
    let issuer = channel::configured_issuer(Some(&access)).await.unwrap();
    let service = tokio::spawn(channel::serve_issuer(issuer, state));
    let basic = json!({"challenge":"3".repeat(64),"domainId":c.domain,"clientId":"test-client",
        "sub":c.actor,"purpose":"read","loginRef":Uuid::new_v4()});
    let mut wrong_peer = request(addr, "client", &basic).await;
    assert_eq!(receive(&mut wrong_peer).await, None);
    for (k, val) in [
        ("challenge", json!("bad")),
        ("domainId", json!(Uuid::new_v4())),
        ("sub", json!(Uuid::new_v4())),
        ("clientId", json!("unpaired")),
        ("activationId", json!(id)),
        ("unknown", Value::Null),
        ("purpose", json!("submit")),
    ] {
        let mut bad = basic.clone();
        bad[k] = val;
        let mut conn = request(addr, "other", &bad).await;
        assert!(receive(&mut conn).await.is_none());
    }
    let mut read = request(addr, "other", &basic).await;
    let view = receive(&mut read).await.unwrap();
    assert_eq!(view["grant_epoch"], c.epoch);
    assert!(view.get("option").is_none());
    drop(read);
    let mut mismatched = request(addr, "other", &basic).await;
    assert!(receive(&mut mismatched).await.is_some());
    let ack = json!({"committed":true,"challenge":"b".repeat(64)});
    mismatched
        .get_mut()
        .write_all(format!("{ack}\n").as_bytes())
        .await
        .unwrap();
    mismatched.get_mut().flush().await.unwrap();
    assert!(receive(&mut mismatched).await.is_none());
    let mut query = basic.clone();
    query["purpose"] = json!("submit");
    query["activationId"] = json!(id);
    query["transitionId"] = json!(Uuid::new_v4());
    let mut bad = request(addr, "other", &query).await;
    assert_eq!(receive(&mut bad).await, None);
    query["transitionId"] = json!(edge);
    query["challenge"] = json!("4".repeat(64));
    let mut conn = request(addr, "other", &query).await;
    let proof = receive(&mut conn).await.unwrap();
    assert_eq!(proof["expiresAt"], until);
    assert_eq!(proof["option"]["transitionId"], json!(edge));
    assert_eq!(
        proof["option"]["questionSha256"],
        svc_workflow::domain::definition::digest::compute_json_digest(&item).unwrap()
    );
    assert!(proof["option"].get("title").is_none());
    let withdrawal = grant(&c.pool, c.domain, c.actor, "revoke");
    tokio::pin!(withdrawal);
    assert!(timeout(Duration::from_millis(75), &mut withdrawal)
        .await
        .is_err());
    let ack = json!({"committed":true,"challenge":query["challenge"]});
    conn.get_mut()
        .write_all(format!("{ack}\n").as_bytes())
        .await
        .unwrap();
    conn.get_mut().flush().await.unwrap();
    assert_eq!(
        receive(&mut conn).await.unwrap(),
        json!({"complete":true,"challenge":query["challenge"]})
    );
    assert!(withdrawal.await > c.epoch);
    let mut revoked = request(addr, "other", &basic).await;
    assert_eq!(receive(&mut revoked).await, None);
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_human_work_item_commands WHERE activation_id=$1",
    )
    .bind(id)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
    service.abort();
}
