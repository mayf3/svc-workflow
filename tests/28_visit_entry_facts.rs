//! CTR-VAI-004/012. Compare production event bytes with the PostgreSQL row
//! and the completed command after a real idempotent replay.
mod common;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use svc_workflow::application::workflow_instance::create::create_workflow_instance;
use svc_workflow::domain::{
    definition::digest::compute_json_digest,
    enums::WorkflowExecutionClass,
    ids::{DefinitionVersionId, DomainId, PrincipalId},
    workflow_instance::{
        commands::CreateWorkflowInstanceCommand, events::InstanceCreatedEventData,
    },
};
use uuid::Uuid;

/// The smallest valid single-step definition for each of the three models.
async fn definition(pool: &PgPool, domain: Uuid, model: i16) -> (Uuid, Uuid) {
    let definition = Uuid::new_v4();
    let version = Uuid::new_v4();
    let start = Uuid::new_v4();
    let end = Uuid::new_v4();
    let edge = Uuid::new_v4();
    let kind = match model {
        1 => "DRAFT",
        2 => "NORMAL",
        3 => "TASK",
        _ => unreachable!(),
    };
    sqlx::query(
        "INSERT INTO workflow_definitions (workflow_definition_id,domain_id,definition_key,display_name)
         VALUES ($1,$2,$3,'Entry')",
    )
    .bind(definition).bind(domain).bind(format!("entry-{definition}"))
    .execute(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO workflow_definition_versions
         (definition_version_id,workflow_definition_id,version_number,version_status,semantic_model_version)
         VALUES ($1,$2,1,'DRAFT',$3)",
    )
    .bind(version).bind(definition).bind(model).execute(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO workflow_node_definitions
         (node_id,definition_version_id,node_key,display_name,order_index,node_type,assignee_ref_type)
         VALUES ($1,$2,'start','Start',0,$3::node_type,'WORKFLOW_CREATOR'),
                ($4,$2,'done','Done',1,'TERMINAL',NULL)",
    )
    .bind(start).bind(version).bind(kind).bind(end).execute(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO workflow_transition_definitions
         (transition_id,definition_version_id,transition_key,display_name,source_node_id,target_node_id,transition_effect)
         VALUES ($1,$2,'finish','Finish',$3,$4,'ADVANCE')",
    )
    .bind(edge).bind(version).bind(start).bind(end).execute(pool).await.unwrap();
    sqlx::query(
        "UPDATE workflow_node_definitions SET primary_advance_transition_id=$1 WHERE node_id=$2",
    )
    .bind(edge)
    .bind(start)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE workflow_definition_versions SET version_status='PUBLISHED' WHERE definition_version_id=$1")
        .bind(version).execute(pool).await.unwrap();
    (version, start)
}

