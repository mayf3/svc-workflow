//! The reviewed migration list is input, never inferred from the running DB.
//! SQLx must load exactly these bytes before it may touch the new private DB.
use super::*;
use sha2::{Digest, Sha384};
use sqlx::migrate::Migrator;

pub(super) const SOURCE_VERSION: &str = "2";
type Tx<'a> = Transaction<'a, Postgres>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    migrations: BTreeMap<String, String>,
    capture: BTreeMap<String, String>,
    fenced: Vec<String>,
}

fn inventory() -> Result<Inventory> {
    Ok(serde_json::from_str(include_str!("storage.json"))?)
}

fn validate<'a>(
    expected: &Inventory,
    rows: impl Iterator<Item = (i64, &'a str, String, bool)>,
) -> Result<()> {
    let mut reviewed = expected.migrations.iter();
    let mut n = 0;
    for (version, description, checksum, success) in rows {
        n += 1;
        let (file, digest) = reviewed.next().context("unreviewed migration")?;
        ensure!(
            success
                && version == n
                && file == &format!("{version:04}_{}.sql", description.replace(' ', "_"))
                && *digest == checksum,
            "migration mismatch"
        );
    }
    ensure!(
        reviewed.next().is_none() && n == crate::http::EXPECTED_MIGRATION_VERSION,
        "incomplete migration history"
    );
    Ok(())
}

pub(super) fn review_sources(migrator: &Migrator) -> Result<()> {
    validate(
        &inventory()?,
        migrator.iter().map(|m| {
            (
                m.version,
                m.description.as_ref(),
                format!("{:x}", Sha384::digest(m.sql.as_bytes())),
                true,
            )
        }),
    )
}

pub(super) async fn applied(tx: &mut Tx<'_>) -> Result<()> {
    let rows: Vec<(i64, String, String, bool)> = sqlx::query_as(
        "SELECT version, description, encode(checksum,'hex'), success
         FROM public._sqlx_migrations ORDER BY version",
    )
    .fetch_all(&mut **tx)
    .await?;
    validate(
        &inventory()?,
        rows.iter()
            .map(|(v, d, h, s)| (*v, d.as_str(), h.clone(), *s)),
    )
}

// Recheck the installed guards, real role privileges and native producer set
// before releasing the setup role and in the verifier's repeatable-read cut.
pub(super) async fn inspect(tx: &mut Tx<'_>) -> Result<String> {
    let expected = inventory()?;
    let triggers: Value = sqlx::query_scalar(include_str!("storage.sql"))
        .bind(json!(expected.capture))
        .bind(expected.fenced)
        .fetch_optional(&mut **tx)
        .await?
        .context("storage coverage mismatch")?;
    hash(&triggers)
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
