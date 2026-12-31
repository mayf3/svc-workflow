//! Atomic lifecycle operations for the PostgreSQL definition repository.
//!
//! B-1: Each lifecycle method runs inside a single transaction with
//! FOR UPDATE row locking:
//! - `atomic_publish`: lock, verify DRAFT, domain checks, re-read graph,
//!   digest consistency check, status update, commit.
//! - `atomic_deprecate`: lock, verify PUBLISHED, domain checks, status update.
//! - `atomic_revoke`: lock, verify PUBLISHED|DEPRECATED, domain checks, status update.
//!
//! Also includes the simple `lock_version`, `publish_version`, and
//! `update_version_status` methods used by non-transactional callers.

use std::collections::HashMap;

use crate::domain::definition::digest;
use crate::domain::definition::error::DefinitionError;
use crate::domain::definition::model::{
    NodeDefinition, SemanticModelVersion, TransitionDefinition, WorkflowDefinition,
    WorkflowDefinitionVersion,
};
use crate::domain::enums::DefinitionVersionStatus;

use sqlx::{Connection, Postgres, Transaction};

use super::error_mapping::map_db_error;
use super::repository_rows::*;
use super::PgDefinitionRepository;

impl PgDefinitionRepository {
    /// Archive a workflow definition: set archived=true with timestamp and actor.
    ///
    /// Idempotent: re-archiving an already-archived definition returns success.
    pub(super) async fn archive_definition_inner(
        &self,
        id: uuid::Uuid,
        actor_principal_id: uuid::Uuid,
    ) -> Result<WorkflowDefinition, DefinitionError> {
        let mut connection = self.connection().await?;
        let mut tx = connection.begin().await.map_err(map_db_error)?;
        Self::fence_definition(&mut tx, id).await?;
        let affected = sqlx::query(
            r#"UPDATE workflow_definitions
               SET archived = TRUE, archived_at = now(),
                   archived_by_principal_id = $1, updated_at = now()
               WHERE workflow_definition_id = $2"#,
        )
        .bind(actor_principal_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(map_db_error)?
        .rows_affected();

        if affected == 0 {
            return Err(DefinitionError::DefinitionNotFound);
        }

        let definition = Self::load_definition(&mut tx, id).await?;
        tx.commit().await.map_err(map_db_error)?;
        Ok(definition)
    }

    /// Lock a version row for update (FOR UPDATE).
    pub(super) async fn lock_version_inner(
        &self,
        version_id: uuid::Uuid,
    ) -> Result<WorkflowDefinitionVersion, DefinitionError> {
        let mut connection = self.connection().await?;
        if let super::connection::Lease::Receipt(tx) = &mut connection {
            // prepare_publish retains this row lock through publish_on_tx.
            // Always take the same publication scope before FOR UPDATE.
            super::super::publication::version(tx, version_id)
                .await
                .map_err(map_db_error)?;
        }
        let row: Option<WorkflowDefinitionVersion> = sqlx::query_as::<_, WorkflowDefinitionVersionRow>(
            "SELECT definition_version_id, workflow_definition_id, version_number, version_status::TEXT AS version_status, semantic_model_version, definition_digest, json_schema_dialect, validator_version, context_schema, submission_schema, metadata, created_at, updated_at, published_at, deprecated_at, revoked_at, published_by_principal_id, deprecated_by_principal_id, revoked_by_principal_id FROM workflow_definition_versions WHERE definition_version_id = $1 FOR UPDATE",
        )
        .bind(version_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(map_db_error)?
        .map(|r| r.into_domain());

        row.ok_or(DefinitionError::DefinitionVersionNotFound)
    }

    /// Simple publish update (non-atomic, used by non-transactional callers).
    pub(super) async fn publish_version_inner(
        &self,
        version_id: uuid::Uuid,
        digest_str: &str,
        actor_principal_id: uuid::Uuid,
    ) -> Result<WorkflowDefinitionVersion, DefinitionError> {
        // This legacy API has neither an admission gate nor a caller revision.
        // Never make a schema-bearing Model 3 RETURN live through it. Take
        // the same writer scope and version lock as draft replacement, then
        // read the edges in a fresh statement after any concurrent writer.
        let mut tx = self.pool()?.begin().await.map_err(map_db_error)?;
        super::super::publication::version(&mut tx, version_id)
            .await
            .map_err(map_db_error)?;
        let draft_model: Option<i16> = sqlx::query_scalar(
            "SELECT semantic_model_version FROM workflow_definition_versions
             WHERE definition_version_id = $1 AND version_status = 'DRAFT' FOR UPDATE",
        )
        .bind(version_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_db_error)?;
        let Some(model) = draft_model else {
            // Keep the historical readback on a no-op. In particular do not
            // run UPDATE on an ID for which we never acquired a draft lock.
            tx.commit().await.map_err(map_db_error)?;
            return self.get_version_inner(version_id).await;
        };
        if model == SemanticModelVersion::VisitActivation.as_i16() {
            let needs_admission: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM workflow_transition_definitions
                 WHERE definition_version_id = $1 AND transition_effect = 'RETURN'
                 AND submission_schema IS NOT NULL)",
            )
            .bind(version_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(map_db_error)?;
            if needs_admission {
                return Err(DefinitionError::InvalidLifecycleTransition);
            }
        }
        sqlx::query(
            r#"
            UPDATE workflow_definition_versions
            SET version_status = 'PUBLISHED', definition_digest = $1, published_at = now(),
                published_by_principal_id = $2, updated_at = now()
            WHERE definition_version_id = $3 AND version_status = 'DRAFT'
            "#,
        )
        .bind(digest_str)
        .bind(actor_principal_id)
        .bind(version_id)
        .execute(&mut *tx)
        .await
        .map_err(map_db_error)?;

        tx.commit().await.map_err(map_db_error)?;
        self.get_version_inner(version_id).await
    }

    /// Simple status update (non-atomic, used by non-transactional callers).
    pub(super) async fn update_version_status_inner(
        &self,
        version_id: uuid::Uuid,
        new_status: DefinitionVersionStatus,
        actor_principal_id: uuid::Uuid,
    ) -> Result<WorkflowDefinitionVersion, DefinitionError> {
        let (status_col, principal_col) = match new_status {
            DefinitionVersionStatus::DEPRECATED => ("deprecated_at", "deprecated_by_principal_id"),
            DefinitionVersionStatus::REVOKED => ("revoked_at", "revoked_by_principal_id"),
            _ => {
                return Err(DefinitionError::InvalidLifecycleTransition);
            }
        };

        let query = format!(
            "UPDATE workflow_definition_versions SET version_status = $1::definition_version_status, {} = now(), {} = $2, updated_at = now() WHERE definition_version_id = $3",
            status_col, principal_col
        );

        sqlx::query(&query)
            .bind(new_status.to_string())
            .bind(actor_principal_id)
            .bind(version_id)
            .execute(self.pool()?)
            .await
            .map_err(map_db_error)?;

        self.get_version_inner(version_id).await
    }

    /// Open a new database transaction.
    pub(super) async fn begin_tx_inner(
        &self,
    ) -> Result<Transaction<'_, Postgres>, DefinitionError> {
        self.pool()?.begin().await.map_err(map_db_error)
    }

