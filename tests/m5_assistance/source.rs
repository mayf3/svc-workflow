//! Isolated source authority, independent of the HTTP caller and routing DTO.
//! Only the test provisioning side can register scoped approvals and source
//! observations. The route, permission, observations and locator are distinct.
use sqlx::PgPool;
use uuid::Uuid;

pub const KINDS: [&str; 4] = ["ACCEPTANCE", "ATTEMPT_RESULT", "NON_COVERAGE", "NECESSITY"];

pub async fn attest(
    pool: &PgPool,
    case_id: Uuid,
    source_type: &str,
    source_id: &str,
    lifetime_ms: Option<i64>,
) {
    let published = publish(pool, case_id, source_type, source_id, "valid").await;
    link(
        pool,
        case_id,
        source_type,
        source_id,
        lifetime_ms,
        published,
    )
    .await;
}

// Register one exact permission and four independently observed facts. The
// fixture can publish negative observations or unrelated subjects as well.
pub async fn publish(
    pool: &PgPool,
    case_id: Uuid,
    source_type: &str,
    source_id: &str,
    mode: &str,
) -> (Uuid, Uuid, [Uuid; 4]) {
    publish_bound(pool, case_id, source_type, source_id, mode, None, None).await
}

// Provision the evidence independently of the request to change the question.
#[allow(dead_code)]
pub async fn attest_revision(pool: &PgPool, case_id: Uuid, source_id: &str, digest: &str) {
    attest_for(pool, case_id, source_id, digest, None).await;
}

#[allow(dead_code)]
pub async fn attest_for(pool: &PgPool, case_id: Uuid, source_id: &str, digest: &str, human: Option<Uuid>) {
    let facts = publish_bound(pool, case_id, "spec", source_id, "valid", Some(digest), human).await;
    link_bound(pool, case_id, ("spec", source_id), None, facts, Some(digest), human).await;
}

