//! Adversarial handoffs across service, principal, and responsibility changes.
use super::*;

fn url(c: &Case, q: Uuid) -> String {
    format!(
        "/internal/v1/assistance-cases/{}/decision-questions/{q}",
        c.id
    )
}

async fn answer(
    c: &Case,
    q: Uuid,
    human: Uuid,
    token: &str,
    rev: i32,
    key: Uuid,
) -> (StatusCode, Value) {
    post_answer(c, q, token, confirmed(c, q, human, rev, key)).await
}

fn confirmed(c: &Case, q: Uuid, human: Uuid, rev: i32, key: Uuid) -> Value {
    let f = &c.fixture;
    let digest = compute_answer_digest(
        f.domain,
        f.instance,
        f.visit,
        c.id,
        q,
        rev,
        human,
        "CHOOSE",
        Some("approve"),
        "yes",
    )
    .unwrap();
    let msg = format!("release-fixture-{key}");
    let proof = sign_confirmation_proof(
        &c.jwks.key_pair,
        human,
        f.domain,
        f.instance,
        f.visit,
        c.id,
        q,
        rev,
        key,
        &digest,
        &msg,
        "personal_workbench",
    );
    json!({"domainId":f.domain,"workflowInstanceId":f.instance,"nodeVisitId":f.visit,
            "sourceRevision":rev,"requestId":key,"action":"CHOOSE","optionId":"approve",
            "answerText":"yes","sourceMessageId":msg,"channel":"personal_workbench",
            "verifierAuthorityRef":proof})
}

async fn post_answer(c: &Case, q: Uuid, token: &str, body: Value) -> (StatusCode, Value) {
    send_json(
        &c.app,
        Method::POST,
        &format!("{}/answers", url(c, q)),
        token,
        None,
        Some(body),
    )
    .await
}

async fn renew(c: &Case, q: Uuid, person: Uuid, previous: i32) -> Value {
    let mut draft = json!({"prompt":"Use the updated attribution?", "recipientDesignationRef":person,
        "options":[{"optionId":"approve","label":"Credit","consequence":"Name displayed"},
                   {"optionId":"DECLINE","label":"No","consequence":"Keep private"}]});
    let data: QuestionDraft = serde_json::from_value(draft.clone()).unwrap();
    let digest = compute_question_draft_digest(&data).unwrap();
    let basis = format!("new-{previous}");
    source::attest_for(&c.pool, c.id, &basis, &digest, Some(person)).await;
    draft["expectedWorkflowStateVersion"] = json!(3);
    draft["expectedSourceRevision"] = json!(previous);
    draft["classification"] = json!("PERSONAL_DECISION");
    draft["evidenceRefs"] = json!([{"sourceType":"spec","id":basis}]);
    let (st, result) = send_json(
        &c.app,
        Method::PUT,
        &url(c, q),
        &c.owner_token,
        Some(&basis),
        Some(draft),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{result}");
    assert_eq!(result["sourceRevision"], previous + 1);
    result
}

#[tokio::test]
async fn unknown_legacy_publisher_does_not_follow_the_first_owner() {
    let c = Case::on(legacy_pool().await).await;
    let (h, t, q) = open_question(&c, true).await;
    let before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT resolution_due_at FROM workflow_decision_questions WHERE question_id=$1",
    )
    .bind(q)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    replace_owner(&c).await;
    // Materialize the v43 successor while B is Owner. That table had no publisher field.
    let mut tx = c.pool.begin().await.unwrap();
    let b:Uuid=sqlx::query_scalar("SELECT principal_id FROM domain_role_bindings WHERE domain_id=$1 AND role_key='DOMAIN_OWNER' AND enabled")
        .bind(c.fixture.domain).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(b, c.fixture.replacement_owner);
    sqlx::query(
        "UPDATE workflow_decision_question_revisions SET active=false WHERE question_id=$1",
    )
    .bind(q)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO workflow_decision_question_revisions
        (question_id,source_revision,active,prompt,options,evidence_summary,question_draft_digest,designated_human_principal_id)
        SELECT question_id,2,true,prompt,options,evidence_summary,question_draft_digest,designated_human_principal_id
        FROM workflow_decision_question_revisions WHERE question_id=$1 AND source_revision=1")
        .bind(q).execute(&mut *tx).await.unwrap();
    sqlx::query("UPDATE workflow_decision_questions SET current_revision=2 WHERE question_id=$1")
        .bind(q)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    change_owner(&c, c.owner).await;
    sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
        .await
        .unwrap()
        .run(&c.pool)
        .await
        .unwrap();
    let inbox = Inbox {
        app: &c.app,
        human: &t,
        domain: c.fixture.domain,
        case: c.id,
        question: q,
    };
    let seen = inbox.read("legacy_changed_publisher").await;
    let (submit, _) = answer(&c, q, h, &t, 2, Uuid::new_v4()).await;
    assert_eq!((seen, submit), ((None, None), StatusCode::CONFLICT));
    let now = renew(&c, q, h, 2).await;
    assert_eq!(
        inbox.read("new_attested_publisher").await,
        (Some(3), Some(3))
    );
    let after: DateTime<Utc> =
        serde_json::from_value(now["humanGateEscalation"]["resolutionDueAt"].clone()).unwrap();
    assert_eq!(after, before);
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*),count(*) FILTER (WHERE published_by_principal_id IS NULL),
        (SELECT count(*) FROM workflow_decision_answers WHERE question_id=$1)
        FROM workflow_decision_question_revisions WHERE question_id=$1",
    )
    .bind(q)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(counts, (3, 2, 0));
}

