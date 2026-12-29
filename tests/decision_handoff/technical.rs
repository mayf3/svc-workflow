//! A technically classified case, a pending offer and an actual acceptance
//! are different observations. Exercise both writers over the real Axum seam.
use super::*;

async fn propose(c: &Case, previous: i32, target: Uuid, key: &str) -> (StatusCode, Value) {
    let disposition = json!({
        "kind":"TECHNICAL", "responsiblePrincipalId":target,
        "sourceAuthorityRef":format!("case:{}",c.id), "originalOperationRef":c.request,
    });
    send_json(&c.app, Method::PUT, &c.url(), &c.owner_token, Some(key),
        Some(json!({"expectedWorkflowStateVersion":2,"expectedDecisionRevision":previous,
            "classification":"TECHNICAL","evidenceRefs":[{"sourceType":"ci_log","id":"original-condition:1"}],
            "disposition":disposition,"questionDraft":null}))).await
}

async fn assert_one(c: &Case, rev: i32, expected: Uuid) {
    let row = c.read().await;
    assert_eq!(row["decisionRevision"], rev);
    assert_eq!(row["custodyState"], "ACCEPTED");
    assert_eq!(row["custodyResponsiblePrincipalId"], json!(expected));
    let facts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM workflow_decision_custody_commits
                  WHERE assistance_case_id=$1 AND state='ACCEPTED'),
                (SELECT count(*) FROM workflow_decision_routings WHERE assistance_case_id=$1),
                (SELECT count(*) FROM workflow_submissions WHERE source_node_visit_id=$2),
                (SELECT count(*) FROM workflow_decision_questions WHERE assistance_case_id=$1)",
    )
    .bind(c.id)
    .bind(c.fixture.visit)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(facts, (1, i64::from(rev), 0, 0));
}

#[tokio::test]
async fn committed_acceptance_wins_over_an_in_flight_replacement() {
    let c = Case::new().await;
    let a = c.fixture.agent;
    assert_eq!(propose(&c, 0, a, "offer").await.0, StatusCode::OK);
    let key = Uuid::new_v4();
    let accepted = c
        .record(1, key, &c.assignee_token, "ACCEPTED", "self")
        .await;
    assert_eq!(accepted.0, StatusCode::OK);
    // The version and revision have not changed since the Owner read PENDING.
    let (status, body) = propose(&c, 1, c.owner, "replacement").await;
    eprintln!("HANDOFF signing_first replacement={status}");
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "custody_conflict");
    assert_eq!(
        propose(&c, 1, a, "same-recipient-stale").await.0,
        StatusCode::CONFLICT
    );
    let (status, replay) = propose(&c, 0, a, "offer").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(replay, c.read().await);
    assert_eq!(
        c.record(1, key, &c.assignee_token, "ACCEPTED", "self")
            .await,
        accepted
    );
    assert_one(&c, 1, a).await;
}

#[tokio::test]
async fn pending_replacement_wins_then_stale_acceptance_fails() {
    let c = Case::new().await;
    assert_eq!(
        propose(&c, 0, c.fixture.agent, "initial").await.0,
        StatusCode::OK
    );
    assert_eq!(
        propose(&c, 1, c.owner, "replacement").await.0,
        StatusCode::OK
    );
    let stale = c
        .record(1, Uuid::new_v4(), &c.assignee_token, "ACCEPTED", "self")
        .await;
    assert_eq!(stale.0, StatusCode::CONFLICT);
    let own = c
        .record(2, Uuid::new_v4(), &c.owner_token, "ACCEPTED", "new")
        .await;
    assert_eq!(own.0, StatusCode::OK);
    assert_one(&c, 2, c.owner).await;
}

