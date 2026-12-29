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
    claim_due_followup_rounds, claim_due_followup_rounds_in, load_obligation, record_followup_ack,
    rediscover_batch, rediscover_batch_in, FollowupAckOutcome, FollowupScope,
    REDISCOVERY_BATCH_LIMIT, REDISCOVERY_SCAN_LIMIT,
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

    change_owner(&pool, &f, f.replacement_owner).await;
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

async fn change_owner(pool: &PgPool, f: &helpers::Fixture, owner: Uuid) {
    replace_owner(
        pool,
        &ReplaceOwnerCommand {
            domain_id: DomainId::from_uuid(f.domain),
            new_owner_id: PrincipalId::from_uuid(owner),
        },
        &Uuid::new_v4().to_string(),
        "owner-followup-replacement",
        &PrincipalId::from_uuid(f.agent),
    )
    .await
    .unwrap();
}

async fn sibling(pool: &PgPool, f: &helpers::Fixture) -> helpers::Fixture {
    use svc_workflow::application::workflow_instance::create::create_workflow_instance;
    use svc_workflow::domain::ids::DefinitionVersionId;
    use svc_workflow::domain::workflow_instance::commands::CreateWorkflowInstanceCommand;
    let version: Uuid = sqlx::query_scalar(
        "SELECT definition_version_id FROM workflow_instances WHERE workflow_instance_id=$1",
    )
    .bind(f.instance)
    .fetch_one(pool)
    .await
    .unwrap();
    let next = create_workflow_instance(
        pool,
        common::admitting_gate(),
        CreateWorkflowInstanceCommand {
            principal_id: PrincipalId::from_uuid(f.agent),
            idempotency_key: Uuid::new_v4().to_string(),
            command_schema_version: "v1".into(),
            execution_class: svc_workflow::domain::enums::WorkflowExecutionClass::Business,
            domain_id: DomainId::from_uuid(f.domain),
            definition_version_id: DefinitionVersionId::from_uuid(version),
            external_reference: None,
            external_url: None,
            metadata: serde_json::json!({}),
            context_payload: serde_json::json!({}),
        },
    )
    .await
    .unwrap();
    helpers::Fixture {
        instance: next.workflow_instance_id,
        visit: next.current_node_visit_id,
        ..*f
    }
}

// All these genuine assistance requests have a still-pending first wake to A.
async fn pending_prefix(pool: &PgPool, size: i64) -> helpers::Fixture {
    let f = setup(pool).await;
    request_case(pool, &f).await;
    for _ in 1..size {
        request_case(pool, &sibling(pool, &f).await).await;
    }
    let mut discovered = 0;
    while discovered < size as u64 {
        let pass = rediscover_batch(pool).await.unwrap();
        assert_eq!(pass.failed, 0);
        assert!(pass.discovered > 0);
        discovered += pass.discovered;
    }
    f
}

async fn eligible_tail(pool: &PgPool) -> Uuid {
    let tail = setup(pool).await;
    let id = insert_open_case(pool, &tail, tail.visit).await;
    assert_eq!(rediscover_batch(pool).await.unwrap().discovered, 1);
    id
}

#[sqlx::test]
async fn returning_owner_round_zero_does_not_fill_scan_limit(pool: PgPool) {
    let f = pending_prefix(&pool, REDISCOVERY_SCAN_LIMIT).await;
    let tail = eligible_tail(&pool).await;
    change_owner(&pool, &f, f.replacement_owner).await;
    change_owner(&pool, &f, f.owner).await;
    let due = worker_clock(&pool, 16).await;
    let pass = rediscover_batch(&due).await.unwrap();
    assert_eq!((pass.failed, pass.frozen, pass.progressed), (0, 0, 1));
    let batch = claim_due_followup_rounds(&due, 2).await.unwrap();
    assert_eq!(batch.claims.len(), 1);
    assert_eq!(batch.claims[0].case_id, tail);
}

async fn ack_replacement(pool: &PgPool, f: &helpers::Fixture, size: i64, round: u8) {
    assert_eq!(
        rediscover_batch(pool).await.unwrap().progressed,
        size as u64
    );
    let batch = claim_due_followup_rounds(pool, size).await.unwrap();
    assert_eq!(batch.claims.len(), size as usize);
    for claim in batch.claims {
        assert_eq!(claim.request.owner_principal_id, f.replacement_owner);
        assert_eq!(claim.round_no, round);
        assert_eq!(
            record_followup_ack(pool, claim.case_id, round, &claim.request_key)
                .await
                .unwrap(),
            FollowupAckOutcome::Recorded {
                obligation_updated: true
            }
        );
    }
}

#[sqlx::test]
async fn returning_owner_freezes_acked_old_round_once_then_yields_batch(pool: PgPool) {
    let size = REDISCOVERY_BATCH_LIMIT;
    let f = pending_prefix(&pool, size).await;
    change_owner(&pool, &f, f.replacement_owner).await;
    ack_replacement(&worker_clock(&pool, 16).await, &f, size, 1).await;
    change_owner(&pool, &f, f.owner).await;
    let tail = eligible_tail(&pool).await;
    let due = worker_clock(&pool, 32).await;
    let first = rediscover_batch(&due).await.unwrap();
    assert_eq!(
        (first.frozen, first.progressed, first.failed),
        (size as u64, 0, 0)
    );
    let second = rediscover_batch(&due).await.unwrap();
    assert_eq!((second.frozen, second.progressed, second.failed), (0, 1, 0));
    let batch = claim_due_followup_rounds(&due, 2).await.unwrap();
    assert_eq!(batch.claims.len(), 1);
    assert_eq!(batch.claims[0].case_id, tail);
}

