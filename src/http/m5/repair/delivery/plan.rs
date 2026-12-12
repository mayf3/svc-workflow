//! CTR-M504B-008. Both workflow coordinates and original submissions come
//! from the primary database, never a caller-supplied receipt or PR URL.
use super::*;
use crate::store::postgres::workflow_instance_repository::query_visibility;
use serde::Deserialize;

#[derive(Deserialize, Clone, PartialEq)]
pub(super) struct Plan {
    pub plan_id: Uuid,
    pub generation: i64,
    pub kind: String,
    pub repair_id: Uuid,
    pub repair_visit: Uuid,
    pub repair_state: i32,
    pub repair_version: Uuid,
    pub workflow_id: Uuid,
    pub workflow_visit: Uuid,
    pub workflow_state: i32,
    pub workflow_version: Uuid,
    submission_digest: String,
    pub members: [Member; 2],
    pub expires_at: i64,
    pub revoked: bool,
    pub approval_id: Uuid,
    grant_id: Uuid,
    source_revision: i64,
}

impl Plan {
    pub async fn load(ctx: &Ctx, tx: &mut Tx<'_>, g: &Grant, id: Uuid) -> Result<Self, ErrCode> {
        let mut row: Value = sqlx::query_scalar(
            "SELECT to_jsonb(p) FROM m5r_delivery_plans p
             WHERE p.plan_id=$1 AND p.domain_id=$2 AND p.root_id=$3 AND p.source_id=$4",
        )
        .bind(id)
        .bind(ctx.domain)
        .bind(g.root)
        .bind(ctx.source_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(ErrCode::Missing)?;
        let plan: Self = serde_json::from_value(row.clone()).map_err(|_| ErrCode::Rejected)?;
        // Reading the original result is not a substitute for a new grant
        // or a change of peer. Only an independently approved reconciler
        // can preserve facts after the original sender loses authority.
        let allowed:bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM m5r_grants a JOIN m5r_grants b USING(cohort)
               WHERE a.grant_id=$1 AND b.grant_id=$2 AND a.operation='closure'
                 AND (a.domain_id,a.source_id,a.kind,a.version_id)=(b.domain_id,b.source_id,b.kind,b.version_id)
                 AND (a.grant_id=b.grant_id OR b.operation='reconcile'
                    OR (b.operation='result' AND a.actor=b.actor AND NOT a.revoked
                       AND a.channel=b.channel AND a.service_id=b.service_id
                       AND a.writer=b.writer AND a.eligibility_epoch=b.eligibility_epoch
                       AND a.policy_revision=b.policy_revision AND a.valid_from<=clock_timestamp()
                       AND a.expires_at>clock_timestamp()
                       AND EXISTS(SELECT FROM principals WHERE principal_id=a.approved_by AND enabled))))"
        ).bind(plan.grant_id).bind(g.id).fetch_one(&mut **tx).await?;
        if !allowed {
            return Err(ErrCode::Forbidden);
        }
        let fields = row.as_object_mut().ok_or(ErrCode::Rejected)?;
        fields.remove("members");
        fields.remove("revoked");
        let binding = digest(&row)?;
        if plan.approval_id.is_nil() || plan.members[0].repo_id == plan.members[1].repo_id {
            return Err(ErrCode::Rejected);
        }
        for (member, repo) in plan.members.iter().zip([host::A, host::B]) {
            if member.repo != repo
                || member.pr < 1
                || member.domain_id != ctx.domain
                || member.binding_digest != binding
                || member.owner != plan.members[0].owner
            {
                return Err(ErrCode::Rejected);
            }
        }
        Ok(plan)
    }

    pub fn matches(&self, ctx: &Ctx, workflow: Uuid, state: i32) -> bool {
        self.members[0].owner == ctx.actor
            && self.kind == ctx.kind
            && self.repair_version == ctx.version
            && self.generation == ctx.generation
            && self.workflow_id == workflow
            && self.workflow_state == state
    }

    pub fn mode(&self, g: &Grant) -> bool {
        g.mode == "modern"
            && self
                .members
                .iter()
                .all(|m| m.mode == g.mode && m.mode_epoch == g.mode_epoch)
    }

    // Preserve the shortest authority deadline through publication,
    // including when the independent read grant outlives the original one.
    pub async fn limit(
        &self,
        tx: &mut Tx<'_>,
        g: &mut Grant,
    ) -> Result<chrono::DateTime<chrono::Utc>, ErrCode> {
        let limit: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
            "SELECT least(a.expires_at,s.expires_at,to_timestamp(p.expires_at))
             FROM m5r_delivery_plans p JOIN m5r_grants a USING(grant_id)
             JOIN m5r_sources s ON (s.domain_id,s.source_id)=(p.domain_id,p.source_id)
             WHERE p.plan_id=$1",
        )
        .bind(self.plan_id)
        .fetch_one(&mut **tx)
        .await?;
        g.deadline = g.deadline.min(limit);
        Ok(limit)
    }

    /// Readback can still settle past effects even when this returns false.
    /// Never use an independently authorized reconciler as a new sender.
    pub async fn eligible(&self, ctx: &Ctx, tx: &mut Tx<'_>, g: &Grant) -> Result<bool, ErrCode> {
        if self.revoked
            || self.source_revision != g.source_revision
            || self.kind != ctx.kind
            || self.repair_version != ctx.version
            || (ctx.operation == "closure" && g.id != self.grant_id)
            || self
                .members
                .iter()
                .any(|m| m.authority_epoch != g.epoch || m.policy_revision != g.policy_revision)
        {
            return Ok(false);
        }
        let source:Option<Option<Uuid>>=sqlx::query_scalar(
            "SELECT s.source_instance FROM m5r_delivery_plans p
             JOIN m5r_generations h USING(domain_id,root_id,kind,generation)
             JOIN m5r_sources s USING(domain_id,root_id,source_id,source_revision)
             JOIN m5r_origins o USING(domain_id,root_id)
             JOIN m5r_environment e ON e.environment=p.environment AND e.sealed
             JOIN m5r_grants a ON (a.grant_id,a.domain_id,a.source_id,a.kind,a.version_id)
                =(p.grant_id,p.domain_id,p.source_id,p.kind,p.repair_version)
             JOIN workflow_m5_epochs ep ON ep.domain_id=p.domain_id
             JOIN domain_role_bindings r ON r.domain_id=p.domain_id AND r.role_key='DOMAIN_OWNER'
                 AND r.principal_id=a.actor AND r.enabled
             JOIN principals u ON u.principal_id=a.actor AND u.enabled
             JOIN principals v ON v.principal_id=a.approved_by AND v.enabled
             JOIN workflow_events ce ON ce.workflow_instance_id=p.repair_id AND ce.event_sequence=1
                 AND ce.command_id=h.create_command AND ce.event_type='INSTANCE_CREATED'
             WHERE p.plan_id=$1 AND NOT p.revoked AND clock_timestamp()<to_timestamp(p.expires_at)
               AND h.instance_id=p.repair_id AND h.version_id=p.repair_version AND NOT h.active
               AND EXISTS(SELECT FROM m5r_current_versions cv WHERE cv.domain_id=p.domain_id AND cv.kind=p.kind
                 AND cv.version_id=p.repair_version AND cv.published)
               AND s.enabled AND s.expires_at>clock_timestamp()
               AND ((o.origin='job' AND s.source_instance IS NULL AND o.issuer<>a.actor
                   AND EXISTS (SELECT FROM principals WHERE principal_id=o.issuer AND enabled)
                   AND NOT EXISTS (SELECT FROM workflow_identity_successor_lines WHERE source_principal_id=o.issuer))
                  OR (o.origin='workflow' AND EXISTS(SELECT FROM m5r_liveness l WHERE l.domain_id=p.domain_id
                    AND l.instance_id=s.source_instance AND l.visit_id=s.source_visit AND l.state_version=s.state_version)))
               AND a.operation='closure' AND a.actor=$2 AND a.writer='modern' AND NOT a.revoked
               AND a.policy_revision=e.policy_revision AND a.eligibility_epoch=ep.eligibility_epoch
               AND EXISTS(SELECT FROM domain_role_bindings b WHERE b.enabled AND b.domain_id=p.domain_id
                   AND b.principal_id=a.approved_by AND b.role_key IN ('DOMAIN_MEMBER','DOMAIN_OWNER'))
               AND NOT EXISTS(SELECT FROM workflow_identity_successor_lines WHERE source_principal_id IN(a.actor,a.approved_by))
               AND a.valid_from<=clock_timestamp() AND clock_timestamp()<a.expires_at",
        )
        .bind(self.plan_id)
        .bind(self.members[0].owner)
        .fetch_optional(&mut **tx)
        .await?;
        let Some(source) = source else {
            return Ok(false);
        };
        if let Some(instance) = source {
            ctx.visible(tx, instance).await?;
            ctx.visible(tx, g.root).await?;
            let binding = super::super::Context {
                domain: ctx.domain,
                instance,
                channel: &ctx.channel,
                actor: ctx.actor,
                epoch: g.epoch,
                not_before: chrono::Utc::now(),
                deadline: g.deadline,
            };
            if super::super::decision::root(tx, &binding)
                .await
                .map_err(|_| ErrCode::Unavailable)?
                != Some(g.root)
            {
                return Ok(false);
            }
        }
        for (instance, version, visit, state) in [
            (
                self.repair_id,
                self.repair_version,
                self.repair_visit,
                self.repair_state,
            ),
            (
                self.workflow_id,
                self.workflow_version,
                self.workflow_visit,
                self.workflow_state,
            ),
        ] {
            if !completed(
                tx,
                ctx,
                instance,
                version,
                visit,
                state,
                instance == self.workflow_id,
            )
            .await?
            {
                return Ok(false);
            }
        }
        self.submissions(tx).await
    }

    async fn submissions(&self, tx: &mut Tx<'_>) -> Result<bool, ErrCode> {
        let rows: Vec<(Uuid,Value,String,bool)> = sqlx::query_as(
            "SELECT s.submission_id,s.payload,s.payload_digest,
                EXISTS(SELECT FROM workflow_events e JOIN workflow_command_receipts r USING(command_id)
                    WHERE e.workflow_instance_id=s.workflow_instance_id AND e.submission_id=s.submission_id
                      AND e.source_node_visit_id=s.source_node_visit_id
                      AND e.actor_principal_id=s.author_principal_id AND r.principal_id=s.author_principal_id
                      AND r.receipt_status='COMPLETED' AND r.response_status BETWEEN 200 AND 299)
             FROM workflow_submissions s WHERE s.workflow_instance_id=$1 ORDER BY s.submission_id",
        ).bind(self.workflow_id).fetch_all(&mut **tx).await?;
        let mut evidence = Vec::new();
        let mut urls = Vec::new();
        for (id, payload, hash, committed) in rows {
            if !committed
                || crate::domain::definition::digest::compute_json_digest(&payload)
                    .map_err(|_| ErrCode::Rejected)?
                    != hash
            {
                return Ok(false);
            }
            evidence.push((id, hash));
            collect(&payload, &mut urls);
        }
        let mut expected = self
            .members
            .each_ref()
            .map(|m| format!("https://github.com/{}/pull/{}", m.repo, m.pr));
        urls.sort();
        expected.sort();
        Ok(urls == expected && digest(&evidence)? == self.submission_digest)
    }
}