#[tokio::test]
async fn simultaneous_technical_handoff_has_one_winner() {
    let c = Case::new().await;
    let a = c.fixture.agent;
    assert_eq!(propose(&c, 0, a, "initial").await.0, StatusCode::OK);
    let (sign, replace) = tokio::join!(
        c.record(1, Uuid::new_v4(), &c.assignee_token, "ACCEPTED", "self"),
        propose(&c, 1, c.owner, "replacement")
    );
    eprintln!("HANDOFF simultaneous sign={} replace={}", sign.0, replace.0);
    match (sign.0, replace.0) {
        (StatusCode::OK, StatusCode::CONFLICT) => assert_one(&c, 1, a).await,
        (StatusCode::CONFLICT, StatusCode::OK) => {
            let signed = c
                .record(2, Uuid::new_v4(), &c.owner_token, "ACCEPTED", "new")
                .await;
            assert_eq!(signed.0, StatusCode::OK);
            assert_one(&c, 2, c.owner).await;
        }
        pair => panic!("handoff lost serialization {pair:?}"),
    }
}

#[tokio::test]
async fn revoked_and_restored_owner_does_not_revive_a_stale_technical_offer() {
    let c = Case::new().await;
    assert_eq!(
        propose(&c, 0, c.owner, "before-change").await.0,
        StatusCode::OK
    );
    replace_owner(&c).await;
    let key = Uuid::new_v4();
    assert!(!c
        .record(1, key, &c.owner_token, "ACCEPTED", "self")
        .await
        .0
        .is_success());
    change_owner(&c, c.owner).await;
    let (status, error) = c.record(1, key, &c.owner_token, "ACCEPTED", "self").await;
    eprintln!("HANDOFF owner_aba signing={status}");
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"]["code"], "custody_conflict");
    assert_eq!(
        propose(&c, 1, c.fixture.agent, "before-change-stale")
            .await
            .0,
        StatusCode::CONFLICT
    );
    let row = c.read().await;
    assert_eq!(row["decisionRevision"], 1);
    assert_eq!(row["custodyState"], "PENDING_HANDOFF");
    assert!(row["custodyReceiptRef"].is_null());
    accept_renewal(&c).await;
}

async fn accept_renewal(c: &Case) {
    let key = Uuid::new_v4();
    assert_eq!(propose(c, 1, c.owner, "fresh-self").await.0, StatusCode::OK);
    let row = c.read().await;
    assert_eq!(row["custodyState"], "PENDING_HANDOFF");
    assert!(row["custodyReceiptRef"].is_null());
    assert_eq!(
        c.record(1, key, &c.owner_token, "ACCEPTED", "prior")
            .await
            .0,
        StatusCode::CONFLICT
    );
    let after = c
        .record(2, Uuid::new_v4(), &c.owner_token, "ACCEPTED", "fresh")
        .await;
    assert_eq!(after.0, StatusCode::OK);
    assert_one(c, 2, c.owner).await;
}

#[tokio::test]
async fn upgrade_49_preserves_pending_without_backfill_or_silent_acceptance() {
    let pool = pool_through(49).await;
    let c = Case::on(pool.clone()).await;
    assert_eq!(
        propose(&c, 0, c.owner, "before-upgrade").await.0,
        StatusCode::OK
    );
    let migrator = sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
        .await
        .unwrap();
    migrator.run(&pool).await.unwrap();
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT technical_offer_epoch IS NULL FROM workflow_decision_routings WHERE assistance_case_id=$1 AND decision_revision=1")
        .bind(c.id).fetch_one(&pool).await.unwrap());
    assert_eq!(
        c.record(1, Uuid::new_v4(), &c.owner_token, "ACCEPTED", "legacy")
            .await
            .0,
        StatusCode::CONFLICT
    );
    accept_renewal(&c).await;
}

#[tokio::test]
async fn new_owner_can_offer_without_inheriting_an_old_acceptance() {
    let mut c = Case::new().await;
    assert_eq!(propose(&c, 0, c.owner, "old-owner").await.0, StatusCode::OK);
    replace_owner(&c).await;
    assert!(!propose(&c, 1, c.owner, "old-owner-late")
        .await
        .0
        .is_success());
    c.owner = c.fixture.replacement_owner;
    c.owner_token = common::v1_token(
        c.owner,
        "workflow.execute workflow.read",
        "next-owner-client",
        300,
        &c.jwks.key_pair,
    );
    accept_renewal(&c).await;
}
