//! Use the native definition, create and execute commands. In particular a
//! product delivery is not a hand-inserted terminal status or invented URL.
use crate::{common, fixture, FixtureState};
use serde_json::{json, Value};
use svc_workflow::{
    application::{
        definition::{
            commands::{
                CreateDefinition, CreateDraftVersion, PublishVersion, RawNodeDefinition,
                RawTransitionDefinition, ReplaceDraftGraph,
            },
            repository::DefinitionRepository,
            DefinitionService,
        },
        workflow_instance::{
            cancel::cancel_workflow_instance, execute_transition::execute_workflow_transition,
        },
    },
    domain::{
        ids::*,
        workflow_instance::commands::{
            CancelWorkflowInstanceCommand, ExecuteWorkflowTransitionCommand,
        },
    },
    store::postgres::definition_repository::PgDefinitionRepository,
};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum End {
    Completed,
    Active,
    Cancelled,
    WrongVisit,
}
pub(super) struct Native {
    pub id: Uuid,
    pub version: Uuid,
    pub visit: Uuid,
    pub state: i32,
    pub digest: String,
}

fn node(key: &str, index: i32, primary: Option<&str>) -> RawNodeDefinition {
    RawNodeDefinition {
        node_key: key.into(),
        display_name: key.into(),
        order_index: index,
        node_type: if primary.is_none() {
            "TERMINAL"
        } else {
            "TASK"
        }
        .into(),
        assignee_ref_type: primary.map(|_| "WORKFLOW_CREATOR".to_owned()),
        fixed_principal_id: None,
        assignee_input_key: None,
        instructions: None,
        primary_advance_transition_key: primary.map(str::to_owned),
        metadata: None,
    }
}
fn edge(key: &str, source: &str, target: &str, effect: &str) -> RawTransitionDefinition {
    RawTransitionDefinition {
        transition_key: key.into(),
        display_name: key.into(),
        source_node_key: source.into(),
        target_node_key: target.into(),
        transition_effect: effect.into(),
        submission_schema: (key == "work_done").then(|| json!({"type":"object"})),
        metadata: None,
    }
}

pub(super) async fn instance(
    s: &FixtureState,
    definition_key: &str,
    payload: Value,
    end: End,
) -> Native {
    let service = DefinitionService::new(PgDefinitionRepository::new(s.pool.clone()));
    let owner = s.f.owner;
    let def = service
        .create_definition(CreateDefinition {
            actor_principal_id: owner,
            owner_domain_id: s.f.domain,
            definition_key: definition_key.to_owned(),
            display_name: "M5 delivery".into(),
            description: None,
            metadata: None,
        })
        .await
        .unwrap();
    let version = service
        .create_draft_version(CreateDraftVersion {
            actor_principal_id: owner,
            workflow_definition_id: def.id.into_uuid(),
            context_schema: Some(json!({"type":"object"})),
            json_schema_dialect: None,
            validator_version: None,
            metadata: None,
            semantic_model_version: 3,
        })
        .await
        .unwrap()
        .id
        .into_uuid();
    service
        .replace_draft_graph(ReplaceDraftGraph {
            actor_principal_id: owner,
            definition_version_id: version,
            context_schema: Some(json!({"type":"object"})),
            nodes: vec![
                node("start", 0, Some("start_work")),
                node("work", 1, Some("work_done")),
                node("completed", 2, None),
            ],
            transitions: vec![
                edge("start_work", "start", "work", "ADVANCE"),
                edge("work_done", "work", "completed", "ADVANCE"),
                edge("work_return", "work", "start", "RETURN"),
                edge("work_terminate", "work", "completed", "TERMINATE"),
            ],
        })
        .await
        .unwrap();
    let (_, edges) = service.repo.get_complete_graph(version).await.unwrap();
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
        .unwrap();
    let id = fixture::create(&s.pool, fixture::Fixture { version, ..s.f }).await;
    let open = matches!(end, End::Active | End::Cancelled);
    for (expected, key, submission_payload) in
        [(1, "start_work", None), (2, "work_done", Some(payload))]
    {
        if expected == 2 && open {
            break;
        }
        let edge = edges.iter().find(|t| t.transition_key == key).unwrap();
        execute_workflow_transition(
            &s.pool,
            common::admitting_gate(),
            ExecuteWorkflowTransitionCommand {
                principal_id: PrincipalId::from_uuid(s.f.agent),
                idempotency_key: Uuid::new_v4().to_string(),
                command_schema_version: "v1".into(),
                workflow_instance_id: WorkflowInstanceId::from_uuid(id),
                expected_workflow_state_version: expected,
                transition_definition_id: TransitionId::from_uuid(edge.transition_id.into_uuid()),
                submission_payload,
            },
        )
        .await
        .unwrap();
    }
    if end == End::Cancelled {
        let key = Uuid::new_v4().to_string();
        let hash =
            jcs_canonicalize::sha256_jcs_hex(&json!([id, s.f.owner, 2, "fixture_cancel"])).unwrap();
        cancel_workflow_instance(
            &s.pool,
            CancelWorkflowInstanceCommand {
                principal_id: PrincipalId::from_uuid(s.f.owner),
                idempotency_key: key,
                command_schema_version: "v1".to_owned(),
                workflow_instance_id: WorkflowInstanceId::from_uuid(id),
                expected_workflow_state_version: 2,
                reason: "fixture_cancel".to_owned(),
            },
            &hash,
        )
        .await
        .unwrap();
    }
    let (mut visit, state, active): (Uuid, i32, bool) = sqlx::query_as(
        "SELECT visit_id,state_version,active FROM m5r_liveness WHERE instance_id=$1",
    )
    .bind(id)
    .fetch_one(&s.pool)
    .await
    .unwrap();
    assert_eq!(active, end == End::Active);
    if end == End::WrongVisit {
        visit = sqlx::query_scalar(
            "SELECT node_visit_id FROM workflow_node_visits
               WHERE workflow_instance_id=$1 AND node_visit_id<>$2 ORDER BY node_visit_id LIMIT 1",
        )
        .bind(id)
        .bind(visit)
        .fetch_one(&s.pool)
        .await
        .unwrap();
    }
    let evidence: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT submission_id,payload_digest FROM workflow_submissions
         WHERE workflow_instance_id=$1 ORDER BY submission_id",
    )
    .bind(id)
    .fetch_all(&s.pool)
    .await
    .unwrap();
    assert_eq!(evidence.len(), if open { 0 } else { 1 });
    let digest = jcs_canonicalize::sha256_jcs_hex(&evidence).unwrap();
    Native {
        id,
        version,
        visit,
        state,
        digest,
    }
}
