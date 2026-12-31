//! CTR-OF-005..007. Real activation, system escalation and current named offer.
//! Two different instances can enter one installation without any instance ID.
use super::*;
#[path = "../common/followup_clock.rs"]
mod followup_clock;
use follow::{FollowupAckOutcome, FollowupScope};
use followup_clock::worker_clock;
use sha2::{Digest, Sha256};
use svc_workflow::application::workflow_instance::execution_escalation::{
    compute_escalation_request_hash, create_system_execution_escalation,
};
use svc_workflow::store::postgres::workflow_instance_repository::execution_escalation::SystemEscalationCommand;
use svc_workflow::store::postgres::{decision_handoff as adh, owner_followup as follow};

#[derive(Clone, Copy)]
struct Binding {
    owner: Uuid,
    scheduler: Uuid,
    creator: Uuid,
    domain: Uuid,
    version: Uuid,
    node: Uuid,
    epoch: i64,
    from: i64,
}

impl Binding {
    async fn new(pool: &PgPool) -> Self {
        let (_, domain) = common::seed_principal_and_domain(pool).await;
        let owner = seed_agent(pool).await;
        common::seed_domain_owner(pool, domain, owner).await;
        let creator = seed_agent(pool).await;
        seed_domain_member(pool, domain, creator).await;
        let scheduler = seed_agent(pool).await;
        grant_scheduler_read(pool, scheduler).await;
        let (version, node, ..) = seed_v1_definition(pool, domain, seed_agent(pool).await).await;
        adh::set_domain_cohort(pool, domain, true, owner)
            .await
            .unwrap();
        let (epoch, from): (i64, i64) = sqlx::query_as(
            "SELECT eligibility_epoch, floor(extract(epoch from clock_timestamp())*1000)::bigint
             FROM workflow_m5_epochs WHERE domain_id=$1",
        )
        .bind(domain)
        .fetch_one(pool)
        .await
        .unwrap();
        Self {
            owner,
            scheduler,
            creator,
            domain,
            version,
            node,
            epoch,
            from,
        }
    }
    fn setting(&self) -> String {
        format!(
            "technical:{}:{}:{}:{}:{}:{}:{}:{}",
            self.domain,
            self.version,
            self.node,
            self.owner,
            self.scheduler,
            self.epoch,
            self.from,
            self.from + 7_200_000
        )
    }
    fn pin(&self) -> FollowupScope {
        FollowupScope::technical(&self.setting()).unwrap()
    }

    async fn escalate(&self, pool: &PgPool) -> Uuid {
        let (i, v, _) = create_instance(pool, self.creator, self.domain, self.version).await;
        let intent: Uuid = sqlx::query_scalar(
            "SELECT activation_id FROM workflow_activations WHERE workflow_instance_id=$1
             AND node_visit_id=$2 AND activation_kind='DISPATCH_INTENT'",
        )
        .bind(i)
        .bind(v)
        .fetch_one(pool)
        .await
        .unwrap();
        let last = format!(
            "wfeat-{}",
            hex::encode(&Sha256::digest(format!("{v}#gen3"))[..12])
        );
        let reason = "ATTEMPTS_EXHAUSTED";
        let outcome = create_system_execution_escalation(
            pool,
            SystemEscalationCommand {
                principal_id: self.scheduler,
                workflow_instance_id: i,
                node_visit_id: v,
                idempotency_key: hex::encode(Sha256::digest(intent.as_bytes())),
                reason: reason.to_string(),
                attempt_count: Some(3),
                dispatch_intent_id: Some(intent),
                request_hash: compute_escalation_request_hash(
                    &i,
                    &v,
                    reason,
                    Some(3),
                    Some(&last),
                    Some(intent),
                )
                .unwrap(),
                last_attempt_id: Some(last),
            },
        )
        .await
        .unwrap();
        assert!(outcome.escalated);
        assert_eq!(outcome.owner_principal_id, Some(self.owner));
        outcome.assistance_case_id
    }

    async fn route(&self, pool: &PgPool, id: Uuid, revision: i32, target: Uuid) {
        let req: Uuid = sqlx::query_scalar(
            "SELECT request_command_id FROM workflow_assistance_cases WHERE assistance_case_id=$1",
        )
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
        let cmd = json!({"expectedWorkflowStateVersion":2,"expectedDecisionRevision":revision,
            "classification":"TECHNICAL","evidenceRefs":[{"sourceType":"case","id":id}],
            "disposition":{"kind":"REPAIR","sourceAuthorityRef":format!("case:{id}"),
             "originalOperationRef":req,"responsiblePrincipalId":target}});
        let result =
            adh::put_decision_routing(pool, self.owner, id, serde_json::from_value(cmd).unwrap())
                .await
                .unwrap();
        assert_eq!(result.decision_revision, revision + 1);
    }
}

