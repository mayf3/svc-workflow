//! Authorization-related database queries for the definition repository.
//!
//! Handles:
//! - Principal existence and enabled checks
//! - Domain enabled check
//! - Domain role binding checks (DOMAIN_OWNER)

use crate::domain::definition::error::DefinitionError;

use super::error_mapping::map_db_error;
use super::PgDefinitionRepository;

impl PgDefinitionRepository {
    pub(super) async fn check_principal_enabled_inner(
        &self,
        principal_id: uuid::Uuid,
    ) -> Result<bool, DefinitionError> {
        let row: Option<(bool,)> =
            sqlx::query_as("SELECT enabled FROM principals WHERE principal_id = $1")
                .bind(principal_id)
                .fetch_optional(&mut *self.connection().await?)
                .await
                .map_err(map_db_error)?;

        Ok(row.map(|r| r.0).unwrap_or(false))
    }

    pub(super) async fn check_domain_enabled_inner(
        &self,
        domain_id: uuid::Uuid,
    ) -> Result<bool, DefinitionError> {
        let mut connection = self.connection().await?;
        if let super::connection::Lease::Receipt(tx) = &mut connection {
            // Serialize the Domain and Owner checks with configuration
            // changes, while leaving independent reads lock-free.
            super::super::publication::domain(tx, domain_id)
                .await
                .map_err(map_db_error)?;
        }
        let row: Option<(bool,)> =
            sqlx::query_as("SELECT enabled FROM domains WHERE domain_id = $1")
                .bind(domain_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(map_db_error)?;

        Ok(row.map(|r| r.0).unwrap_or(false))
    }

    pub(super) async fn check_domain_role_inner(
        &self,
        principal_id: uuid::Uuid,
        domain_id: uuid::Uuid,
        role_key: &str,
    ) -> Result<bool, DefinitionError> {
        let row: Option<(bool,)> = sqlx::query_as(
            "SELECT enabled FROM domain_role_bindings WHERE domain_id = $1 AND principal_id = $2 AND role_key = $3",
        )
        .bind(domain_id)
        .bind(principal_id)
        .bind(role_key)
        .fetch_optional(&mut *self.connection().await?)
        .await
        .map_err(map_db_error)?;

        Ok(row.map(|r| r.0).unwrap_or(false))
    }

    /// The create-instance admission predicate
    /// (`workflow_instance_repository::validation_helpers::validate_domain_membership`):
    /// any enabled binding row in the domain, role_key unrestricted.
    pub(super) async fn check_active_membership_binding_inner(
        &self,
        principal_id: uuid::Uuid,
        domain_id: uuid::Uuid,
    ) -> Result<bool, DefinitionError> {
        let membership: Option<(bool,)> = sqlx::query_as(
            "SELECT enabled FROM domain_role_bindings \
             WHERE domain_id = $1 AND principal_id = $2 AND enabled = TRUE \
             LIMIT 1",
        )
        .bind(domain_id)
        .bind(principal_id)
        .fetch_optional(&mut *self.connection().await?)
        .await
        .map_err(map_db_error)?;

        Ok(membership.is_some())
    }

    pub(super) async fn check_global_role_inner(
        &self,
        principal_id: uuid::Uuid,
        role_key: &str,
    ) -> Result<bool, DefinitionError> {
        let row: Option<(bool,)> = sqlx::query_as(
            "SELECT enabled FROM global_role_bindings WHERE principal_id = $1 AND role_key = $2",
        )
        .bind(principal_id)
        .bind(role_key)
        .fetch_optional(&mut *self.connection().await?)
        .await
        .map_err(map_db_error)?;

        Ok(row.map(|r| r.0).unwrap_or(false))
    }

    pub(super) async fn check_principal_exists_inner(
        &self,
        principal_id: uuid::Uuid,
    ) -> Result<bool, DefinitionError> {
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT COUNT(*) FROM principals WHERE principal_id = $1")
                .bind(principal_id)
                .fetch_optional(&mut *self.connection().await?)
                .await
                .map_err(map_db_error)?;

        Ok(row.map(|r| r.0 > 0).unwrap_or(false))
    }
}
