//! CTR-M5B-007/009: there is always a locator. Every other binding is
//! independently varied against a real request, routing and decision draft.
use super::{common, source, Case, PgPool, Uuid};

async fn exercise(p: &PgPool, m: &common::MockJwksServer, mode: &str, unrelated: &[Uuid; 4]) {
    let c = Case::new(p, true, true, false).await;
    let (rev, digest) = c.route(p, "PERSONAL_DECISION", 1, true, false, None).await;
    let (mut verifier, permission, mut proofs) =
        source::publish(p, c.id, "acceptance", "release", mode).await;
    if mode == "other-member" {
        verifier = common::seed_domain_member(p, c.domain, true).await;
    }
    for (i, kind) in source::KINDS.iter().enumerate() {
        if mode == format!("foreign-{kind}") {
            proofs[i] = unrelated[i];
        }
        if mode == format!("revoked-{kind}") {
            let result = sqlx::query(
                "UPDATE workflow_m5_escalation_facts SET revoked=true WHERE proof_ref=$1",
            )
            .bind(proofs[i])
            .execute(p)
            .await
            .unwrap();
            assert_eq!(result.rows_affected(), 1);
        }
    }
    if mode == "revoked-permission" {
        let result = sqlx::query(
            "UPDATE workflow_m5_escalation_authorities SET revoked=true WHERE authority_ref=$1",
        )
        .bind(permission)
        .execute(p)
        .await
        .unwrap();
        assert_eq!(result.rows_affected(), 1);
    }
    source::link(
        p,
        c.id,
        "acceptance",
        "release",
        None,
        (verifier, permission, proofs),
    )
    .await;
    if mode == "verifier-aba" || mode == "owner-aba" {
        let principal = if mode == "owner-aba" {
            c.owner
        } else {
            verifier
        };
        let role = if mode == "owner-aba" {
            "DOMAIN_OWNER"
        } else {
            "DOMAIN_MEMBER"
        };
        for enabled in [false, true] {
            let result=sqlx::query(
                "UPDATE domain_role_bindings SET enabled=$3, disabled_at=CASE WHEN $3 THEN NULL ELSE clock_timestamp() END
                 WHERE domain_id=$1 AND principal_id=$2 AND role_key=$4"
            ).bind(c.domain).bind(principal).bind(enabled).bind(role).execute(p).await.unwrap();
            assert_eq!(result.rows_affected(), 1);
        }
        let ended:bool=sqlx::query_scalar(
            "SELECT g.eligibility_epoch>a.eligibility_epoch FROM workflow_m5_escalation_authorities a
             JOIN workflow_m5_epochs g USING(domain_id) WHERE a.authority_ref=$1"
        ).bind(permission).fetch_one(p).await.unwrap();
        assert!(ended);
    }
    let before = c.snapshot(p).await;
    let (rc, reply) = c
        .execute(p, m, c.owner, mode, c.payload(rev, &digest))
        .await;
    if mode == "registered" {
        assert_eq!(rc, 200, "{mode}: {reply}");
        let exact: bool = sqlx::query_scalar(
            "SELECT w.source_versions->0->>'authorityRef'=s.authority_ref::text
                AND w.source_versions->0->>'acceptanceRef'=s.acceptance_ref::text
                AND w.source_versions->0->>'attemptResultRef'=s.attempt_result_ref::text
                AND w.source_versions->0->>'nonCoverageRef'=s.non_coverage_ref::text
                AND w.source_versions->0->>'necessityRef'=s.necessity_ref::text
             FROM workflow_m5_escalation_witnesses w
             JOIN workflow_m5_escalation_sources s USING(assistance_case_id,decision_revision)
             WHERE w.assistance_case_id=$1",
        )
        .bind(c.id)
        .fetch_one(p)
        .await
        .unwrap();
        assert!(exact);
    } else {
        assert_eq!(rc, 422, "{mode}: {reply}");
        assert_eq!(
            reply["error"]["code"], "decision_routing_guard_failed",
            "{mode}: {reply}"
        );
        assert_eq!(c.snapshot(p).await, before, "{mode}");
    }
}

pub async fn run(p: &PgPool, m: &common::MockJwksServer) {
    // Genuine, independently registered facts in a different Domain and R.
    let foreign = Case::new(p, true, true, false).await;
    foreign
        .route(p, "PERSONAL_DECISION", 1, true, false, None)
        .await;
    let (_, _, unrelated) = source::publish(p, foreign.id, "acceptance", "release", "valid").await;
    for mode in [
        "ordinary-member",
        "other-member",
        "edition",
        "other-draft",
        "other-designation",
        "expired-permission",
        "revoked-permission",
        "verifier-aba",
        "owner-aba",
        "registered",
    ] {
        exercise(p, m, mode, &unrelated).await;
    }
    for kind in source::KINDS {
        for mutation in [
            "missing", "negative", "subject", "expired", "revoked", "foreign",
        ] {
            exercise(p, m, &format!("{mutation}-{kind}"), &unrelated).await;
        }
    }
    println!("M5B authority, real request and four independent source controls PASS");
}