#[tokio::test]
async fn a_new_recipient_does_not_inherit_original_receipts() {
    let c = Case::new().await;
    let (h1, t1, q) = open_question(&c, false).await;
    let id = Uuid::new_v4();
    let (st, a) = answer(&c, q, h1, &t1, 1, id).await;
    assert_eq!(st, StatusCode::OK, "{a}");
    let receipt = &a["verifiedHumanAnswer"]["verificationReceiptId"];
    let original = format!("{}/answers/{id}", url(&c, q));
    let get = |token: &str, path: &str| {
        let app = c.app.clone();
        let token = token.to_owned();
        let path = path.to_owned();
        async move { send_json(&app, Method::GET, &path, &token, None, None).await }
    };
    assert_eq!(get(&t1, &original).await, (StatusCode::OK, a.clone()));
    let h2 = Uuid::new_v4();
    let t2 = sign_decision_human_token(
        &c.jwks.key_pair,
        h2,
        "workflow.decision.answer workflow.decision.read",
    );
    let (st, _) = send_json(
        &c.app,
        Method::PUT,
        &format!(
            "/internal/v1/domains/{}/decision-designations",
            c.fixture.domain
        ),
        &c.owner_token,
        None,
        Some(json!({"humanPrincipalId":h2,"active":true})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    renew(&c, q, h2, 1).await;
    assert_eq!(get(&t2, &url(&c, q)).await.0, StatusCode::OK);
    assert_eq!(get(&t1, &original).await.0, StatusCode::NOT_FOUND);
    let other = get(&t2, &original).await;
    // A change of recipient leaves the old answer in history only.
    let (st,done)=send_json(&c.app,Method::POST,&format!("{original}/resolve"),&c.owner_token,
        Some("resolve-first"),Some(json!({"expectedWorkflowStateVersion":3,
            "verificationReceiptId":receipt,"resolution":{"message":"Owner disposed of the original answer"}}))).await;
    assert_eq!(st, StatusCode::CONFLICT, "{done}");
    assert_eq!(done["error"]["code"], "decision_answer_not_current");

    // Exercise the positive control on the new revision. A real link now
    // exists on the same question, but not on the historical request.
    let second = Uuid::new_v4();
    let (st, current) = answer(&c, q, h2, &t2, 2, second).await;
    assert_eq!(st, StatusCode::OK, "{current}");
    let current_receipt = &current["verifiedHumanAnswer"]["verificationReceiptId"];
    let (st, resolved) = send_json(
        &c.app,
        Method::POST,
        &format!("{}/answers/{second}/resolve", url(&c, q)),
        &c.owner_token,
        Some("resolve-second"),
        Some(json!({
            "expectedWorkflowStateVersion":3,
            "verificationReceiptId":current_receipt,
            "resolution":{"message":"Owner used the current decision"}
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{resolved}");
    assert_eq!(&resolved["humanGateResolutionLink"]["verificationReceiptId"], current_receipt);
    let resolution = get(&t2, &format!("{original}/resolution")).await;
    assert_eq!(resolution.0, StatusCode::OK);
    assert_eq!(
        (other.0, &other.1["status"], &resolution.1["status"]),
        (
            StatusCode::ACCEPTED,
            &json!("UNKNOWN"),
            &json!("AWAITING_RESOLUTION")
        )
    );
    assert_eq!(other.1, json!({"status":"UNKNOWN","requestId":id}));
    assert!(resolution.1["humanGateResolutionLink"].is_null());
    let stored:i64=sqlx::query_scalar("SELECT count(*) FROM workflow_decision_resolution_links l JOIN workflow_decision_answers a
        USING(question_id,verification_receipt_id) WHERE a.question_id=$1 AND a.human_principal_id=$2")
        .bind(q).bind(h1).fetch_one(&c.pool).await.unwrap();
    assert_eq!(stored, 0);
}

#[tokio::test]
async fn a_case_reference_cannot_certify_an_existing_decision() {
    let c = Case::new().await;
    for (n, claim) in [
        Value::Null,
        json!({"expiresAt":"2024-01-01T00:00:00Z"}),
        json!({"revoked":true}),
        json!({"scope":Uuid::new_v4()}),
    ]
    .into_iter()
    .enumerate()
    {
        let revision = n as i32 + 1;
        let (st,row)=send_json(&c.app,Method::PUT,&c.url(),&c.owner_token,Some(&format!("prior-{n}")),
            Some(json!({"expectedWorkflowStateVersion":2,"expectedDecisionRevision":revision-1,
            "classification":"EXISTING_DECISION","evidenceRefs":[{"sourceType":"decision","id":format!("prior-{n}")}],
            "disposition":{"kind":"EXISTING_DECISION","sourceAuthorityRef":format!("case:{}",c.id),
              "responsiblePrincipalId":c.owner,"originalOperationRef":c.request,
              "releaseConditionRef":"local-job:1:recheck","claim":claim},"questionDraft":null}))).await;
        assert_eq!(st, StatusCode::OK, "{row}");
        for action in ["ACCEPTED", "WAITING"] {
            let (code, error) = c
                .record(
                    revision,
                    Uuid::new_v4(),
                    &c.owner_token,
                    action,
                    "self-asserted",
                )
                .await;
            assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
            assert_eq!(error["error"]["code"], "custody_evidence_incomplete");
        }
        assert_eq!(c.read().await["custodyState"], "PENDING_HANDOFF");
    }
    let claims: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_decision_custody_commits WHERE assistance_case_id=$1",
    )
    .bind(c.id)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(claims, 0);
}

#[tokio::test]
async fn a_replayed_answer_keeps_its_own_proof_and_requires_current_access() {
    let c = Case::new().await;
    let (h, t, q) = open_question(&c, false).await;
    let k1 = Uuid::new_v4();
    let k2 = Uuid::new_v4();
    let first = confirmed(&c, q, h, 1, k1);
    let second = confirmed(&c, q, h, 1, k2);
    let (st, a) = post_answer(&c, q, &t, first.clone()).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        post_answer(&c, q, &t, first.clone()).await,
        (StatusCode::OK, a.clone())
    );

    // Different verified source, same meaning. The second request is
    // entitled to the first receipt and must replay using its own proof.
    let (st, b) = post_answer(&c, q, &t, second.clone()).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(a["verifiedHumanAnswer"], b["verifiedHumanAnswer"]);
    assert_eq!(
        post_answer(&c, q, &t, second.clone()).await,
        (StatusCode::OK, b.clone())
    );
    let changed = confirmed(&c, q, h, 1, k2);
    assert_ne!(
        second["verifierAuthorityRef"],
        changed["verifierAuthorityRef"]
    );
    let (different, body) = post_answer(&c, q, &t, changed).await;
    let original = format!("{}/answers/{k2}", url(&c, q));
    let read = || send_json(&c.app, Method::GET, &original, &t, None, None);
    assert_eq!(read().await, (StatusCode::OK, b));
    sqlx::query("UPDATE domains SET enabled = false WHERE domain_id=$1")
        .bind(c.fixture.domain)
        .execute(&c.pool)
        .await
        .unwrap();
    let get = read().await.0;
    let disabled = post_answer(&c, q, &t, first).await.0;
    let count:(i64,i64,i64)=sqlx::query_as("SELECT count(*),count(distinct verifier_authority_jti),
        count(distinct verification_receipt_id) FROM workflow_decision_answer_requests WHERE question_id=$1")
        .bind(q).fetch_one(&c.pool).await.unwrap();
    assert_eq!(count, (2, 2, 1));
    eprintln!(
        "OBSERVE {}",
        json!({"phase":"live_replay","proof":different.as_u16(),
        "disabled_read":get.as_u16(),"disabled_replay":disabled.as_u16(),
        "requests":count.0,"proofs":count.1,"receipts":count.2})
    );
    assert_eq!(
        (different, get, disabled),
        (
            StatusCode::CONFLICT,
            StatusCode::NOT_FOUND,
            StatusCode::NOT_FOUND
        )
    );
    assert_eq!(body["error"]["code"], "decision_answer_request_conflict");
}