async fn publish_bound(
    pool: &PgPool, case_id: Uuid, source_type: &str, source_id: &str, mode: &str,
    revision_digest: Option<&str>, revision_human: Option<Uuid>,
) -> (Uuid, Uuid, [Uuid; 4]) {
    let domain: Uuid = sqlx::query_scalar(
        "SELECT domain_id FROM workflow_m5_case_births WHERE assistance_case_id=$1",
    )
    .bind(case_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let verifier = crate::common::seed_domain_member(pool, domain, true).await;
    if mode == "ordinary-member" {
        return (
            verifier,
            Uuid::new_v4(),
            std::array::from_fn(|_| Uuid::new_v4()),
        );
    }
    let permission:Uuid=sqlx::query_scalar(
        "INSERT INTO workflow_m5_escalation_authorities
         (authority_ref,assistance_case_id,domain_id,workflow_instance_id,node_visit_id,decision_revision,
          source_type,source_id,source_version,verifier_id,owner_id,eligibility_epoch,
          request_event_id,context_revision_id,workflow_state_version,
          question_draft_digest,human_principal_id,designation_epoch,valid_from,expires_at)
         SELECT $2,r.assistance_case_id,r.domain_id,r.workflow_instance_id,r.node_visit_id,r.decision_revision,
                $3,$4,CASE WHEN $6='edition' THEN 2 ELSE 1 END,$5,r.created_by_principal_id,g.eligibility_epoch,
                e.event_id,w.current_context_revision_id,w.workflow_state_version,
                CASE WHEN $6='other-draft' THEN repeat('1',64) ELSE COALESCE($7,r.question_draft_digest) END,
                d.human_principal_id,d.designation_epoch+CASE WHEN $6='other-designation' THEN 1 ELSE 0 END,
                clock_timestamp()-interval '1 minute',
                clock_timestamp()+CASE WHEN $6='expired-permission' THEN interval '-1 second' ELSE interval '1 hour' END
         FROM workflow_decision_routings r JOIN workflow_instances w USING(workflow_instance_id,domain_id)
         JOIN workflow_m5_epochs g USING(domain_id)
         JOIN workflow_assistance_cases c ON c.assistance_case_id=r.assistance_case_id
         JOIN workflow_events e ON e.command_id=c.request_command_id AND e.event_type='ASSISTANCE_REQUESTED'
           AND e.workflow_instance_id=r.workflow_instance_id AND e.source_node_visit_id=r.node_visit_id
         JOIN workflow_decision_human_designations d ON d.domain_id=r.domain_id AND d.active
            AND d.human_principal_id=COALESCE($8::uuid,(r.question_draft->>'recipientDesignationRef')::uuid)
         WHERE r.assistance_case_id=$1 ORDER BY r.decision_revision DESC LIMIT 1
         RETURNING authority_ref"
    ).bind(case_id).bind(Uuid::new_v4()).bind(source_type).bind(source_id).bind(verifier).bind(mode).bind(revision_digest).bind(revision_human)
        .fetch_one(pool).await.unwrap();
    let mut proofs = [Uuid::nil(); 4];
    let observations = [
        ("VERIFY_ORIGINAL_GOAL", "GOAL_CONFIRMED", "UNKNOWN"),
        (
            "EVALUATE_OPTIONS",
            "NO_DELEGABLE_OPTION",
            "AUTOMATIC_RESULT",
        ),
        (
            "CHECK_PRIOR_DECISIONS",
            "NO_APPLICABLE_DECISION",
            "ALREADY_COVERED",
        ),
        ("CHECK_HUMAN_REQUIREMENT", "NEW_CHOICE", "PERSONAL_FACT"),
    ];
    for (i, kind) in KINDS.iter().copied().enumerate() {
        if mode == format!("missing-{kind}") {
            proofs[i] = Uuid::new_v4();
            continue;
        }
        let (operation, ok, negative) = observations[i];
        proofs[i]=sqlx::query_scalar(
            "INSERT INTO workflow_m5_escalation_facts
              (proof_ref,authority_ref,domain_id,kind,subject_digest,operation,outcome,valid_from,expires_at)
             SELECT $1,a.authority_ref,a.domain_id,$3,
                 CASE WHEN $6 THEN repeat('0',64)
                      WHEN $3='ACCEPTANCE' THEN c.request_payload_digest
                      WHEN $3='NON_COVERAGE' THEN ctx.payload_digest
                      ELSE a.question_draft_digest END,
                 $4,$5,clock_timestamp()-interval '1 minute',
                 clock_timestamp()+CASE WHEN $7 THEN interval '-1 second' ELSE interval '5 minutes' END
             FROM workflow_m5_escalation_authorities a
             JOIN workflow_assistance_cases c ON c.assistance_case_id=a.assistance_case_id
             JOIN workflow_context_revisions ctx ON ctx.context_revision_id=a.context_revision_id
             WHERE a.authority_ref=$2 RETURNING proof_ref"
        ).bind(Uuid::new_v4()).bind(permission).bind(kind).bind(operation)
            .bind(if mode==format!("negative-{kind}") {negative} else {ok})
            .bind(mode==format!("subject-{kind}")).bind(mode==format!("expired-{kind}"))
            .fetch_one(pool).await.unwrap();
    }
    (verifier, permission, proofs)
}

pub async fn link(
    pool: &PgPool,
    case_id: Uuid,
    source_type: &str,
    source_id: &str,
    lifetime_ms: Option<i64>,
    (verifier, permission, proofs): (Uuid, Uuid, [Uuid; 4]),
) {
    link_bound(pool, case_id, (source_type, source_id), lifetime_ms, (verifier, permission, proofs), None, None).await;
}

async fn link_bound(
    pool: &PgPool, case_id: Uuid, (source_type, source_id): (&str, &str), lifetime_ms: Option<i64>,
    (verifier, permission, proofs): (Uuid, Uuid, [Uuid; 4]), revision_digest: Option<&str>, revision_human: Option<Uuid>,
) {
    let result=sqlx::query(
        "INSERT INTO workflow_m5_escalation_sources
         (assistance_case_id,domain_id,workflow_instance_id,node_visit_id,decision_revision,
          source_type,source_id,source_version,authority_ref,verified_by,owner_id,workflow_state_version,
          question_draft_digest,human_principal_id,designation_epoch,need,
          acceptance_ref,attempt_result_ref,non_coverage_ref,necessity_ref,valid_from,expires_at)
         SELECT r.assistance_case_id,r.domain_id,r.workflow_instance_id,r.node_visit_id,r.decision_revision,
            $2,$3,1,$4,$5,r.created_by_principal_id,w.workflow_state_version,COALESCE($11,r.question_draft_digest),
            d.human_principal_id,d.designation_epoch,'NEW_CHOICE',$6,$7,$8,$9,
            clock_timestamp()-interval '1 day',clock_timestamp()+($10::bigint * interval '1 millisecond')
         FROM workflow_decision_routings r JOIN workflow_instances w USING(workflow_instance_id,domain_id)
         JOIN workflow_decision_human_designations d ON d.domain_id=r.domain_id AND d.active
            AND d.human_principal_id=COALESCE($12::uuid,(r.question_draft->>'recipientDesignationRef')::uuid)
         WHERE r.assistance_case_id=$1 ORDER BY r.decision_revision DESC LIMIT 1"
    ).bind(case_id).bind(source_type).bind(source_id).bind(permission).bind(verifier)
        .bind(proofs[0]).bind(proofs[1]).bind(proofs[2]).bind(proofs[3]).bind(lifetime_ms).bind(revision_digest).bind(revision_human)
        .execute(pool).await.unwrap();
    assert_eq!(result.rows_affected(), 1);
}
