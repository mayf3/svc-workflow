//! Runs only in an explicitly provided disposable database.
use sqlx::{postgres::PgConnectOptions, PgPool};
use uuid::Uuid;

async fn database() -> PgPool {
    let url = std::env::var("TEST_DATABASE_URL").expect("dedicated PG fixture required");
    let socket = std::path::PathBuf::from(std::env::var_os("PGHOST").expect("isolated PG socket"));
    let options: PgConnectOptions = url.parse().unwrap();
    assert!(socket.is_absolute());
    assert_eq!(options.get_socket(), Some(&socket));
    assert!(std::env::var_os("M503B_TLS_DIR").is_some());
    let pool = PgPool::connect_with(options).await.unwrap();
    sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    pool
}

async fn epoch(pool: &PgPool, domain: Uuid) -> i64 {
    sqlx::query_scalar("SELECT authority_epoch FROM workflow_m5_epochs WHERE domain_id=$1")
        .bind(domain)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn real_domain_fence_prevents_stale_release_and_restored_values_cannot_reuse_epoch() {
    let pool = database().await;
    let domain = Uuid::new_v4();
    let other = Uuid::new_v4();
    for id in [domain, other] {
        sqlx::query(
            "INSERT INTO domains(domain_id, domain_key, display_name)
                     VALUES ($1, $1::uuid::text, 'isolated domain')",
        )
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(epoch(&pool, id).await, 1);
    }
    let mut publishing = pool.begin().await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock_shared(51303,1),
                        pg_advisory_xact_lock_shared(51304,hashtext($1::uuid::text))",
    )
    .bind(domain)
    .execute(&mut *publishing)
    .await
    .unwrap();
    let mut writer = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL lock_timeout = '200ms'")
        .execute(&mut *writer)
        .await
        .unwrap();
    let blocked = sqlx::query("UPDATE domains SET enabled=false WHERE domain_id=$1")
        .bind(domain)
        .execute(&mut *writer)
        .await
        .unwrap_err();
    assert_eq!(
        blocked.as_database_error().unwrap().code().as_deref(),
        Some("55P03")
    );
    writer.rollback().await.unwrap();
    assert_eq!(epoch(&pool, domain).await, 1);
    publishing.rollback().await.unwrap();
    let mut disable = pool.begin().await.unwrap();
    sqlx::query("UPDATE domains SET enabled=false WHERE domain_id=$1")
        .bind(domain)
        .execute(&mut *disable)
        .await
        .unwrap();
    let acquired: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_xact_lock_shared(51304,hashtext($1::uuid::text))",
    )
    .bind(domain)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!acquired);
    disable.commit().await.unwrap();
    assert_eq!(epoch(&pool, domain).await, 2);
    sqlx::query("UPDATE domains SET enabled=true WHERE domain_id=$1")
        .bind(domain)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(epoch(&pool, domain).await, 3);
    // A stale authorization cannot come back after a Domain delete/recreate,
    // even when the same UUID and visible fields are restored.
    sqlx::query("DELETE FROM domains WHERE domain_id=$1")
        .bind(domain)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(epoch(&pool, domain).await, 4);
    sqlx::query(
        "INSERT INTO domains(domain_id,domain_key,display_name)
             VALUES($1,$1::uuid::text,'isolated domain')",
    )
    .bind(domain)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(epoch(&pool, domain).await, 5);
    // Exhaustion must abort the entire change. No wraparound or best effort.
    sqlx::query(
        "UPDATE workflow_m5_epochs SET authority_epoch=9007199254740991 WHERE domain_id=$1",
    )
    .bind(domain)
    .execute(&pool)
    .await
    .unwrap();
    let exhausted = sqlx::query("UPDATE domains SET enabled=false WHERE domain_id=$1")
        .bind(domain)
        .execute(&pool)
        .await
        .unwrap_err();
    assert_eq!(
        exhausted.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT enabled FROM domains WHERE domain_id=$1")
            .bind(domain)
            .fetch_one(&pool)
            .await
            .unwrap()
    );
    assert_eq!(epoch(&pool, domain).await, 9_007_199_254_740_991);
    assert_eq!(epoch(&pool, other).await, 1);
    for sql in [
        "UPDATE workflow_m5_epochs SET authority_epoch=1 WHERE domain_id=$1",
        "DELETE FROM workflow_m5_epochs WHERE domain_id=$1",
    ] {
        assert!(sqlx::query(sql).bind(domain).execute(&pool).await.is_err());
    }
    assert_eq!(epoch(&pool, domain).await, 9_007_199_254_740_991);
}
