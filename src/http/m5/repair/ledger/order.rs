use super::*;
use crate::domain::{
    enums::WorkflowExecutionClass,
    ids::{DefinitionVersionId, DomainId, PrincipalId},
    workflow_instance::commands::CreateWorkflowInstanceCommand,
};
use native_repair::Predecessor;

// A sensor request is a locator for an immutable approved request. Never
// deserialize a principal, graph, policy or operation supplied on the wire.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Approved {
    domain_id: Uuid,
    definition_version_id: Uuid,
    execution_class: String,
    external_reference: Value,
    metadata: Value,
    context_payload: Value,
}
fn matches_source(
    value: &Value,
    root: Uuid,
    original: Uuid,
    workflow: bool,
) -> Result<(), ErrCode> {
    match value {
        Value::Object(m) => {
            for (k, v) in m {
                let id = match k.as_str() {
                    "rootInstanceId" | "rootId" | "originWorkflowInstanceId" => Some(root),
                    "jobId" if !workflow => Some(original),
                    "jobId" => return Err(ErrCode::Rejected),
                    _ => None,
                };
                if let Some(i) = id {
                    if v != &json!(i) {
                        return Err(ErrCode::Rejected);
                    }
                }
                matches_source(v, root, original, workflow)?;
            }
        }
        Value::Array(a) => {
            for v in a {
                matches_source(v, root, original, workflow)?
            }
        }
        _ => (),
    }
    Ok(())
}

pub(super) async fn resolve(
    ctx: &Ctx,
    tx: &mut Tx<'_>,
    g: &Grant,
    q: &Request,
    ticket: Uuid,
) -> Result<Plan, ErrCode> {
    let row=sqlx::query("SELECT x.*,o.original_id,o.origin FROM m5r_orders x JOIN m5r_grants a USING(grant_id)
      JOIN m5r_sources s USING(domain_id,source_id) JOIN m5r_origins o USING(domain_id,root_id)
      JOIN domain_role_bindings owner ON owner.domain_id=a.domain_id AND owner.principal_id=x.approved_by
      AND owner.enabled AND owner.role_key='DOMAIN_OWNER'
      WHERE x.order_id=$1 AND x.grant_id=$2 AND x.expected_generation=$3 AND x.source_revision=s.source_revision")
      .bind(q.order_id).bind(g.id).bind(g.generation).fetch_optional(&mut **tx).await?.ok_or(ErrCode::Forbidden)?;
    let approved: Value = row.try_get("approved_body")?;
    let trigger: String = row.try_get("trigger_key")?;
    let digest = jcs_canonicalize::sha256_jcs_hex(&approved).map_err(|_| ErrCode::Rejected)?;
    if trigger != ctx.key
        || !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
          SELECT FROM m5r_findings f JOIN m5r_sources s USING(domain_id,source_id,source_revision)
          WHERE f.actor=$1 AND f.trigger_key=$2 AND f.domain_id=$3 AND f.source_id=$4
          AND f.source_proof=s.proof AND f.body_digest=$5)",
        )
        .bind(ctx.actor)
        .bind(&trigger)
        .bind(ctx.domain)
        .bind(ctx.source_id)
        .bind(digest)
        .fetch_one(&mut **tx)
        .await?
    {
        return Err(ErrCode::Rejected);
    }
    let body: Approved = serde_json::from_value(approved).map_err(|_| ErrCode::Rejected)?;
    let context = &body.context_payload;
    let cursor = &context["persistentCursor"];
    if body.domain_id != ctx.domain
        || body.definition_version_id != ctx.version
        || !body.metadata.is_object()
        || (!body.external_reference.is_null()
            && body
                .external_reference
                .as_str()
                .is_none_or(|v| v.trim().is_empty() || v.chars().count() > 512))
        || context["scope"]
            .as_str()
            .is_none_or(|v| v.trim().is_empty())
        || cursor.as_object().is_none_or(|m| m.is_empty())
        || context["acceptanceCriteria"].as_array().is_none_or(|a| {
            a.is_empty()
                || a.iter()
                    .any(|x| x.as_str().is_none_or(|v| v.trim().is_empty()))
        })
    {
        return Err(ErrCode::Rejected);
    }
    let original: Uuid = row.try_get("original_id")?;
    let workflow = row.try_get::<String, _>("origin")? == "workflow";
    if !workflow && cursor["jobId"] != json!(original) {
        return Err(ErrCode::Rejected);
    }
    matches_source(context, g.root, original, workflow)?;
    matches_source(&body.metadata, g.root, original, workflow)?;
    let execution_class = match body.execution_class.as_str() {
        "BUSINESS" => WorkflowExecutionClass::Business,
        "NON_BUSINESS_TEST" => WorkflowExecutionClass::NonBusinessTest,
        _ => return Err(ErrCode::Rejected),
    };
    let create = CreateWorkflowInstanceCommand {
        principal_id: PrincipalId::from_uuid(ctx.actor),
        domain_id: DomainId::from_uuid(ctx.domain),
        definition_version_id: DefinitionVersionId::from_uuid(ctx.version),
        idempotency_key: format!("m5r:create:{ticket}"),
        command_schema_version: "v1".into(),
        execution_class,
        external_reference: Some(format!("m5r:{}:{}:{}", g.root, ctx.kind, g.generation + 1)),
        external_url: None,
        metadata: body.metadata,
        context_payload: body.context_payload,
    };
    let previous: Option<Uuid> = row.try_get("predecessor")?;
    if (
        previous,
        row.try_get("predecessor_visit")?,
        row.try_get("predecessor_state")?,
        row.try_get("decision_id")?,
    ) != (q.predecessor, q.visit_id, q.state_version, q.decision_id)
    {
        return Err(ErrCode::Conflict);
    }
    let cancel = if let Some(id) = previous {
        if !g.owner || row.try_get::<Uuid, _>("approved_by")? != ctx.actor {
            return Err(ErrCode::Forbidden);
        }
        let v: Uuid = row.try_get("predecessor_version")?;
        if !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM m5r_generations h JOIN m5r_settlements s USING(instance_id)
        WHERE h.domain_id=$1 AND h.root_id=$2 AND h.kind=$3 AND h.generation=$4 AND h.active
        AND h.instance_id=$5 AND h.version_id=$6 AND s.proof=$7 AND s.visit_id=$8 AND s.state_version=$9
        AND s.stopped AND s.effects_settled AND s.late_fenced AND NOT s.revoked AND s.expires_at>clock_timestamp())")
        .bind(ctx.domain).bind(g.root).bind(&ctx.kind).bind(g.generation).bind(id).bind(v)
        .bind(row.try_get::<String,_>("settlement")?).bind(q.visit_id).bind(q.state_version).fetch_one(&mut **tx).await?{
        return Err(ErrCode::Conflict)
    }
        Some(Predecessor {
            instance_id: id,
            definition_version_id: v,
            visit_id: row.try_get("predecessor_visit")?,
            workflow_state_version: row.try_get("predecessor_state")?,
            reason: row.try_get("reason")?,
            key: format!("m5r:cancel:{ticket}"),
        })
    } else {
        None
    };
    Ok(Plan { create, cancel })
}

