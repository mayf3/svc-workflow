//! CTR-FRC-006 command facts must preserve CTR-DKC-004 continuation keys.
use super::*;
use chrono::{DateTime, Utc};
use svc_workflow::application::workflow_instance::query_service::WorkflowQueryService;

type Key = (DateTime<Utc>, Uuid);

// Use the production reader, including its scheduler gate and snapshot. Other
// tests can have due rows in this database, so walk past unrelated pages.
async fn find_due(
    pool: &PgPool,
    scheduler: Uuid,
    activation: Uuid,
    mut cursor: Option<Key>,
) -> Option<Key> {
    let reader = WorkflowQueryService::new(pool.clone());
    loop {
        let page = reader
            .list_due_dispatch_intents(scheduler, 100, cursor)
            .await
            .unwrap();
        for item in &page {
            let key = (item.next_eligible_at, item.dispatch_intent_id);
            assert!(Some(key) > cursor, "non-increasing feed key");
            if item.dispatch_intent_id == activation {
                return Some(key);
            }
            cursor = Some(key);
        }
        if page.len() < 100 {
            return None;
        }
    }
}

#[tokio::test]
async fn svc_recovery_cursor_due_rewind_never_reexposes_returned_row() {
    let (pool, r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    let id = insert(&pool, &r).await;
    let activation = r.dispatch_intent_id.unwrap();
    let scheduler = seed_agent(&pool).await;
    grant_scheduler_read(&pool, scheduler).await;
    let returned = find_due(&pool, scheduler, activation, None).await.unwrap();
    let command = Uuid::new_v4();
    for _ in 0..2 {
        assert!(
            responsibility_chain::rewind_original_eligibility(&pool, id, "caller", command)
                .await
                .unwrap()
        );
    }
    assert_eq!(rewinds(&pool, activation).await, [command]);
    assert_eq!(state(&pool, id).await.3, 1);
    assert_eq!(
        find_due(&pool, scheduler, activation, Some(returned)).await,
        None,
        "CTR-DKC-004: a trusted rewind re-exposed the same activation after its own cursor"
    );
    assert_eq!(
        find_due(&pool, scheduler, activation, None).await,
        Some(returned)
    );
    let (previous, new, recorded): (DateTime<Utc>, DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT previous_next_eligible_at, new_next_eligible_at, created_at
           FROM workflow_dispatch_eligibility_events WHERE activation_id=$1 AND command_id=$2",
    )
    .bind(activation)
    .bind(command)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((previous, new), (returned.0, returned.0));
    assert!(
        recorded > returned.0,
        "record time must remain separate from eligibility"
    );
}

#[tokio::test]
async fn svc_recovery_cursor_latest_future_fact_then_stable_due_key() {
    let (pool, r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    let id = insert(&pool, &r).await;
    let activation = r.dispatch_intent_id.unwrap();
    let scheduler = seed_agent(&pool).await;
    grant_scheduler_read(&pool, scheduler).await;
    // Test fixture only, as in 28_visit_activation_v1. No defer writer is enabled.
    let future: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO workflow_dispatch_eligibility_events
            (eligibility_event_id, activation_id, previous_next_eligible_at,
             new_next_eligible_at, cause_class, command_id)
         SELECT gen_random_uuid(), activation_id, initial_next_eligible_at,
                now() + interval '1 hour', 'SCHEDULER_DEFER', gen_random_uuid()
           FROM workflow_activations WHERE activation_id=$1
         RETURNING new_next_eligible_at",
    )
    .bind(activation)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(find_due(&pool, scheduler, activation, None).await, None);
    let first = Uuid::new_v4();
    assert!(
        responsibility_chain::rewind_original_eligibility(&pool, id, "caller", first)
            .await
            .unwrap()
    );
    let returned = find_due(&pool, scheduler, activation, None).await.unwrap();
    let (previous, recorded): (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT previous_next_eligible_at, created_at FROM workflow_dispatch_eligibility_events
         WHERE activation_id=$1 AND command_id=$2",
    )
    .bind(activation)
    .bind(first)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((previous, returned.0), (future, recorded));
    assert!(returned.0 < future);
    let second = Uuid::new_v4();
    for command in [second, first] {
        assert!(
            responsibility_chain::rewind_original_eligibility(&pool, id, "caller", command)
                .await
                .unwrap()
        );
    }
    assert_eq!(rewinds(&pool, activation).await.len(), 2);
    assert_eq!(state(&pool, id).await.3, 2);
    assert_eq!(
        find_due(&pool, scheduler, activation, None).await,
        Some(returned)
    );
    assert_eq!(
        find_due(&pool, scheduler, activation, Some(returned)).await,
        None
    );
}
