use sqlx::{postgres::PgPoolOptions, PgPool};

// Offset only the worker's database clock in this fresh SQLx database. The
// Case timestamps and immutable follow-up records remain untouched.
pub(crate) async fn worker_clock(pool: &PgPool, minutes: i32) -> PgPool {
    sqlx::raw_sql(
        "CREATE SCHEMA IF NOT EXISTS test_clock;
         CREATE OR REPLACE FUNCTION test_clock.clock_timestamp()
         RETURNS timestamptz VOLATILE LANGUAGE SQL AS $$
           SELECT pg_catalog.clock_timestamp()
                + current_setting('test_clock.offset_minutes')::int * interval '1 minute'
         $$;",
    )
    .execute(pool)
    .await
    .unwrap();
    PgPoolOptions::new()
        .max_connections(1)
        .after_connect(move |conn, _| {
            Box::pin(async move {
                sqlx::query(
                    "SELECT set_config('search_path','test_clock,pg_catalog,public',false),
                                 set_config('test_clock.offset_minutes',$1,false)",
                )
                .bind(minutes.to_string())
                .execute(conn)
                .await?;
                Ok(())
            })
        })
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap()
}
