//! CTR-SWER-002. A 4xx denial is a published decision and requires
//! its own durable audit. The denied request never receives evidence.
use super::*;

#[tokio::test]
async fn missing_first_audit_prevents_normal_denial() {
    let x = Fixture::open().await;
    let before = x.state().await;
    lose_audit_at_commit(&x).await;
    let denied = direct_token(x.actor, "workflow.read", &x.signer.key_pair);
    for request in [
        get(&x.path(), &denied, KEY),
        get(&format!("{}&extra=1", x.path()), &x.token, KEY),
    ] {
        let error = send(x.app.clone(), request, 503).await;
        assert_eq!(error["error"]["code"], "service_unavailable");
        assert!(audits(&x).await.is_empty());
    }
    assert_eq!(before, x.state().await);
    x.close().await;
}

#[tokio::test]
async fn revocation_requires_both_committed_audits() {
    // The late refusal transaction commits successfully. A deferred trigger
    // removes one of the two records, after every in-transaction assertion.
    for (lost, survivor) in [
        ("SCHEDULER_BINDING_REQUIRED", "AUTHORIZED_EVIDENCE"),
        ("AUTHORIZED_EVIDENCE", "SCHEDULER_BINDING_REQUIRED"),
    ] {
        let x = Fixture::open().await;
        let before = x.state().await;
        sqlx::raw_sql(&format!(
            "CREATE FUNCTION lose_one() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN DELETE FROM m5r_audits WHERE actor=NEW.actor AND decision='{lost}';
             RETURN NULL; END $$;
             CREATE CONSTRAINT TRIGGER lose_one AFTER INSERT ON m5r_audits
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
             WHEN (NEW.decision='SCHEDULER_BINDING_REQUIRED') EXECUTE FUNCTION lose_one();"
        ))
        .execute(&x.pool)
        .await
        .unwrap();
        let error = revoke_during_audit(&x, 503).await;
        assert_eq!(error["error"]["code"], "service_unavailable");
        let rows = audits(&x).await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].2, survivor);
        assert_eq!(before, x.state().await);
        x.close().await;
    }
}
