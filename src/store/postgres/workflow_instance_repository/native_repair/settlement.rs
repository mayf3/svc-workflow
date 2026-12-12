//! Local half of CTR-M504B-003. The caller holds the domain/root barriers
//! and must separately require the independent stop, effects and permanent
//! late-attempt fence proof for every relevant generation. Neither an empty
//! outbox nor a closed instance establishes those external facts.

use super::super::{prerequisite, query_visibility};
use super::{Error, Postgres, Transaction, Uuid};
use crate::domain::definition::prerequisite as contract;
use serde_json::Value;

pub(crate) async fn settled(
    tx: &mut Transaction<'_, Postgres>,
    instance_id: Uuid,
) -> Result<bool, Error> {
    let Some(base) = query_visibility::load_base(tx, instance_id)
        .await
        .map_err(|_| Error::Unavailable)?
    else {
        return Ok(false);
    };
    query_visibility::validate_base(&base).map_err(|_| Error::Conflict)?;
    query_visibility::validate_all_facts(tx, &base)
        .await
        .map_err(|_| Error::Unavailable)?;

    // Traverse real FK relationships (including dependency and child cases).
    // UNION, not UNION ALL, makes a shared or cyclic graph finite.
    let related: Vec<Uuid> = sqlx::query_scalar(
        "WITH RECURSIVE edges(source, child) AS (
            SELECT source_instance_id, governance_child_instance_id FROM workflow_governance_child_bindings
            UNION ALL
            SELECT c.workflow_instance_id, m.workflow_instance_id
              FROM workflow_owner_managed_instances m JOIN workflow_assistance_cases c ON c.assistance_case_id=m.case_id
            UNION ALL
            SELECT source_instance_id, managed_instance_id FROM workflow_owner_obligation_intents
              WHERE managed_instance_id IS NOT NULL
            UNION ALL
            SELECT parent_managed_instance_id, created_instance_id FROM workflow_owner_dependency_origins
         ), family(id) AS (
            SELECT $1::uuid UNION
            SELECT e.child FROM family f JOIN edges e ON e.source=f.id
         ) SELECT id FROM family ORDER BY id"
    ).bind(instance_id).fetch_all(&mut **tx).await?;
    if !lifecycle_closed(tx, instance_id, base.domain_id, &related).await?
        || pending_work(tx, &related).await?
        || pending_cases(tx, &related).await?
    {
        return Ok(false);
    }
    dependencies_closed(tx, base.domain_id, &related).await
}

async fn lifecycle_closed(
    tx: &mut Transaction<'_, Postgres>,
    instance: Uuid,
    domain: Uuid,
    related: &[Uuid],
) -> Result<bool, Error> {
    // There may be exactly one current V3 activation on the live generation
    // to cancel. It is a work item, not evidence that execution has stopped.
    // A second, mismatched or orphan activation cannot be taken over.
    Ok(sqlx::query_scalar(
        "WITH current_facts AS (
            SELECT i.workflow_instance_id AS id, i.semantic_model_version AS model,
              i.current_node_visit_id AS visit, v.assignee_principal_id AS owner_id,
              NOT i.cancelled AND i.archived_at IS NULL AND n.node_type<>'TERMINAL' AS live
            FROM workflow_instances i
            JOIN workflow_node_visits v ON v.node_visit_id=i.current_node_visit_id
              AND v.workflow_instance_id=i.workflow_instance_id
            JOIN workflow_node_definitions n ON n.node_id=v.node_id AND n.definition_version_id=i.definition_version_id
            WHERE i.workflow_instance_id=ANY($3) AND i.domain_id=$2
         ), outstanding AS (
            SELECT a.* FROM workflow_activations a LEFT JOIN workflow_activation_closures c USING(activation_id)
            WHERE a.workflow_instance_id=ANY($3) AND c.activation_id IS NULL
         )
         SELECT (SELECT count(*) FROM current_facts)=cardinality($3)
           AND NOT EXISTS (SELECT FROM workflow_owner_managed_instances WHERE workflow_instance_id=$1)
           AND NOT EXISTS (SELECT FROM current_facts WHERE live AND id<>$1)
           AND NOT EXISTS (
             SELECT FROM outstanding a JOIN current_facts f ON f.id=a.workflow_instance_id
             WHERE NOT f.live OR f.model<>3 OR a.node_visit_id<>f.visit
              OR a.owner_principal_id IS DISTINCT FROM f.owner_id
           )
           AND (SELECT count(*) FROM outstanding)=(SELECT count(*) FROM current_facts WHERE live AND model=3)"
    ).bind(instance).bind(domain).bind(related).fetch_one(&mut **tx).await?)
}

