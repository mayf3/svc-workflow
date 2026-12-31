//! A single observable holder even when renewal is not authorized.
use super::*;

pub(super) async fn budget(pool: &PgPool, id: Uuid) -> i32 {
    sqlx::query_scalar(
        "SELECT recovery_remaining FROM workflow_custody WHERE workflow_instance_id=$1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn holder(pool: &PgPool, id: Uuid) -> (String, Uuid, String, String) {
    let rows: Vec<_> = sqlx::query_as(
        "SELECT role, holder_id, trigger_kind, reason FROM workflow_custody
         WHERE workflow_instance_id=$1 AND isfinite(since) AND isfinite(next_trigger_at)",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    rows.into_iter().next().unwrap()
}

#[tokio::test]
async fn no_orphan_or_hidden_terminal_and_no_renewal_by_observation() {
    let (pool, r) = fixture(EffectEvidence::EffectUnknown).await;
    let id = r.workflow_instance_id;
    let (role, holder_id, trigger, reason) = holder(&pool, id).await;
    assert_eq!(
        (role.as_str(), trigger.as_str(), reason.as_str()),
        ("AG", "SLA", "CHECK_PROGRESS")
    );
    let exact:bool=sqlx::query_scalar(
        "SELECT holder_id=a.owner_principal_id AND next_trigger_at=greatest(since,dispatch_eligible_at)+interval '30 minutes'
           FROM workflow_custody JOIN workflow_activations a USING(activation_id) WHERE a.workflow_instance_id=$1")
        .bind(id).fetch_one(&pool).await.unwrap();
    assert!(exact);
    assert_ne!(holder_id, id);
    let failure = insert(&pool, &r).await;
    expire(&pool, failure).await;
    let before = holder(&pool, id).await;
    assert_eq!(
        before,
        ("SY".into(), id, "LEASE".into(), "RECONCILE".into())
    );
    let stats = responsibility_worker::tick(&pool).await;
    assert!(stats.custody_overdue.unwrap().2 >= 1);
    assert_eq!(holder(&pool, id).await, before);
    assert_eq!(budget(&pool, id).await, 2);
    let case = owner_case(&pool, &r).await;
    let (role, owner, kind, _) = holder(&pool, id).await;
    assert_eq!((role.as_str(), kind.as_str()), ("OW", "WAKE"));
    let bound: bool = sqlx::query_scalar(
        "SELECT c.next_trigger_at=a.created_at+interval '1 hour' FROM workflow_custody c
         JOIN workflow_assistance_cases a USING(assistance_case_id) WHERE a.assistance_case_id=$1",
    )
    .bind(case)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(bound);
    common::set_principal_enabled(&pool, owner, false).await;
    assert_eq!(
        holder(&pool, id).await,
        ("SY".into(), id, "LEASE".into(), "OWNER_MISSING".into())
    );
    assert_eq!(
        sqlx::query_scalar::<_, Uuid>(
            "SELECT assistance_case_id FROM workflow_custody WHERE workflow_instance_id=$1"
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        case
    );
    responsibility_worker::tick(&pool).await;
    assert!(wake_keys(&pool, id).await.is_empty());
    common::set_principal_enabled(&pool, owner, true).await;
    let (a, b) = tokio::join!(
        responsibility_worker::tick(&pool),
        responsibility_worker::tick(&pool)
    );
    assert!(a.custody_overdue.is_some() && b.custody_overdue.is_some());
    assert_eq!(wake_keys(&pool, id).await.len(), 1);
    assert_eq!(budget(&pool, id).await, 1);
    assert_eq!(holder(&pool, id).await.0, "OW");
    assert!(rewinds(&pool, r.dispatch_intent_id.unwrap())
        .await
        .is_empty());
}

#[tokio::test]
async fn missing_current_coordinates_and_no_pre_upgrade_credit() {
    let (pool, r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    let id = r.workflow_instance_id;
    let responsibility = insert(&pool, &r).await;
    expire(&pool, responsibility).await;
    // Exact pre-0053 shape. Neither a scan nor a registration creates credit for a legacy instance.
    sqlx::query("DELETE FROM workflow_custody_credit WHERE workflow_instance_id=$1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    responsibility_worker::tick(&pool).await;
    assert_eq!(budget(&pool, id).await, 0);
    assert_eq!(holder(&pool, id).await.3, "RECOVERY_EXHAUSTED");
    assert!(!responsibility_chain::rewind_original_eligibility(
        &pool,
        responsibility,
        "caller",
        Uuid::new_v4()
    )
    .await
    .unwrap());
    sqlx::query(
        "UPDATE workflow_instances SET current_node_visit_id=NULL WHERE workflow_instance_id=$1",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        holder(&pool, id).await,
        ("SY".into(), id, "LEASE".into(), "ACTIVATION_GAP".into())
    );
    sqlx::query("UPDATE workflow_instances SET cancelled=true WHERE workflow_instance_id=$1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM workflow_custody WHERE workflow_instance_id=$1"
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        0
    );
}

#[tokio::test]
async fn two_total_not_two_per_key_even_across_competing_writers() {
    let (pool, r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    let id = r.workflow_instance_id;
    let record = insert(&pool, &r).await;
    let a = r.dispatch_intent_id.unwrap();
    let rewind =
        |key| responsibility_chain::rewind_original_eligibility(&pool, record, "caller", key);
    let first = Uuid::new_v4();
    let (one, two) = tokio::join!(rewind(first), rewind(first));
    assert!(one.unwrap() && two.unwrap());
    assert_eq!(budget(&pool, id).await, 1);
    let (left, right) = tokio::join!(rewind(Uuid::new_v4()), rewind(Uuid::new_v4()));
    assert_ne!(left.unwrap(), right.unwrap());
    assert_eq!(budget(&pool, id).await, 0);
    assert!(rewind(first).await.unwrap());
    assert!(!rewind(Uuid::new_v4()).await.unwrap());
    assert_eq!(rewinds(&pool, a).await.len(), 2);
    assert_eq!(state(&pool, record).await.3, 2);
    assert_eq!(holder(&pool, id).await.3, "RECOVERY_EXHAUSTED");
}

#[tokio::test]
async fn locked_spend_respects_domain_time_execution_and_conflicting_effects() {
    for guard in ["domain", "class", "time", "case", "effect"] {
        let (pool, mut r) = fixture(EffectEvidence::TrustedNotExecuted).await;
        let id = r.workflow_instance_id;
        let activation = r.dispatch_intent_id.unwrap();
        let record = insert(&pool, &r).await;
        expire(&pool, record).await;
        match guard {
            "domain" => {
                let domain: Uuid = sqlx::query_scalar(
                    "SELECT domain_id FROM workflow_instances WHERE workflow_instance_id=$1",
                )
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
                common::set_domain_enabled(&pool, domain, false).await;
            }
            "class" => nonbusiness(&pool, id).await,
            "time" => {
                sqlx::query("INSERT INTO workflow_dispatch_eligibility_events
                    (eligibility_event_id,activation_id,previous_next_eligible_at,new_next_eligible_at,cause_class,command_id)
                    SELECT gen_random_uuid(),activation_id,initial_next_eligible_at,now()+interval '1 hour',
                       'SCHEDULER_DEFER',gen_random_uuid() FROM workflow_activations WHERE activation_id=$1")
                    .bind(activation).execute(&pool).await.unwrap();
            }
            "case" => {
                owner_case(&pool, &r).await;
            }
            _ => {
                r.effect_evidence = EffectEvidence::EffectObserved;
                insert(&pool, &r).await;
            }
        }
        responsibility_worker::tick(&pool).await;
        assert!(rewinds(&pool, activation).await.is_empty(), "{guard}");
        assert_eq!(budget(&pool, id).await, 2, "{guard}");
        assert_eq!(state(&pool, record).await.1, 0);
    }
}

#[tokio::test]
async fn every_remaining_balance_and_evidence_class_through_the_real_rewind() {
    for available in 0..=2 {
        for evidence in [
            EffectEvidence::TrustedNotExecuted,
            EffectEvidence::EffectUnknown,
            EffectEvidence::EffectObserved,
            EffectEvidence::MissingPreconditionOrAuth,
        ] {
            let (pool, r) = fixture(evidence).await;
            let id = r.workflow_instance_id;
            let record = insert(&pool, &r).await;
            sqlx::query(
                "UPDATE workflow_custody_credit SET remaining=$2 WHERE workflow_instance_id=$1",
            )
            .bind(id)
            .bind(available as i16)
            .execute(&pool)
            .await
            .unwrap();
            let key = Uuid::new_v4();
            let expected = available > 0 && evidence == EffectEvidence::TrustedNotExecuted;
            for _ in 0..2 {
                let actual =
                    responsibility_chain::rewind_original_eligibility(&pool, record, "caller", key)
                        .await
                        .unwrap();
                assert_eq!(actual, expected);
                assert_eq!(budget(&pool, id).await, available - i32::from(expected));
            }
            assert_eq!(
                rewinds(&pool, r.dispatch_intent_id.unwrap()).await.len(),
                usize::from(expected)
            );
        }
    }
}

#[tokio::test]
async fn closed_write_gate_observes_without_taking_over_or_spending() {
    let (pool, r) = fixture(EffectEvidence::TrustedNotExecuted).await;
    let (other, w) = fixture(EffectEvidence::EffectUnknown).await;
    owner_case(&other, &w).await;
    let a = insert(&pool, &r).await;
    let b = insert(&other, &w).await;
    expire(&pool, a).await;
    expire(&other, b).await;
    let stats = responsibility_worker::tick_with_gate(&pool, false).await;
    assert_eq!(
        (
            stats.taken_over,
            stats.rewound,
            stats.wakes_emitted,
            stats.errors
        ),
        (0, 0, 0, 0)
    );
    assert!(stats.custody_overdue.unwrap().2 >= 1);
    for (data, row) in [(&r, a), (&w, b)] {
        assert_eq!(budget(&pool, data.workflow_instance_id).await, 2);
        assert_eq!(state(&pool, row).await, ("open".into(), 0, None, 0));
        assert!(rewinds(&pool, data.dispatch_intent_id.unwrap())
            .await
            .is_empty());
        assert!(wake_keys(&pool, data.workflow_instance_id).await.is_empty());
    }
    let enabled = responsibility_worker::tick_with_gate(&pool, true).await;
    assert!(enabled.rewound >= 1 && enabled.wakes_emitted >= 1);
    assert_eq!(budget(&pool, r.workflow_instance_id).await, 1);
    assert_eq!(budget(&pool, w.workflow_instance_id).await, 1);
}
