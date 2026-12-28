use super::*;
use svc_workflow::application::definition::{commands::PublishVersion, DefinitionService};

#[tokio::test]
async fn both_storage_limits_are_needed() {
    let pool = common::create_pool().await;
    for (n, expected, outcome) in [
        (1, (106, 130), Classification::Compatible),
        (270000, (810103, 1080126), Classification::Unproven),
    ] {
        let schema = json!({"type":"object","required":["items"],"properties":{
            "items":{"type":"array","minItems":n,"items":{"type":"string"}}
        }});
        let payload = json!({"rootCauseNodeVisitId":"00000000-0000-4000-8000-000000000001",
                           "reasonCode":"x","reason":"x","items":vec!["";n]});
        let text = serde_json::to_string(&payload).unwrap();
        let sizes: (i32, i32) =
            sqlx::query_as("SELECT octet_length($1::text),pg_column_size($1::text::jsonb)")
                .bind(&text)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(sizes, expected);
        assert_eq!(
            assess(
                SemanticModelVersion::VisitActivation,
                TransitionEffect::Return,
                &Some(schema)
            )
            .unwrap()
            .classification,
            outcome
        );
    }
}

#[tokio::test]
async fn authorization_revision_and_replay_precede_locked_rejection() {
    let svc = Service::start().await;
    let draft = svc.draft().await;
    svc.replace(&draft, "private_return_key", original()).await;
    let before = svc.snapshot(draft.id).await;
    assert_eq!(before["approvals"], 0);
    let repo = svc.repository();
    let digest = svc.digest(draft.id).await;
    let denied = svc
        .send(
            "POST",
            &format!("{}/publish", draft.base),
            &svc.other,
            &key(),
            json!({"versionId":draft.id}),
        )
        .await;
    assert_eq!(denied.0, 404, "{denied:?}");
    assert_eq!(denied.1["error"]["code"], "definition_not_found");
    assert!(denied.1["error"].get("details").is_none());

    let stale = svc.publish(&draft, &key(), Some(&"0".repeat(64))).await;
    assert_eq!(stale.0, 409, "{stale:?}");
    assert_eq!(stale.1["error"]["code"], "revision_conflict");
    assert!(matches!(
        repo.publish_version(draft.id, &digest, svc.owner).await,
        Err(DefinitionError::InvalidLifecycleTransition)
    ));
    let direct = DefinitionService::new(svc.repository())
        .publish_version(
            PublishVersion {
                actor_principal_id: svc.owner,
                definition_version_id: draft.id,
                expected_revision: Some(digest.clone()),
            },
            AdmissionGate::disabled(),
        )
        .await;
    assert!(
        matches!(direct,Err(DefinitionError::GraphValidationFailed(ref errors))
                     if errors.len()==1 && errors[0].code=="INVALID_SUBMISSION_SCHEMA"),
        "{direct:?}"
    );

    let idem = key();
    let rejected = svc.publish(&draft, &idem, None).await;
    assert_blocked(&rejected);
    assert!(!rejected.1.to_string().contains("private_return_key"));
    assert_eq!(svc.publish(&draft, &idem, None).await, rejected);
    assert_eq!(svc.snapshot(draft.id).await, before);

    svc.replace(&draft, "private_return_key", repaired(true))
        .await;
    let fixed_digest = svc.digest(draft.id).await;
    assert_ne!(fixed_digest, digest);
    let after_edit = svc.snapshot(draft.id).await;
    // Same command hash, even though the stored graph has changed.
    assert_eq!(svc.publish(&draft, &idem, None).await, rejected);
    let changed = svc.publish(&draft, &idem, Some(&fixed_digest)).await;
    assert_eq!(changed.0, 409);
    assert_eq!(changed.1["error"]["code"], "idempotency_conflict");
    assert!(matches!(
        repo.publish_version(draft.id, &fixed_digest, svc.owner)
            .await,
        Err(DefinitionError::InvalidLifecycleTransition)
    ));
    assert_eq!(svc.snapshot(draft.id).await, after_edit);
    let fresh = key();
    let success = svc.publish(&draft, &fresh, Some(&fixed_digest)).await;
    assert_eq!(success.0, 200, "{success:?}");
    assert_eq!(success.1["digest"], fixed_digest);
    let live = svc.snapshot(draft.id).await;
    assert_eq!(live["version"]["version_status"], "PUBLISHED");
    assert_eq!(
        svc.publish(&draft, &fresh, Some(&fixed_digest)).await,
        success
    );
    assert_eq!(svc.publish(&draft, &idem, None).await, rejected);
    assert_eq!(svc.snapshot(draft.id).await, live);
}