#[sqlx::test]
async fn returning_owner_still_hands_off_at_round_three_without_new_send(pool: PgPool) {
    let f = pending_prefix(&pool, 1).await;
    change_owner(&pool, &f, f.replacement_owner).await;
    ack_replacement(&worker_clock(&pool, 16).await, &f, 1, 1).await;
    ack_replacement(&worker_clock(&pool, 32).await, &f, 1, 2).await;
    change_owner(&pool, &f, f.owner).await;
    let due = worker_clock(&pool, 48).await;
    let pass = rediscover_batch(&due).await.unwrap();
    assert_eq!((pass.frozen, pass.progressed, pass.failed), (1, 1, 0));
    let state: (String, i16, Uuid) =
        sqlx::query_as("SELECT state,round,owner_principal_id FROM workflow_owner_followups")
            .fetch_one(&due)
            .await
            .unwrap();
    assert_eq!(state, ("GOV_REQUIRED".into(), 2, f.replacement_owner));
    assert!(claim_due_followup_rounds(&due, 1)
        .await
        .unwrap()
        .claims
        .is_empty());
}

fn scope(f: &helpers::Fixture) -> FollowupScope {
    FollowupScope::Instance {
        domain_id: f.domain,
        workflow_instance_id: f.instance,
    }
}

async fn outside_snapshot(pool: &PgPool, instance: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT to_jsonb(f)::text FROM workflow_owner_followups f WHERE workflow_instance_id <> $1
         UNION ALL
         SELECT to_jsonb(r)::text FROM workflow_owner_followup_rounds r WHERE workflow_instance_id <> $1
         ORDER BY 1",
    )
    .bind(instance)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test]
async fn scoped_install_deadline_uses_original_time_and_excludes_other_instances(pool: PgPool) {
    let other = setup(&pool).await;
    let peer = setup(&pool).await;
    let selected = sibling(&pool, &peer).await;
    for f in [&other, &peer, &selected] {
        insert_open_case(&pool, f, f.visit).await;
    }
    let expired = worker_clock(&pool, 61).await;
    let mismatched = FollowupScope::Instance {
        domain_id: other.domain,
        workflow_instance_id: selected.instance,
    };
    assert_eq!(
        rediscover_batch_in(&expired, mismatched)
            .await
            .unwrap()
            .discovered,
        0
    );
    let pin = scope(&selected);
    let pass = rediscover_batch_in(&expired, pin).await.unwrap();
    assert_eq!((pass.discovered, pass.failed), (1, 0));
    let on_time: bool = sqlx::query_scalar(
        "SELECT f.state = 'GOV_REQUIRED' AND f.deadline_at = c.created_at + interval '60 minutes'
           FROM workflow_owner_followups f JOIN workflow_assistance_cases c USING (assistance_case_id)
          WHERE f.workflow_instance_id=$1",
    ).bind(selected.instance).fetch_one(&pool).await.unwrap();
    assert!(on_time);
    assert!(claim_due_followup_rounds_in(&expired, 1, mismatched)
        .await
        .unwrap()
        .claims
        .is_empty());
    let claimed = claim_due_followup_rounds_in(&expired, 1, pin)
        .await
        .unwrap();
    assert_eq!(claimed.claims.len(), 1);
    assert_eq!(
        claimed.claims[0].request.workflow_instance_id,
        selected.instance
    );
    assert_eq!(claimed.claims[0].request.reason, FollowupReason::Deadline);
    assert!(outside_snapshot(&pool, selected.instance).await.is_empty());
    assert_eq!(
        rediscover_batch_in(&expired, pin).await.unwrap().discovered,
        0
    );
    assert!(claim_due_followup_rounds_in(&expired, 1, pin)
        .await
        .unwrap()
        .claims
        .is_empty());
}

#[sqlx::test]
async fn scoped_install_skips_foreign_due_rows_and_expired_leases_before_limit(pool: PgPool) {
    let other = setup(&pool).await;
    let peer = setup(&pool).await;
    let selected = sibling(&pool, &peer).await;
    let foreign = insert_open_case(&pool, &other, other.visit).await;
    insert_open_case(&pool, &peer, peer.visit).await;
    let id = insert_open_case(&pool, &selected, selected.visit).await;
    // Pre-existing work from the unrestricted installation. Both older
    // domain and same-domain rows precede the selected one in the queue.
    assert_eq!(rediscover_batch(&pool).await.unwrap().discovered, 3);
    let due = worker_clock(&pool, 16).await;
    assert_eq!(
        rediscover_batch_in(&due, scope(&other))
            .await
            .unwrap()
            .progressed,
        1
    );
    let prior = claim_due_followup_rounds_in(&due, 1, scope(&other))
        .await
        .unwrap();
    assert_eq!(prior.claims[0].case_id, foreign);
    let later = worker_clock(&pool, 17).await;
    let pre = outside_snapshot(&pool, selected.instance).await;
    let pin = scope(&selected);
    assert_eq!(
        rediscover_batch_in(&later, pin).await.unwrap().progressed,
        1
    );
    assert_eq!(outside_snapshot(&pool, selected.instance).await, pre);
    assert_eq!(
        rediscover_batch_in(&due, scope(&peer))
            .await
            .unwrap()
            .progressed,
        1
    );
    let pre = outside_snapshot(&pool, selected.instance).await;
    assert_eq!(pre.len(), 4);
    let batch = claim_due_followup_rounds_in(&later, 1, pin).await.unwrap();
    assert_eq!(batch.claims.len(), 1);
    assert_eq!(batch.claims[0].case_id, id);
    assert_eq!(batch.claims[0].request.reason, FollowupReason::Recheck);
    assert!(claim_due_followup_rounds_in(&later, 20, pin)
        .await
        .unwrap()
        .claims
        .is_empty());
    assert_eq!(outside_snapshot(&pool, selected.instance).await, pre);
}
