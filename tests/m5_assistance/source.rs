//! Isolated source authority, independent of the HTTP caller and routing DTO.
use sqlx::PgPool;
use uuid::Uuid;

pub async fn attest(
    pool: &PgPool,
    case_id: Uuid,
    source_type: &str,
    source_id: &str,
    lifetime_ms: Option<i64>,
) {
    let domain: Uuid = sqlx::query_scalar(
        "SELECT domain_id FROM workflow_m5_case_births WHERE assistance_case_id=$1",
    )
    .bind(case_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let verifier = crate::common::seed_domain_member(pool, domain, true).await;
    let result=sqlx::query(
        "INSERT INTO workflow_m5_escalation_sources
         (assistance_case_id,domain_id,workflow_instance_id,node_visit_id,decision_revision,
          source_type,source_id,source_version,authority_ref,verified_by,owner_id,workflow_state_version,
          question_draft_digest,human_principal_id,designation_epoch,need,
          acceptance_ref,attempt_result_ref,non_coverage_ref,valid_from,expires_at)
         SELECT r.assistance_case_id,r.domain_id,r.workflow_instance_id,r.node_visit_id,r.decision_revision,
            $2,$3,1,$4,$5,r.created_by_principal_id,w.workflow_state_version,r.question_draft_digest,
            d.human_principal_id,d.designation_epoch,'NEW_CHOICE',$6,$7,$8,
            clock_timestamp()-interval '1 day',clock_timestamp()+($9::bigint * interval '1 millisecond')
         FROM workflow_decision_routings r JOIN workflow_instances w USING(workflow_instance_id,domain_id)
         JOIN workflow_decision_human_designations d ON d.domain_id=r.domain_id AND d.active
            AND d.human_principal_id::text=r.question_draft->>'recipientDesignationRef'
         WHERE r.assistance_case_id=$1 ORDER BY r.decision_revision DESC LIMIT 1"
    ).bind(case_id).bind(source_type).bind(source_id).bind(Uuid::new_v4()).bind(verifier)
        .bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(lifetime_ms)
        .execute(pool).await.unwrap();
    assert_eq!(result.rows_affected(), 1);
}
