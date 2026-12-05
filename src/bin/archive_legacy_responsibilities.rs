// WPBC-L3A T2 executor: 官方历史冻结责任行归档维护命令。
//
// 受控入口（无裸 SQL 旁路）：仅归档「切点前已停涨的历史冻结基线」——
// status='open' ∧ effect_evidence='effect_unknown' ∧ lease_expires_at IS NULL
// ∧ claimed_by IS NULL ∧ created_at < cutoff；归档 = 置 status='resolved'
// （表 CHECK 枚举内的终态），不删除任何行；幂等，可重复执行。
//
// 用法：
//   archive_legacy_responsibilities --dry-run [--cutoff 2026-12-04T00:00:00Z]
//   archive_legacy_responsibilities --apply   [--cutoff ...]
// 缺省 cutoff = 当前时刻（即「此前所有存量」）。输出 JSON 摘要。
use chrono::{DateTime, Utc};
use svc_workflow::store::postgres::responsibility_chain::archive_legacy_frozen_responsibilities;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut dry_run = true;
    let mut cutoff: DateTime<Utc> = Utc::now();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--apply" => dry_run = false,
            "--dry-run" => dry_run = true,
            "--cutoff" => {
                i += 1;
                cutoff = args
                    .get(i)
                    .ok_or("--cutoff requires an RFC3339 timestamp")?
                    .parse()?;
            }
            other => return Err(format!("unknown argument: {other}").into()),
        }
        i += 1;
    }

    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&url)
        .await?;

    let cutoff_str = cutoff.to_rfc3339();
    let (matched, archived) = archive_legacy_frozen_responsibilities(&pool, cutoff, dry_run).await?;
    println!(
        "{{\"mode\":\"{}\",\"cutoff\":\"{}\",\"matched\":{},\"archived\":{}}}",
        if dry_run { "dry-run" } else { "apply" },
        cutoff_str,
        matched,
        archived
    );
    Ok(())
}
