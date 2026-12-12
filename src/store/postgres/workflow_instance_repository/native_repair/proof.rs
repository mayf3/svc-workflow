//! Re-read effects on the writing connection; an affected-row count or an
//! earlier successful command does not prove that this pair was performed.

use super::super::query_visibility;
use super::*;
use crate::domain::definition::digest;
use crate::domain::workflow_instance::events::{
    INSTANCE_CREATED_EVENT_TYPE, WORKFLOW_INSTANCE_CANCELLED_EVENT_TYPE,
};
use cancel_transaction::CancelResult;
use create_transaction::CreateResult;
use serde_json::Value;

impl Predecessor {
    pub(super) async fn lock_current(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        c: &CreateWorkflowInstanceCommand,
    ) -> Result<(), Error> {
        let actor = c.principal_id.into_uuid();
        let domain = c.domain_id.into_uuid();
        // No cross-domain lock acquisition after the root has been taken.
        let found: Option<Uuid> = sqlx::query_scalar(
            "SELECT domain_id FROM workflow_instances WHERE workflow_instance_id=$1",
        )
        .bind(self.instance_id)
        .fetch_optional(&mut **tx)
        .await?;
        if found != Some(domain) {
            return Err(Error::Conflict);
        }
        // A coordinator or managed-cleanup role alone can never succeed an instance.
        if !query_visibility::check_domain_owner(tx, actor, domain)
            .await
            .map_err(|_| Error::Unavailable)?
        {
            return Err(Error::Forbidden);
        }
        owner_obligation::intents::fence(tx, self.instance_id).await?;
        let current: Option<Uuid> = sqlx::query_scalar(
            "SELECT i.workflow_instance_id FROM workflow_instances i
             JOIN workflow_node_visits v ON v.node_visit_id=i.current_node_visit_id
                 AND v.workflow_instance_id=i.workflow_instance_id
             JOIN workflow_node_definitions n ON n.node_id=v.node_id
                 AND n.definition_version_id=i.definition_version_id
             WHERE i.workflow_instance_id=$1 AND i.domain_id=$2 AND i.current_node_visit_id=$3
                AND i.workflow_state_version=$4 AND i.definition_version_id=$5
                AND NOT i.cancelled AND i.archived_at IS NULL AND n.node_type<>'TERMINAL'
                AND i.external_reference IS DISTINCT FROM $6
             FOR UPDATE OF i",
        )
        .bind(self.instance_id)
        .bind(domain)
        .bind(self.visit_id)
        .bind(self.workflow_state_version)
        .bind(self.definition_version_id)
        .bind(&c.external_reference)
        .fetch_optional(&mut **tx)
        .await?;
        if current.is_none() || !settled(tx, self.instance_id).await? {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

impl Owned {
    /// Match both IDs to the immutable plan and to this very transaction.
    /// A receipt from a rolled-back savepoint cannot be re-used even if the
    /// outer transaction is still alive.
    pub(super) async fn verify_receipts(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        completed: Option<(&CreateResult, Option<&CancelResult>)>,
    ) -> Result<(), Error> {
        let (create_hash, cancel_hash) = self.plan.hashes()?;
        self.check_receipt(
            tx,
            self.create_id,
            COMMAND_TYPE_CREATE_INSTANCE,
            &self.plan.create.idempotency_key,
            &create_hash,
            completed.map(|(r, _)| create_transaction::created_body(r)),
        )
        .await?;
        match (&self.plan.cancel, self.cancel_id, cancel_hash) {
            (None, None, None) => Ok(()),
            (Some(p), Some(id), Some(hash)) => {
                let body = match completed {
                    None => None,
                    Some((_, Some(cancel))) => {
                        Some(serde_json::to_value(cancel).map_err(|_| Error::Unavailable)?)
                    }
                    _ => return Err(Error::Unavailable),
                };
                self.check_receipt(
                    tx,
                    id,
                    COMMAND_TYPE_CANCEL_WORKFLOW_INSTANCE,
                    &p.key,
                    &hash,
                    body,
                )
                .await
            }
            _ => Err(Error::Unavailable),
        }
    }

    async fn check_receipt(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: Uuid,
        command_type: &str,
        key: &str,
        hash: &str,
        response: Option<Value>,
    ) -> Result<(), Error> {
        let digest = response
            .as_ref()
            .map(digest::compute_json_digest)
            .transpose()
            .map_err(|_| Error::Unavailable)?;
        let ok: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                SELECT FROM workflow_command_receipts
                WHERE pg_current_xact_id()::text=$1 AND command_id=$2 AND principal_id=$3
                  AND idempotency_key=$4 AND command_type=$5 AND request_hash=$6
                  AND response_body IS NOT DISTINCT FROM $7::jsonb
                  AND response_digest IS NOT DISTINCT FROM $8::text
                  AND CASE WHEN $7 IS NULL THEN receipt_status='PROCESSING' AND response_status IS NULL
                      ELSE receipt_status='COMPLETED' AND response_status=200 END
             )"
        ).bind(&self.xid).bind(id).bind(self.plan.create.principal_id.into_uuid())
            .bind(key).bind(command_type).bind(hash).bind(response).bind(digest)
            .fetch_one(&mut **tx).await?;
        if !ok {
            return Err(Error::Unavailable);
        }
        Ok(())
    }

    pub(super) async fn verify_facts(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        created: &CreateResult,
        cancelled: Option<&CancelResult>,
    ) -> Result<(), Error> {
        let c = &self.plan.create;
        let valid: bool = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM workflow_events WHERE command_id=$1)=1 AND EXISTS (
              SELECT FROM workflow_instances i
              JOIN workflow_events e USING(workflow_instance_id)
              JOIN workflow_context_revisions x ON x.workflow_instance_id=i.workflow_instance_id
                  AND x.context_revision_id=i.current_context_revision_id
              JOIN workflow_node_visits v ON v.workflow_instance_id=i.workflow_instance_id
                  AND v.node_visit_id=i.current_node_visit_id
              JOIN workflow_node_definitions n ON n.node_id=v.node_id AND n.definition_version_id=i.definition_version_id
              WHERE e.command_id=$1 AND e.event_type=$2 AND e.event_sequence=1
                  AND e.old_workflow_state_version=0 AND e.new_workflow_state_version=1
                  AND i.workflow_instance_id=$3 AND i.current_node_visit_id=$4 AND e.target_node_visit_id=$4
                  AND i.current_context_revision_id=$5 AND e.context_revision_id=$5
                  AND i.domain_id=$6 AND i.definition_version_id=$7
                  AND i.created_by_principal_id=$8 AND e.actor_principal_id=$8 AND x.created_by_principal_id=$8
                  AND i.external_reference=$9 AND i.execution_class::text=$10
                  AND i.metadata=$11 AND x.payload=$12 AND i.external_url IS NOT DISTINCT FROM $13
                  AND i.workflow_state_version=1 AND NOT i.cancelled AND i.archived_at IS NULL
                  AND x.revision_number=1 AND v.visit_number=1 AND n.node_type<>'TERMINAL'
                  AND (SELECT count(*) FROM workflow_activations a WHERE a.workflow_instance_id=$3)
                    = CASE WHEN i.semantic_model_version=3 THEN 1 ELSE 0 END
                  AND (i.semantic_model_version<>3 OR EXISTS (
                      SELECT FROM workflow_activations a LEFT JOIN workflow_activation_closures cl USING(activation_id)
                      WHERE a.command_id=$1 AND a.workflow_instance_id=$3 AND a.node_visit_id=$4
                        AND cl.activation_id IS NULL AND a.owner_principal_id=v.assignee_principal_id
                  ))
            )"
        ).bind(self.create_id).bind(INSTANCE_CREATED_EVENT_TYPE).bind(created.workflow_instance_id)
            .bind(created.current_node_visit_id).bind(created.current_context_revision_id)
            .bind(c.domain_id.into_uuid()).bind(c.definition_version_id.into_uuid())
            .bind(c.principal_id.into_uuid()).bind(&c.external_reference).bind(c.execution_class.as_str())
            .bind(&c.metadata).bind(&c.context_payload).bind(&c.external_url)
            .fetch_one(&mut **tx).await?;
        if !valid || created.workflow_state_version != 1 || created.event_sequence != 1 {
            return Err(Error::Unavailable);
        }
        match (&self.plan.cancel, self.cancel_id, cancelled) {
            (None, None, None) => Ok(()),
            (Some(p), Some(id), Some(result)) => p.verify_cancel(tx, c, id, result).await,
            _ => Err(Error::Unavailable),
        }
    }
}

