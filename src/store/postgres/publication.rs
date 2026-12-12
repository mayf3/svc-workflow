//! Entry points for the transaction-scoped M5 publication barrier.
//! Take the publication scope before business row locks, including on
//! non-M5 routes. Authorization is still checked on the locked records.
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;

pub(crate) async fn identity_snapshot(tx: &mut Tx<'_>) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock_shared(51303, 1)")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) async fn global(tx: &mut Tx<'_>) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT workflow_m5_writer(NULL)")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) async fn domain(tx: &mut Tx<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT workflow_m5_writer($1)")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) async fn instance(tx: &mut Tx<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT workflow_m5_writer(domain_id) FROM workflow_instances WHERE workflow_instance_id=$1")
        .bind(id).execute(&mut **tx).await?;
    Ok(())
}

// Order by actual advisory key (not UUID), including hash collisions.
pub(crate) async fn pair(tx: &mut Tx<'_>, a: Uuid, b: Uuid) -> Result<(), sqlx::Error> {
    let domains: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT ON (hashtext(domain_id::text)) domain_id
         FROM workflow_instances WHERE workflow_instance_id IN ($1,$2)
         ORDER BY hashtext(domain_id::text), domain_id",
    )
    .bind(a)
    .bind(b)
    .fetch_all(&mut **tx)
    .await?;
    for id in domains {
        domain(tx, id).await?;
    }
    Ok(())
}

pub(crate) async fn version(tx: &mut Tx<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT workflow_m5_writer(f.domain_id) FROM workflow_definitions f
                 JOIN workflow_definition_versions v USING(workflow_definition_id)
                 WHERE v.definition_version_id=$1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(crate) async fn intent(tx: &mut Tx<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT workflow_m5_writer(w.domain_id) FROM workflow_owner_obligation_intents i
                 JOIN workflow_instances w ON w.workflow_instance_id=i.source_instance_id
                 WHERE i.intent_id=$1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(crate) async fn case(tx: &mut Tx<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT workflow_m5_writer(w.domain_id) FROM workflow_assistance_cases c
                 JOIN workflow_instances w USING(workflow_instance_id) WHERE c.assistance_case_id=$1")
        .bind(id).execute(&mut **tx).await?;
    Ok(())
}
