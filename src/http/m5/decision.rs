use super::*;

/// Resolve every native parent edge; metadata and an absent foreign parent
/// cannot establish a root. Two references to the same parent are one edge.
pub(super) async fn root(tx: &mut Tx<'_>, ctx: &Context<'_>) -> Result<Option<Uuid>, Failure> {
    let mut seen = std::collections::HashSet::new();
    let mut id = ctx.instance;
    while seen.insert(id) {
        let parents: Vec<Option<Uuid>> = sqlx::query_scalar(
            "SELECT p.parent FROM workflow_instances i LEFT JOIN LATERAL (
               SELECT b.source_instance_id AS parent FROM workflow_governance_child_bindings b
                 WHERE b.governance_child_instance_id=i.workflow_instance_id
               UNION SELECT c.workflow_instance_id FROM workflow_owner_managed_instances m
                 JOIN workflow_assistance_cases c ON c.assistance_case_id=m.case_id
                 WHERE m.workflow_instance_id=i.workflow_instance_id
               UNION SELECT o.parent_managed_instance_id FROM workflow_owner_dependency_origins o
                 WHERE o.created_instance_id=i.workflow_instance_id
             ) p ON TRUE WHERE i.workflow_instance_id=$1 AND i.domain_id=$2",
        )
        .bind(id)
        .bind(ctx.domain)
        .fetch_all(&mut **tx)
        .await?;
        match parents.as_slice() {
            [Some(parent)] => id = *parent,
            [None] => return Ok(Some(id)),
            _ => return Ok(None),
        }
    }
    Ok(None)
}

pub(super) async fn target(
    tx: &mut Tx<'_>,
    ctx: &Context<'_>,
) -> Result<Option<QueryBaseRow>, Failure> {
    let base = query_visibility::load_base(tx, ctx.instance).await?;
    Ok(base.filter(|b| b.domain_id == ctx.domain && b.domain_enabled))
}

pub(super) async fn check(
    tx: &mut Tx<'_>,
    ctx: &mut Context<'_>,
    audit: &mut Audit,
    q: wire::Precheck,
) -> Result<Response, Failure> {
    if q.actor_principal_id != ctx.actor {
        return Err(Failure::Forbidden);
    }
    let expiry: DateTime<Utc> = sqlx::query_scalar(
        "SELECT expires_at FROM workflow_m5_current_grants
         WHERE domain_id=$1 AND channel_id=$2 AND actor_principal_id=$3
         AND operation=$4 AND instance_id=$5 ORDER BY expires_at,grant_id LIMIT 1",
    )
    .bind(ctx.domain)
    .bind(ctx.channel)
    .bind(ctx.actor)
    .bind(audit.operation)
    .bind(ctx.instance)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Failure::Forbidden)?;
    ctx.deadline = ctx.deadline.min(expiry);
    audit.instance = Some(ctx.instance);
    let mut allowed = false;
    if let Some(base) = target(tx, ctx).await? {
        let (scope, _) = query_visibility::m5_visibility(tx, &base, ctx.actor, false).await?;
        // Restricted history neither exposes nor authorizes a current Visit.
        allowed = scope.is_some_and(|s| s.is_full())
            && base.current_node_visit_id == Some(q.visit_id)
            && root(tx, ctx).await? == Some(q.root_instance_id);
    }
    audit.verdict(tx, allowed).await
}

pub(super) async fn detail(
    tx: &mut Tx<'_>,
    ctx: &mut Context<'_>,
    audit: &mut Audit,
    binding: Uuid,
    probe: bool,
    credential: ActionCredential,
) -> Result<Response, Failure> {
    let disclosure = if probe {
        evidence::grant(tx, ctx, binding, false).await?;
        None
    } else {
        Some(
            disclosure::relation(tx, ctx, binding, false)
                .await?
                .ok_or(Failure::Forbidden)?,
        )
    };
    audit.binding = Some(binding);
    audit.instance = Some(ctx.instance);
    let mut denial = None;
    let mut response = None;
    if let Some(base) = target(tx, ctx).await? {
        let (scope, native_denial) =
            query_visibility::m5_visibility(tx, &base, ctx.actor, true).await?;
        denial = native_denial;
        if let Some(visibility) = scope {
            let detail =
                query_authorized_actions::project(tx, &base, visibility, ctx.actor, credential)
                    .await?;
            let mut native = Json(detail).into_response();
            if !native.status().is_success() {
                return Err(Failure::Unavailable);
            }
            let mut issued = false;
            if let Some(policy) = disclosure {
                if visibility.is_full() {
                    issued = disclosure::issue(tx, ctx, audit, &base, policy, &mut native).await?;
                }
            }
            if !issued {
                audit.save(tx, "native", "ok").await?;
            }
            response = Some(native);
        }
    }
    let mut response = match response {
        Some(response) => response,
        None => {
            let masked =
                ApiError::from_query(WorkflowQueryError::WorkflowInstanceNotFoundOrNotVisible)
                    .into_response();
            if masked.status() != StatusCode::NOT_FOUND {
                return Err(Failure::Unavailable);
            }
            audit.save(tx, "masked", "not_confirmed").await?;
            if probe {
                evidence::record(tx, ctx, audit, denial).await?;
            }
            masked
        }
    };
    response.headers_mut().insert(
        "workflow-m5-request-id",
        audit
            .request_id
            .to_string()
            .parse()
            .map_err(|_| Failure::Unavailable)?,
    );
    if probe {
        response.headers_mut().insert(
            "workflow-m5-decision-id",
            audit
                .decision_id
                .to_string()
                .parse()
                .map_err(|_| Failure::Unavailable)?,
        );
    }
    Ok(response)
}