impl Predecessor {
    async fn verify_cancel(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        c: &CreateWorkflowInstanceCommand,
        id: Uuid,
        result: &CancelResult,
    ) -> Result<(), Error> {
        let next = self
            .workflow_state_version
            .checked_add(1)
            .ok_or(Error::Conflict)?;
        if result.replayed
            || result.workflow_instance_id != self.instance_id
            || result.workflow_state_version != next
            || result.event_sequence != next
        {
            return Err(Error::Unavailable);
        }
        let ok: bool = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM workflow_events WHERE command_id=$1)=1 AND EXISTS (
              SELECT FROM workflow_instances i JOIN workflow_events e USING(workflow_instance_id)
              WHERE e.command_id=$1 AND e.event_type=$2 AND i.workflow_instance_id=$3
                AND i.current_node_visit_id=$4 AND e.source_node_visit_id=$4
                AND e.old_workflow_state_version=$5 AND e.new_workflow_state_version=$6
                AND i.workflow_state_version=$6 AND e.event_sequence=$6 AND i.cancelled
                AND i.domain_id=$7 AND i.definition_version_id=$8 AND i.archived_at IS NULL
                AND i.cancel_reason=$9 AND i.cancelled_by_principal_id=$10 AND e.actor_principal_id=$10
                AND NOT EXISTS (
                    SELECT FROM workflow_activations a LEFT JOIN workflow_activation_closures cl USING(activation_id)
                    WHERE a.workflow_instance_id=$3 AND cl.activation_id IS NULL
                )
                AND (i.semantic_model_version<>3 OR EXISTS (
                    SELECT FROM workflow_activations a JOIN workflow_activation_closures cl USING(activation_id)
                    WHERE a.workflow_instance_id=$3 AND a.node_visit_id=$4
                        AND cl.closure_reason='CANCELLED' AND cl.command_id=$1 AND cl.event_id=e.event_id
                ))
            )"
        ).bind(id).bind(WORKFLOW_INSTANCE_CANCELLED_EVENT_TYPE).bind(self.instance_id)
            .bind(self.visit_id).bind(self.workflow_state_version).bind(next)
            .bind(c.domain_id.into_uuid()).bind(self.definition_version_id).bind(&self.reason)
            .bind(c.principal_id.into_uuid()).fetch_one(&mut **tx).await?;
        if !ok {
            return Err(Error::Unavailable);
        }
        Ok(())
    }
}
