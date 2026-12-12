mod common;
#[path = "authorized_actions_r4/fixture.rs"]
#[allow(dead_code)]
mod fixture;
mod m5_delegation_transport;
mod m5_delivery;
mod m5_host;
use fixture::Fixture;
use m5_delegation_transport::Server;
use serde_json::{json, Value};
use sqlx::{postgres::PgConnectOptions, PgPool};
use uuid::Uuid;

mod support {
    pub fn persist_probe(name: &str, body: &serde_json::Value) {
        let dir = std::path::PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").unwrap());
        std::fs::write(
            dir.join(format!("m5-{name}.json")),
            serde_json::to_vec(body).unwrap(),
        )
        .unwrap();
    }
}

struct FixtureState {
    pool: PgPool,
    http: Server,
    f: Fixture,
}
async fn setup() -> FixtureState {
    use std::{env, path::PathBuf};
    let socket = PathBuf::from(env::var_os("PGHOST").expect("isolated PG socket"));
    assert!(socket.is_absolute());
    let options: PgConnectOptions = env::var("TEST_DATABASE_URL")
        .expect("disposable DB")
        .parse()
        .unwrap();
    assert_eq!(options.get_socket(), Some(&socket));
    assert!(env::var("M503B_TLS_DIR").is_ok() && env::var("M503B_STUB_PORT_3").is_ok());
    let pool = PgPool::connect_with(options.application_name("m5-svc-a"))
        .await
        .unwrap();
    sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    let http = m5_delegation_transport::start_mode(&pool, true).await;
    let f = fixture::setup(&pool, 3).await;

    FixtureState { pool, http, f }
}

async fn register(
    s: &FixtureState,
    root: Uuid,
    source: Uuid,
    kind: &str,
    version: Uuid,
    actor: Uuid,
    op: &str,
) -> Uuid {
    let a = s.f.coordinator;
    sqlx::query("INSERT INTO m5r_enrollment VALUES ($1,$2,$3,$4,$5,$6,'m5-transport-test') ON CONFLICT DO NOTHING")
        .bind(s.f.domain).bind(source).bind(kind).bind(version).bind(root).bind(s.http.channel_id())
        .execute(&s.pool).await.unwrap();
    sqlx::query(
        "INSERT INTO domain_role_bindings(binding_id,domain_id,principal_id,role_key)
       VALUES(gen_random_uuid(),$1,$2,'DOMAIN_MEMBER') ON CONFLICT DO NOTHING",
    )
    .bind(s.f.domain)
    .bind(a)
    .execute(&s.pool)
    .await
    .unwrap();
    sqlx::query_scalar("INSERT INTO m5r_grants SELECT gen_random_uuid(),e.domain_id,$2,$3,$4,$5,$6,
         $7,$8,'modern',$9,$10,e.eligibility_epoch,p.policy_revision,now()-interval '1 minute',now()+interval '1 hour',false
         FROM workflow_m5_epochs e CROSS JOIN m5r_environment p WHERE e.domain_id=$1 RETURNING grant_id")
         .bind(s.f.domain).bind(source).bind(kind).bind(version).bind(actor).bind(s.http.channel_id())
         .bind("m5-transport-test").bind(root).bind(op).bind(a).fetch_one(&s.pool).await.unwrap()
}

#[path = "m5_repair_cases/ledger.rs"]
mod ledger;
