use super::*;

async fn probe(s: &FixtureState, target: Uuid) -> (Value, Value) {
    let r = s.grant(s.f.outsider, "probe", target, false).await;
    let v = s
        .grant(s.f.coordinator, "verify-denial", target, true)
        .await;
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO workflow_m5_probes(probe_id,domain_id,instance_id,reader_principal_id,
        verifier_principal_id,probe_grant_id,verifier_grant_id,approved_by,approval_id,valid_from,expires_at)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,now(),now()+interval '5 minutes')")
        .bind(id).bind(s.f.domain).bind(target).bind(s.f.outsider).bind(s.f.coordinator)
        .bind(r).bind(v).bind(s.f.owner).bind(Uuid::new_v4()).execute(&s.pool).await.unwrap();
    let supplied = Uuid::new_v4().to_string();
    let response = s
        .detail("probe-v1", id, target, &s.recipient)
        .header("x-request-id", supplied.clone())
        .send()
        .await
        .unwrap();
    let h = response.headers();
    assert!(!h.contains_key("workflow-m5-snapshot"));
    let request_id = h["workflow-m5-request-id"].to_str().unwrap();
    assert_ne!(request_id, supplied);
    let q = json!({"domain_id":s.f.domain,"instance_id":target,"probe_id":id,
        "actor_principal_id":s.f.outsider,"operation":"workflow_instance_detail",
        "request_id":request_id,"decision_id":h["workflow-m5-decision-id"].to_str().unwrap()});
    let (status, body) = read(response).await;
    assert_eq!(status, 404);
    assert_eq!(
        body["error"]["code"],
        "workflow_instance_not_found_or_not_visible"
    );
    let replay = s
        .detail("probe-v1", id, target, &s.recipient)
        .send()
        .await
        .unwrap();
    assert_eq!(replay.status(), 403);
    (q, body)
}

async fn verify(s: &FixtureState, q: &Value, operation: &str, expected: &str) {
    let mut body = q.clone();
    body["correlation_id"] = json!(Uuid::new_v4());
    let path = format!("/internal/v1/m5/denial-verifications/{operation}");
    let response = s
        .http
        .request_other_peer("POST", &path, &s.verifier)
        .json(&body)
        .send()
        .await
        .unwrap();
    let (status, result) = read(response).await;
    assert_eq!(status, 200, "{result}");
    assert_eq!(
        result,
        json!({"decision_id":body["decision_id"],"request_id":body["request_id"],
        "correlation_id":body["correlation_id"],"verdict":expected})
    );
}

pub(super) async fn run(s: &FixtureState) {
    let (q, masked) = probe(s, s.instance).await;
    let mut wrong = q.clone();
    wrong["correlation_id"] = json!(Uuid::new_v4());
    for token in [&s.recipient, &s.verifier] {
        s.post(
            "/internal/v1/m5/denial-verifications/denial",
            token,
            &wrong,
            403,
        )
        .await;
    }
    for kind in ["existence", "denial"] {
        verify(s, &q, kind, "MATCH").await;
        verify(s, &q, kind, "UNKNOWN").await;
    }
    let (absent, other) = probe(s, Uuid::new_v4()).await;
    assert_eq!(masked, other);
    for kind in ["existence", "denial"] {
        verify(s, &absent, kind, "UNKNOWN").await;
    }
    for field in ["actor_principal_id", "request_id", "decision_id"] {
        let (mut q, _) = probe(s, s.instance).await;
        q[field] = json!(Uuid::new_v4());
        verify(s, &q, "existence", "UNKNOWN").await;
        verify(s, &q, "denial", "UNKNOWN").await;
    }
    // Missing historical sources may not be repaired from an unrelated
    // current row; no command, business event or assistance side effect.
    let (incomplete, _) = probe(s, s.instance).await;
    let id = Uuid::parse_str(incomplete["decision_id"].as_str().unwrap()).unwrap();
    let rows = sqlx::query(
        "DELETE FROM workflow_security_audits a USING workflow_m5_denials d
            WHERE d.decision_id=$1 AND a.audit_id=d.security_audit_id",
    )
    .bind(id)
    .execute(&s.pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(rows, 1);
    verify(s, &incomplete, "existence", "UNKNOWN").await;
    verify(s, &incomplete, "denial", "UNKNOWN").await;
}