async fn deliver_first(pool: &PgPool, count: usize) {
    let (base, mut rx, task) = escalation_receipt::receiver(false).await;
    let client = escalation_receipt::wake_client(&base);
    assert_eq!(
        svc_workflow::forum_sync::run_once(pool, &client).await,
        count
    );
    for _ in 0..count {
        assert!(rx.try_recv().is_ok());
    }
    assert!(rx.try_recv().is_err());
    task.abort();
}

#[sqlx::test]
async fn future_cases_use_one_binding_and_recheck_each_named_revision(pool: PgPool) {
    let b = Binding::new(&pool).await;
    let scope = b.pin();
    let first = b.escalate(&pool).await;
    let second = b.escalate(&pool).await;
    assert_eq!(
        follow::rediscover_batch_in(&pool, scope)
            .await
            .unwrap()
            .discovered,
        0
    );
    b.route(&pool, first, 0, b.owner).await;
    b.route(&pool, second, 0, b.owner).await;
    let rows = follow::rediscover_batch_in(&pool, scope).await.unwrap();
    assert_eq!((rows.discovered, rows.failed), (2, 0));
    let due = worker_clock(&pool, 16).await;
    // The original wake still owns delivery.
    assert_eq!(
        follow::rediscover_batch_in(&due, scope)
            .await
            .unwrap()
            .progressed,
        0
    );
    deliver_first(&pool, 2).await;
    assert_eq!(
        follow::rediscover_batch_in(&due, scope)
            .await
            .unwrap()
            .progressed,
        2
    );
    // A replaced, foreign offer cannot take a slot or be signed for the owner.
    b.route(&pool, first, 1, b.creator).await;
    let concurrent_worker = worker_clock(&pool, 16).await;
    let (p, q) = tokio::join!(
        follow::claim_due_followup_rounds_in(&due, 1, scope),
        follow::claim_due_followup_rounds_in(&concurrent_worker, 1, scope)
    );
    let mut claims = p.unwrap().claims;
    claims.extend(q.unwrap().claims);
    assert_eq!(claims.len(), 1);
    let c = &claims[0];
    assert_eq!((c.case_id, c.round_no, c.attempt_count), (second, 1, 1));
    assert_eq!(c.request.owner_principal_id, b.owner);
    assert!(c.ready_to_send(&due, scope).await.unwrap());
    assert_eq!(
        c.acknowledge(&due).await.unwrap(),
        FollowupAckOutcome::Recorded {
            obligation_updated: true
        }
    );
    assert_eq!(
        c.acknowledge(&due).await.unwrap(),
        FollowupAckOutcome::AlreadyAcked
    );
    let submitted = adh::put_custody(
        &pool,
        b.owner,
        second,
        1,
        Uuid::new_v4(),
        adh::PutCustodyRequest {
            custody_state: "ACCEPTED".into(),
            receipt_ref: None,
        },
    )
    .await
    .unwrap();
    assert!(submitted.is_object());
    let next = worker_clock(&pool, 32).await;
    assert_eq!(
        follow::rediscover_batch_in(&next, scope)
            .await
            .unwrap()
            .progressed,
        1
    );
    let claims = follow::claim_due_followup_rounds_in(&next, 1, scope)
        .await
        .unwrap()
        .claims;
    assert_eq!(
        (claims.len(), claims[0].case_id, claims[0].round_no),
        (1, second, 2)
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM workflow_assistance_cases WHERE status='OWNER_PENDING'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        2
    );
}

