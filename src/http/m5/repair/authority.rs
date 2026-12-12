use super::*;
use crate::store::postgres::publication;
impl Ctx {
    pub(super) async fn begin(&self) -> Result<(Tx<'static>, Grant), ErrCode> {
        let mut tx = self.pool.begin().await?;
        publication::identity_snapshot(&mut tx).await?;
        let g = self.lock(&mut tx).await?;
        Ok((tx, g))
    }
    pub(super) async fn lock(&self, tx: &mut Tx<'_>) -> Result<Grant, ErrCode> {
        if !self.key.is_empty() {
            sqlx::query("SELECT pg_advisory_xact_lock(51305,hashtext($1::uuid::text || $2))")
                .bind(self.actor)
                .bind(&self.key)
                .execute(&mut **tx)
                .await?;
        }
        publication::domain(tx, self.domain).await?;
        let rows=sqlx::query(
    "SELECT g.grant_id,g.writer,w.mode,w.mode_epoch,w.policy_revision,w.authority_epoch,e.eligibility_epoch,
        s.root_id,s.source_revision,s.source_instance,s.source_visit,s.state_version,s.enabled,s.expires_at AS source_end,
        o.original_id,o.origin,o.issuer,v.contract_major::bigint major,r.revision,r.spent,r.budget,
        g.expires_at,clock_timestamp() AS tick,
        EXISTS(SELECT FROM domain_role_bindings WHERE principal_id=g.actor AND domain_id=g.domain_id
            AND enabled AND role_key='DOMAIN_OWNER') AS owner,
        (SELECT coalesce(max(generation),0) FROM m5r_generations h
         WHERE (h.domain_id,h.root_id,h.kind)=(s.domain_id,s.root_id,g.kind)) AS generation
     FROM m5r_grants g JOIN m5r_environment w ON w.policy_revision=g.policy_revision
       JOIN m5r_enrollment a ON (a.domain_id,a.source_id,a.kind,a.version_id,a.cohort,a.channel,a.service_id)=
         (g.domain_id,g.source_id,g.kind,g.version_id,g.cohort,g.channel,g.service_id)
       JOIN workflow_m5_epochs e ON e.domain_id=g.domain_id AND e.eligibility_epoch=g.eligibility_epoch
       JOIN domains d ON d.domain_id=g.domain_id AND d.enabled
       JOIN m5r_sources s ON s.domain_id=g.domain_id AND s.source_id=g.source_id
       JOIN m5r_origins o ON (o.domain_id,o.root_id)=(s.domain_id,s.root_id)
       JOIN m5r_roots r ON (r.domain_id,r.root_id)=(s.domain_id,s.root_id)
       JOIN m5r_families f ON f.domain_id=g.domain_id AND f.kind=g.kind
       JOIN m5r_versions v ON v.domain_id=g.domain_id AND v.version_id=g.version_id AND v.family=f.family
     WHERE g.actor=$1 AND g.domain_id=$2 AND g.source_id=$3 AND g.kind=$4 AND g.version_id=$5
       AND g.channel=$6 AND g.service_id=$7 AND g.operation=$8 AND NOT g.revoked
       AND g.valid_from<=clock_timestamp() AND g.expires_at>clock_timestamp() AND NOT pg_is_in_recovery()
       AND (SELECT count(DISTINCT p.principal_id) FROM domain_role_bindings b JOIN principals p USING(principal_id)
           WHERE b.enabled AND p.enabled AND b.domain_id=g.domain_id AND b.role_key IN ('DOMAIN_OWNER','DOMAIN_MEMBER')
             AND p.principal_id IN (g.actor,g.approved_by))=2
       AND NOT EXISTS(SELECT FROM workflow_identity_successor_lines WHERE source_principal_id IN(g.actor,g.approved_by))
     FOR UPDATE OF r")
    .bind(self.actor).bind(self.domain).bind(self.source_id).bind(&self.kind).bind(self.version)
    .bind(&self.channel).bind(&self.service).bind(&self.operation).fetch_all(&mut **tx).await?;
        let [row] = rows.as_slice() else {
            return Err(ErrCode::Forbidden);
        };
        let mut deadline = self.deadline.min(row.try_get("expires_at")?);
        // Repeat on every decisive transaction, including final publication.
        // A distinct, authorized ticket reconciler never reads this actor's
        // original response. Different bodies still get a generic key conflict.
        if !self.key.is_empty() && self.operation != "reconcile" {
            let original: Option<(bool,DateTime<Utc>)> = sqlx::query_as(
                "SELECT coalesce(
                   a.actor=b.actor AND a.service_id=b.service_id AND a.channel=b.channel
                   AND a.cohort=b.cohort AND a.operation=r.operation
                   AND a.domain_id=b.domain_id AND a.source_id=b.source_id
                   AND a.kind=b.kind AND a.version_id=b.version_id AND a.writer=b.writer
                   AND a.eligibility_epoch=b.eligibility_epoch AND a.policy_revision=b.policy_revision
                   AND (b.operation='result' OR a.grant_id=b.grant_id)
                   AND NOT a.revoked AND a.valid_from<=clock_timestamp() AND a.expires_at>clock_timestamp()
                   AND NOT EXISTS(SELECT FROM workflow_identity_successor_lines WHERE source_principal_id=a.approved_by)
                   AND EXISTS(SELECT FROM domain_role_bindings d JOIN principals p USING(principal_id)
                       WHERE d.domain_id=a.domain_id AND d.principal_id=a.approved_by AND d.enabled AND p.enabled
                       AND d.role_key IN ('DOMAIN_MEMBER','DOMAIN_OWNER'))
                   AND (r.original_plan IS NULL OR (NOT pl.revoked AND pl.grant_id=a.grant_id
                       AND to_timestamp(pl.expires_at)>clock_timestamp())), false),
                   least(a.expires_at,to_timestamp(pl.expires_at))
                 FROM m5r_requests r JOIN m5r_grants a ON a.grant_id=r.original_grant
                 JOIN m5r_grants b ON b.grant_id=$3 LEFT JOIN m5r_delivery_plans pl ON pl.plan_id=r.original_plan
                 WHERE r.actor=$1 AND r.key=$2 AND (b.operation='result' OR r.request_hash=$4)")
                .bind(self.actor).bind(&self.key).bind(row.try_get::<Uuid,_>("grant_id")?)
                .bind(&self.hash).fetch_optional(&mut **tx).await?;
            match original {
                Some((true, limit)) => deadline = deadline.min(limit),
                Some((false, _)) => return Err(ErrCode::Forbidden),
                None if self.operation == "result" => return Err(ErrCode::Missing),
                None => (),
            }
        }
        let now: DateTime<Utc> = row.try_get("tick")?;
        let root: Uuid = row.try_get("root_id")?;
        sqlx::query("SELECT m5r_pin(ARRAY(SELECT instance_id FROM m5r_generations WHERE domain_id=$1 AND root_id=$2))")
            .bind(self.domain).bind(root).execute(&mut **tx).await?;
        if !matches!(self.operation.as_str(), "result" | "reconcile") {
            deadline = deadline.min(row.try_get("source_end")?);
            if !row.try_get::<bool, _>("enabled")? {
                return Err(ErrCode::Forbidden);
            }
            let source: Option<Uuid> = row.try_get("source_instance")?;
            if row.try_get::<String, _>("origin")? == "workflow" {
                let id = source.ok_or(ErrCode::Rejected)?;
                self.visible(tx, root).await?;
                self.visible(tx, id).await?;
                let c = Context {
                    domain: self.domain,
                    instance: id,
                    channel: &self.channel,
                    actor: self.actor,
                    epoch: 0,
                    not_before: now,
                    deadline,
                };
                if decision::root(tx, &c)
                    .await
                    .map_err(|_| ErrCode::Unavailable)?
                    != Some(root)
                    || !sqlx::query_scalar::<_, bool>(
                        "SELECT EXISTS(SELECT FROM m5r_liveness WHERE instance_id=$1
                   AND visit_id=$2 AND state_version=$3 AND (active OR $4='closure'))",
                    )
                    .bind(id)
                    .bind(row.try_get::<Uuid, _>("source_visit")?)
                    .bind(row.try_get::<i32, _>("state_version")?)
                    .bind(&self.operation)
                    .fetch_one(&mut **tx)
                    .await?
                {
                    return Err(ErrCode::Conflict);
                }
            } else {
                let issuer: Uuid = row.try_get("issuer")?;
                if source.is_some()||issuer==self.actor||!sqlx::query_scalar::<_,bool>(
           "SELECT EXISTS(SELECT FROM principals p WHERE enabled AND principal_id=$1 AND NOT EXISTS
           (SELECT FROM workflow_identity_successor_lines WHERE source_principal_id=p.principal_id))")
           .bind(issuer).fetch_one(&mut **tx).await?{return Err(ErrCode::Forbidden)}
            }
            if !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT FROM m5r_current_versions
                 WHERE domain_id=$1 AND kind=$2 AND version_id=$3 AND published)",
            )
            .bind(self.domain)
            .bind(&self.kind)
            .bind(self.version)
            .fetch_one(&mut **tx)
            .await?
            {
                return Err(ErrCode::Rejected);
            }
        }
        if deadline <= now {
            return Err(ErrCode::Forbidden);
        }
        Ok(Grant {
            id: row.try_get("grant_id")?,
            root,
            revision: row.try_get("revision")?,
            generation: row.try_get("generation")?,
            mode_epoch: row.try_get("mode_epoch")?,
            mode: row.try_get("mode")?,
            writer: row.try_get("writer")?,
            policy_revision: row.try_get("policy_revision")?,
            epoch: row.try_get("authority_epoch")?,
            eligibility: row.try_get("eligibility_epoch")?,
            source_revision: row.try_get("source_revision")?,
            deadline,
            major: row.try_get("major")?,
            owner: row.try_get("owner")?,
            spent: row.try_get("spent")?,
            budget: row.try_get("budget")?,
        })
    }
    pub(super) fn check(&self, g: &Grant) -> Result<(), ErrCode> {
        if (g.generation, g.revision, g.mode_epoch)
            != (self.generation, self.revision, self.mode_epoch)
            || g.writer != g.mode
            || (matches!(self.operation.as_str(), "succeed" | "closure") && g.mode != "modern")
        {
            return Err(ErrCode::Conflict);
        }
        Ok(())
    }
    pub(super) async fn visible(&self, tx: &mut Tx<'_>, id: Uuid) -> Result<(), ErrCode> {
        let base = query_visibility::load_base(tx, id)
            .await?
            .filter(|b| b.domain_id == self.domain && b.domain_enabled)
            .ok_or(ErrCode::Missing)?;
        if !query_visibility::m5_visibility(tx, &base, self.actor, false)
            .await?
            .0
            .is_some_and(|v| v.is_full())
        {
            return Err(ErrCode::Missing);
        }
        Ok(())
    }
    pub(super) async fn bump(&self, tx: &mut Tx<'_>, g: &Grant) -> Result<i64, ErrCode> {
        sqlx::query_scalar("UPDATE m5r_roots SET revision=revision+1 WHERE domain_id=$1 AND root_id=$2 AND revision=$3 RETURNING revision")
      .bind(self.domain).bind(g.root).bind(g.revision).fetch_optional(&mut **tx).await?.ok_or(ErrCode::Conflict)
    }
    pub(super) async fn audit(
        &self,
        tx: &mut Tx<'_>,
        g: &Grant,
        code: &str,
    ) -> Result<(), ErrCode> {
        sqlx::query("INSERT INTO m5r_audits(request_id,actor,domain_id,operation,decision) VALUES($1,$2,$3,$4,$5)")
        .bind(self.request_id).bind(self.actor).bind(self.domain).bind(&self.operation).bind(code).execute(&mut **tx).await?;
        if !sqlx::query_scalar::<_, bool>("SELECT clock_timestamp()<$1")
            .bind(g.deadline)
            .fetch_one(&mut **tx)
            .await?
        {
            return Err(ErrCode::Forbidden);
        }
        Ok(())
    }
    pub(super) async fn commit(
        &self,
        mut tx: Tx<'_>,
        g: &Grant,
        code: &str,
    ) -> Result<(), ErrCode> {
        self.audit(&mut tx, g, code).await?;
        tx.commit().await.map_err(|_| ErrCode::Unknown)
    }
}
