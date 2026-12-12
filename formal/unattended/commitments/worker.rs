//! Characterization of the current responsibility worker. Only the disposable
//! database's clock input (lease expiration) is accelerated between ticks.
#![allow(dead_code)]
mod common;
#[path = "fixture/mod.rs"]
mod fixture;

use chain::{EffectEvidence, RegisterOutcome, ResponsibilityRegistration};
use serde_json::json;
use sqlx::PgPool;
use svc_workflow::store::postgres::{responsibility_chain as chain, responsibility_worker};
use uuid::Uuid;

fn registration(f: &fixture::Fixture) -> ResponsibilityRegistration {
    ResponsibilityRegistration {
        workflow_instance_id: f.instance,
        node_visit_id: Some(f.visit),
        dispatch_intent_id: None,
        attempt_id: Some("local".into()),
        generation: Some(1),
        recovery_owner_role: "domain_owner".into(),
        wait_reason: "delivery_failed:delivery_rejected:SESSION_WORKSPACE_MISMATCH".into(),
        effect_evidence: EffectEvidence::EffectUnknown,
        wake_event_id: None,
        wake_condition: None,
        original_op_key: f.instance.to_string(),
        next_eligible_at: None,
    }
}
async fn read(pool: &PgPool, id: Uuid) -> (i64, String, String, i64, i64) {
    sqlx::query_as("SELECT r.claim_epoch,r.status,r.effect_evidence,
      (SELECT count(*) FROM workflow_outbox w WHERE w.outbox_kind='OWNER_ASSISTANCE_WAKE'
        AND w.event_key LIKE 'wpb-responsibility:'||r.responsibility_id::text||':%'),
      (SELECT count(*) FROM workflow_responsibility_claim_audit a WHERE a.responsibility_id=r.responsibility_id AND a.event='takeover_timeout')
      FROM workflow_responsibility_records r WHERE r.responsibility_id=$1")
      .bind(id).fetch_one(pool).await.unwrap()
}
async fn expire(pool: &PgPool, id: Uuid) {
    let n=sqlx::query("UPDATE workflow_responsibility_records SET lease_expires_at=now()-interval '1 second' WHERE responsibility_id=$1 AND status='open'")
      .bind(id).execute(pool).await.unwrap().rows_affected();
    assert_eq!(n, 1);
}
async fn create(pool: &PgPool, f: &fixture::Fixture) -> Uuid {
    let r = chain::register_failure(pool, &registration(f))
        .await
        .unwrap();
    let RegisterOutcome::Inserted(x) = r else {
        panic!("not new: {r:?}")
    };
    x.responsibility_id
}

#[tokio::test]
async fn takeover_can_run_forever_in_a_quiet_environment() {
    let pool = common::create_pool().await;
    let private:bool=sqlx::query_scalar("SELECT inet_server_addr() IS NULL AND current_setting('listen_addresses')='' AND current_setting('port')='55439' AND current_setting('is_superuser')='off' AND current_user='unattended_fixture' AND (SELECT count(*)=44 FROM _sqlx_migrations WHERE success)").fetch_one(&pool).await.unwrap();
    assert!(private);
    let ended = fixture::setup(&pool).await;
    let waiting = fixture::setup(&pool).await;
    let done = create(&pool, &ended).await;
    let open = create(&pool, &waiting).await;
    assert_eq!(fixture::transition(&pool, &ended, 1).await, 2);
    fixture::request_case(&pool, &waiting).await;

    // Starting at a terminal is guarded. A responsibility born earlier survives.
    assert!(matches!(
        chain::register_failure(&pool, &registration(&ended))
            .await
            .unwrap(),
        RegisterOutcome::TerminalNoop
    ));
    assert!(!chain::close_on_ac_satisfied(&pool, open, 0, "fixture")
        .await
        .unwrap());
    let first = responsibility_worker::tick(&pool).await;
    assert_eq!(
        (first.taken_over, first.wakes_emitted, first.rewound),
        (0, 0, 0)
    );
    for epoch in 1_i64..=6 {
        expire(&pool, done).await;
        expire(&pool, open).await;
        let step = responsibility_worker::tick(&pool).await;
        assert_eq!(
            (step.taken_over, step.wakes_emitted, step.rewound),
            (2, 1, 0)
        );
        for (id, case) in [(done, false), (open, true)] {
            let (actual, status, effect, wakes, audit) = read(&pool, id).await;
            assert_eq!((actual, audit), (epoch, epoch));
            assert_eq!(status, "open");
            assert_eq!(effect, "effect_unknown");
            assert_eq!(wakes, if case { epoch } else { 0 });
            println!(
                "WPB {}",
                json!({"epoch":actual,"activeCase":case,"open":true,"unknown":true,"wakes":wakes,"takeovers":audit})
            );
        }
    }

    // Separate authorized operation simulated only in the disposable DB.
    // A successful ledger close is not evidence that an external effect applied.
    let stale = chain::close_on_ac_satisfied(&pool, done, 5, "fixture")
        .await
        .unwrap();
    let close = chain::close_on_ac_satisfied(&pool, done, 6, "fixture")
        .await
        .unwrap();
    let again = chain::close_on_ac_satisfied(&pool, done, 6, "fixture")
        .await
        .unwrap();
    let (_, status, evidence, _, _) = read(&pool, done).await;
    assert!(!stale && close && !again);
    assert_eq!(status, "resolved");
    assert_eq!(evidence, "effect_unknown");
    println!(
        "WPB {}",
        json!({"stale":stale,"close":close,"duplicate":again,"unknown":evidence=="effect_unknown","activeCase":false})
    );
    pool.close().await;
}
