//! Original denial evidence. The two checks are deliberately conjunctive:
//! neither is a stand-alone existence oracle.
use super::*;

pub(super) async fn grant(
    tx: &mut Tx<'_>,
    ctx: &mut Context<'_>,
    probe: Uuid,
    verify: bool,
) -> Result<(), Failure> {
    let expiry:DateTime<Utc>=sqlx::query_scalar(
        "SELECT LEAST(p.expires_at,r.expires_at,v.expires_at)
         FROM workflow_m5_probes p
         JOIN workflow_m5_current_grants r ON r.grant_id=p.probe_grant_id AND r.operation='probe'
         JOIN workflow_m5_current_grants v ON v.grant_id=p.verifier_grant_id AND v.operation='verify-denial'
         WHERE p.probe_id=$1 AND p.domain_id=$2 AND p.instance_id=$3
            AND p.approved_by=r.approved_by AND p.approved_by=v.approved_by
            AND p.revoked_at IS NULL AND p.valid_from <= clock_timestamp()
            AND clock_timestamp() < p.expires_at
            AND CASE WHEN $4 THEN v.actor_principal_id=$5 AND v.channel_id=$6
                     ELSE r.actor_principal_id=$5 AND r.channel_id=$6 END")
        .bind(probe).bind(ctx.domain).bind(ctx.instance).bind(verify)
        .bind(ctx.actor).bind(ctx.channel).fetch_optional(&mut **tx).await?.ok_or(Failure::Forbidden)?;
    ctx.deadline = ctx.deadline.min(expiry);
    Ok(())
}

pub(super) async fn record(
    tx: &mut Tx<'_>,
    ctx: &Context<'_>,
    audit: &Audit,
    denial: Option<Uuid>,
) -> Result<(), Failure> {
    // Independent read of the authoritative Instance and both original
    // event coordinates. No row means no witness, even for masked 404.
    let coherent = if let Some(base) = query_visibility::load_base(tx, ctx.instance).await? {
        if base.domain_id != ctx.domain || query_visibility::validate_base(&base).is_err() {
            false
        } else {
            match query_visibility::validate_all_facts(tx, &base).await {
                Ok(()) => true,
                Err(WorkflowQueryError::InternalConsistency(_)) => false,
                Err(error) => return Err(error.into()),
            }
        }
    } else {
        false
    };
    if coherent {
        sqlx::query(
        "INSERT INTO workflow_m5_existence
         (decision_id,request_id,domain_id,instance_id,probe_id,actor_principal_id,operation,
          creation_event_id,version_event_id,workflow_state_version)
         SELECT $1,$2,i.domain_id,i.workflow_instance_id,$5,$6,'workflow_instance_detail',
                b.event_id,e.event_id,i.workflow_state_version
         FROM workflow_instances i JOIN workflow_events b USING(workflow_instance_id)
         JOIN workflow_events e USING(workflow_instance_id)
         JOIN workflow_definition_versions v ON v.definition_version_id=i.definition_version_id
         JOIN workflow_definitions d ON d.workflow_definition_id=v.workflow_definition_id
         WHERE i.domain_id=$3 AND i.workflow_instance_id=$4 AND d.domain_id=i.domain_id
           AND b.event_sequence=1 AND b.event_type='INSTANCE_CREATED' AND b.old_workflow_state_version=0
           AND b.actor_principal_id=i.created_by_principal_id
           AND e.event_sequence=i.workflow_state_version AND e.new_workflow_state_version=i.workflow_state_version")
        .bind(audit.decision_id).bind(audit.request_id).bind(ctx.domain).bind(ctx.instance)
        .bind(audit.binding).bind(ctx.actor).execute(&mut **tx).await?;
    }
    if let Some(audit_id) = denial {
        sqlx::query(
            "INSERT INTO workflow_m5_denials
             (decision_id,request_id,domain_id,instance_id,probe_id,actor_principal_id,operation,security_audit_id)
             VALUES ($1,$2,$3,$4,$5,$6,'workflow_instance_detail',$7)")
            .bind(audit.decision_id).bind(audit.request_id).bind(ctx.domain).bind(ctx.instance)
            .bind(audit.binding).bind(ctx.actor).bind(audit_id).execute(&mut **tx).await?;
    }
    Ok(())
}

pub(super) async fn verify(
    tx: &mut Tx<'_>,
    ctx: &mut Context<'_>,
    audit: &mut Audit,
    q: wire::Verify,
) -> Result<Response, Failure> {
    grant(tx, ctx, q.probe_id, true).await?;
    audit.binding = Some(q.probe_id);
    audit.instance = Some(ctx.instance);
    let matched:bool=sqlx::query_scalar(
        "SELECT EXISTS (
           SELECT 1 FROM workflow_m5_existence x
           JOIN workflow_m5_denials u USING(decision_id,request_id,domain_id,instance_id,probe_id,actor_principal_id,operation)
           JOIN workflow_m5_audits a ON a.decision_id=x.decision_id
           JOIN workflow_m5_probes p ON p.probe_id=x.probe_id AND p.reader_principal_id=x.actor_principal_id
           JOIN workflow_m5_grants g ON g.grant_id=p.probe_grant_id AND g.channel_id=a.channel_id
           JOIN workflow_events b ON b.event_id=x.creation_event_id AND b.workflow_instance_id=x.instance_id
                AND b.event_sequence=1 AND b.event_type='INSTANCE_CREATED'
           JOIN workflow_events e ON e.event_id=x.version_event_id AND e.workflow_instance_id=x.instance_id
                AND e.event_sequence=x.workflow_state_version AND e.new_workflow_state_version=x.workflow_state_version
           JOIN workflow_security_audits s ON s.audit_id=u.security_audit_id
           WHERE x.domain_id=$1 AND x.probe_id=$2 AND x.request_id=$3 AND x.decision_id=$4
             AND x.actor_principal_id=$5 AND x.instance_id=$6 AND x.operation='workflow_instance_detail'
             AND a.operation='probe' AND a.verdict='masked'
             AND a.created_at + interval '8760 hours' > clock_timestamp()
             AND NOT EXISTS (SELECT FROM workflow_m5_lost_denials l WHERE l.decision_id=u.decision_id)
             AND s.action='UNAUTHORIZED_WORKFLOW_READ' AND s.principal_id=x.actor_principal_id
             AND s.resource_type='WORKFLOW_INSTANCE' AND s.resource_id=x.instance_id::text
             AND s.details->>'domainId'=x.domain_id::text
             AND s.details->>'queryType'='GetWorkflowInstanceDetail' AND s.details->>'reason'='NO_VISIBILITY'
        )")
        .bind(ctx.domain).bind(q.probe_id).bind(q.request_id).bind(q.decision_id)
        .bind(q.actor_principal_id).bind(ctx.instance).fetch_one(&mut **tx).await?;
    audit.original = matched.then_some(q.decision_id);
    let mut verdict = if matched { "MATCH" } else { "UNKNOWN" };
    match audit
        .save(tx, verdict, if matched { "ok" } else { "not_confirmed" })
        .await
    {
        Ok(()) => {}
        Err(Failure::Duplicate) => {
            verdict = "UNKNOWN";
            audit.original = None;
            // The probe/type is spent, and this attempt's fresh correlation
            // must still be recorded. A spent correlation cannot enter here.
            audit.save(tx, "rejected", "duplicate").await?;
        }
        Err(other) => return Err(other),
    }
    Ok(Json(
        json!({"correlation_id":q.correlation_id,"decision_id":q.decision_id,
        "request_id":q.request_id,"verdict":verdict}),
    )
    .into_response())
}
