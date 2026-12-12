//! Definition CRUD operations for the PostgreSQL definition repository.
//!
//! Handles creation and retrieval of definitions and versions
//! (excluding graph nodes/transitions and lifecycle operations).

use crate::domain::definition::error::DefinitionError;
use crate::domain::definition::model::{
    SemanticModelVersion, WorkflowDefinition, WorkflowDefinitionVersion,
};
use sqlx::{Connection, PgConnection, Postgres, Transaction};

use super::super::publication;
use super::error_mapping::map_db_error;
use super::repository_rows::*;
use super::PgDefinitionRepository;

impl PgDefinitionRepository {
    pub(super) async fn fence_definition(
        tx: &mut Transaction<'_, Postgres>,
        id: uuid::Uuid,
    ) -> Result<(), DefinitionError> {
        let domain = sqlx::query_scalar(
            "SELECT domain_id FROM workflow_definitions WHERE workflow_definition_id=$1",
        )
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(map_db_error)?
        .ok_or(DefinitionError::DefinitionNotFound)?;
        publication::domain(tx, domain).await.map_err(map_db_error)
    }

    pub(super) async fn create_definition_inner(
        &self,
        id: uuid::Uuid,
        domain_id: uuid::Uuid,
        definition_key: &str,
        display_name: &str,
        description: Option<&str>,
        metadata: Option<&serde_json::Value>,
    ) -> Result<WorkflowDefinition, DefinitionError> {
        let mut connection = self.connection().await?;
        // BEGIN for standalone writes, SAVEPOINT on an owned receipt.
        let mut tx = connection.begin().await.map_err(map_db_error)?;
        publication::domain(&mut tx, domain_id)
            .await
            .map_err(map_db_error)?;
        sqlx::query(
            r#"
            INSERT INTO workflow_definitions (workflow_definition_id, domain_id, definition_key, display_name, description, metadata)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
        )
        .bind(id)
        .bind(domain_id)
        .bind(definition_key)
        .bind(display_name)
        .bind(description)
        .bind(metadata)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            if let sqlx::Error::Database(ref db_err) = e {
                if let Some(code) = db_err.code() {
                    if code == "23505" {
                        return DefinitionError::DefinitionKeyConflict;
                    }
                }
            }
            map_db_error(e)
        })?;

        let definition = Self::load_definition(&mut tx, id).await?;
        tx.commit().await.map_err(map_db_error)?;
        Ok(definition)
    }

    #[allow(dead_code)]
    pub(super) async fn definition_key_exists_inner(
        &self,
        domain_id: uuid::Uuid,
        definition_key: &str,
    ) -> Result<bool, DefinitionError> {
        let row: Option<(i64,)> = sqlx::query_as(
            "SELECT COUNT(*) FROM workflow_definitions WHERE domain_id = $1 AND definition_key = $2",
        )
        .bind(domain_id)
        .bind(definition_key)
        .fetch_optional(&mut *self.connection().await?)
        .await
        .map_err(map_db_error)?;

        Ok(row.map(|r| r.0 > 0).unwrap_or(false))
    }

    pub(super) async fn get_definition_inner(
        &self,
        id: uuid::Uuid,
    ) -> Result<WorkflowDefinition, DefinitionError> {
        Self::load_definition(&mut *self.connection().await?, id).await
    }

    pub(super) async fn load_definition(
        connection: &mut PgConnection,
        id: uuid::Uuid,
    ) -> Result<WorkflowDefinition, DefinitionError> {
        let row: Option<WorkflowDefinition> = sqlx::query_as::<_, WorkflowDefinitionRow>(
            "SELECT * FROM workflow_definitions WHERE workflow_definition_id = $1",
        )
        .bind(id)
        .fetch_optional(connection)
        .await
        .map_err(map_db_error)?
        .map(|r| r.into_domain());

        row.ok_or(DefinitionError::DefinitionNotFound)
    }

    pub(super) async fn get_definition_domain_inner(
        &self,
        definition_id: uuid::Uuid,
    ) -> Result<uuid::Uuid, DefinitionError> {
        let row: Option<(uuid::Uuid,)> = sqlx::query_as(
            "SELECT domain_id FROM workflow_definitions WHERE workflow_definition_id = $1",
        )
        .bind(definition_id)
        .fetch_optional(&mut *self.connection().await?)
        .await
        .map_err(map_db_error)?;

        row.map(|r| r.0).ok_or(DefinitionError::DefinitionNotFound)
    }

    pub(super) async fn get_version_definition_id_inner(
        &self,
        version_id: uuid::Uuid,
    ) -> Result<uuid::Uuid, DefinitionError> {
        let row: Option<(uuid::Uuid,)> = sqlx::query_as(
            "SELECT workflow_definition_id FROM workflow_definition_versions WHERE definition_version_id = $1",
        )
        .bind(version_id)
        .fetch_optional(&mut *self.connection().await?)
        .await
        .map_err(map_db_error)?;

        row.map(|r| r.0)
            .ok_or(DefinitionError::DefinitionVersionNotFound)
    }

    pub(super) async fn get_version_inner(
        &self,
        version_id: uuid::Uuid,
    ) -> Result<WorkflowDefinitionVersion, DefinitionError> {
        Self::load_version(&mut *self.connection().await?, version_id).await
    }

    async fn load_version(
        connection: &mut PgConnection,
        version_id: uuid::Uuid,
    ) -> Result<WorkflowDefinitionVersion, DefinitionError> {
        let row: Option<WorkflowDefinitionVersion> = sqlx::query_as::<_, WorkflowDefinitionVersionRow>(
            "SELECT definition_version_id, workflow_definition_id, version_number, version_status::TEXT AS version_status, semantic_model_version, definition_digest, json_schema_dialect, validator_version, context_schema, submission_schema, metadata, created_at, updated_at, published_at, deprecated_at, revoked_at, published_by_principal_id, deprecated_by_principal_id, revoked_by_principal_id FROM workflow_definition_versions WHERE definition_version_id = $1",
        )
        .bind(version_id)
        .fetch_optional(connection)
        .await
        .map_err(map_db_error)?
        .map(|r| r.into_domain());

        row.ok_or(DefinitionError::DefinitionVersionNotFound)
    }

    pub(super) async fn create_draft_version_inner(
        &self,
        id: uuid::Uuid,
        workflow_definition_id: uuid::Uuid,
        version_number: i32,
        context_schema: Option<&serde_json::Value>,
        json_schema_dialect: Option<&str>,
        validator_version: Option<&str>,
        metadata: Option<&serde_json::Value>,
        semantic_model_version: i16,
    ) -> Result<WorkflowDefinitionVersion, DefinitionError> {
        let mut connection = self.connection().await?;
        let mut tx = connection.begin().await.map_err(map_db_error)?;
        Self::fence_definition(&mut tx, workflow_definition_id).await?;
        sqlx::query(
            r#"
            INSERT INTO workflow_definition_versions (definition_version_id, workflow_definition_id, version_number, version_status, semantic_model_version, context_schema, json_schema_dialect, validator_version, metadata)
            VALUES ($1, $2, $3, 'DRAFT', $4, $5, $6, $7, $8)
            "#,
        )
        .bind(id)
        .bind(workflow_definition_id)
        .bind(version_number)
        .bind(semantic_model_version)
        .bind(context_schema)
        .bind(json_schema_dialect)
        .bind(validator_version)
        .bind(metadata)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            if let sqlx::Error::Database(ref db_err) = e {
                if let Some(code) = db_err.code() {
                    if code == "23505" {
                        return DefinitionError::ConcurrentModification(
                            "duplicate version number".to_string(),
                        );
                    }
                }
            }
            map_db_error(e)
        })?;

        let version = Self::load_version(&mut tx, id).await?;
        tx.commit().await.map_err(map_db_error)?;
        Ok(version)
    }

    pub(super) async fn next_version_number_inner(
        &self,
        workflow_definition_id: uuid::Uuid,
    ) -> Result<i32, DefinitionError> {
        let row: Option<(Option<i32>,)> = sqlx::query_as(
            "SELECT MAX(version_number) FROM workflow_definition_versions WHERE workflow_definition_id = $1",
        )
        .bind(workflow_definition_id)
        .fetch_optional(&mut *self.connection().await?)
        .await
        .map_err(map_db_error)?;

        Ok(row.and_then(|r| r.0).unwrap_or(0) + 1)
    }

    pub(super) async fn list_definitions_by_domain_inner(
        &self,
        domain_id: uuid::Uuid,
        before_created_at: Option<chrono::DateTime<chrono::Utc>>,
        before_id: Option<uuid::Uuid>,
        limit: u32,
        include_archived: bool,
    ) -> Result<
        (
            Vec<WorkflowDefinition>,
            Option<(chrono::DateTime<chrono::Utc>, uuid::Uuid)>,
        ),
        DefinitionError,
    > {
        let query_limit = limit as i64 + 1;
        let archived_filter = if include_archived {
            "TRUE"
        } else {
            "archived = FALSE"
        };
        let query = format!(
            r#"SELECT workflow_definition_id, domain_id, definition_key, display_name,
                      description, metadata, created_at, updated_at,
                      archived, archived_at, archived_by_principal_id
               FROM workflow_definitions
               WHERE domain_id = $1
                 AND ({archived_filter})
                 AND ($2::timestamptz IS NULL
                      OR (created_at, workflow_definition_id) < ($2, $3))
               ORDER BY created_at DESC, workflow_definition_id DESC
               LIMIT $4"#
        );
        let rows: Vec<WorkflowDefinition> =
            sqlx::query_as::<_, super::repository_rows::WorkflowDefinitionRow>(&query)
                .bind(domain_id)
                .bind(before_created_at)
                .bind(before_id)
                .bind(query_limit)
                .fetch_all(&mut *self.connection().await?)
                .await
                .map_err(map_db_error)?
                .into_iter()
                .map(|r| r.into_domain())
                .collect();

        let has_more = rows.len() > limit as usize;
        let items: Vec<WorkflowDefinition> = rows.into_iter().take(limit as usize).collect();
        let next_cursor = has_more.then(|| {
            let last = items.last().expect("non-empty page after has_more check");
            (last.created_at, last.id.into_uuid())
        });

        Ok((items, next_cursor))
    }

    pub(super) async fn list_versions_inner(
        &self,
        workflow_definition_id: uuid::Uuid,
    ) -> Result<Vec<WorkflowDefinitionVersion>, DefinitionError> {
        let rows: Vec<WorkflowDefinitionVersion> = sqlx::query_as::<_, WorkflowDefinitionVersionRow>(
            "SELECT definition_version_id, workflow_definition_id, version_number, version_status::TEXT AS version_status, semantic_model_version, definition_digest, json_schema_dialect, validator_version, context_schema, submission_schema, metadata, created_at, updated_at, published_at, deprecated_at, revoked_at, published_by_principal_id, deprecated_by_principal_id, revoked_by_principal_id FROM workflow_definition_versions WHERE workflow_definition_id = $1 ORDER BY version_number DESC",
        )
        .bind(workflow_definition_id)
        .fetch_all(&mut *self.connection().await?)
        .await
        .map_err(map_db_error)?
        .into_iter()
        .map(|r| r.into_domain())
        .collect();

        Ok(rows)
    }
}