#[tokio::test]
async fn a_draft_edit_while_the_writer_waits_cannot_carry_a_stale_pass() {
    let svc = Service::start().await;
    for simple in [false, true] {
        let draft = svc.draft().await;
        let prior = if simple { Value::Null } else { repaired(false) };
        svc.replace(&draft, "back", prior.clone()).await;
        let check = assess(
            SemanticModelVersion::VisitActivation,
            TransitionEffect::Return,
            &(!prior.is_null()).then_some(prior),
        )
        .unwrap();
        assert_eq!(
            check.classification,
            if simple {
                Classification::OutOfScope
            } else {
                Classification::Compatible
            }
        );
        let stale = svc.digest(draft.id).await;

        // Force the order with a real blocked lock acquisition, not a sleep.
        let mut edit = svc.pool.begin().await.unwrap();
        let pid: i32 = sqlx::query_scalar(
            "SELECT pg_backend_pid() FROM workflow_definition_versions
            WHERE definition_version_id=$1 FOR UPDATE",
        )
        .bind(draft.id)
        .fetch_one(&mut *edit)
        .await
        .unwrap();
        let changed = sqlx::query(
            "UPDATE workflow_transition_definitions SET submission_schema=$2
            WHERE definition_version_id=$1 AND transition_effect='RETURN'",
        )
        .bind(draft.id)
        .bind(original())
        .execute(&mut *edit)
        .await
        .unwrap();
        assert_eq!(changed.rows_affected(), 1);
        let repo = svc.repository();
        let (id, owner) = (draft.id, svc.owner);
        let pending = tokio::spawn(async move {
            if simple {
                repo.publish_version(id, &stale, owner).await
            } else {
                repo.atomic_publish(id, owner, &stale, None, AdmissionGate::disabled())
                    .await
            }
        });
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let waiting: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM pg_stat_activity
                    WHERE datname=current_database() AND $1=ANY(pg_blocking_pids(pid)))",
                )
                .bind(pid)
                .fetch_one(&svc.pool)
                .await
                .unwrap();
                if waiting {
                    break;
                }
                assert!(!pending.is_finished(), "publisher escaped the draft lock");
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("publisher reached version lock");
        edit.commit().await.unwrap();
        let outcome = pending.await.unwrap();
        if simple {
            assert!(
                matches!(outcome, Err(DefinitionError::InvalidLifecycleTransition)),
                "{outcome:?}"
            );
        } else {
            assert!(
                matches!(outcome, Err(DefinitionError::ConcurrentModification(_))),
                "{outcome:?}"
            );
        }
        let fixed = svc.digest(id).await;
        let locked = svc.snapshot(id).await;
        assert_eq!(locked["version"]["version_status"], "DRAFT");
        assert_blocked(&svc.publish(&draft, &key(), Some(&fixed)).await);
        assert_eq!(svc.snapshot(id).await, locked);
    }
}

#[tokio::test]
async fn both_publication_paths_leave_earlier_models_and_absent_schema_out_of_scope() {
    let svc = Service::start().await;
    for model in [1, 2, 3] {
        for simple in [false, true] {
            let draft = svc.draft_for(model).await;
            let mut graph = smv3_graph_with_schemas(draft.id);
            graph["transitions"][2]["submission_schema"] =
                if model == 3 { Value::Null } else { original() };
            if model == 1 {
                graph["nodes"][0]["node_type"] = json!("DRAFT");
                graph["nodes"][1]["node_type"] = json!("NORMAL");
                graph["nodes"][1]["metadata"] = json!({"readyContractExempt":true});
            }
            if model == 2 {
                for n in [0, 1] {
                    graph["nodes"][n]["node_type"] = json!("NORMAL");
                    graph["nodes"][n]
                        .as_object_mut()
                        .unwrap()
                        .remove("primary_advance_transition_key");
                }
            }
            svc.ok("PUT", &format!("{}/draft", draft.base), graph).await;
            let digest = svc.digest(draft.id).await;
            if simple {
                let published = svc
                    .repository()
                    .publish_version(draft.id, &digest, svc.owner)
                    .await
                    .unwrap();
                assert_eq!(
                    published.definition_digest.as_deref(),
                    Some(digest.as_str())
                );
            } else {
                let response = svc.publish(&draft, &key(), Some(&digest)).await;
                assert_eq!(response.0, 200, "model {model}: {response:?}");
            }
            let version = &svc.snapshot(draft.id).await["version"];
            assert_eq!(version["version_status"], "PUBLISHED");
            assert_eq!(version["semantic_model_version"], model);
        }
    }
}

