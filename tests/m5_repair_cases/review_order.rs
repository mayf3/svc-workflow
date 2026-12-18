//! A native review retirement races an actual Owner replacement. Only
//! the two test barriers take a row lock outside of the service.
use super::*;
use sqlx::PgPool;
use svc_workflow::{
    application::{
        provisioning::replace_owner, workflow_instance::assistance::bind_governance_child,
    },
    domain::{
        ids::{AssistanceCaseId, DomainId, PrincipalId, TransitionId, WorkflowInstanceId},
        provisioning::ReplaceOwnerCommand,
        workflow_instance::assistance::BindGovernanceChildCommand,
    },
    forum_sync::{run_once, ForumClient, OutboxReconcilerConfig},
};

#[path = "../authorized_actions_r4/managed_fixture.rs"]
#[allow(dead_code)]
mod child;

async fn change_owner(s: &FixtureState, owner: Uuid) {
    let answer = replace_owner(
        &s.pool,
        &ReplaceOwnerCommand {
            domain_id: DomainId::from_uuid(s.f.domain),
            new_owner_id: PrincipalId::from_uuid(owner),
        },
        &Uuid::new_v4().to_string(),
        "isolated-M5-review",
        &PrincipalId::from_uuid(s.f.coordinator),
    )
    .await
    .unwrap();
    assert_eq!(answer["newOwnerId"], json!(owner));
}