    // -----------------------------------------------------------------------
    // B-1: Atomic lifecycle operations (single transaction with row lock)
    // -----------------------------------------------------------------------

    /// Execute a complete publish inside a single transaction.
    ///
    /// `precomputed_digest` is the digest computed by the caller before
    /// entering the transaction.  `expected_revision` is the client's
    /// last-known digest (if supplied).  Both are verified against the
    /// re-computed digest inside the transaction, making optimistic
    /// concurrency control atomic with the status write.
    ///
    /// CTR-CIR-003: the graph's identity literals were admitted by the
    /// caller before this transaction opened; the gate binds the database
    /// statement deadline to the remaining admission budget and re-checks
    /// the budget before commit (dormant mode issues no statement and always
    /// passes).
    pub(super) async fn atomic_publish_inner(
        &self,
        version_id: uuid::Uuid,
        actor_principal_id: uuid::Uuid,
        precomputed_digest: &str,
        expected_revision: Option<&str>,
        admission: crate::store::postgres::admission_gate::AdmissionGate<'_>,
    ) -> Result<WorkflowDefinitionVersion, DefinitionError> {
        let mut tx = self.pool()?.begin().await.map_err(map_db_error)?;
        let result = Self::publish_on_tx(
            &mut tx,
            version_id,
            actor_principal_id,
            precomputed_digest,
            expected_revision,
            admission,
            None,
            None,
        )
        .await?;
        admission
            .check_commit_budget()
            .map_err(DefinitionError::AdmissionFailed)?;
        tx.commit().await.map_err(map_db_error)?;
        Ok(result)
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn publish_on_tx(
        tx: &mut Transaction<'_, Postgres>,
        version_id: uuid::Uuid,
        actor_principal_id: uuid::Uuid,
        precomputed_digest: &str,
        expected_revision: Option<&str>,
        admission: crate::store::postgres::admission_gate::AdmissionGate<'_>,
        policy_command: Option<uuid::Uuid>,
        policy_actor: Option<uuid::Uuid>,
    ) -> Result<WorkflowDefinitionVersion, DefinitionError> {
        super::super::publication::version(tx, version_id)
            .await
            .map_err(map_db_error)?;
        sqlx::query("SELECT d.domain_id FROM workflow_definitions f JOIN workflow_definition_versions v USING(workflow_definition_id) JOIN domains d USING(domain_id) WHERE v.definition_version_id=$1 FOR UPDATE OF d").bind(version_id).fetch_optional(&mut **tx).await.map_err(map_db_error)?;
        let actor_enabled: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM principals WHERE principal_id=$1 AND enabled)",
        )
        .bind(actor_principal_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(map_db_error)?;
        if !actor_enabled {
            return Err(DefinitionError::PrincipalDisabled);
        }
        // CTR-CIR-003: the database statement deadline must be no later than
        // the 5-second admission-through-commit bound. No-op in dormant mode.
        admission
            .bind_statement_deadline(tx)
            .await
            .map_err(map_db_error)?;

        // 1. Lock version with FOR UPDATE and verify DRAFT
        let version: Option<WorkflowDefinitionVersion> =
            sqlx::query_as::<_, WorkflowDefinitionVersionRow>(
                "SELECT definition_version_id, workflow_definition_id, version_number, version_status::TEXT AS version_status, semantic_model_version, definition_digest, json_schema_dialect, validator_version, context_schema, submission_schema, metadata, created_at, updated_at, published_at, deprecated_at, revoked_at, published_by_principal_id, deprecated_by_principal_id, revoked_by_principal_id FROM workflow_definition_versions WHERE definition_version_id = $1 FOR UPDATE",
            )
            .bind(version_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(map_db_error)?
            .map(|r| r.into_domain());

        let version = match version {
            None => return Err(DefinitionError::DefinitionVersionNotFound),
            Some(v) if v.version_status != DefinitionVersionStatus::DRAFT => {
                return Err(DefinitionError::VersionNotDraft);
            }
            Some(v) => v,
        };

        // 2. Read definition inside tx
        let def: Option<WorkflowDefinition> = sqlx::query_as::<_, WorkflowDefinitionRow>(
            "SELECT * FROM workflow_definitions WHERE workflow_definition_id = $1",
        )
        .bind(version.workflow_definition_id.into_uuid())
        .fetch_optional(&mut **tx)
        .await
        .map_err(map_db_error)?
        .map(|r| r.into_domain());

        let def = def.ok_or(DefinitionError::DefinitionNotFound)?;
        let domain_id = def.domain_id.into_uuid();

        // 3. Verify domain enabled
        let domain: Option<(bool,)> =
            sqlx::query_as("SELECT enabled FROM domains WHERE domain_id = $1")
                .bind(domain_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(map_db_error)?;

        match domain {
            None => return Err(DefinitionError::DomainNotFound),
            Some((enabled,)) if !enabled => return Err(DefinitionError::DomainDisabled),
            _ => {}
        }

        // 4. Verify domain owner
        let is_owner: Option<(bool,)> = sqlx::query_as(
            "SELECT enabled FROM domain_role_bindings WHERE domain_id = $1 AND principal_id = $2 AND role_key = 'DOMAIN_OWNER'",
        )
        .bind(domain_id)
        .bind(actor_principal_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(map_db_error)?;

        match is_owner {
            None => return Err(DefinitionError::PermissionDenied),
            Some((enabled,)) if !enabled => return Err(DefinitionError::PermissionDenied),
            _ => {}
        }

        // 5. Re-read complete graph inside tx
        let (nodes, transitions) = graph_on_tx(tx, version_id).await.map_err(map_db_error)?;
        let graph = crate::domain::definition::model::WorkflowGraph {
            nodes,
            transitions,
            context_schema: version.context_schema.clone(),
        };
        let errors =
            crate::domain::definition::delivery::validate(version.semantic_model_version, &graph);
        if !errors.is_empty() {
            return Err(DefinitionError::GraphValidationFailed(errors));
        }
        let (nodes, transitions) = (graph.nodes, graph.transitions);

        // 6. Re-compute digest from data read inside tx to verify consistency
        let node_key_map: HashMap<_, _> = nodes
            .iter()
            .map(|n| (n.node_id, n.node_key.clone()))
            .collect();
        let transition_key_map: HashMap<_, _> = transitions
            .iter()
            .map(|t| (t.transition_id, t.transition_key.clone()))
            .collect();

        let actual_digest = digest::compute_digest(
            &def.definition_key,
            version.version_number,
            version.json_schema_dialect.as_deref(),
            version.validator_version.as_deref(),
            version.context_schema.as_ref(),
            &nodes,
            &transitions,
            &node_key_map,
            &transition_key_map,
        )?;

        if actual_digest != precomputed_digest {
            return Err(DefinitionError::ConcurrentModification(
                "definition graph changed during publish; retry with fresh data".to_string(),
            ));
        }

        // 6b. Check expected_revision (client-side optimistic concurrency).
        //     Must be inside the same transaction as the read + write.
        if let Some(expected) = expected_revision {
            if expected != actual_digest {
                return Err(DefinitionError::ConcurrentModification(
                    "expected_revision does not match current definition digest".to_string(),
                ));
            }
        }

        // CTR-RSC-002: policy eligibility can itself be an opaque denial.
        // Preserve those checks before reporting any new graph diagnostic.
        let approval =
            super::super::workflow_instance_repository::owner_obligation::policy::prepare_approval(
                tx,
                version_id,
                domain_id,
                actor_principal_id,
                &actual_digest,
                version.context_schema.as_ref(),
                &nodes,
                policy_command,
                policy_actor,
            )
            .await?;

        // Both kinds of graph pass this guard, before the first approval write.
        crate::application::definition::return_schema::validate_publication(
            version.semantic_model_version,
            &transitions,
        )?;
        if let Some(approval) = approval {
            approval.insert(tx).await?;
        }
        let literals =
            crate::store::postgres::admission_gate::collect_definition_publish_identity_literals(
                &nodes,
                version.context_schema.as_ref(),
            )
            .map_err(DefinitionError::GraphValidationFailed)?;
        admission
            .admit_on_tx(tx, literals)
            .await
            .map_err(DefinitionError::AdmissionFailed)?;

        // 7. Write publish status inside tx
        sqlx::query(
            r#"
            UPDATE workflow_definition_versions
            SET version_status = 'PUBLISHED', definition_digest = $1, published_at = now(),
                published_by_principal_id = $2, updated_at = now()
            WHERE definition_version_id = $3 AND version_status = 'DRAFT'
            "#,
        )
        .bind(precomputed_digest)
        .bind(actor_principal_id)
        .bind(version_id)
        .execute(&mut **tx)
        .await
        .map_err(map_db_error)?;

        let row=sqlx::query_as::<_,WorkflowDefinitionVersionRow>("SELECT definition_version_id,workflow_definition_id,version_number,version_status::text AS version_status,semantic_model_version,definition_digest,json_schema_dialect,validator_version,context_schema,submission_schema,metadata,created_at,updated_at,published_at,deprecated_at,revoked_at,published_by_principal_id,deprecated_by_principal_id,revoked_by_principal_id FROM workflow_definition_versions WHERE definition_version_id=$1").bind(version_id).fetch_one(&mut **tx).await.map_err(map_db_error)?;
        Ok(row.into_domain())
    }

    /// Execute a complete deprecation inside a single transaction.
    ///
    /// `deprecation_reason` (CTR-CIR-003 SOURCE_IDENTITY_UNRESOLVED
    /// stop-new provenance) is written in the SAME transaction as the status
    /// flip; `None` writes NULL. No instance/visit/history row is touched.
    pub(super) async fn atomic_deprecate_inner(
        &self,
        version_id: uuid::Uuid,
        actor_principal_id: uuid::Uuid,
        deprecation_reason: Option<&str>,
    ) -> Result<WorkflowDefinitionVersion, DefinitionError> {
        let mut tx = self.pool()?.begin().await.map_err(map_db_error)?;
        super::super::publication::version(&mut tx, version_id)
            .await
            .map_err(map_db_error)?;

        // Lock + verify PUBLISHED status
        let version: Option<WorkflowDefinitionVersion> =
            sqlx::query_as::<_, WorkflowDefinitionVersionRow>(
                "SELECT definition_version_id, workflow_definition_id, version_number, version_status::TEXT AS version_status, semantic_model_version, definition_digest, json_schema_dialect, validator_version, context_schema, submission_schema, metadata, created_at, updated_at, published_at, deprecated_at, revoked_at, published_by_principal_id, deprecated_by_principal_id, revoked_by_principal_id FROM workflow_definition_versions WHERE definition_version_id = $1 FOR UPDATE",
            )
            .bind(version_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_db_error)?
            .map(|r| r.into_domain());

        let version = match version {
            None => return Err(DefinitionError::DefinitionVersionNotFound),
            Some(v) if v.version_status != DefinitionVersionStatus::PUBLISHED => {
                return Err(DefinitionError::InvalidLifecycleTransition);
            }
            Some(v) => v,
        };

        // Check domain enabled + domain owner inside tx
        let domain_id = {
            let def_row: Option<(uuid::Uuid,)> = sqlx::query_as(
                "SELECT domain_id FROM workflow_definitions WHERE workflow_definition_id = $1",
            )
            .bind(version.workflow_definition_id.into_uuid())
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_db_error)?;
            match def_row {
                None => return Err(DefinitionError::DefinitionNotFound),
                Some((id,)) => id,
            }
        };

        let domain: Option<(bool,)> =
            sqlx::query_as("SELECT enabled FROM domains WHERE domain_id = $1")
                .bind(domain_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_db_error)?;

        match domain {
            None => return Err(DefinitionError::DomainNotFound),
            Some((enabled,)) if !enabled => return Err(DefinitionError::DomainDisabled),
            _ => {}
        }

        let is_owner: Option<(bool,)> = sqlx::query_as(
            "SELECT enabled FROM domain_role_bindings WHERE domain_id = $1 AND principal_id = $2 AND role_key = 'DOMAIN_OWNER'",
        )
        .bind(domain_id)
        .bind(actor_principal_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_db_error)?;

        match is_owner {
            None => return Err(DefinitionError::PermissionDenied),
            Some((enabled,)) if !enabled => return Err(DefinitionError::PermissionDenied),
            _ => {}
        }

        // Write deprecate status inside tx; the reason is recorded in the
        // same transaction (CTR-CIR-003 SOURCE_IDENTITY_UNRESOLVED provenance).
        sqlx::query(
            r#"
            UPDATE workflow_definition_versions
            SET version_status = 'DEPRECATED', deprecated_at = now(),
                deprecated_by_principal_id = $1, deprecation_reason = $3, updated_at = now()
            WHERE definition_version_id = $2
            "#,
        )
        .bind(actor_principal_id)
        .bind(version_id)
        .bind(deprecation_reason)
        .execute(&mut *tx)
        .await
        .map_err(map_db_error)?;

        tx.commit().await.map_err(map_db_error)?;

        self.get_version_inner(version_id).await
    }

    /// Execute a complete revocation inside a single transaction.
    pub(super) async fn atomic_revoke_inner(
        &self,
        version_id: uuid::Uuid,
        actor_principal_id: uuid::Uuid,
    ) -> Result<WorkflowDefinitionVersion, DefinitionError> {
        let mut tx = self.pool()?.begin().await.map_err(map_db_error)?;
        super::super::publication::version(&mut tx, version_id)
            .await
            .map_err(map_db_error)?;

        // Lock + verify PUBLISHED or DEPRECATED status
        let version: Option<WorkflowDefinitionVersion> =
            sqlx::query_as::<_, WorkflowDefinitionVersionRow>(
                "SELECT definition_version_id, workflow_definition_id, version_number, version_status::TEXT AS version_status, semantic_model_version, definition_digest, json_schema_dialect, validator_version, context_schema, submission_schema, metadata, created_at, updated_at, published_at, deprecated_at, revoked_at, published_by_principal_id, deprecated_by_principal_id, revoked_by_principal_id FROM workflow_definition_versions WHERE definition_version_id = $1 FOR UPDATE",
            )
            .bind(version_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_db_error)?
            .map(|r| r.into_domain());

        let version = match version {
            None => return Err(DefinitionError::DefinitionVersionNotFound),
            Some(v)
                if v.version_status != DefinitionVersionStatus::PUBLISHED
                    && v.version_status != DefinitionVersionStatus::DEPRECATED =>
            {
                return Err(DefinitionError::InvalidLifecycleTransition);
            }
            Some(v) => v,
        };

        // Check domain enabled + domain owner inside tx
        let domain_id = {
            let def_row: Option<(uuid::Uuid,)> = sqlx::query_as(
                "SELECT domain_id FROM workflow_definitions WHERE workflow_definition_id = $1",
            )
            .bind(version.workflow_definition_id.into_uuid())
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_db_error)?;
            match def_row {
                None => return Err(DefinitionError::DefinitionNotFound),
                Some((id,)) => id,
            }
        };

        let domain: Option<(bool,)> =
            sqlx::query_as("SELECT enabled FROM domains WHERE domain_id = $1")
                .bind(domain_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_db_error)?;

        match domain {
            None => return Err(DefinitionError::DomainNotFound),
            Some((enabled,)) if !enabled => return Err(DefinitionError::DomainDisabled),
            _ => {}
        }

        let is_owner: Option<(bool,)> = sqlx::query_as(
            "SELECT enabled FROM domain_role_bindings WHERE domain_id = $1 AND principal_id = $2 AND role_key = 'DOMAIN_OWNER'",
        )
        .bind(domain_id)
        .bind(actor_principal_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_db_error)?;

        match is_owner {
            None => return Err(DefinitionError::PermissionDenied),
            Some((enabled,)) if !enabled => return Err(DefinitionError::PermissionDenied),
            _ => {}
        }

        // Write revoke status inside tx
        sqlx::query(
            r#"
            UPDATE workflow_definition_versions
            SET version_status = 'REVOKED', revoked_at = now(),
                revoked_by_principal_id = $1, updated_at = now()
            WHERE definition_version_id = $2
            "#,
        )
        .bind(actor_principal_id)
        .bind(version_id)
        .execute(&mut *tx)
        .await
        .map_err(map_db_error)?;

        tx.commit().await.map_err(map_db_error)?;

        self.get_version_inner(version_id).await
    }
}

/// The version row must already be locked by the caller. Publication and
/// marked-command execution use the very same current graph, on this connection.
pub(crate) async fn graph_on_tx(
    tx: &mut Transaction<'_, Postgres>,
    version_id: uuid::Uuid,
) -> Result<(Vec<NodeDefinition>, Vec<TransitionDefinition>), sqlx::Error> {
    let nodes: Vec<NodeDefinition> = sqlx::query_as::<_, NodeDefinitionRow>(
        "SELECT node_id, definition_version_id, node_key, display_name, order_index, node_type::TEXT AS node_type, assignee_ref_type::TEXT AS assignee_ref_type, fixed_principal_id, assignee_input_key, instructions, primary_advance_transition_id, metadata, created_at FROM workflow_node_definitions WHERE definition_version_id = $1 ORDER BY order_index",
    )
    .bind(version_id)
    .fetch_all(&mut **tx)
    .await
    ?
    .into_iter()
    .map(|r| r.into_domain())
    .collect();

    let transitions: Vec<TransitionDefinition> = sqlx::query_as::<_, TransitionDefinitionRow>(
        "SELECT transition_id, definition_version_id, transition_key, display_name, source_node_id, target_node_id, transition_effect::TEXT AS transition_effect, submission_schema, metadata, created_at FROM workflow_transition_definitions WHERE definition_version_id = $1 ORDER BY transition_key",
    )
    .bind(version_id)
    .fetch_all(&mut **tx)
    .await
    ?
    .into_iter()
    .map(|r| r.into_domain())
    .collect();

    Ok((nodes, transitions))
}