#[sqlx::test]
async fn authority_is_bounded_on_each_pass_and_before_claim(pool: PgPool) {
    let b = Binding::new(&pool).await;
    let c = b.escalate(&pool).await;
    b.route(&pool, c, 0, b.owner).await;
    for invalid in [
        Binding {
            domain: Uuid::new_v4(),
            ..b
        },
        Binding {
            version: Uuid::new_v4(),
            ..b
        },
        Binding {
            node: Uuid::new_v4(),
            ..b
        },
        Binding {
            scheduler: b.creator,
            ..b
        },
        Binding {
            owner: b.creator,
            ..b
        },
        Binding {
            epoch: b.epoch + 1,
            ..b
        },
        Binding {
            from: b.from + 86_400_000,
            ..b
        },
        Binding {
            from: b.from - 86_400_000,
            ..b
        },
    ] {
        assert_eq!(
            follow::rediscover_batch_in(&pool, invalid.pin())
                .await
                .unwrap(),
            follow::RediscoveryStats::default()
        );
    }
    let after_deadline = worker_clock(&pool, 61).await;
    assert_eq!(
        follow::rediscover_batch_in(&pool, b.pin())
            .await
            .unwrap()
            .discovered,
        1
    );
    deliver_first(&pool, 1).await;
    let due = worker_clock(&pool, 16).await;

    // A competing publisher owns the domain. Do not wait while taking a case.
    let mut changing = pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(51304,hashtext($1::uuid::text))")
        .bind(b.domain)
        .execute(&mut *changing)
        .await
        .unwrap();
    assert_eq!(
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            follow::rediscover_batch_in(&due, b.pin())
        )
        .await
        .unwrap()
        .unwrap()
        .progressed,
        0
    );
    changing.rollback().await.unwrap();
    assert_eq!(
        follow::rediscover_batch_in(&due, b.pin())
            .await
            .unwrap()
            .progressed,
        1
    );
    let expired = worker_clock(&pool, 121).await;
    assert!(follow::claim_due_followup_rounds_in(&expired, 1, b.pin())
        .await
        .unwrap()
        .claims
        .is_empty());
    let claim = follow::claim_due_followup_rounds_in(&due, 1, b.pin())
        .await
        .unwrap()
        .claims
        .remove(0);
    assert!(claim.ready_to_send(&due, b.pin()).await.unwrap());
    assert!(!claim.ready_to_send(&expired, b.pin()).await.unwrap());
    // M5 advances the eligibility epoch. Restoring the role cannot revive
    // the old binding or a pending round created under a revoked grant.
    for enabled in [false, true] {
        sqlx::query(
            "UPDATE global_role_bindings SET enabled=$2
            WHERE principal_id=$1 AND role_key='GLOBAL_SCHEDULER_READ'",
        )
        .bind(b.scheduler)
        .bind(enabled)
        .execute(&pool)
        .await
        .unwrap();
        let epoch: i64 = sqlx::query_scalar(
            "SELECT eligibility_epoch FROM workflow_m5_epochs WHERE domain_id=$1",
        )
        .bind(b.domain)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(epoch > b.epoch);
        assert!(!claim.ready_to_send(&due, b.pin()).await.unwrap());
        for pin in [b.pin(), Binding { epoch, ..b }.pin()] {
            assert!(follow::claim_due_followup_rounds_in(&due, 1, pin)
                .await
                .unwrap()
                .claims
                .is_empty());
            assert_eq!(
                follow::rediscover_batch_in(&after_deadline, pin)
                    .await
                    .unwrap()
                    .progressed,
                0
            );
        }
    }
    let original:(String,i32)=sqlx::query_as("SELECT delivery_state,attempt_count::integer FROM workflow_owner_followup_rounds WHERE assistance_case_id=$1")
        .bind(c).fetch_one(&pool).await.unwrap();
    assert_eq!(original, ("IN_FLIGHT".to_string(), 1));
    assert_eq!(
        claim.acknowledge(&due).await.unwrap(),
        FollowupAckOutcome::Recorded {
            obligation_updated: false
        }
    );
}

#[sqlx::test]
async fn copying_policy_support_does_not_turn_a_voluntary_request_into_exhaustion(pool: PgPool) {
    use svc_workflow::application::workflow_instance::assistance::request_assistance;
    use svc_workflow::domain::ids::{NodeVisitId, PrincipalId, WorkflowInstanceId};
    use svc_workflow::domain::workflow_instance::assistance::{
        AssistancePayload, RequestAssistanceCommand,
    };

    let b = Binding::new(&pool).await;
    let (i, v, _) = create_instance(&pool, b.creator, b.domain, b.version).await;
    let intent:Uuid=sqlx::query_scalar("SELECT activation_id FROM workflow_activations WHERE node_visit_id=$1 AND activation_kind='DISPATCH_INTENT'").bind(v).fetch_one(&pool).await.unwrap();
    let voluntary=request_assistance(&pool,RequestAssistanceCommand{
        principal_id:PrincipalId::from_uuid(b.creator),
        idempotency_key:Uuid::new_v4().to_string(),
        command_schema_version:"v1".into(),
        workflow_instance_id:WorkflowInstanceId::from_uuid(i),
        current_node_visit_id:NodeVisitId::from_uuid(v),
        expected_workflow_state_version:1,
        request:AssistancePayload{
            message:"Review required".into(),
            supporting_payload:Some(json!({"source":"execution_policy","reason":"ATTEMPTS_EXHAUSTED",
                "attemptCount":3,"lastAttemptId":format!("wfeat-{}",hex::encode(&Sha256::digest(format!("{v}#gen3"))[..12])),
                "dispatchIntentId":intent})),
        },
    },5).await.unwrap().assistance_case_id;
    b.route(&pool, voluntary, 0, b.owner).await;
    let genuine = b.escalate(&pool).await;
    b.route(&pool, genuine, 0, b.owner).await;
    let stats = follow::rediscover_batch_in(&pool, b.pin()).await.unwrap();
    assert_eq!((stats.discovered, stats.failed), (1, 0));
    let all: Vec<Uuid> =
        sqlx::query_scalar("SELECT assistance_case_id FROM workflow_owner_followups")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(all, vec![genuine]);
}

