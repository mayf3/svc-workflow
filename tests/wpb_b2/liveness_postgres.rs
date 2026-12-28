//! Evidence for formal/Liveness. Call the real store and project committed
//! rows. The decoder supplies the transition sequence and the expected states.
use super::*;
use responsibility_chain as chain;

fn emit(kind: &str, label: &str, projection: Value) {
    if let Ok(run) = std::env::var("SVC_LIVENESS_RUN") {
        assert!(run.len() == 32 && run.bytes().all(|b| b.is_ascii_hexdigit()));
        let row = json!([run, kind, label, projection]);
        println!("\nSVC_LIVENESS_V1 {row}");
    }
}

struct Trace {
    reg: ResponsibilityRegistration,
    row: Uuid,
    first: &'static str,
    commands: [Uuid; 2],
}

impl Trace {
    async fn observe(&self, pool: &PgPool, label: &str) {
        // One snapshot. Row retirement and original activation closure are
        // deliberately separate. A second command fact need not move a key.
        let (serial, epoch, holder, live, closed, due, moves, commands, audits):
            (i64, i64, Option<String>, bool, bool, bool, i64, Vec<Uuid>, i64) = sqlx::query_as(
            "WITH cohort AS (
                 SELECT responsibility_id,claim_epoch,claimed_by,status FROM workflow_responsibility_records
                 WHERE workflow_instance_id=$1 AND node_visit_id=$2 AND original_op_key=$3 AND effect_evidence=$4
             ), facts AS (
                 SELECT * FROM workflow_dispatch_eligibility_events WHERE activation_id=$5
             )
             SELECT (SELECT count(*) FROM cohort),claim_epoch,claimed_by,status='open',
               EXISTS(SELECT FROM workflow_activation_closures WHERE activation_id=$5 AND closure_reason='TRANSITIONED'),
               (SELECT new_next_eligible_at <= clock_timestamp() FROM facts
                ORDER BY created_at DESC,eligibility_event_id DESC LIMIT 1),
               (SELECT count(*) FROM facts WHERE cause_class='WPB_B2_ELIGIBILITY_REWIND'
                  AND new_next_eligible_at < previous_next_eligible_at),
               ARRAY(SELECT command_id FROM facts WHERE cause_class='WPB_B2_ELIGIBILITY_REWIND'
                  ORDER BY created_at DESC,eligibility_event_id DESC),
               (SELECT count(*) FROM workflow_responsibility_claim_audit JOIN cohort USING(responsibility_id))
             FROM cohort WHERE responsibility_id=$6"
        ).bind(self.reg.workflow_instance_id).bind(self.reg.node_visit_id)
         .bind(&self.reg.original_op_key).bind(self.reg.effect_evidence.as_db())
         .bind(self.reg.dispatch_intent_id).bind(self.row).fetch_one(pool).await.unwrap();
        let holder = match holder.as_deref() {
            None => 0,
            Some(a) if a == self.first => 1,
            Some("left" | "right") => 2,
            _ => panic!("unknown holder"),
        };
        let keys: Vec<_> = commands
            .iter()
            .map(|k| self.commands.iter().position(|x| x == k).unwrap() + 1)
            .collect();
        emit(
            self.reg.effect_evidence.as_db(),
            label,
            json!([serial, epoch, holder, live, closed, due, moves, keys, audits]),
        );
    }

    async fn rewind(&self, pool: &PgPool, index: usize, label: &str) {
        let ok =
            chain::rewind_original_eligibility(pool, self.row, self.first, self.commands[index])
                .await
                .unwrap();
        assert_eq!(
            ok,
            self.reg.effect_evidence == EffectEvidence::TrustedNotExecuted
        );
        self.observe(pool, label).await;
    }
}

