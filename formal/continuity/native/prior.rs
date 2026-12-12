// This crate is compiled only against the archived pre-0036 sources.
const TIP: i64 = 35;

async fn migration_control(pool: &PgPool, _: &Value, phase: &str) -> Vec<Value> {
    assert_eq!(phase, "old-check");
    let tip: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success")
        .fetch_one(pool)
        .await
        .unwrap();
    assert!(matches!(tip, 41 | 44));
    let old = sqlx::migrate::Migrator::new(std::path::Path::new("migrations35"))
        .await
        .unwrap();
    let version = match old.run(pool).await.unwrap_err() {
        sqlx::migrate::MigrateError::VersionMissing(v) if v > TIP && v <= tip => v,
        other => panic!("unexpected refusal {other:?}"),
    };
    let retained: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations WHERE success")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(tip, retained);
    vec![json!({"denied":"VersionMissing","version":version,"tip":tip})]
}
