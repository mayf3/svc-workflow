"""Generate a fresh synthetic Svc migration-29 or migration-30 history using the actual predecessor."""
import os
import sys
from pathlib import Path
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_local import OLD, ROOT, WORK, archive, build, setup
from isolate import run

TEST = """
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;
#[tokio::test]
async fn capture() {
    let options: sqlx::postgres::PgConnectOptions = std::env::var("TEST_DATABASE_URL").unwrap().parse().unwrap();
    assert_eq!(options.get_username(), "unattended_fixture");
    assert_eq!(options.get_socket().unwrap(), std::env::temp_dir().parent().unwrap());
    let pool = PgPool::connect_with(options).await.unwrap();
    sqlx::migrate::Migrator::new(std::path::Path::new("migrations")).await.unwrap().run(&pool).await.unwrap();
    let (owner, domain) = seed(&pool).await;
    let (v, _) = version(&pool, domain, owner, json!({"type":"object"})).await;
    svc_workflow::application::definition_governance::governance_publish_version(
        &pool,owner,"old-publish","isolated-test",v,None,
        svc_workflow::store::postgres::admission_gate::AdmissionGate::disabled()).await.unwrap();
    let w = create(&pool, owner,domain,v,json!({"business":"real predecessor data"})).await.unwrap();
    assert_eq!(w.workflow_state_version, 1);
    let mut data = json!({});
    let names:Vec<String> = sqlx::query_scalar(
       "SELECT tablename::text FROM pg_tables WHERE schemaname='public' AND tablename <> '_sqlx_migrations' ORDER BY tablename")
       .fetch_all(&pool).await.unwrap();
    for name in names {
        assert!(name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'));
        let rows:Option<Value> = sqlx::query_scalar(&format!("SELECT jsonb_agg(to_jsonb(t)) FROM {name} t"))
            .fetch_one(&pool).await.unwrap();
        if let Some(rows) = rows {data[name] = rows;}
    }
    std::fs::write(std::env::temp_dir().join("history.json"), serde_json::to_vec(&data).unwrap()).unwrap();
}
"""


def export(tag):
    setup()
    revision = {"v30": OLD, "v29": "bc53ce4a63572de9d8b28ebb07e5b9b9b45c3fec"}[tag]
    support = (ROOT / "tests/owner_obligations/support.rs").read_text()
    adapter = (support[support.index("pub async fn seed("):support.index("pub async fn actor(")]
               + support[support.index("pub async fn create("):support.index("pub async fn request(")])
    adapter = adapter.replace("crate::common::admitting_gate()", "AdmissionGate::disabled()")
    with tempfile.TemporaryDirectory(dir=WORK, prefix=tag+"-") as td:
        old = Path(td)
        archive(revision, old)
        (old / "tests/old_history.rs").write_text(TEST + adapter)
        binary = build(old, tag, ["old_history"])
        result, output = run(WORK / f"bin/{tag}_old_history", source=old, export_history=tag)
        if result["exit"]:
            raise RuntimeError(output[-680:])
        print(revision, binary, result)


if __name__ == "__main__":
    export(sys.argv[1] if len(sys.argv) == 2 else "v30")
