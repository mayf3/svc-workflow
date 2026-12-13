// Extra test included only in a disposable archived test module.
// No service binary, product file, command schema or migration changes.
#[tokio::test]
async fn independent_pending_observations() {
    use svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::reconcile::reconcile_pending;
    for mask in 0..8 {
        let approved = mask & 1 != 0;
        let processor = mask & 2 != 0;
        let current = mask & 4 != 0;
        let p = pool().await;
        let (owner, domain, pm, source, _, _) = policy_fixture(&p).await;
        let mut no_actor_denied = false;
        let actual = if approved {
            source
        } else {
            // A definition that declares a policy without its required
            // actor fails at publication. Keep that negative control.
            let err = publish(&p, owner, source, None, "missing-actor")
                .await
                .unwrap_err();
            no_actor_denied = matches!(err,
                svc_workflow::application::definition_governance::DefinitionGovernanceError::DefinitionNotFound);
            assert!(no_actor_denied);
            let schema: Value = sqlx::query_scalar(
                "SELECT context_schema - 'x-workflow-owner-obligation-v1'
                 FROM workflow_definition_versions WHERE definition_version_id=$1",
            )
            .bind(source)
            .fetch_one(&p)
            .await
            .unwrap();
            version(&p, domain, owner, schema).await.0
        };
        publish(&p, owner, actual, approved.then_some(pm), "source")
            .await
            .unwrap();
        let root = create(
            &p,
            owner,
            domain,
            actual,
            json!({"ownerIntakeContext":{}, "ownerReviewContext":{}}),
        )
        .await
        .unwrap();
        let case = request(
            &p,
            owner,
            root.workflow_instance_id,
            root.current_node_visit_id,
        )
        .await;
        let before: (String, i64, i64) = sqlx::query_as(
            "SELECT c.status,
             (SELECT count(*) FROM workflow_owner_obligation_intents i
              WHERE i.kind='INTAKE' AND i.case_id=c.assistance_case_id),
             (SELECT count(*) FROM workflow_outbox o
              WHERE o.outbox_kind='OWNER_ASSISTANCE_WAKE'
              AND o.payload->>'assistanceCaseId'=c.assistance_case_id::text
              AND o.payload->>'workflowInstanceId'=c.workflow_instance_id::text)
             FROM workflow_assistance_cases c WHERE c.assistance_case_id=$1",
        )
        .bind(case.assistance_case_id)
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(before.0, "OWNER_PENDING");
        let mut errors = vec![];
        for i in 0..3 {
            let result = adopt(
                &p,
                owner,
                case.assistance_case_id,
                case.node_visit_id,
                if current { 2 } else { 1 },
                &format!("probe-{i}"),
            )
            .await;
            errors.push(result.unwrap_err().code());
        }
        assert!(errors.iter().all(|x| *x == errors[0]));
        for _ in 0..3 {
            let actor = if processor { pm } else { owner };
            reconcile_pending(&p, actor, crate::common::admitting_gate())
                .await
                .unwrap();
        }
        let after: (String, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT c.status,
             (SELECT count(*) FROM workflow_owner_obligation_intents i
              WHERE i.kind='INTAKE' AND i.case_id=c.assistance_case_id),
             (SELECT count(*) FROM workflow_owner_managed_instances m
              WHERE m.kind='INTAKE' AND m.case_id=c.assistance_case_id),
             (SELECT count(*) FROM workflow_owner_obligation_intents i
              WHERE i.kind='INTAKE' AND i.case_id=c.assistance_case_id AND i.state='STOPPED'),
             (SELECT count(*) FROM workflow_submissions s
              WHERE s.workflow_instance_id=c.workflow_instance_id AND s.source_node_visit_id=c.node_visit_id)
             FROM workflow_assistance_cases c WHERE c.assistance_case_id=$1")
            .bind(case.assistance_case_id).fetch_one(&p).await.unwrap();
        println!(
            "OBSERVE {}",
            json!({
                "mask":mask, "deniedControl": no_actor_denied, "before":before, "after":after,
                "adoptError":errors[0], "newKeys":errors.len(), "sweeps":3
            })
        );
        p.close().await;
    }
}