pub(super) async fn stopped(
    ctx: &Ctx,
    tx: &mut Tx<'_>,
    g: &mut Grant,
    predecessor: Option<Uuid>,
) -> Result<(), ErrCode> {
    if sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM m5r_delivery_pending WHERE domain_id=$1 AND root_id=$2)",
    )
    .bind(ctx.domain)
    .bind(g.root)
    .fetch_one(&mut **tx)
    .await?
    {
        return Err(ErrCode::Conflict);
    }
    let rows=sqlx::query("SELECT h.instance_id,h.active,(h.active=l.active AND l.version_id=h.version_id
     AND s.state_version=l.state_version AND s.visit_id=l.visit_id AND s.stopped AND s.effects_settled AND s.late_fenced
     AND NOT s.revoked AND s.issuer<>$3 AND p.enabled AND s.expires_at>clock_timestamp()) AS ready,s.expires_at
     FROM m5r_generations h LEFT JOIN m5r_liveness l USING(instance_id,domain_id)
     LEFT JOIN m5r_settlements s ON s.instance_id=h.instance_id AND s.visit_id=l.visit_id
       AND s.state_version=l.state_version AND NOT s.revoked LEFT JOIN principals p ON p.principal_id=s.issuer
     WHERE h.domain_id=$1 AND h.root_id=$2 ORDER BY h.kind COLLATE \"C\",h.generation")
     .bind(ctx.domain).bind(g.root).bind(ctx.actor).fetch_all(&mut **tx).await?;
    for r in rows {
        let id: Uuid = r.try_get("instance_id")?;
        if (r.try_get::<bool, _>("active")? && Some(id) != predecessor)
            || r.try_get::<Option<bool>, _>("ready")? != Some(true)
            || !native_repair::settled(tx, id).await?
        {
            return Err(ErrCode::Conflict);
        }
        g.deadline = g.deadline.min(r.try_get("expires_at")?)
    }
    Ok(())
}
