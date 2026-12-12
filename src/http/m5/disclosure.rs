use super::*;
use chrono::{Duration, SecondsFormat};
use wire::{Binding, Consume};

#[derive(sqlx::FromRow)]
pub(super) struct Relation {
    binding_id: Uuid,
    root_instance_id: Uuid,
    visit_id: Uuid,
    issuer_principal_id: Uuid,
    recipient_principal_id: Uuid,
    purpose: String,
    target_session_id: String,
    summary_policy_id: Uuid,
    binding_version: i64,
    snapshot_version: i64,
    consume_version: i64,
    expires_at: DateTime<Utc>,
}

pub(super) async fn relation(
    tx: &mut Tx<'_>,
    ctx: &mut Context<'_>,
    binding: Uuid,
    consume: bool,
) -> Result<Option<Relation>, Failure> {
    // Metadata only. Read the approved literal separately, after both grants,
    // the current assignee and (for consume) the issuance have been verified.
    let policy=sqlx::query_as::<_,Relation>(
        "SELECT b.binding_id,b.root_instance_id,b.visit_id,b.issuer_principal_id,b.recipient_principal_id,
             b.purpose,b.target_session_id,b.summary_policy_id,b.version AS binding_version,
             s.version AS snapshot_version,c.version AS consume_version,
             LEAST(b.expires_at,s.expires_at,c.expires_at) AS expires_at
         FROM workflow_m5_disclosures b
         JOIN workflow_m5_current_grants s ON s.grant_id=b.snapshot_grant_id AND s.operation='snapshot'
         JOIN workflow_m5_current_grants c ON c.grant_id=b.consume_grant_id AND c.operation='consume'
         WHERE b.binding_id=$1 AND b.domain_id=$2 AND b.instance_id=$3
           AND b.approved_by=s.approved_by AND b.approved_by=c.approved_by
           AND b.revoked_at IS NULL AND b.valid_from<=clock_timestamp() AND clock_timestamp()<b.expires_at
           AND CASE WHEN $4 THEN b.recipient_principal_id=$5 AND c.channel_id=$6
                    ELSE b.issuer_principal_id=$5 AND s.channel_id=$6 END")
        .bind(binding).bind(ctx.domain).bind(ctx.instance).bind(consume).bind(ctx.actor).bind(ctx.channel)
        .fetch_optional(&mut **tx).await?;
    if let Some(p) = &policy {
        ctx.deadline = ctx.deadline.min(p.expires_at);
    }
    Ok(policy)
}

impl Relation {
    async fn active(
        &self,
        tx: &mut Tx<'_>,
        ctx: &Context<'_>,
        base: &QueryBaseRow,
    ) -> Result<bool, Failure> {
        if base.current_assignee_principal_id != Some(self.issuer_principal_id)
            || base.current_node_visit_id != Some(self.visit_id)
            || base.instance_cancelled
            || base.instance_archived_at.is_some()
            || !matches!(
                base.current_node_type.as_deref(),
                Some("DRAFT" | "NORMAL" | "TASK")
            )
            || !matches!(
                base.definition_version_status.as_str(),
                "PUBLISHED" | "DEPRECATED"
            )
            || decision::root(tx, ctx).await? != Some(self.root_instance_id)
        {
            return Ok(false);
        }
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM workflow_instances i WHERE i.workflow_instance_id=$1 AND
             (i.semantic_model_version=1 OR (i.semantic_model_version=3 AND EXISTS (
                 SELECT FROM workflow_activations a WHERE a.workflow_instance_id=i.workflow_instance_id
                   AND a.node_visit_id=i.current_node_visit_id AND a.owner_principal_id=$2
                   AND NOT EXISTS(SELECT FROM workflow_activation_closures c WHERE c.activation_id=a.activation_id)
             ))))")
            .bind(ctx.instance).bind(self.issuer_principal_id).fetch_one(&mut **tx).await?)
    }

    async fn payload(
        &self,
        tx: &mut Tx<'_>,
        base: &QueryBaseRow,
    ) -> Result<serde_json::Value, Failure> {
        let summary:String=sqlx::query_scalar(
            "SELECT sanitized_summary FROM workflow_m5_disclosures WHERE binding_id=$1
             AND summary_policy_id=$2 AND version=$3 AND revoked_at IS NULL AND clock_timestamp()<expires_at")
            .bind(self.binding_id).bind(self.summary_policy_id).bind(self.binding_version)
            .fetch_one(&mut **tx).await?;
        Ok(json!({
            "root_instance_id":self.root_instance_id,"instance_id":base.workflow_instance_id,
            "visit_id":self.visit_id,"definition_version":base.definition_version_id,
            "state":"ACTIVE","step_id":base.current_node_id.ok_or(Failure::Unavailable)?,
            "sanitized_summary":summary,
        }))
    }

    fn binding(&self, epoch: i64, version: i32, issued_at: String, expires_at: String) -> Binding {
        Binding {
            issuer_principal_id: self.issuer_principal_id,
            recipient_principal_id: self.recipient_principal_id,
            purpose: self.purpose.clone(),
            target_session_id: self.target_session_id.clone(),
            authority_epoch: epoch,
            workflow_state_version: i64::from(version),
            issued_at,
            expires_at,
            max_hop: 0,
        }
    }
}

