use super::*;
use std::path::Path;

#[tokio::test]
async fn source_bytes_and_version_are_reviewed() -> Result<()> {
    let migrations =
        Migrator::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations")).await?;
    review_sources(&migrations)?;
    let row = |m: &sqlx::migrate::Migration| {
        (
            m.version,
            m.description.to_string(),
            format!("{:x}", Sha384::digest(m.sql.as_bytes())),
            true,
        )
    };
    let source = migrations.iter().map(row).collect::<Vec<_>>();
    for case in 0..5 {
        let mut bad = source.clone();
        match case {
            0 => bad.truncate(50),
            1 => bad[0].0 += 1,
            2 => bad[0].1.push('x'),
            3 => bad[0].2.replace_range(..1, "z"),
            _ => bad[0].3 = false,
        }
        assert!(validate(
            &inventory()?,
            bad.iter()
                .map(|(v, d, h, s)| (*v, d.as_str(), h.clone(), *s))
        )
        .is_err());
    }
    Ok(())
}