#[tokio::test]
async fn check_every_return_even_when_another_edge_has_a_witness() {
    let svc = Service::start().await;
    let draft = svc.draft().await;
    let mut graph = smv3_graph_with_schemas(draft.id);
    let mut second = graph["transitions"][2].clone();
    second["transition_key"] = json!("second_return");
    second["submission_schema"] = original();
    graph["transitions"].as_array_mut().unwrap().push(second);
    for _ in 0..2 {
        svc.ok("PUT", &format!("{}/draft", draft.base), graph.clone())
            .await;
        let before = svc.snapshot(draft.id).await;
        assert_blocked(&svc.publish(&draft, &key(), None).await);
        assert_eq!(svc.snapshot(draft.id).await, before);
        graph["transitions"].as_array_mut().unwrap().swap(2, 3);
    }
    graph["transitions"][3]["submission_schema"] = repaired(false);
    svc.ok("PUT", &format!("{}/draft", draft.base), graph).await;
    assert_eq!(svc.publish(&draft, &key(), None).await.0, 200);
}

#[tokio::test]
async fn historical_diagnostics_and_unknown_outcomes_are_reconciled_by_original_key() {
    use svc_workflow::domain::definition::digest::compute_sha256;
    let svc = Service::start().await;
    for completed in [true, false] {
        let draft = svc.draft().await;
        svc.replace(&draft, "back", repaired(false)).await;
        let idem = key();
        let command = json!({"commandType":"DEFINITION_PUBLISH",
             "command":{"definitionVersionId":draft.id,"expectedRevision":null}});
        let hash = compute_sha256(&serde_json::to_vec(&command).unwrap());
        if completed {
            // Construct the previous catalog format independently of the live validator.
            let body = json!({"error":"graph_validation_failed","graphInputHash":hash,
                "details":{"truncated":false,"errors":[{"code":"INVALID_SUBMISSION_SCHEMA",
                "message":"Fix the transition submission schema using supported local references."}]}});
            sqlx::query("INSERT INTO workflow_command_receipts(command_id,principal_id,idempotency_key,
                command_type,request_hash,receipt_status,response_status,response_body,response_digest,completed_at)
                VALUES ($1,$2,$3,'DEFINITION_PUBLISH',$4,'COMPLETED',422,$5,$6,now())")
                .bind(Uuid::new_v4()).bind(svc.owner).bind(&idem).bind(&hash).bind(&body)
                .bind(compute_sha256(&serde_json::to_vec(&body).unwrap())).execute(&svc.pool).await.unwrap();
        } else {
            sqlx::query("INSERT INTO workflow_command_receipts(command_id,principal_id,idempotency_key,
                command_type,request_hash,receipt_status) VALUES ($1,$2,$3,'DEFINITION_PUBLISH',$4,'PROCESSING')")
                .bind(Uuid::new_v4()).bind(svc.owner).bind(&idem).bind(&hash).execute(&svc.pool).await.unwrap();
        }
        let before = svc.snapshot(draft.id).await;
        let response = svc.publish(&draft, &idem, None).await;
        if completed {
            assert_blocked(&response);
        } else {
            assert_eq!(response.0, 425, "{response:?}");
            assert_eq!(response.1["error"]["code"], "command_still_processing");
        }
        assert_eq!(svc.snapshot(draft.id).await, before);
    }
    // Simulate an unobserved response body after a real committing request.
    let draft = svc.draft().await;
    svc.replace(&draft, "back", repaired(true)).await;
    let idem = key();
    drop(
        svc.client
            .post(format!("{}{}/publish", svc.origin, draft.base))
            .bearer_auth(&svc.token)
            .header("idempotency-key", &idem)
            .json(&json!({"versionId":draft.id}))
            .send()
            .await
            .unwrap(),
    );
    let committed = svc.snapshot(draft.id).await;
    assert_eq!(committed["version"]["version_status"], "PUBLISHED");
    let response = svc.publish(&draft, &idem, None).await;
    assert_eq!(response.0, 200);
    assert_eq!(
        response.1["digest"],
        committed["version"]["definition_digest"]
    );
    assert_eq!(svc.snapshot(draft.id).await, committed);
}