fn digest(payload: &serde_json::Value, binding: &Binding) -> Result<String, Failure> {
    jcs_canonicalize::sha256_jcs_hex(&json!({
        "schema":"M5A.ReadProjection.v1","payload":payload,"binding":binding
    }))
    .map_err(|_| Failure::Unavailable)
}

pub(super) async fn issue(
    tx: &mut Tx<'_>,
    ctx: &mut Context<'_>,
    audit: &Audit,
    base: &QueryBaseRow,
    p: Relation,
    response: &mut Response,
) -> Result<bool, Failure> {
    if !p.active(tx, ctx, base).await? {
        return Ok(false);
    }
    let mut payload = p.payload(tx, base).await?;
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut **tx)
        .await?;
    ctx.not_before = ctx.not_before.max(now);
    ctx.deadline = ctx.deadline.min(now + Duration::seconds(60));
    if now >= ctx.deadline {
        return Err(Failure::Unavailable);
    }
    let binding = p.binding(
        ctx.epoch,
        base.workflow_state_version,
        now.to_rfc3339_opts(SecondsFormat::Micros, true),
        ctx.deadline.to_rfc3339_opts(SecondsFormat::Micros, true),
    );
    let hash = digest(&payload, &binding)?;
    let metadata = json!({
        "request_id":audit.request_id,"domain_id":ctx.domain,
        "issuer_principal_id":binding.issuer_principal_id,"authority_epoch":ctx.epoch,
        "workflow_state_version":base.workflow_state_version,"summary_policy_id":p.summary_policy_id,
        "issued_at":binding.issued_at,"expires_at":binding.expires_at,
    });
    payload
        .as_object_mut()
        .ok_or(Failure::Unavailable)?
        .extend(metadata.as_object().ok_or(Failure::Unavailable)?.clone());
    let canonical =
        jcs_canonicalize::canonicalize(&payload.to_string()).map_err(|_| Failure::Unavailable)?;
    let encoded = URL_SAFE_NO_PAD.encode(canonical);
    if encoded.len() > 4096 {
        return Ok(false);
    }
    response.headers_mut().insert(
        "workflow-m5-snapshot",
        encoded.parse().map_err(|_| Failure::Unavailable)?,
    );
    audit.save(tx, "issued", "ok").await?;
    sqlx::query(
        "INSERT INTO workflow_m5_issuances
         (decision_id,request_id,domain_id,instance_id,binding_id,issuer_principal_id,
          authority_epoch,workflow_state_version,binding_version,snapshot_version,consume_version,
          summary_policy_id,issued_at,expires_at,content_digest)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)",
    )
    .bind(audit.decision_id)
    .bind(audit.request_id)
    .bind(ctx.domain)
    .bind(ctx.instance)
    .bind(p.binding_id)
    .bind(ctx.actor)
    .bind(ctx.epoch)
    .bind(base.workflow_state_version)
    .bind(p.binding_version)
    .bind(p.snapshot_version)
    .bind(p.consume_version)
    .bind(p.summary_policy_id)
    .bind(binding.issued_at)
    .bind(binding.expires_at)
    .bind(hash)
    .execute(&mut **tx)
    .await?;
    Ok(true)
}

#[derive(sqlx::FromRow)]
struct Original {
    decision_id: Uuid,
    binding_id: Uuid,
    workflow_state_version: i32,
    binding_version: i64,
    snapshot_version: i64,
    consume_version: i64,
    summary_policy_id: Uuid,
    issued_at: String,
    expires_at: String,
    content_digest: String,
}

fn inside_window(start: DateTime<Utc>, end: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    start <= now && now < end && end - start <= Duration::seconds(60)
}