async fn retired_wake(s: &FixtureState, source: Uuid) -> (Uuid, Uuid) {
    let p = &s.pool;
    let owner = s.f.owner;
    let (version, terminal) = child::version(p, s.f.domain, owner, json!({"type":"object"})).await;
    sqlx::query(
        "UPDATE workflow_transition_definitions SET submission_schema=$2 WHERE transition_id=$1",
    )
    .bind(terminal)
    .bind(child::acceptance_schema())
    .execute(p)
    .await
    .unwrap();
    svc_workflow::application::definition_governance::governance_publish_version_with_actor(
        p,
        owner,
        "isolated-child",
        "isolated-test",
        version,
        None,
        common::admitting_gate(),
        None,
    )
    .await
    .unwrap();
    let work = native_create(s, version, "isolated-child-create", None, json!({}))
        .await
        .unwrap();
    let visit: Uuid = sqlx::query_scalar("SELECT visit_id FROM m5r_liveness WHERE instance_id=$1")
        .bind(source)
        .fetch_one(p)
        .await
        .unwrap();
    let case = child::request(p, owner, source, visit).await;
    let binding = bind_governance_child(
        p,
        BindGovernanceChildCommand {
            principal_id: PrincipalId::from_uuid(owner),
            idempotency_key: Uuid::new_v4().to_string(),
            command_schema_version: "v1".into(),
            assistance_case_id: AssistanceCaseId::from_uuid(case.assistance_case_id),
            governance_child_instance_id: WorkflowInstanceId::from_uuid(work),
            acceptance_transition_id: TransitionId::from_uuid(terminal),
            expected_workflow_state_version: 2,
        },
    )
    .await
    .unwrap();
    let proof = json!({"governanceAcceptance":{
        "bindingId":binding["bindingId"],
        "acceptanceContractDigest":binding["acceptanceContractDigest"],
        "sourceRequestPayloadDigest":binding["source"]["requestPayloadDigest"],
        "verdict":"ACCEPTED"
    }});
    svc_workflow::application::workflow_instance::execute_transition::execute_workflow_transition(
        p,
        common::admitting_gate(),
        svc_workflow::domain::workflow_instance::commands::ExecuteWorkflowTransitionCommand {
            principal_id: PrincipalId::from_uuid(owner),
            idempotency_key: Uuid::new_v4().to_string(),
            command_schema_version: "v1".into(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(work),
            expected_workflow_state_version: 1,
            transition_definition_id: TransitionId::from_uuid(terminal),
            submission_payload: Some(proof),
        },
    )
    .await
    .unwrap();

    // First replacement retires the old wake without draining its durable row.
    change_owner(s, s.f.agent).await;
    let id = uuid(&binding["bindingId"]);
    let outbox: Uuid = sqlx::query_scalar(
        "SELECT r.outbox_id FROM workflow_governance_child_reviews r
         JOIN workflow_outbox o USING(outbox_id)
         JOIN m5r_generations g ON g.instance_id=o.workflow_instance_id
         WHERE r.binding_id=$1 AND r.owner_principal_id=$2 AND r.retired_reason='OWNER_REPLACED'
           AND o.workflow_instance_id=$3 AND o.delivered_at IS NULL AND o.dead_lettered_at IS NULL",
    )
    .bind(id)
    .bind(owner)
    .bind(source)
    .fetch_one(p)
    .await
    .unwrap();
    // Leave only this review due. Do not acknowledge any live wake.
    sqlx::query(
        "UPDATE workflow_outbox SET next_attempt_at=now()+interval '1 hour'
                 WHERE outbox_kind='OWNER_ASSISTANCE_WAKE' AND outbox_id<>$1",
    )
    .bind(outbox)
    .execute(p)
    .await
    .unwrap();
    (id, outbox)
}

#[tokio::test]
async fn retired_review_and_owner_replacement_take_publication_before_business() {
    let s = &setup().await;
    provision(s).await;
    let j = job(s, 1).await;
    enable(s).await;
    let source = create(s, j, None).await;
    let (binding, outbox) = retired_wake(s, source).await;

    let mut domain_gate = s.pool.begin().await.unwrap();
    let domain_pid: i32 =
        sqlx::query_scalar("SELECT pg_backend_pid() FROM domains WHERE domain_id=$1 FOR UPDATE")
            .bind(s.f.domain)
            .fetch_one(&mut *domain_gate)
            .await
            .unwrap();
    let mut binding_gate = s.pool.begin().await.unwrap();
    let binding_pid: i32 = sqlx::query_scalar(
        "SELECT pg_backend_pid() FROM workflow_governance_child_bindings WHERE binding_id=$1 FOR UPDATE",
    ).bind(binding).fetch_one(&mut *binding_gate).await.unwrap();
    // No HTTP credentials or endpoint. A mistaken send would record a
    // failed attempt rather than the exact suppression asserted below.
    let worker = ForumClient::new(OutboxReconcilerConfig {
        forum: None,
        kick: None,
        owner_assistance_wake: Err("isolated disabled transport"),
        hr_escalation_wake: Ok(None),
        poll_interval_ms: 10,
    });
    let sequence = async {
        let reviewer = waiter_for(s, domain_pid).await;
        // At its FIRST wait for domains FOR SHARE, this very backend must
        // already own the global shared gate, the domain and the real root.
        let locked: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM pg_locks WHERE pid=$1 AND granted AND locktype='advisory'
                AND classid=51303 AND objid=1 AND mode='ShareLock')
              AND EXISTS(SELECT FROM pg_locks WHERE pid=$1 AND granted AND locktype='advisory'
                AND classid=51304 AND objid=hashtext($2::uuid::text)::oid AND mode='ExclusiveLock')"
        ).bind(reviewer).bind(s.f.domain).fetch_one(&s.pool).await.unwrap();
        assert!(locked, "owner read took business locks before publication");
        let root: Option<Uuid> = sqlx::query_scalar(
            "SELECT root_id FROM m5r_roots WHERE domain_id=$1 AND root_id=$2 FOR UPDATE SKIP LOCKED",
        ).bind(s.f.domain).bind(j.root).fetch_optional(&mut *domain_gate).await.unwrap();
        assert!(
            root.is_none(),
            "managed root must be pinned before business locks"
        );
        domain_gate.rollback().await.unwrap();
        // The worker now holds domains FOR SHARE and is waiting on the
        // binding. A second replacement must queue before its domains lock.
        assert_eq!(waiter_for(s, binding_pid).await, reviewer);
        let release = async {
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    let waiting: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT FROM pg_locks WHERE NOT granted AND locktype='advisory'
                         AND classid=51303 AND objid=1 AND mode='ExclusiveLock'
                         AND $1=ANY(pg_blocking_pids(pid)))"
                    ).bind(reviewer).fetch_one(&s.pool).await.unwrap();
                    if waiting { break; }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }).await.expect("replacement must wait for the review's global shared lock");
            binding_gate.rollback().await.unwrap();
        };
        tokio::join!(change_owner(s, s.f.owner), release);
    };
    let (sent, ()) = tokio::time::timeout(Duration::from_secs(12), async {
        tokio::join!(run_once(&s.pool, &worker), sequence)
    })
    .await
    .expect("retirement and replacement must complete without deadlock");
    assert_eq!(sent, 0);
    let retired: bool = sqlx::query_scalar(
        "SELECT o.delivered_at IS NOT NULL AND o.attempt_count=0
         AND o.last_error::jsonb->>'suppressed'='OWNER_REPLACED' AND r.retired_reason='OWNER_REPLACED'
         AND EXISTS(SELECT FROM workflow_governance_child_reviews n JOIN workflow_outbox next USING(outbox_id)
             WHERE n.binding_id=r.binding_id AND n.owner_principal_id=$2 AND n.retired_reason IS NULL
               AND n.outbox_id<>o.outbox_id AND next.delivered_at IS NULL)
         FROM workflow_outbox o JOIN workflow_governance_child_reviews r USING(outbox_id)
         WHERE o.outbox_id=$1"
    ).bind(outbox).bind(s.f.owner).fetch_one(&s.pool).await.unwrap();
    assert!(retired);
}