async fn lifecycle(ev: EffectEvidence) {
    let (pool, reg) = fixture(ev).await;
    let activation = reg.dispatch_intent_id.unwrap();
    let (creator, version, advance): (Uuid, i32, Uuid) = sqlx::query_as(
        "SELECT i.created_by_principal_id, i.workflow_state_version, n.primary_advance_transition_id
         FROM workflow_instances i JOIN workflow_node_visits v ON i.current_node_visit_id=v.node_visit_id
         JOIN workflow_node_definitions n ON n.node_id=v.node_id WHERE i.workflow_instance_id=$1"
    ).bind(reg.workflow_instance_id).fetch_one(&pool).await.unwrap();
    // Only the initial deadline is a synthetic seed. Production readers and
    // writers own every subsequent eligibility event.
    sqlx::query("INSERT INTO workflow_dispatch_eligibility_events
        (eligibility_event_id,activation_id,previous_next_eligible_at,new_next_eligible_at,cause_class,command_id)
        SELECT gen_random_uuid(),activation_id,initial_next_eligible_at,now()+interval '1 hour','SCHEDULER_DEFER',
        gen_random_uuid() FROM workflow_activations WHERE activation_id=$1")
        .bind(activation).execute(&pool).await.unwrap();
    let id = insert(&pool, &reg).await;
    let mut trace = Trace {
        reg,
        row: id,
        first: "left",
        commands: [Uuid::new_v4(), Uuid::new_v4()],
    };
    trace.observe(&pool, "insert").await;
    assert!(
        matches!(register_failure(&pool,&trace.reg).await.unwrap(), RegisterOutcome::Existing(r) if r.responsibility_id == id)
    );
    trace.observe(&pool, "duplicate").await;
    assert!(!chain::close_on_ac_satisfied(&pool, id, 0, "left")
        .await
        .unwrap());
    trace.observe(&pool, "noProof").await;
    // Classify the two real sessions by the observed winner, not task order.
    let peer = common::create_pool().await;
    let (x, y) = tokio::join!(
        chain::claim(&pool, id, 0, "left", 300),
        chain::claim(&peer, id, 0, "right", 300)
    );
    let other = match (x.unwrap(), y.unwrap()) {
        (ClaimOutcome::Won { claim_epoch: 1 }, ClaimOutcome::Lost { current_epoch: 1 }) => "right",
        (ClaimOutcome::Lost { current_epoch: 1 }, ClaimOutcome::Won { claim_epoch: 1 }) => {
            trace.first = "right";
            "left"
        }
        _ => panic!("concurrent grants did not serialize"),
    };
    peer.close().await;
    trace.observe(&pool, "race").await;
    assert!(matches!(
        chain::acknowledge(&pool, id, 1, other).await.unwrap(),
        AckOutcome::LateRejected { .. }
    ));
    trace.observe(&pool, "wrongActor").await;
    assert_eq!(
        chain::take_over_timeout(&pool, id, other, 300)
            .await
            .unwrap(),
        None
    );
    trace.observe(&pool, "early").await;
    expire(&pool, id).await;
    assert_eq!(
        chain::take_over_timeout(&pool, id, other, 300)
            .await
            .unwrap(),
        Some(2)
    );
    trace.observe(&pool, "expired").await;
    assert!(matches!(
        chain::acknowledge(&pool, id, 1, trace.first).await.unwrap(),
        AckOutcome::LateRejected { .. }
    ));
    trace.observe(&pool, "late").await;
    trace.rewind(&pool, 0, "first").await;
    trace.rewind(&pool, 0, "replay").await;
    assert_eq!(
        chain::acknowledge(&pool, id, 2, other).await.unwrap(),
        AckOutcome::Applied { claim_epoch: 2 }
    );
    trace.observe(&pool, "retired").await;
    pool.close().await;
    let pool = common::create_pool().await;
    trace.observe(&pool, "reconnect").await;
    trace.row = insert(&pool, &trace.reg).await;
    assert_ne!(trace.row, id);
    trace.observe(&pool, "nextRow").await;
    assert!(matches!(
        chain::claim(&pool, trace.row, 0, trace.first, 300)
            .await
            .unwrap(),
        ClaimOutcome::Won { claim_epoch: 1 }
    ));
    trace.observe(&pool, "claimAgain").await;
    assert!(matches!(
        chain::acknowledge(&pool, id, 1, trace.first).await.unwrap(),
        AckOutcome::LateRejected { .. }
    ));
    trace.observe(&pool, "oldRow").await;
    trace.rewind(&pool, 0, "originalCommand").await;
    trace.rewind(&pool, 1, "freshCommand").await;
    assert!(
        !chain::close_on_ac_satisfied(&pool, trace.row, 1, trace.first)
            .await
            .unwrap()
    );
    trace.observe(&pool, "stillOpen").await;
    let (next, v) = transition_v1(
        &pool,
        creator,
        trace.reg.workflow_instance_id,
        version,
        advance,
    )
    .await;
    assert_eq!(v, version + 1);
    assert_ne!(Some(next), trace.reg.node_visit_id);
    trace.observe(&pool, "advance").await;
    for (label, ok) in [("close", true), ("repeatClose", false)] {
        assert_eq!(
            chain::close_on_ac_satisfied(&pool, trace.row, 1, trace.first)
                .await
                .unwrap(),
            ok
        );
        trace.observe(&pool, label).await;
    }
}

#[tokio::test]
async fn four_evidence_classes_across_rows_and_reconnect() {
    for ev in [
        EffectEvidence::EffectUnknown,
        EffectEvidence::EffectObserved,
        EffectEvidence::MissingPreconditionOrAuth,
        EffectEvidence::TrustedNotExecuted,
    ] {
        lifecycle(ev).await;
    }
}

#[tokio::test]
async fn unknown_without_destination_never_closes_and_case_wake_survives_reregistration() {
    let (pool, reg) = fixture(EffectEvidence::EffectUnknown).await;
    let id = insert(&pool, &reg).await;
    let instance = reg.workflow_instance_id;
    for _ in 0..4 {
        expire(&pool, id).await;
        responsibility_worker::tick(&pool).await;
        assert!(matches!(register_failure(&pool, &reg).await.unwrap(),
            RegisterOutcome::Existing(r) if r.responsibility_id == id));
    }
    assert_eq!(state(&pool, id).await, ("open".into(), 0, None, 0));
    assert!(wake_keys(&pool, instance).await.is_empty());
    let case = owner_case(&pool, &reg).await;
    tokio::join!(
        responsibility_worker::tick(&pool),
        responsibility_worker::tick(&pool)
    );
    assert_eq!(state(&pool, id).await.1, 1);
    expire(&pool, id).await;
    assert_eq!(
        chain::take_over_timeout(&pool, id, "successor", 300)
            .await
            .unwrap(),
        Some(2)
    );
    assert_eq!(
        chain::acknowledge(&pool, id, 2, "successor").await.unwrap(),
        AckOutcome::Applied { claim_epoch: 2 }
    );
    pool.close().await;
    let pool = common::create_pool().await;
    let next = insert(&pool, &reg).await;
    assert_ne!(next, id);
    expire(&pool, next).await;
    responsibility_worker::tick(&pool).await;
    let keys = wake_keys(&pool, instance).await;
    assert_eq!(keys, [format!("owner-assistance:{case}")]);
    assert_eq!(state(&pool, next).await, ("open".into(), 0, None, 0));
    assert!(rewinds(&pool, reg.dispatch_intent_id.unwrap())
        .await
        .is_empty());
    emit("worker", "caseWake", json!(keys.len()));
}

#[tokio::test]
async fn a_full_locked_worker_page_cannot_hide_the_next_row() {
    let (pool, r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    // All candidates are visible. Holding the first 256 prevents even one
    // successful prefix action from being used as the continuation key.
    sqlx::query(
        "INSERT INTO workflow_responsibility_records
        (responsibility_id,workflow_instance_id,node_visit_id,dispatch_intent_id,
         recovery_owner_role,wait_reason,effect_evidence,original_op_key,lease_expires_at)
        SELECT gen_random_uuid(),$1,$2,$3,'domain_owner','probe','trusted_not_executed',
               'op:page:'||g::text,now()-interval '1 minute' FROM generate_series(1,257) AS g",
    )
    .bind(r.workflow_instance_id)
    .bind(r.node_visit_id)
    .bind(r.dispatch_intent_id)
    .execute(&pool)
    .await
    .unwrap();
    let mut fence = pool.begin().await.unwrap();
    let held: Vec<Uuid> = sqlx::query_scalar(
        "SELECT responsibility_id FROM workflow_responsibility_records
        WHERE workflow_instance_id=$1 ORDER BY responsibility_id LIMIT 256 FOR UPDATE",
    )
    .bind(r.workflow_instance_id)
    .fetch_all(&mut *fence)
    .await
    .unwrap();
    assert_eq!(held.len(), 256);
    let tick = tokio::time::timeout(
        std::time::Duration::from_secs(25),
        responsibility_worker::tick(&pool),
    )
    .await;
    // Fence these test-only rows before releasing locks to unrelated tests.
    sqlx::query(
        "UPDATE workflow_responsibility_records SET lease_expires_at=now()+interval '1 day'
        WHERE responsibility_id=ANY($1)",
    )
    .bind(&held)
    .execute(&mut *fence)
    .await
    .unwrap();
    fence.commit().await.unwrap();
    tick.expect("the worker must advance past a locked page");
    let epochs: Vec<i64> = sqlx::query_scalar(
        "SELECT claim_epoch FROM workflow_responsibility_records
        WHERE workflow_instance_id=$1 ORDER BY responsibility_id",
    )
    .bind(r.workflow_instance_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(epochs.len(), 257);
    assert!(epochs[..256].iter().all(|e| *e == 0));
    assert_eq!(epochs[256], 1);
    assert_eq!(rewinds(&pool, r.dispatch_intent_id.unwrap()).await.len(), 1);
    emit(
        "worker",
        "lockedPage",
        json!([held.len(), epochs.len(), epochs[256]]),
    );
}

#[tokio::test]
async fn cursor_visits_tied_due_activations_exactly_once() {
    use svc_workflow::application::workflow_instance::query_service::WorkflowQueryService;
    let pool = common::create_pool().await;
    let (_, domain) = common::seed_principal_domain_with_owner(&pool).await;
    let agent = seed_agent(&pool).await;
    seed_domain_member(&pool, domain, agent).await;
    grant_scheduler_read(&pool, agent).await;
    let (ver, ..) = seed_v1_definition(&pool, domain, agent).await;
    let mut instances = vec![];
    for _ in 0..7 {
        instances.push(create_v1_instance(&pool, agent, domain, ver).await.0);
    }
    // A single timestamp forces use of the UUID tiebreaker.
    let mut cohort:Vec<Uuid> = sqlx::query_scalar("INSERT INTO workflow_dispatch_eligibility_events
        (eligibility_event_id,activation_id,previous_next_eligible_at,new_next_eligible_at,cause_class,command_id)
        SELECT gen_random_uuid(),activation_id,initial_next_eligible_at,now()-interval '10 seconds',
             'SCHEDULER_DEFER',gen_random_uuid() FROM workflow_activations WHERE workflow_instance_id=ANY($1)
        RETURNING activation_id").bind(&instances).fetch_all(&pool).await.unwrap();
    cohort.sort();
    assert_eq!(cohort.len(), 7);
    let reader = WorkflowQueryService::new(pool.clone());
    let mut cursor = None;
    let mut ranks = vec![];
    loop {
        let page = reader
            .list_due_dispatch_intents(agent, 2, cursor)
            .await
            .unwrap();
        assert!(page.len() <= 2);
        for row in &page {
            let key = (row.next_eligible_at, row.dispatch_intent_id);
            assert!(Some(key) > cursor);
            cursor = Some(key);
            if let Ok(i) = cohort.binary_search(&row.dispatch_intent_id) {
                ranks.push(i);
            }
        }
        if page.len() < 2 {
            break;
        }
    }
    assert_eq!(ranks, (0..7).collect::<Vec<_>>());
    emit("dispatch", "tiedPage", json!(ranks));
}