#[sqlx::test]
async fn late_first_discovery_goes_to_the_original_deadline_without_a_recheck(pool: PgPool) {
    let b = Binding::new(&pool).await;
    let c = b.escalate(&pool).await;
    b.route(&pool, c, 0, b.owner).await;
    let due = worker_clock(&pool, 61).await;
    let stats = follow::rediscover_batch_in(&due, b.pin()).await.unwrap();
    assert_eq!((stats.discovered, stats.failed), (1, 0));
    let handoff:(String,String,bool,bool)=sqlx::query_as(
        "SELECT f.state,f.reason,f.deadline_at=c.created_at+interval '60 minutes',f.next_check_at IS NULL
         FROM workflow_owner_followups f JOIN workflow_assistance_cases c USING(assistance_case_id)
         WHERE c.assistance_case_id=$1"
    ).bind(c).fetch_one(&pool).await.unwrap();
    assert_eq!(
        handoff,
        ("GOV_REQUIRED".into(), "DEADLINE".into(), true, true)
    );
    // Handoff is durable even when initial delivery is still pending.
    assert!(follow::claim_due_followup_rounds_in(&due, 1, b.pin())
        .await
        .unwrap()
        .claims
        .is_empty());
    deliver_first(&pool, 1).await;
    assert_eq!(
        follow::rediscover_batch_in(&due, b.pin())
            .await
            .unwrap()
            .progressed,
        0
    );
    assert!(follow::claim_due_followup_rounds_in(&due, 1, b.pin())
        .await
        .unwrap()
        .claims
        .is_empty());
    // Another case had its original wake delivered before the same outage.
    // It gets a single deadline handoff and no ordinary retry.
    let notified = b.escalate(&pool).await;
    b.route(&pool, notified, 0, b.owner).await;
    deliver_first(&pool, 1).await;
    assert_eq!(
        follow::rediscover_batch_in(&due, b.pin())
            .await
            .unwrap()
            .discovered,
        1
    );
    let claim = follow::claim_due_followup_rounds_in(&due, 1, b.pin())
        .await
        .unwrap()
        .claims
        .remove(0);
    assert_eq!(claim.case_id, notified);
    assert_eq!(
        claim.request.reason,
        svc_workflow::domain::workflow_instance::owner_followup::FollowupReason::Deadline
    );
    assert!(claim.ready_to_send(&due, b.pin()).await.unwrap());
    assert_eq!(
        claim.acknowledge(&due).await.unwrap(),
        FollowupAckOutcome::Recorded {
            obligation_updated: false
        }
    );
}

#[sqlx::test]
async fn leased_attempt_is_fenced_before_send_and_late_ack_only_reconciles_it(pool: PgPool) {
    let b = Binding::new(&pool).await;
    let a = b.escalate(&pool).await;
    let z = b.escalate(&pool).await;
    for c in [a, z] {
        b.route(&pool, c, 0, b.owner).await;
    }
    assert_eq!(
        follow::rediscover_batch_in(&pool, b.pin())
            .await
            .unwrap()
            .discovered,
        2
    );
    deliver_first(&pool, 2).await;
    let due = worker_clock(&pool, 16).await;
    assert_eq!(
        follow::rediscover_batch_in(&due, b.pin())
            .await
            .unwrap()
            .progressed,
        2
    );
    let batch = follow::claim_due_followup_rounds_in(&due, 2, b.pin())
        .await
        .unwrap();
    assert_eq!(batch.claims.len(), 2);
    let expired = worker_clock(&pool, 17).await;
    for claim in batch.claims {
        assert!(claim.ready_to_send(&due, b.pin()).await.unwrap());
        assert!(!claim.ready_to_send(&expired, b.pin()).await.unwrap());
        let mut wrong = claim.clone();
        wrong.attempt_count += 1;
        assert!(!wrong.ready_to_send(&due, b.pin()).await.unwrap());
        let at = if claim.case_id == a {
            // Same recipient after a route replacement is a different offer.
            b.route(&pool, a, 1, b.creator).await;
            b.route(&pool, a, 2, b.owner).await;
            assert!(!claim.ready_to_send(&due, b.pin()).await.unwrap());
            &due
        } else {
            &expired
        };
        assert_eq!(
            claim.acknowledge(at).await.unwrap(),
            FollowupAckOutcome::Recorded {
                obligation_updated: false
            }
        );
    }
    let unchanged:i64=sqlx::query_scalar(
        "SELECT count(*) FROM workflow_owner_followups f JOIN workflow_owner_followup_rounds r USING(assistance_case_id)
         WHERE f.state='PENDING' AND r.delivery_state='ACKED' AND r.attempt_count=1"
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(unchanged, 2);
}
