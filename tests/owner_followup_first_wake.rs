//! CTR-OF-005/007. The original outbox owns delivery while it is pending.
//! Rediscovery, replacement and the hard deadline must remain independent.
#[allow(dead_code, unused_imports)]
mod common;
#[allow(dead_code)]
#[path = "25_workflow_assistance/helpers.rs"]
mod helpers;

use std::time::Duration;

use helpers::{insert_open_case, request_case, setup};
use sqlx::{postgres::PgPoolOptions, PgPool};
use svc_workflow::application::provisioning::replace_owner;
use svc_workflow::domain::ids::{DomainId, PrincipalId};
use svc_workflow::domain::provisioning::ReplaceOwnerCommand;
use svc_workflow::domain::workflow_instance::owner_followup::{FollowupReason, FollowupState};
use svc_workflow::store::postgres::owner_followup::{
    claim_due_followup_rounds, load_obligation, rediscover_batch,
};
use uuid::Uuid;

// Offset only the worker's database clock in this fresh SQLx database. The
// Case timestamps and immutable follow-up records remain untouched.
async fn worker_clock(pool: &PgPool, minutes: i32) -> PgPool {
    sqlx::raw_sql(
        "CREATE SCHEMA IF NOT EXISTS test_clock;
         CREATE OR REPLACE FUNCTION test_clock.clock_timestamp()
         RETURNS timestamptz VOLATILE LANGUAGE SQL AS $$
           SELECT pg_catalog.clock_timestamp()
                + current_setting('test_clock.offset_minutes')::int * interval '1 minute'
         $$;",
    )
    .execute(pool)
    .await
    .unwrap();
    PgPoolOptions::new()
        .max_connections(1)
        .after_connect(move |conn, _| {
            Box::pin(async move {
                sqlx::query(
                    "SELECT set_config('search_path','test_clock,pg_catalog,public',false),
                                 set_config('test_clock.offset_minutes',$1,false)",
                )
                .bind(minutes.to_string())
                .execute(conn)
                .await?;
                Ok(())
            })
        })
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap()
}

#[sqlx::test]
async fn first_wake_in_flight_does_not_block_handoff_or_spend_a_round(pool: PgPool) {
    let f = setup(&pool).await;
    let case = request_case(&pool, &f).await;
    let id = case.assistance_case_id;
    let due = worker_clock(&pool, 16).await;
    let expired = worker_clock(&pool, 61).await;
    // The initial sender holds this lock across HTTP. Its outcome is unknown.
    let mut sender = pool.begin().await.unwrap();
    sqlx::query(
        "SELECT 1 FROM workflow_outbox WHERE outbox_kind='OWNER_ASSISTANCE_WAKE'
                   AND event_key=$1 AND delivered_at IS NULL FOR UPDATE",
    )
    .bind(format!("owner-assistance:{id}"))
    .fetch_one(&mut *sender)
    .await
    .unwrap();

    for (clock, expected) in [
        (&due, FollowupState::Waiting),
        (&expired, FollowupState::GovRequired),
    ] {
        tokio::time::timeout(Duration::from_secs(3), async {
            assert_eq!(rediscover_batch(clock).await.unwrap().failed, 0);
            let batch = claim_due_followup_rounds(clock, 1).await.unwrap();
            assert_eq!(batch.failed, 0);
            assert!(batch.claims.is_empty());
            let mut tx = clock.begin().await.unwrap();
            let row = load_obligation(&mut tx, id).await.unwrap().unwrap();
            assert_eq!(row.state, expected);
            assert_eq!(row.round, 0);
            assert_eq!(
                row.deadline_at,
                case.created_at + chrono::Duration::minutes(60)
            );
        })
        .await
        .expect("rediscovery must not wait for the initial HTTP result");
    }
    sender.rollback().await.unwrap();
}

#[sqlx::test]
async fn first_wake_for_old_owner_does_not_suppress_current_owner(pool: PgPool) {
    let f = setup(&pool).await;
    let case = request_case(&pool, &f).await;
    let id = case.assistance_case_id;
    let due = worker_clock(&pool, 16).await;
    // A future retry is still pending, even when the first channel has
    // nothing due in this pass.
    sqlx::query(
        "UPDATE workflow_outbox SET attempt_count=9, next_attempt_at=now()+interval '18 minutes'
                  WHERE outbox_kind='OWNER_ASSISTANCE_WAKE' AND event_key=$1 RETURNING outbox_id",
    )
    .bind(format!("owner-assistance:{id}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rediscover_batch(&due).await.unwrap().failed, 0);
    assert!(claim_due_followup_rounds(&due, 1)
        .await
        .unwrap()
        .claims
        .is_empty());

    replace_owner(
        &pool,
        &ReplaceOwnerCommand {
            domain_id: DomainId::from_uuid(f.domain),
            new_owner_id: PrincipalId::from_uuid(f.replacement_owner),
        },
        &Uuid::new_v4().to_string(),
        "owner-followup-replacement",
        &PrincipalId::from_uuid(f.agent),
    )
    .await
    .unwrap();
    assert_eq!(rediscover_batch(&due).await.unwrap().failed, 0);
    let batch = claim_due_followup_rounds(&due, 1).await.unwrap();
    assert_eq!(batch.claims.len(), 1);
    let claim = &batch.claims[0];
    assert_eq!(claim.case_id, id);
    assert_eq!(claim.request.owner_principal_id, f.replacement_owner);
    assert_eq!(claim.request.reason, FollowupReason::OwnerChanged);
    assert_eq!(claim.round_no, 1);
}

#[sqlx::test]
async fn existing_unsent_round_cannot_bypass_first_wake_or_fill_the_batch(pool: PgPool) {
    let due = worker_clock(&pool, 16).await;
    let a = setup(&pool).await;
    let held = insert_open_case(&pool, &a, a.visit).await;
    assert_eq!(rediscover_batch(&due).await.unwrap().progressed, 1);

    // Model an upgrade with an already-allocated UNSENT round and a
    // pending first wake. The other legacy Case has no first wake at all.
    sqlx::query(
        "INSERT INTO workflow_outbox
            (outbox_id, workflow_instance_id, outbox_kind, event_key, payload)
         VALUES ($1, $2, 'OWNER_ASSISTANCE_WAKE', $3, $4)",
    )
    .bind(Uuid::new_v4())
    .bind(a.instance)
    .bind(format!("owner-assistance:{held}"))
    .bind(serde_json::json!({
        "workflowInstanceId": a.instance,
        "nodeVisitId": a.visit,
        "assistanceCaseId": held,
        "ownerPrincipalId": a.owner,
        "reason": "ASSISTANCE_REQUESTED",
    }))
    .execute(&pool)
    .await
    .unwrap();
    let b = setup(&pool).await;
    let eligible = insert_open_case(&pool, &b, b.visit).await;
    assert_eq!(rediscover_batch(&due).await.unwrap().progressed, 1);
    let batch = claim_due_followup_rounds(&due, 1).await.unwrap();
    assert_eq!(batch.claims.len(), 1);
    assert_eq!(batch.claims[0].case_id, eligible);
    assert!(claim_due_followup_rounds(&due, 1)
        .await
        .unwrap()
        .claims
        .is_empty());
}