pub(super) async fn consume(
    tx: &mut Tx<'_>,
    ctx: &mut Context<'_>,
    audit: &mut Audit,
    q: Consume,
) -> Result<Response, Failure> {
    if q.actor_principal_id != ctx.actor {
        return Err(Failure::Forbidden);
    }
    let permitted: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM workflow_m5_current_grants
             WHERE domain_id=$1 AND channel_id=$2 AND actor_principal_id=$3
               AND operation='consume' AND instance_id=$4)",
    )
    .bind(ctx.domain)
    .bind(ctx.channel)
    .bind(ctx.actor)
    .bind(ctx.instance)
    .fetch_one(&mut **tx)
    .await?;
    if !permitted {
        return Err(Failure::Forbidden);
    }
    audit.instance = Some(ctx.instance);
    let original=sqlx::query_as::<_,Original>(
        "SELECT i.decision_id,i.binding_id,i.workflow_state_version,i.binding_version,i.snapshot_version,
          i.consume_version,i.summary_policy_id,i.issued_at,i.expires_at,i.content_digest
         FROM workflow_m5_issuances i JOIN workflow_m5_audits a USING(decision_id,request_id)
         JOIN workflow_m5_disclosures b ON b.binding_id=i.binding_id
         JOIN workflow_m5_grants g ON g.grant_id=b.snapshot_grant_id AND g.channel_id=a.channel_id
         WHERE i.request_id=$1 AND i.domain_id=$2 AND i.instance_id=$3 AND i.authority_epoch=$4
           AND a.authority_epoch=i.authority_epoch AND a.operation='snapshot' AND a.verdict='issued'
           AND a.created_at + interval '8760 hours' > clock_timestamp()
           AND i.issuer_principal_id=b.issuer_principal_id AND b.recipient_principal_id=$5")
        .bind(q.request_id).bind(ctx.domain).bind(ctx.instance).bind(ctx.epoch).bind(ctx.actor)
        .fetch_optional(&mut **tx).await?;
    let Some(original) = original else {
        return audit.verdict(tx, false).await;
    };
    let Some(p) = relation(tx, ctx, original.binding_id, true).await? else {
        return audit.verdict(tx, false).await;
    };
    audit.binding = Some(p.binding_id);
    audit.original = Some(original.decision_id);
    let binding = p.binding(
        ctx.epoch,
        original.workflow_state_version,
        original.issued_at,
        original.expires_at,
    );
    if q.binding != binding
        || q.visit_id != p.visit_id
        || q.root_instance_id != p.root_instance_id
        || q.content_digest != original.content_digest
        || p.summary_policy_id != original.summary_policy_id
        || p.binding_version != original.binding_version
        || p.snapshot_version != original.snapshot_version
        || p.consume_version != original.consume_version
    {
        return audit.verdict(tx, false).await;
    }
    let (start, end) = binding.window()?;
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut **tx)
        .await?;
    if !inside_window(start, end, now) || end > p.expires_at {
        return audit.verdict(tx, false).await;
    }
    ctx.not_before = ctx.not_before.max(start);
    ctx.deadline = ctx.deadline.min(end);
    let Some(base) = decision::target(tx, ctx).await? else {
        return audit.verdict(tx, false).await;
    };
    let (scope, _) =
        query_visibility::m5_visibility(tx, &base, p.issuer_principal_id, false).await?;
    if !scope.is_some_and(|s| s.is_full())
        || base.workflow_state_version != original.workflow_state_version
        || !p.active(tx, ctx, &base).await?
        || digest(&p.payload(tx, &base).await?, &binding)? != original.content_digest
    {
        return audit.verdict(tx, false).await;
    }
    audit.save(tx, "allowed", "ok").await?;
    Ok(Json(json!({"correlation_id":q.correlation_id,"decision_id":audit.decision_id,
        "verdict":"allowed","request_id":q.request_id,"authority_epoch":ctx.epoch,
        "workflow_state_version":base.workflow_state_version,"binding_valid":true,"disclosure_granted":true})).into_response())
}

#[test]
fn half_open_authority_lifetime() {
    let issue = DateTime::from_timestamp(0, 0).unwrap();
    let end = issue + Duration::seconds(60);
    assert!(inside_window(issue, end, issue));
    assert!(inside_window(issue, end, end - Duration::microseconds(1)));
    assert!(!inside_window(issue, end, end));
    assert!(!inside_window(issue, end, end + Duration::seconds(1)));
    assert!(!inside_window(issue, end, issue - Duration::seconds(1)));
    assert!(!inside_window(
        issue,
        end + Duration::microseconds(1),
        issue
    ));
}