async fn completed(
    tx: &mut Tx<'_>,
    ctx: &Ctx,
    id: Uuid,
    version: Uuid,
    visit: Uuid,
    state: i32,
    delivery: bool,
) -> Result<bool, ErrCode> {
    let Some(base) = query_visibility::load_base(tx, id)
        .await
        .map_err(|_| ErrCode::Unavailable)?
    else {
        return Ok(false);
    };
    if base.domain_id != ctx.domain
        || base.definition_domain_id != ctx.domain
        || !base.domain_enabled
        || base.instance_cancelled
        || base.instance_archived_at.is_some()
        || base.current_node_key.as_deref() != Some("completed")
        || base.current_node_type.as_deref() != Some("TERMINAL")
        || base.definition_version_id != version
        || base.current_node_visit_id != Some(visit)
        || base.workflow_state_version != state
    {
        return Ok(false);
    }
    let (scope, _) = query_visibility::m5_visibility(tx, &base, ctx.actor, false)
        .await
        .map_err(|_| ErrCode::Unavailable)?;
    if !scope.is_some_and(|s| s.is_full()) {
        return Err(ErrCode::Missing);
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM workflow_definition_versions v JOIN workflow_definitions d USING(workflow_definition_id)
         JOIN workflow_events e ON e.workflow_instance_id=$1 AND e.target_node_visit_id=$2 AND e.new_workflow_state_version=$3
         JOIN workflow_command_receipts r USING(command_id)
         WHERE v.definition_version_id=$4 AND d.domain_id=$5 AND (NOT $6 OR d.definition_key='cto-workflow-development-v1')
           AND e.event_type='WORKFLOW_TRANSITION_COMMITTED' AND r.principal_id=e.actor_principal_id
           AND v.version_status='PUBLISHED' AND NOT d.archived
           AND r.receipt_status='COMPLETED' AND r.response_status BETWEEN 200 AND 299 AND e.to_node_id=$7)",
    ).bind(id).bind(visit).bind(state).bind(version).bind(ctx.domain).bind(delivery)
     .bind(base.current_node_id).fetch_one(&mut **tx).await?)
}

// The sensor searches all submission payloads. Never use last-match-wins:
// require two exact standalone canonical PR tokens across the entire history.
fn collect(v: &Value, urls: &mut Vec<String>) {
    match v {
        Value::Array(a) => {
            for item in a {
                collect(item, urls)
            }
        }
        Value::Object(o) => {
            for (key, item) in o {
                tokens(key, urls);
                collect(item, urls)
            }
        }
        Value::String(s) => tokens(s, urls),
        _ => {}
    }
}

fn tokens(s: &str, urls: &mut Vec<String>) {
    for token in s.split_whitespace() {
        let lower = token.to_ascii_lowercase();
        if lower.contains("/pull/")
            || lower.contains("/pulls/")
            || (lower.contains("github.com/")
                && (lower.contains("/pull") || lower.contains("%2fpull")))
        {
            urls.push(token.to_owned());
        }
    }
}
