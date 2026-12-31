//! Direct calls to the production store, worker and router, with all migrations.
use super::*;
use responsibility_chain::{register_failure, RegisterOutcome};
use svc_workflow::forum_sync::{self, ForumClient, OutboxReconcilerConfig};
use svc_workflow::store::postgres::responsibility_worker;

async fn fixture(e: EffectEvidence) -> (PgPool, ResponsibilityRegistration) {
    let (pool, instance) = chain_fixture().await;
    let (visit, activation) = sqlx::query_as(
        "SELECT node_visit_id, activation_id FROM workflow_activations
         WHERE workflow_instance_id=$1 AND activation_kind='DISPATCH_INTENT'",
    )
    .bind(instance)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut r = registration(instance, visit, e);
    r.dispatch_intent_id = Some(activation);
    (pool, r)
}
async fn insert(pool: &PgPool, r: &ResponsibilityRegistration) -> Uuid {
    let RegisterOutcome::Inserted(rec) = register_failure(pool, r).await.unwrap() else {
        panic!("new row expected")
    };
    rec.responsibility_id
}
async fn expire(pool: &PgPool, id: Uuid) {
    sqlx::query("UPDATE workflow_responsibility_records SET lease_expires_at=now()-interval '1 second' WHERE responsibility_id=$1")
        .bind(id).execute(pool).await.unwrap();
}
async fn state(pool: &PgPool, id: Uuid) -> (String, i64, Option<String>, i64) {
    sqlx::query_as("SELECT status,claim_epoch,claimed_by,
        (SELECT count(*) FROM workflow_responsibility_claim_audit a WHERE a.responsibility_id=r.responsibility_id)
        FROM workflow_responsibility_records r WHERE responsibility_id=$1")
        .bind(id).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn svc_recovery_concurrent_registration_serializes_null_and_present_visit() {
    let (pool, mut reg) = fixture(EffectEvidence::EffectUnknown).await;
    for visit in [None, reg.node_visit_id] {
        reg.node_visit_id = visit;
        let mut fence = pool.begin().await.unwrap();
        sqlx::query("LOCK TABLE workflow_responsibility_records IN SHARE MODE")
            .execute(&mut *fence)
            .await
            .unwrap();
        let contender = || {
            let (p, r) = (pool.clone(), reg.clone());
            tokio::spawn(async move { register_failure(&p, &r).await.unwrap() })
        };
        let (a, b) = (contender(), contender());
        tokio::time::timeout(std::time::Duration::from_secs(5),async {
            loop {
                let waiting:i64=sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity
                    WHERE datname=current_database() AND usename=current_user AND wait_event_type='Lock'
                    AND (query LIKE '%workflow_responsibility_records%' OR query LIKE '%workflow_instances%')")
                    .fetch_one(&pool).await.unwrap();
                if waiting>=2 { break; }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }).await.expect("both contenders must have reached the database");
        fence.commit().await.unwrap();
        match (a.await.unwrap(), b.await.unwrap()) {
            (RegisterOutcome::Inserted(x), RegisterOutcome::Existing(y))
            | (RegisterOutcome::Existing(x), RegisterOutcome::Inserted(y)) => {
                assert_eq!(x.responsibility_id, y.responsibility_id)
            }
            _ => panic!("two same-key registrations must produce one insert and one replay"),
        }
    }
}

#[tokio::test]
async fn svc_recovery_missing_condition_rejects_whitespace() {
    let (pool, mut r) = fixture(EffectEvidence::MissingPreconditionOrAuth).await;
    r.wake_condition = Some(" \n\t".into());
    assert!(register_failure(&pool, &r).await.is_err());
}

#[tokio::test]
async fn svc_recovery_unroutable_never_claims_or_resolves() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let id = insert(&pool, &r).await;
    for _ in 0..6 {
        expire(&pool, id).await;
        responsibility_worker::tick(&pool).await;
    }
    let replay = register_failure(&pool, &r).await.unwrap();
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
    assert!(matches!(replay,RegisterOutcome::Existing(rec) if rec.responsibility_id==id));
}

#[tokio::test]
async fn svc_recovery_stale_visit_never_fakes_ac() {
    let (pool, mut r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    r.node_visit_id = Some(Uuid::new_v4());
    let id = insert(&pool, &r).await;
    expire(&pool, id).await;
    responsibility_worker::tick(&pool).await;
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
}

// Inject a constraint failure scoped to just this record. Remove it before asserting.
async fn reject_audit(pool: &PgPool, id: Uuid, event: &str) -> String {
    let key = format!("test_audit_{}", id.simple());
    sqlx::query(&format!(
        "ALTER TABLE workflow_responsibility_claim_audit ADD CONSTRAINT {key}
        CHECK (responsibility_id <> '{id}' OR event <> '{event}') NOT VALID"
    ))
    .execute(pool)
    .await
    .unwrap();
    key
}
async fn allow_audit(pool: &PgPool, key: &str) {
    sqlx::query(&format!(
        "ALTER TABLE workflow_responsibility_claim_audit DROP CONSTRAINT {key}"
    ))
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn svc_recovery_claim_audit_failure_rolls_back() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let id = insert(&pool, &r).await;
    expire(&pool, id).await;
    let key = reject_audit(&pool, id, "claim").await;
    let failed = responsibility_chain::claim(&pool, id, 0, "a", 30).await;
    allow_audit(&pool, &key).await;
    assert!(
        matches!(failed,Err(sqlx::Error::Database(ref e)) if e.constraint()==Some(key.as_str()))
    );
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
}
#[tokio::test]
async fn svc_recovery_timeout_audit_failure_rolls_back() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let id = insert(&pool, &r).await;
    expire(&pool, id).await;
    let key = reject_audit(&pool, id, "takeover_timeout").await;
    let failed = responsibility_chain::take_over_timeout(&pool, id, "b", 30).await;
    allow_audit(&pool, &key).await;
    assert!(
        matches!(failed,Err(sqlx::Error::Database(ref e)) if e.constraint()==Some(key.as_str()))
    );
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
}
#[tokio::test]
async fn svc_recovery_wrong_actor_and_stale_epoch_have_durable_denials() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let id = insert(&pool, &r).await;
    expire(&pool, id).await;
    assert_eq!(
        responsibility_chain::take_over_timeout(&pool, id, "current", 30)
            .await
            .unwrap(),
        Some(1)
    );
    for e in [0, 1] {
        assert_eq!(
            responsibility_chain::acknowledge(&pool, id, e, "other")
                .await
                .unwrap(),
            AckOutcome::LateRejected {
                ack_epoch: e,
                current_epoch: 1
            }
        );
    }
    assert_eq!(
        state(&pool, id).await,
        ("open".into(), 1, Some("current".into()), 3)
    );
    let details: Vec<String> = sqlx::query_scalar(
        "SELECT detail FROM workflow_responsibility_claim_audit
        WHERE responsibility_id=$1 AND event='late_ack_rejected' ORDER BY audit_id",
    )
    .bind(id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        details,
        ["stale epoch or non-open status", "claimed_by != actor"]
    );
}

async fn rewinds(pool: &PgPool, activation: Uuid) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT command_id FROM workflow_dispatch_eligibility_events
        WHERE activation_id=$1 AND cause_class='WPB_B2_ELIGIBILITY_REWIND'",
    )
    .bind(activation)
    .fetch_all(pool)
    .await
    .unwrap()
}
#[tokio::test]
async fn svc_recovery_same_command_one_rewind() {
    let (pool, r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    let id = insert(&pool, &r).await;
    let command = Uuid::new_v4();
    let call = || responsibility_chain::rewind_original_eligibility(&pool, id, "caller", command);
    let (a, b) = tokio::join!(call(), call());
    assert!(a.unwrap() && b.unwrap());
    assert_eq!(
        rewinds(&pool, r.dispatch_intent_id.unwrap()).await,
        vec![command]
    );
    assert_eq!(state(&pool, id).await.3, 1);
}

#[tokio::test]
async fn svc_recovery_wrong_intent_never_rewinds_or_closes() {
    let (pool, mut r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    let activation = r.dispatch_intent_id.replace(Uuid::new_v4()).unwrap();
    let id = insert(&pool, &r).await;
    assert!(!responsibility_chain::rewind_original_eligibility(
        &pool,
        id,
        "caller",
        Uuid::new_v4()
    )
    .await
    .unwrap());
    sqlx::query("INSERT INTO workflow_activation_closures (activation_id,closed_at,closure_reason,command_id)
        VALUES ($1,now(),'TRANSITIONED',gen_random_uuid())").bind(activation).execute(&pool).await.unwrap();
    assert!(
        !responsibility_chain::close_on_ac_satisfied(&pool, id, 0, "caller")
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn svc_recovery_worker_rewind_atomic_once_across_ticks() {
    let (pool, r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    let activation = r.dispatch_intent_id.unwrap();
    let id = insert(&pool, &r).await;
    expire(&pool, id).await;
    let key = reject_audit(&pool, id, "eligibility_rewind").await;
    responsibility_worker::tick(&pool).await;
    allow_audit(&pool, &key).await;
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
    assert_eq!(custody::budget(&pool, r.workflow_instance_id).await, 2);
    assert!(rewinds(&pool, activation).await.is_empty());
    for _ in 0..3 {
        expire(&pool, id).await;
        responsibility_worker::tick(&pool).await;
    }
    assert_eq!(rewinds(&pool, activation).await.len(), 1);
    assert_eq!(state(&pool, id).await.1, 1);
    assert_eq!(state(&pool, id).await.3, 2);
}
async fn owner_case(pool: &PgPool, r: &ResponsibilityRegistration) -> Uuid {
    let mut tx = pool.begin().await.unwrap();
    let cmd = Uuid::new_v4();
    sqlx::query("INSERT INTO workflow_command_receipts
       (command_id,principal_id,idempotency_key,command_type,request_hash,receipt_status,
        response_status,response_body,completed_at)
       SELECT $2,created_by_principal_id,$2::uuid::text,'REQUEST_WORKFLOW_ASSISTANCE',
              repeat('1',64),'COMPLETED',200,'{}',now() FROM workflow_instances WHERE workflow_instance_id=$1")
        .bind(r.workflow_instance_id).bind(cmd).execute(&mut *tx).await.unwrap();
    let case_id=sqlx::query_scalar("INSERT INTO workflow_assistance_cases
       (assistance_case_id,workflow_instance_id,node_visit_id,status,requested_by_principal_id,
        request_payload,request_payload_digest,request_command_id)
       SELECT gen_random_uuid(),workflow_instance_id,current_node_visit_id,'OWNER_PENDING',created_by_principal_id,'{}',
               '44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a',$2 FROM workflow_instances
       WHERE workflow_instance_id=$1 RETURNING assistance_case_id")
       .bind(r.workflow_instance_id).bind(cmd).fetch_one(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    case_id
}

async fn nonbusiness(pool: &PgPool, instance: Uuid) {
    sqlx::query(
        "UPDATE workflow_instances SET execution_class='NON_BUSINESS_TEST'
        WHERE workflow_instance_id=$1",
    )
    .bind(instance)
    .execute(pool)
    .await
    .unwrap();
}
async fn wake_keys(pool: &PgPool, instance: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT event_key FROM workflow_outbox WHERE outbox_kind='OWNER_ASSISTANCE_WAKE'
        AND workflow_instance_id=$1 ORDER BY event_key",
    )
    .bind(instance)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn svc_recovery_nonbusiness_never_queues_wake() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    nonbusiness(&pool, r.workflow_instance_id).await;
    owner_case(&pool, &r).await;
    let id = insert(&pool, &r).await;
    expire(&pool, id).await;
    responsibility_worker::tick(&pool).await;
    assert!(wake_keys(&pool, r.workflow_instance_id).await.is_empty());
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
}

#[tokio::test]
async fn svc_recovery_original_case_key_across_ticks_and_registrations() {
    let (pool, mut r) = fixture(EffectEvidence::EffectUnknown).await;
    let id = insert(&pool, &r).await;
    expire(&pool, id).await;
    responsibility_worker::tick(&pool).await; // no target yet
    let case_id = owner_case(&pool, &r).await;
    for _ in 0..3 {
        expire(&pool, id).await;
        tokio::join!(
            responsibility_worker::tick(&pool),
            responsibility_worker::tick(&pool)
        );
    }
    r.original_op_key.push_str("-adjacent");
    let neighbor = insert(&pool, &r).await;
    expire(&pool, neighbor).await;
    responsibility_worker::tick(&pool).await;
    assert_eq!(
        wake_keys(&pool, r.workflow_instance_id).await,
        vec![format!("owner-assistance:{case_id}")]
    );
    assert_eq!(state(&pool, id).await.1, 1);
    assert_eq!(state(&pool, neighbor).await.1, 0);
    assert!(rewinds(&pool, r.dispatch_intent_id.unwrap())
        .await
        .is_empty());
}

async fn drive_owner_failure(
    pool: &PgPool,
    instance: Uuid,
    case_id: Uuid,
) -> (i32, bool, bool, bool) {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO workflow_outbox (outbox_id, workflow_instance_id, outbox_kind, event_key, payload,attempt_count)
        VALUES ($1,$2,'OWNER_ASSISTANCE_WAKE',$3,$4,29)")
        .bind(id).bind(instance).bind(format!("owner-assistance:{case_id}"))
        .bind(json!({"workflowInstanceId":instance, "assistanceCaseId":case_id})).execute(pool).await.unwrap();
    let client = ForumClient::new(OutboxReconcilerConfig {
        forum: None,
        kick: None,
        owner_assistance_wake: Err("synthetic missing configuration"),
        hr_escalation_wake: Ok(None),
        poll_interval_ms: 5000,
    });
    forum_sync::run_once(pool, &client).await;
    sqlx::query_as(
        "SELECT attempt_count,delivered_at IS NULL,dead_lettered_at IS NULL,next_attempt_at>now()
        FROM workflow_outbox WHERE outbox_id=$1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn svc_recovery_business_owner_failure_thirty_remains_pending() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let case_id = owner_case(&pool, &r).await;
    assert_eq!(
        drive_owner_failure(&pool, r.workflow_instance_id, case_id).await,
        (30, true, true, true)
    );
}

#[tokio::test]
async fn svc_recovery_nonbusiness_historical_row_is_dormant() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    nonbusiness(&pool, r.workflow_instance_id).await;
    let case_id = owner_case(&pool, &r).await;
    assert_eq!(
        drive_owner_failure(&pool, r.workflow_instance_id, case_id).await,
        (29, true, true, false)
    );
}

#[tokio::test]
async fn svc_recovery_router_all_six_canary_writes_blocked() {
    let pool = common::create_pool().await;
    let app = app_with_writes(pool, "http://127.0.0.1:9/unused", vec![], false);
    for operation in ["", "claim", "ack", "takeover", "rewind", "close-ac"] {
        let mut path = "/internal/v1/responsibilities".to_owned();
        if !operation.is_empty() {
            path.push_str(&format!("/{}/{operation}", Uuid::new_v4()));
        }
        let (status, body) = do_post(
            app.clone(),
            &path,
            "invalid",
            json!({}),
            "svc-recovery-gate",
        )
        .await;
        assert_eq!(status, 403, "{operation} {body}");
        assert!(body.to_string().contains("canary_read_only"));
    }
}

#[tokio::test]
async fn svc_recovery_router_deterministic_rewind_and_invalid_commands() {
    let (pool, r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    let id = insert(&pool, &r).await;
    let scheduler = seed_agent(&pool).await;
    grant_scheduler_read(&pool, scheduler).await;
    let mock = common::MockJwksServer::start().await;
    let app = build_app(pool.clone(), &mock.url, vec![]);
    let token = direct_token(scheduler, "workflow.execute", &mock.key_pair);
    let path = format!("/internal/v1/responsibilities/{id}/rewind");
    for bad in [json!(null), json!(42), json!("not-a-uuid")] {
        let (status, body) =
            do_post(app.clone(), &path, &token, json!({"command_id":bad}), "bad").await;
        assert_eq!(status, 422, "{body}");
        assert!(body.to_string().contains("invalid_command_id"));
    }
    for _ in 0..2 {
        let (status, body) = do_post(app.clone(), &path, &token, json!({}), "ok").await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["rewound"], true);
    }
    let ids = rewinds(&pool, r.dispatch_intent_id.unwrap()).await;
    assert_eq!(ids.len(), 1);
    assert_eq!(ids[0].get_version_num(), 5);
}

// Inactive is authoritative even if there is no usable visit projection.
#[tokio::test]
async fn svc_recovery_cancelled_without_current_visit_is_noop() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    sqlx::query(
        "UPDATE workflow_instances SET cancelled=true,current_node_visit_id=NULL
                 WHERE workflow_instance_id=$1",
    )
    .bind(r.workflow_instance_id)
    .execute(&pool)
    .await
    .unwrap();
    assert!(matches!(
        register_failure(&pool, &r).await.unwrap(),
        RegisterOutcome::TerminalNoop
    ));
}

#[tokio::test]
async fn svc_recovery_lease_is_not_stealable_before_expiry() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let id = insert(&pool, &r).await;
    assert_eq!(
        responsibility_chain::take_over_timeout(&pool, id, "premature", 60)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        responsibility_chain::claim(&pool, id, 0, "one", 60)
            .await
            .unwrap(),
        ClaimOutcome::Won { claim_epoch: 1 }
    );
    let duration: i32 = sqlx::query_scalar(
        "SELECT extract(epoch from lease_expires_at-updated_at)::int
        FROM workflow_responsibility_records WHERE responsibility_id=$1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(duration, 60);
    assert_eq!(
        responsibility_chain::claim(&pool, id, 1, "two", 60)
            .await
            .unwrap(),
        ClaimOutcome::Lost { current_epoch: 1 }
    );
    assert_eq!(
        responsibility_chain::take_over_timeout(&pool, id, "two", 60)
            .await
            .unwrap(),
        None
    );
    let key = reject_audit(&pool, id, "ack").await;
    let failed = responsibility_chain::acknowledge(&pool, id, 1, "one").await;
    allow_audit(&pool, &key).await;
    assert!(
        matches!(failed,Err(sqlx::Error::Database(ref e)) if e.constraint()==Some(key.as_str()))
    );
    assert_eq!(
        state(&pool, id).await,
        ("open".into(), 1, Some("one".into()), 1)
    );
    assert_eq!(
        responsibility_chain::acknowledge(&pool, id, 1, "one")
            .await
            .unwrap(),
        AckOutcome::Applied { claim_epoch: 1 }
    );
    assert_eq!(
        responsibility_chain::acknowledge(&pool, id, 1, "one")
            .await
            .unwrap(),
        AckOutcome::LateRejected {
            ack_epoch: 1,
            current_epoch: 1
        }
    );
    assert_eq!(
        state(&pool, id).await,
        ("resolved".into(), 1, Some("one".into()), 3)
    );
}

#[tokio::test]
async fn svc_recovery_owner_insert_fault_preserves_epoch_and_retries_once() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let case = owner_case(&pool, &r).await;
    let id = insert(&pool, &r).await;
    expire(&pool, id).await;
    let instance = r.workflow_instance_id;
    let key = format!("test_outbox_{}", id.simple());
    sqlx::query(&format!("ALTER TABLE workflow_outbox ADD CONSTRAINT {key}
        CHECK (workflow_instance_id <> '{instance}' OR outbox_kind <> 'OWNER_ASSISTANCE_WAKE') NOT VALID"))
        .execute(&pool).await.unwrap();
    responsibility_worker::tick(&pool).await;
    sqlx::query(&format!(
        "ALTER TABLE workflow_outbox DROP CONSTRAINT {key}"
    ))
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
    assert!(wake_keys(&pool, instance).await.is_empty());
    responsibility_worker::tick(&pool).await;
    assert_eq!(state(&pool, id).await.1, 1);
    assert_eq!(
        wake_keys(&pool, instance).await,
        vec![format!("owner-assistance:{case}")]
    );
}

#[tokio::test]
async fn svc_recovery_locked_batch_head_cannot_hide_due_owner() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let instance = r.workflow_instance_id;
    let mut other = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO workflow_outbox (outbox_id,workflow_instance_id,outbox_kind,event_key,payload,created_at)
                 SELECT gen_random_uuid(),$1,'OWNER_ASSISTANCE_WAKE','owner-assistance:'||gen_random_uuid()::text,
                    '{}'::jsonb,now()-interval '1 year' FROM generate_series(1,20)")
        .bind(instance).execute(&pool).await.unwrap();
    let held = sqlx::query(
        "SELECT outbox_id FROM workflow_outbox
            WHERE workflow_instance_id=$1 AND outbox_kind='OWNER_ASSISTANCE_WAKE' FOR UPDATE",
    )
    .bind(instance)
    .fetch_all(&mut *other)
    .await
    .unwrap();
    assert_eq!(held.len(), 20);
    let case = owner_case(&pool, &r).await;
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        drive_owner_failure(&pool, instance, case),
    )
    .await;
    // Keep this synthetic prefix out of other tests' shared outbox, even
    // when running the known-bad version that never sees the 21st row.
    sqlx::query(
        "UPDATE workflow_outbox SET next_attempt_at=now()+interval '1 day'
            WHERE workflow_instance_id=$1 AND outbox_kind='OWNER_ASSISTANCE_WAKE'",
    )
    .bind(instance)
    .execute(&mut *other)
    .await
    .unwrap();
    other.commit().await.unwrap();
    assert_eq!(outcome.unwrap(), (30, true, true, true));
}

#[tokio::test]
async fn svc_recovery_legacy_case_row_blocks_duplicate() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let case = owner_case(&pool, &r).await;
    let id = insert(&pool, &r).await;
    let key = format!("wpb-responsibility:{}:1", Uuid::new_v4());
    sqlx::query(
        "INSERT INTO workflow_outbox
        (outbox_id,workflow_instance_id,outbox_kind,event_key,payload,delivered_at)
        VALUES (gen_random_uuid(),$1,'OWNER_ASSISTANCE_WAKE',$2,$3,now())",
    )
    .bind(r.workflow_instance_id)
    .bind(&key)
    .bind(json!({"assistanceCaseId":case}))
    .execute(&pool)
    .await
    .unwrap();
    expire(&pool, id).await;
    responsibility_worker::tick(&pool).await;
    assert_eq!(wake_keys(&pool, r.workflow_instance_id).await, vec![key]);
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
}

#[tokio::test]
async fn svc_recovery_lock_reread_observes_concurrent_cancellation() {
    let (pool, r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    let id = insert(&pool, &r).await;
    expire(&pool, id).await;
    let mut transition = pool.begin().await.unwrap();
    sqlx::query("SELECT workflow_m5_writer(domain_id) FROM workflow_instances WHERE workflow_instance_id=$1")
        .bind(r.workflow_instance_id).execute(&mut *transition).await.unwrap();
    let other = pool.clone();
    let worker = tokio::spawn(async move { responsibility_worker::tick(&other).await });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM pg_stat_activity
                WHERE datname=current_database() AND usename=current_user
                AND wait_event_type='Lock' AND query LIKE '%workflow_m5_writer%')",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            if blocked {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("worker must have reached the real publication lock");
    sqlx::query("UPDATE workflow_instances SET cancelled=true WHERE workflow_instance_id=$1")
        .bind(r.workflow_instance_id)
        .execute(&mut *transition)
        .await
        .unwrap();
    transition.commit().await.unwrap();
    worker.await.unwrap();
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
    assert!(rewinds(&pool, r.dispatch_intent_id.unwrap())
        .await
        .is_empty());
}

#[tokio::test]
async fn svc_recovery_router_scheduler_authority_and_obo_bridge() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let scheduler = seed_agent(&pool).await;
    let delegator = seed_agent(&pool).await;
    grant_scheduler_read(&pool, scheduler).await;
    let mock = common::MockJwksServer::start().await;
    let app = build_app(pool.clone(), &mock.url, vec![]);
    let path = "/internal/v1/responsibilities";
    for invalid in [
        direct_token(delegator, "workflow.execute", &mock.key_pair),
        direct_token(scheduler, "workflow.read", &mock.key_pair),
    ] {
        let (status, body) = do_post(app.clone(), path, &invalid, json!(r), "deny").await;
        assert_eq!(status, 403, "{body}");
    }
    let obo = common::v1_obo_token(
        scheduler,
        delegator,
        "workflow.execute",
        Some("test-client"),
        300,
        &mock.key_pair,
    );
    let (status, body) = do_post(app, path, &obo, json!(r), "bridge").await;
    assert_eq!(status, 200, "{body}");
    assert!(body["responsibilityId"].is_string());
}

async fn writer(pool: &PgPool) -> (axum::Router, String, common::MockJwksServer) {
    let principal = seed_agent(pool).await;
    grant_scheduler_read(pool, principal).await;
    let mock = common::MockJwksServer::start().await;
    let app = build_app(pool.clone(), &mock.url, vec![]);
    let token = direct_token(principal, "workflow.execute", &mock.key_pair);
    (app, token, mock)
}

#[tokio::test]
async fn svc_recovery_cannot_erase_a_supplied_coordinate() {
    let (pool, r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    let (app, token, _jwks) = writer(&pool).await;
    let path = "/internal/v1/responsibilities";
    let mut wrong = vec![];
    for (field, bad) in [
        ("dispatch_intent_id", json!("malformed-fixture")),
        ("node_visit_id", json!(123)),
        ("wake_event_id", json!("not-uuid")),
        ("attempt_id", json!(false)),
        ("generation", json!(4294967297_i64)),
        ("generation", json!(1.5)),
        ("generation", json!(0)),
        ("generation", json!(-1)),
        ("next_eligible_at", json!("not-a-time")),
        ("wake_condition", json!({})),
        ("recovery_owner_role", json!([])),
        ("wait_reason", json!(42)),
    ] {
        let mut input = json!(r);
        input[field] = bad;
        let (status, _) = do_post(app.clone(), path, &token, input, "bad-field").await;
        if status != 422 {
            wrong.push((field, status));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_responsibility_records WHERE workflow_instance_id=$1",
    )
    .bind(r.workflow_instance_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 0);
    let mut valid = json!(r);
    valid["generation"] = json!(i32::MAX);
    let (status, _) = do_post(app, path, &token, valid, "valid").await;
    assert_eq!(status, 200);
    let stored:(i32,Uuid)=sqlx::query_as("SELECT generation,dispatch_intent_id FROM workflow_responsibility_records WHERE workflow_instance_id=$1")
        .bind(r.workflow_instance_id).fetch_one(&pool).await.unwrap();
    assert_eq!(stored, (i32::MAX, r.dispatch_intent_id.unwrap()));
}

#[tokio::test]
async fn svc_recovery_wire_must_reject_invalid_leases_without_defaulting() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let id = insert(&pool, &r).await;
    let (app, token, _jwks) = writer(&pool).await;
    let mut bad_statuses = vec![];
    for endpoint in ["claim", "takeover"] {
        let path = format!("/internal/v1/responsibilities/{id}/{endpoint}");
        for bad in [
            json!(-1),
            json!(0),
            json!("30"),
            json!(false),
            json!(null),
            json!(1.5),
            json!(i64::MAX),
        ] {
            expire(&pool, id).await;
            let (status, _) = do_post(
                app.clone(),
                &path,
                &token,
                json!({"expected_epoch":0,"lease_secs":bad}),
                "lease",
            )
            .await;
            if status != 422 {
                bad_statuses.push((endpoint, bad, status));
            }
        }
    }
    assert!(bad_statuses.is_empty(), "{bad_statuses:?}");
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
    let path = format!("/internal/v1/responsibilities/{id}/claim");
    let (code, v) = do_post(app, &path, &token, json!({"expected_epoch":0}), "default").await;
    assert_eq!((code, v["claimEpoch"].as_i64()), (200, Some(1)));
}

#[tokio::test]
async fn svc_recovery_store_must_reject_nonpositive_lease() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let id = insert(&pool, &r).await;
    for secs in [-1, 0, i64::MAX] {
        expire(&pool, id).await;
        assert!(matches!(
            responsibility_chain::claim(&pool, id, 0, "test", secs).await,
            Err(sqlx::Error::Protocol(_))
        ));
        assert!(matches!(
            responsibility_chain::take_over_timeout(&pool, id, "test", secs).await,
            Err(sqlx::Error::Protocol(_))
        ));
        assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
    }
}

#[tokio::test]
async fn svc_recovery_direct_grants_recheck_visit_and_activity() {
    for mode in ["stale", "cancelled", "archived"] {
        let (pool, mut r) = fixture(EffectEvidence::EffectUnknown).await;
        if mode == "stale" {
            r.node_visit_id = Some(Uuid::new_v4());
        }
        let id = insert(&pool, &r).await;
        if mode != "stale" {
            sqlx::query(
                "UPDATE workflow_instances SET cancelled=($2='cancelled'),
                          archived_at=CASE WHEN $2='archived' THEN now() ELSE NULL END
                         WHERE workflow_instance_id=$1",
            )
            .bind(r.workflow_instance_id)
            .bind(mode)
            .execute(&pool)
            .await
            .unwrap();
        }
        expire(&pool, id).await;
        assert_eq!(
            responsibility_chain::take_over_timeout(&pool, id, "other", 30)
                .await
                .unwrap(),
            None,
            "{mode}"
        );
        assert_eq!(
            responsibility_chain::claim(&pool, id, 0, "other", 30)
                .await
                .unwrap(),
            ClaimOutcome::Lost { current_epoch: 0 },
            "{mode}"
        );
        assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
    }
}

#[tokio::test]
async fn svc_recovery_all_routes_audit_known_denials_and_surface_audit_outage() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let id = insert(&pool, &r).await;
    let scope = seed_agent(&pool).await;
    let role = seed_agent(&pool).await;
    grant_scheduler_read(&pool, scope).await;
    let mock = common::MockJwksServer::start().await;
    let app = build_app(pool.clone(), &mock.url, vec![]);
    for (actor, permission, reason, error_code) in [
        (scope, "workflow.read", "scope_required", "forbidden"),
        (
            role,
            "workflow.execute",
            "scheduler_read_role_required",
            "scheduler_read_role_required",
        ),
    ] {
        let token = direct_token(actor, permission, &mock.key_pair);
        let root = "/internal/v1/responsibilities";
        for op in ["register", "claim", "ack", "takeover", "rewind", "close-ac"] {
            let path = if op == "register" {
                root.to_owned()
            } else {
                format!("{root}/{id}/{op}")
            };
            let (status, body) = do_post(app.clone(), &path, &token, json!(r), "deny").await;
            assert_eq!(status, 403);
            assert_eq!(body["error"]["code"], error_code);
            let facts: Vec<Value> = sqlx::query_scalar(
                "SELECT details FROM workflow_security_audits
                WHERE principal_id=$1 AND action='RESPONSIBILITY_WRITE_DENIED'
                AND resource_type='RESPONSIBILITY' AND details->>'operation'=$2",
            )
            .bind(actor)
            .bind(op)
            .fetch_all(&pool)
            .await
            .unwrap();
            assert_eq!(facts, vec![json!({"operation":op,"reason":reason})]);
        }
        let name = format!("test_deny_{}", actor.simple());
        sqlx::query(&format!(
            "ALTER TABLE workflow_security_audits ADD CONSTRAINT {name}
                 CHECK(principal_id<>'{actor}') NOT VALID"
        ))
        .execute(&pool)
        .await
        .unwrap();
        let (blocked, body) = do_post(app.clone(), root, &token, json!(r), "fault").await;
        sqlx::query(&format!(
            "ALTER TABLE workflow_security_audits DROP CONSTRAINT {name}"
        ))
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(blocked, 403);
        assert_eq!(body["error"]["code"], error_code);
        assert_eq!(body["error"]["details"]["audit"], "unavailable");
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM workflow_security_audits WHERE principal_id=$1",
        )
        .bind(actor)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 6);
    }
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
}

#[path = "cursor_postgres.rs"]
mod cursor_postgres;

#[path = "liveness_postgres.rs"]
mod liveness_postgres;

#[path = "custody.rs"]
mod custody;
