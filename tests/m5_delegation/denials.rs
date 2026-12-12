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

async fn verify(s: &FixtureState, q: &Value, operation: &str, expected: &str) -> Value {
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
    body
}

async fn refused(s: &FixtureState, body: &Value, token: &str, operation: &str) {
    let reply = s
        .http
        .request_other_peer(
            "POST",
            &format!("/internal/v1/m5/denial-verifications/{operation}"),
            token,
        )
        .json(body)
        .send()
        .await
        .unwrap();
    let (status, body) = read(reply).await;
    assert_eq!(status, 403);
    assert!(body.get("verdict").is_none());
}

pub(super) async fn foreign(s: &FixtureState, foreign_instance: Uuid) {
    let before = business(s).await;
    let (q, masked) = probe(s, foreign_instance).await;
    let (_, absent) = probe(s, Uuid::new_v4()).await;
    assert_eq!(masked, absent);
    for kind in ["existence", "denial"] {
        verify(s, &q, kind, "UNKNOWN").await;
    }
    assert_eq!(business(s).await, before);
}

pub(super) async fn run(s: &FixtureState) {
    let before = business(s).await;
    let (q, masked) = probe(s, s.instance).await;
    let mut wrong = q.clone();
    wrong["correlation_id"] = json!(Uuid::new_v4());
    for token in [&s.recipient, &s.verifier] {
        wrong["correlation_id"] = json!(Uuid::new_v4());
        s.post(
            "/internal/v1/m5/denial-verifications/denial",
            token,
            &wrong,
            403,
        )
        .await;
    }
    // Correct mTLS identity alone cannot promote the reader to verifier.
    refused(s, &wrong, &s.recipient, "denial").await;
    refused(s, &wrong, &s.verifier, "denial").await;
    for field in ["domain_id", "probe_id", "instance_id"] {
        let mut swapped = q.clone();
        swapped["correlation_id"] = json!(Uuid::new_v4());
        swapped[field] = json!(Uuid::new_v4());
        refused(s, &swapped, &s.verifier, "existence").await;
    }
    // A new number on an already-answered probe is still spent. Reuse
    // against the other (not yet queried) operation must not yield MATCH.
    let answered = verify(s, &q, "existence", "MATCH").await;
    refused(s, &answered, &s.verifier, "denial").await;
    let repeated = verify(s, &q, "existence", "UNKNOWN").await;
    refused(s, &repeated, &s.verifier, "denial").await;
    verify(s, &q, "denial", "MATCH").await;
    verify(s, &q, "denial", "UNKNOWN").await;

    // Cross-endpoint reuse of a verifier's new number after a rejected
    // decision must fail before either original proof can be disclosed.
    let (mut q, _) = probe(s, s.instance).await;
    let rejected = s.check("fresh-read", s.f.coordinator);
    let reply = s
        .http
        .request_other_peer("POST", DECISIONS, &s.verifier)
        .json(&rejected)
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), 403);
    q["correlation_id"] = rejected["correlation_id"].clone();
    refused(s, &q, &s.verifier, "existence").await;
    for kind in ["existence", "denial"] {
        verify(s, &q, kind, "MATCH").await;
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
    lost_source(s).await;
    missing_existence(s).await;
    assert_eq!(business(s).await, before);
}

async fn lost_source(s: &FixtureState) {
    // No prior verification. Delete and restore the *identical* row in a
    // later transaction, or replace the original by an UPDATE.
    for replace in [false, true] {
        let (q, _) = probe(s, s.instance).await;
        let id = Uuid::parse_str(q["decision_id"].as_str().unwrap()).unwrap();
        if replace {
            let changed=sqlx::query("UPDATE workflow_security_audits a SET created_at=created_at - interval '1 hour'
                FROM workflow_m5_denials d WHERE d.decision_id=$1 AND a.audit_id=d.security_audit_id")
                .bind(id).execute(&s.pool).await.unwrap().rows_affected();
            assert_eq!(changed, 1);
        } else {
            let original: Value = sqlx::query_scalar(
                "DELETE FROM workflow_security_audits a USING workflow_m5_denials d
                 WHERE d.decision_id=$1 AND a.audit_id=d.security_audit_id RETURNING to_jsonb(a)",
            )
            .bind(id)
            .fetch_one(&s.pool)
            .await
            .unwrap();
            let restored:Value=sqlx::query_scalar("INSERT INTO workflow_security_audits AS a
                 SELECT * FROM jsonb_populate_record(NULL::workflow_security_audits,$1) RETURNING to_jsonb(a)")
                .bind(&original).fetch_one(&s.pool).await.unwrap();
            assert_eq!(original, restored);
        }
        for kind in ["denial", "existence"] {
            verify(s, &q, kind, "UNKNOWN").await;
        }
    }
}

async fn missing_existence(s: &FixtureState) {
    // In this isolated fixture alone, omit the independent witness on an
    // existing target while retaining its genuine security audit.
    let name = format!("omit_existence_{}", s.f.domain.simple());
    sqlx::raw_sql(&format!(
        "CREATE FUNCTION {name}() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN RETURN NULL; END $$;
        CREATE TRIGGER {name} BEFORE INSERT ON workflow_m5_existence FOR EACH ROW
        WHEN (NEW.domain_id='{}') EXECUTE FUNCTION {name}()",
        s.f.domain
    ))
    .execute(&s.pool)
    .await
    .unwrap();
    let (q, _) = probe(s, s.instance).await;
    sqlx::raw_sql(&format!(
        "DROP TRIGGER {name} ON workflow_m5_existence; DROP FUNCTION {name}()"
    ))
    .execute(&s.pool)
    .await
    .unwrap();
    let id = Uuid::parse_str(q["decision_id"].as_str().unwrap()).unwrap();
    let witnesses: (bool, bool) = sqlx::query_as(
        "SELECT EXISTS(SELECT FROM workflow_m5_existence WHERE decision_id=$1),
        EXISTS(SELECT FROM workflow_m5_denials WHERE decision_id=$1)",
    )
    .bind(id)
    .fetch_one(&s.pool)
    .await
    .unwrap();
    assert_eq!(witnesses, (false, true));
    // Even with coherent current Instance and historical Event IDs it is
    // forbidden to backfill evidence absent at the original decision.
    let err=sqlx::query("INSERT INTO workflow_m5_existence
        SELECT d.decision_id,d.request_id,d.domain_id,d.instance_id,d.probe_id,d.actor_principal_id,d.operation,
            b.event_id,e.event_id,i.workflow_state_version
        FROM workflow_m5_denials d JOIN workflow_instances i ON i.workflow_instance_id=d.instance_id
        JOIN workflow_events b ON b.workflow_instance_id=i.workflow_instance_id AND b.event_sequence=1
        JOIN workflow_events e ON e.workflow_instance_id=i.workflow_instance_id AND e.event_sequence=i.workflow_state_version
        WHERE d.decision_id=$1")
        .bind(id).execute(&s.pool).await.unwrap_err();
    assert!(err
        .as_database_error()
        .unwrap()
        .message()
        .contains("decision transaction"));
    for kind in ["existence", "denial"] {
        verify(s, &q, kind, "UNKNOWN").await;
    }
}