async fn pending_work(tx: &mut Transaction<'_, Postgres>, related: &[Uuid]) -> Result<bool, Error> {
    // A dead letter can still be redriven. An expired lease is not a release.
    // Forum thread creation is drained independently from queued messages.
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT FROM workflow_outbox WHERE workflow_instance_id=ANY($1) AND delivered_at IS NULL
         ) OR EXISTS (
             SELECT FROM workflow_forum_bindings WHERE workflow_instance_id=ANY($1)
               AND (binding_state<>'BOUND' OR nullif(btrim(forum_thread_id),'') IS NULL)
         ) OR EXISTS (
             SELECT FROM workflow_responsibility_records WHERE workflow_instance_id=ANY($1)
               AND (status<>'resolved' OR effect_evidence NOT IN ('trusted_not_executed','effect_observed'))
         )"
    ).bind(related).fetch_one(&mut **tx).await?)
}

async fn pending_cases(
    tx: &mut Transaction<'_, Postgres>,
    related: &[Uuid],
) -> Result<bool, Error> {
    // A child/dependency cannot be detached from its upstream responsibility.
    // Questions and routing are governed by the life of their original Case.
    Ok(sqlx::query_scalar(
        "WITH cases(id) AS (
             SELECT assistance_case_id FROM workflow_assistance_cases WHERE workflow_instance_id=ANY($1)
             UNION SELECT assistance_case_id FROM workflow_decision_questions WHERE workflow_instance_id=ANY($1)
             UNION SELECT assistance_case_id FROM workflow_decision_routings WHERE workflow_instance_id=ANY($1)
             UNION SELECT assistance_case_id FROM workflow_governance_child_bindings
                 WHERE source_instance_id=ANY($1) OR governance_child_instance_id=ANY($1)
             UNION SELECT case_id FROM workflow_owner_dependency_origins
                 WHERE created_instance_id=ANY($1) OR parent_managed_instance_id=ANY($1)
             UNION SELECT case_id FROM workflow_owner_managed_instances WHERE workflow_instance_id=ANY($1)
         )
         SELECT EXISTS (
             SELECT FROM workflow_assistance_cases WHERE assistance_case_id IN (SELECT id FROM cases)
               AND status NOT IN ('RESOLVED','VOIDED')
         ) OR EXISTS (
             SELECT FROM workflow_owner_obligation_intents
             WHERE (source_instance_id=ANY($1) OR managed_instance_id=ANY($1) OR case_id IN (SELECT id FROM cases))
               AND state NOT IN ('COMPLETED','RETIRED')
         ) OR EXISTS (
             SELECT FROM workflow_operation_effects
             WHERE (managed_instance_id=ANY($1) OR case_id IN (SELECT id FROM cases))
               AND state NOT IN ('SUCCEEDED','REJECTED_ZERO_FACTS')
         ) OR EXISTS (
             SELECT FROM workflow_governance_child_bindings b
             LEFT JOIN workflow_governance_child_reviews r USING(binding_id)
             LEFT JOIN workflow_outbox o USING(outbox_id)
             WHERE b.assistance_case_id IN (SELECT id FROM cases)
               AND (b.terminal_event_id IS NULL OR (r.review_wake_id IS NOT NULL AND o.delivered_at IS NULL))
         )"
    ).bind(related).fetch_one(&mut **tx).await?)
}

async fn dependencies_closed(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    related: &[Uuid],
) -> Result<bool, Error> {
    // The prerequisite is the accepted Definition annotation plus the fixed
    // Context reference. A similarly named user field confers no dependency.
    // Inspect both directions: cancelling a source must not strand a waiter.
    let candidates: Vec<(Uuid, Value, Value)> = sqlx::query_as(
        "SELECT i.workflow_instance_id, d.context_schema, x.payload
         FROM workflow_instances i
         JOIN workflow_definition_versions d USING(definition_version_id)
         JOIN workflow_context_revisions x ON x.context_revision_id=i.current_context_revision_id
            AND x.workflow_instance_id=i.workflow_instance_id
         WHERE i.domain_id=$1 AND d.context_schema ? $2
           AND (i.workflow_instance_id=ANY($3) OR EXISTS (
             SELECT FROM unnest($3::uuid[]) AS ref(id)
             WHERE translate(replace(lower(x.payload#>>'{workflowPrerequisite,workflowInstanceId}'),'urn:uuid:',''),'-{}','')
                   =replace(ref.id::text,'-','')
           ))"
    ).bind(domain).bind(contract::MARKER).bind(related).fetch_all(&mut **tx).await?;
    for (candidate, schema, payload) in candidates {
        let Ok(Some(reference)) = contract::parse(Some(&schema), &payload) else {
            return Ok(false);
        };
        if related.contains(&candidate) || related.contains(&reference.workflow_instance_id) {
            let observation = prerequisite::evaluate_reference(tx, domain, &reference)
                .await
                .map_err(|_| Error::Unavailable)?;
            if !matches!(observation["status"].as_str(), Some("READY" | "CLOSED")) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
