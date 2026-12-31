//! Store-side manual recovery with a typed, directly authorized caller.
//! The ordinary HTTP verifier remains machine-only. This test grants no
//! credential and does not claim that a human issuer has been deployed.
use super::*;
use sqlx::postgres::PgPoolOptions;

#[tokio::test]
async fn manual_rearm_requires_same_human_authority_generation_and_unsettled_key() {
    let url = std::env::var("TEST_DATABASE_URL").expect("an isolated PostgreSQL 16 test database");
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .unwrap();
    sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    // Start at an escalation. All identities and facts exist in this session
    // only. Use native command, authority, audit and deferred pairing checks.
    let [actor, domain, a, b, va, vb, edge, wake, up, output] =
        std::array::from_fn(|_| Uuid::new_v4());
    let body = json!({"i":"upstreamInstanceId","v":"sourceDefinitionVersionId",
          "accept":"acceptanceId","digest":"artifactSha256"});
    for name in [
        "domains",
        "principals",
        "domain_role_bindings",
        "workflow_m5_epochs",
        "workflow_definitions",
        "workflow_definition_versions",
        "workflow_subscriptions",
        "workflow_wake_ledger",
        "workflow_outbox",
        "workflow_command_receipts",
        "m5r_audits",
    ] {
        sqlx::query(&format!(
            "CREATE TEMP TABLE {name} AS TABLE public.{name} WITH NO DATA"
        ))
        .execute(&pool)
        .await
        .unwrap();
    }
    let seed = format!(
        r#"
      CREATE UNIQUE INDEX on pg_temp.workflow_command_receipts(principal_id,idempotency_key);
      ALTER TABLE pg_temp.m5r_audits ALTER COLUMN created_at SET DEFAULT clock_timestamp();
      INSERT INTO pg_temp.domains(domain_id,enabled) VALUES ('{domain}',true);
      INSERT INTO pg_temp.principals(principal_id,principal_type,enabled) VALUES ('{actor}','HUMAN',true);
      INSERT INTO pg_temp.domain_role_bindings(domain_id,principal_id,role_key,enabled)
        VALUES ('{domain}','{actor}','DOMAIN_OWNER',true);
      INSERT INTO pg_temp.workflow_m5_epochs(domain_id,eligibility_epoch) VALUES ('{domain}',7);
      INSERT INTO pg_temp.workflow_definitions(workflow_definition_id,domain_id,archived)
        VALUES ('{a}','{domain}',false),('{b}','{domain}',false);
      INSERT INTO pg_temp.workflow_definition_versions(workflow_definition_id,definition_version_id,
           version_status,semantic_model_version,definition_digest,context_schema)
        SELECT d.workflow_definition_id,CASE WHEN d.workflow_definition_id='{a}' THEN '{va}'::uuid ELSE '{vb}'::uuid END,
          'PUBLISHED',3,repeat('a',64),'{{"type":"object","x-workflow-wake-level":0}}'::jsonb
          FROM pg_temp.workflow_definitions d;
      INSERT INTO pg_temp.workflow_subscriptions(subscription_id,domain_id,source_definition_id,target_definition_id,
          source_definition_version_id,target_definition_version_id,source_digest,target_digest,
          created_by_principal_id,eligibility_epoch,payload_template,enabled,mode,generation)
        VALUES ('{edge}','{domain}','{a}','{b}','{va}','{vb}',repeat('a',64),repeat('a',64),
          '{actor}',7,'{body}'::jsonb,true,'ACTIVE',5);
      INSERT INTO pg_temp.workflow_wake_ledger(wake_id,outbox_id,subscription_id,subscription_generation,
          upstream_instance_id,generation,mode,attempt_count,state,reason)
        VALUES ('{wake}','{output}','{edge}',5,'{up}',1,'ACTIVE',3,'ESCALATED','RETRIES_EXHAUSTED');
      INSERT INTO pg_temp.workflow_outbox(outbox_id,outbox_kind,workflow_instance_id,event_key,payload,attempt_count,
          last_error,dead_lettered_at)
        VALUES ('{output}','CROSS_WORKFLOW_WAKE','{up}','wake:{wake}','{{"wakeId":"{wake}"}}'::jsonb,3,
          'RETRIES_EXHAUSTED',clock_timestamp());
      CREATE TRIGGER same_identity BEFORE UPDATE ON pg_temp.workflow_wake_ledger
        FOR EACH ROW EXECUTE FUNCTION wf_pin_wake();
      CREATE CONSTRAINT TRIGGER ledger_pair AFTER UPDATE ON pg_temp.workflow_wake_ledger
        DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION wf_wake_pair();
      CREATE CONSTRAINT TRIGGER output_pair AFTER UPDATE ON pg_temp.workflow_outbox
        DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION wf_wake_pair();
    "#
    );
    sqlx::raw_sql(&seed).execute(&pool).await.unwrap();
    let human = Caller {
        actor,
        direct: true,
        human: true,
        scoped: true,
        writes: true,
    };
    let invoke = |who, key: &str, n: i64| {
        execute(
            &pool,
            who,
            Some(Request::Rearm(wake)),
            Some(json!({"expectedGeneration":n})),
            Some(key.to_owned()),
        )
    };
    assert_eq!(
        invoke(
            Caller {
                human: false,
                ..human
            },
            "wrong-type",
            1
        )
        .await,
        Err(Problem::Invisible)
    );
    assert_eq!(
        invoke(
            Caller {
                direct: false,
                ..human
            },
            "proxy",
            1
        )
        .await,
        Err(Problem::Forbidden)
    );
    assert_eq!(invoke(human, "stale", 2).await, Err(Problem::Conflict));
    let answer = invoke(human, "owner", 1).await.unwrap();
    assert_eq!(
        answer,
        json!({"wakeId":wake,"generation":2,"state":"ARMED"})
    );
    assert_eq!(invoke(human, "owner", 1).await, Ok(answer));
    assert_eq!(invoke(human, "owner", 2).await, Err(Problem::Conflict));
    assert_eq!(invoke(human, "other", 1).await, Err(Problem::Conflict));
    let row: (Uuid, i64, i32, i32, bool) = sqlx::query_as(
        "SELECT w.outbox_id,w.generation,w.attempt_count,
         o.attempt_count,o.dead_lettered_at IS NULL AND o.delivered_at IS NULL
         FROM pg_temp.workflow_wake_ledger w JOIN pg_temp.workflow_outbox o USING(outbox_id)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row, (output, 2, 0, 0, true));
    sqlx::query("UPDATE pg_temp.domain_role_bindings SET enabled=false")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(invoke(human, "owner", 1).await, Err(Problem::Invisible));
}