async fn check_event(model: i16, agent: bool) {
    let pool = common::create_pool().await;
    let (human, domain) = common::seed_principal_domain_with_owner(&pool).await;
    let creator = if agent {
        common::seed_domain_member(&pool, domain, true).await
    } else {
        human
    };
    let (version, start) = definition(&pool, domain, model).await;
    let command = CreateWorkflowInstanceCommand {
        principal_id: PrincipalId::from_uuid(creator),
        idempotency_key: Uuid::new_v4().to_string(),
        command_schema_version: "v1".into(),
        execution_class: WorkflowExecutionClass::Business,
        domain_id: DomainId::from_uuid(domain),
        definition_version_id: DefinitionVersionId::from_uuid(version),
        external_reference: None,
        external_url: None,
        metadata: json!({}),
        context_payload: json!({"fixture":"private"}),
    };
    let result = create_workflow_instance(&pool, common::admitting_gate(), command.clone())
        .await
        .unwrap();
    let replay = create_workflow_instance(&pool, common::admitting_gate(), command)
        .await
        .unwrap();
    assert_eq!(replay.workflow_instance_id, result.workflow_instance_id);
    assert_eq!(replay.current_node_visit_id, result.current_node_visit_id);
    assert_eq!(
        (replay.event_sequence, replay.workflow_state_version),
        (1, 1)
    );

    let events: Vec<(Value, String, Uuid, Uuid)> = sqlx::query_as(
        "SELECT event_data,event_data_digest,target_node_visit_id,command_id
           FROM workflow_events WHERE workflow_instance_id=$1 AND event_type='INSTANCE_CREATED'",
    )
    .bind(result.workflow_instance_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(events.len(), 1);
    let (event, digest, visit, command_id) = events.into_iter().next().unwrap();
    assert_eq!(visit, result.current_node_visit_id);
    assert_eq!(digest, compute_json_digest(&event).unwrap());

    let mut expected = json!({
        "definition_version_id":version,
        "definition_digest":"",
        "initial_node_id":start,
        "assignee_resolution_type":"WORKFLOW_CREATOR"
    });
    type Activation = (Uuid, String, DateTime<Utc>, Option<DateTime<Utc>>, bool);
    let activations:Vec<Activation>=sqlx::query_as(
        "SELECT a.activation_id,a.activation_kind::text,a.activation_at,a.initial_next_eligible_at,a.xmin=e.xmin
           FROM workflow_activations a JOIN workflow_events e USING(workflow_instance_id,command_id)
          WHERE a.node_visit_id=$1 AND a.command_id=$2 AND a.owner_principal_id=$3",
    )
    .bind(visit).bind(command_id).bind(creator).fetch_all(&pool).await.unwrap();
    if model == 3 {
        assert_eq!(activations.len(), 1);
        let (id, kind, at, due, same_tx) = activations.into_iter().next().unwrap();
        assert!(same_tx);
        assert_eq!(
            kind,
            if agent {
                "DISPATCH_INTENT"
            } else {
                "HUMAN_WORK_ITEM"
            }
        );
        assert_eq!(due, agent.then_some(at));
        assert!(event.get("activationId").is_some(), "missing activationId");
        assert!(
            event.get("activationKind").is_some(),
            "missing activationKind"
        );
        assert!(
            event.get("initialNextEligibleAt").is_some(),
            "missing initialNextEligibleAt (null required for human)"
        );
        expected["activationId"] = json!(id);
        expected["activationKind"] = json!(kind);
        expected["initialNextEligibleAt"] = json!(due);
    } else {
        assert!(activations.is_empty());
    }
    assert_eq!(event, expected);
    let decoded: InstanceCreatedEventData = serde_json::from_value(event.clone()).unwrap();
    assert_eq!(serde_json::to_value(decoded).unwrap(), event);
}

#[tokio::test]
async fn entry_agent_event_tracks_stored_activation() {
    check_event(3, true).await;
}

#[tokio::test]
async fn entry_person_event_includes_explicit_null() {
    check_event(3, false).await;
}

#[tokio::test]
async fn entry_historical_models_keep_original_fields() {
    check_event(1, false).await;
    check_event(2, false).await;
}

/// Both authorship boundaries must check the edge's source, including a
/// pre-existing draft persisted before the stricter validation was installed.
async fn check_borrowed_primary(at_publish: bool) {
    use svc_workflow::application::definition::{commands::*, DefinitionService};
    use svc_workflow::domain::definition::error::DefinitionError;
    use svc_workflow::store::postgres::definition_repository::PgDefinitionRepository;

    let pool = common::create_pool().await;
    let (owner, domain) = common::seed_principal_domain_with_owner(&pool).await;
    let service = DefinitionService::new(PgDefinitionRepository::new(pool.clone()));
    let def = service
        .create_definition(CreateDefinition {
            actor_principal_id: owner,
            owner_domain_id: domain,
            definition_key: format!("contract-{}", Uuid::new_v4()),
            display_name: "Entry".into(),
            description: None,
            metadata: None,
        })
        .await
        .unwrap();
    let version = service
        .create_draft_version(CreateDraftVersion {
            actor_principal_id: owner,
            workflow_definition_id: def.id.into_uuid(),
            context_schema: None,
            json_schema_dialect: None,
            validator_version: None,
            metadata: None,
            semantic_model_version: 3,
        })
        .await
        .unwrap()
        .id
        .into_uuid();
    let node = |key: &str, index: i32, primary: Option<&str>| RawNodeDefinition {
        node_key: key.into(),
        display_name: key.into(),
        order_index: index,
        node_type: if primary.is_some() {
            "TASK"
        } else {
            "TERMINAL"
        }
        .into(),
        assignee_ref_type: primary.map(|_| "WORKFLOW_CREATOR".into()),
        fixed_principal_id: None,
        assignee_input_key: None,
        instructions: None,
        primary_advance_transition_key: primary.map(str::to_string),
        metadata: None,
    };
    let edge = |key: &str, src: &str, dst: &str| RawTransitionDefinition {
        transition_key: key.into(),
        display_name: key.into(),
        source_node_key: src.into(),
        target_node_key: dst.into(),
        transition_effect: "ADVANCE".into(),
        submission_schema: None,
        metadata: None,
    };
    let valid = ReplaceDraftGraph {
        actor_principal_id: owner,
        definition_version_id: version,
        context_schema: None,
        nodes: vec![
            node("first", 0, Some("send")),
            node("review", 1, Some("finish")),
            node("done", 2, None),
        ],
        transitions: vec![
            edge("finish", "review", "done"),
            edge("send", "first", "review"),
        ],
    };
    service.replace_draft_graph(valid.clone()).await.unwrap();
    let read = || {
        sqlx::query_as::<_,(String,Uuid,String)>(
        "SELECT v.version_status::text,n.node_id,t.transition_key
           FROM workflow_definition_versions v JOIN workflow_node_definitions n USING(definition_version_id)
           JOIN workflow_transition_definitions t ON t.transition_id=n.primary_advance_transition_id
          WHERE v.definition_version_id=$1 AND n.node_key='first'"
    ).bind(version).fetch_one(&pool)
    };
    let original = read().await.unwrap();
    assert_eq!(original.2, "send");
    let result = if at_publish {
        let changed=sqlx::query(
            "UPDATE workflow_node_definitions SET primary_advance_transition_id=
             (SELECT transition_id FROM workflow_transition_definitions WHERE definition_version_id=$1 AND transition_key='finish')
             WHERE node_id=$2"
        ).bind(version).bind(original.1).execute(&pool).await.unwrap();
        assert_eq!(changed.rows_affected(), 1);
        service
            .publish_version(
                PublishVersion {
                    actor_principal_id: owner,
                    definition_version_id: version,
                    expected_revision: None,
                },
                common::admitting_gate(),
            )
            .await
            .map(|_| ())
    } else {
        let mut invalid = valid;
        invalid.nodes[0].primary_advance_transition_key = Some("finish".into());
        service.replace_draft_graph(invalid).await
    };
    assert!(
        matches!(result,Err(DefinitionError::GraphValidationFailed(ref errors))
        if errors.iter().any(|e|e.code=="v1_primary_advance_invalid")),
        "expected isolated primary ownership error, got {result:?}"
    );
    let after = read().await.unwrap();
    assert_eq!(
        after,
        (
            "DRAFT".into(),
            original.1,
            if at_publish { "finish" } else { "send" }.into()
        )
    );
}

#[tokio::test]
async fn entry_reject_borrowed_primary_on_replace() {
    check_borrowed_primary(false).await;
}

#[tokio::test]
async fn entry_reject_borrowed_primary_on_publish() {
    check_borrowed_primary(true).await;
}
