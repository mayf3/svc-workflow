// Compiled in a disposable copy of the existing paths test crate only.
// Gates are external counterfactual inputs, not found or granted by this test.
// Each round discards all previous response state and reads from PostgreSQL.
async fn call_key(pool: &PgPool, task: &Task, c: &Current, e: &Value, op: &str) -> Result<i32, E> {
    let cmd = ExecuteWorkflowTransitionCommand {
        principal_id: PrincipalId::from_uuid(c.2.unwrap()),
        idempotency_key: op.to_owned(),
        command_schema_version: "v1".into(),
        workflow_instance_id: WorkflowInstanceId::from_uuid(task.root),
        expected_workflow_state_version: c.3,
        transition_definition_id: TransitionId::from_uuid(task.transitions[string(e, "key")]),
        submission_payload: Some(e["fixture"].clone()),
    };
    execute_workflow_transition(pool, common::admitting_gate(), cmd)
        .await
        .map(|r| r.workflow_state_version)
}

struct Origin {
    task: Task,
    assistance: Uuid,
    at_hold: Current,
    failed_operation: String,
    goal: &'static str,
    version: i32,
}
impl Origin {
    async fn held(&self, pool: &PgPool) -> bool {
        let s: String = sqlx::query_scalar(
            "SELECT status::text FROM workflow_assistance_cases
             WHERE assistance_case_id=$1 AND node_visit_id=$2 AND workflow_instance_id=$3",
        )
        .bind(self.assistance)
        .bind(self.at_hold.1)
        .bind(self.task.root)
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(matches!(s.as_str(), "RESOLVED" | "OWNER_PENDING"));
        s == "OWNER_PENDING"
    }

    async fn tick(&self, pool: &PgPool, ready: bool) -> &'static str {
        let t = &self.task;
        let c = t.current(pool).await;
        if self.held(pool).await {
            assert_eq!(c, self.at_hold);
            if !ready {
                return "held";
            }
            t.resolve_control(pool, &c, self.assistance).await;
            assert!(!self.held(pool).await);
            assert_eq!(t.current(pool).await.1, c.1);
            return "resolved";
        }
        assert!(ready);
        if c.0 == self.goal {
            return "stop";
        }
        assert!(c.2.is_some() && c.0 != "approval");
        let edge = t.edge(&c.0, false);
        if c.1 == self.at_hold.1 {
            // Test-only adversarial replays. Never retry an external publication.
            let cached = call_key(pool, t, &self.at_hold, edge, &self.failed_operation).await;
            assert!(
                matches!(cached, Err(E::AssistanceOpen)),
                "old denial {cached:?}"
            );
            let changed = call_key(pool, t, &c, edge, &self.failed_operation).await;
            assert!(
                matches!(changed, Err(E::IdempotencyConflict { .. })),
                "changed command {changed:?}"
            );
            let stale = call_key(pool, t, &self.at_hold, edge, &key()).await;
            assert!(
                matches!(stale, Err(E::WorkflowStateVersionConflict { .. })),
                "old visit {stale:?}"
            );
            assert_eq!(t.current(pool).await, c);
        }
        let op = key();
        // Two overlapping attempts at one local, fully bound Svc command.
        let (a, b) = tokio::join!(
            call_key(pool, t, &c, edge, &op),
            call_key(pool, t, &c, edge, &op)
        );
        let next = c.3 + 1;
        assert!(
            a.as_ref().ok() == Some(&next) || b.as_ref().ok() == Some(&next),
            "both failed {a:?} {b:?}"
        );
        for result in [a, b] {
            match result {
                Ok(version) => assert_eq!(version, next),
                Err(E::CommandStillProcessing) => {}
                Err(e) => panic!("concurrent replay {e:?}"),
            }
        }
        // Simulate both acknowledgments being lost. Re-read through the same key.
        assert_eq!(call_key(pool, t, &c, edge, &op).await.unwrap(), next);
        let now = t.current(pool).await;
        assert_eq!(now.0, edge["to"]);
        assert_eq!(now.3, next);
        let recorded:Vec<Value>=sqlx::query_scalar(
            "SELECT payload FROM workflow_submissions WHERE workflow_instance_id=$1 AND source_node_visit_id=$2")
            .bind(t.root).bind(c.1).fetch_all(pool).await.unwrap();
        assert_eq!(recorded, vec![edge["fixture"].clone()]);
        "commit"
    }
}

#[tokio::test]
async fn recovery_matrix() {
    let pool = common::create_pool().await;
    let private:bool=sqlx::query_scalar("SELECT inet_server_addr() IS NULL AND current_setting('listen_addresses')='' AND current_setting('port')='55439' AND current_setting('is_superuser')='off' AND current_user='unattended_fixture' AND (SELECT count(*)=44 FROM _sqlx_migrations WHERE success)").fetch_one(&pool).await.unwrap();
    assert!(private);
    let graphs: Value = serde_json::from_str(include_str!("all.json")).unwrap();
    for mask in 0u8..16 {
        let mut orders = Vec::new();
        for (g, v, cut, goal) in [
            ("repair9", 9, "step_2", "done"),
            ("article9", 9, "outline_review", "approval"),
            ("distribution7", 7, "waiting_authorization", "done"),
            ("distribution7", 7, "waiting_authorization", "done"),
        ] {
            let task = seed(&pool, graphs[g].clone(), v).await;
            loop {
                let c = task.current(&pool).await;
                if c.0 == cut {
                    break;
                }
                assert!(c.3 < 5);
                let edge = task.edge(&c.0, false);
                task.advance(&pool, &c, edge, edge["fixture"].clone()).await;
            }
            let assistance = task.request(&pool, &task.current(&pool).await).await;
            let at_hold = task.current(&pool).await;
            let failed_operation = key();
            let refusal = call_key(
                &pool,
                &task,
                &at_hold,
                task.edge(&at_hold.0, false),
                &failed_operation,
            )
            .await;
            assert!(matches!(refusal, Err(E::AssistanceOpen)));
            orders.push(Origin {
                task,
                assistance,
                at_hold,
                failed_operation,
                goal,
                version: v,
            });
        }
        let mut frames = Vec::new();
        for round in 0..=7 {
            let mut changes = vec!["init"; 4];
            if round > 0 {
                // Reverse order on alternating rounds. One slot per original.
                for offset in 0..4 {
                    let i = if round % 2 == 0 { 3 - offset } else { offset };
                    changes[i] = orders[i].tick(&pool, mask & (1 << i) != 0).await;
                }
            }
            let mut actual = Vec::new();
            for (i, o) in orders.iter().enumerate() {
                let node = o.task.current(&pool).await;
                actual.push(json!([
                    node.0,
                    node.3 - o.at_hold.3,
                    o.held(&pool).await,
                    node.0 == o.goal,
                    changes[i]
                ]));
                assert_eq!(o.version, if i < 2 { 9 } else { 7 });
            }
            frames.push(actual);
        }
        println!(
            "MATRIX {}",
            json!({"mask":mask,"frames":frames,"external":false})
        );
    }
    pool.close().await;
}
