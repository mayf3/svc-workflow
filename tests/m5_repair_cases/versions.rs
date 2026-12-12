//! Create the same legal V3 graph using the native publication service. The
//! independent major approvals differ while the graph numbers stay 4 and 9.
use super::*;
use svc_workflow::{
    application::{
        definition::{commands::*, DefinitionService},
        workflow_instance::{
            cancel::cancel_workflow_instance, create::create_workflow_instance,
            execute_transition::execute_workflow_transition,
            idempotency::compute_cancel_request_hash,
        },
    },
    domain::{enums::WorkflowExecutionClass, ids::*, workflow_instance::commands::*},
    store::postgres::definition_repository::PgDefinitionRepository,
};

pub(super) async fn publish_pair(
    s: &FixtureState,
    kind: &'static str,
    compatible: bool,
) -> (Uuid, Uuid) {
    let actor = s.f.owner;
    let service = DefinitionService::new(PgDefinitionRepository::new(s.pool.clone()));
    let family = service
        .create_definition(CreateDefinition {
            actor_principal_id: actor,
            owner_domain_id: s.f.domain,
            definition_key: format!("m5-{kind}"),
            display_name: "Isolated M5".into(),
            description: None,
            metadata: None,
        })
        .await
        .unwrap()
        .id
        .into_uuid();
    let node = |key: &str, idx: i32, advance: Option<&str>| RawNodeDefinition {
        node_key: key.into(),
        display_name: key.into(),
        order_index: idx,
        node_type: if advance.is_some() {
            "TASK"
        } else {
            "TERMINAL"
        }
        .into(),
        assignee_ref_type: advance.map(|_| "WORKFLOW_CREATOR".into()),
        fixed_principal_id: None,
        assignee_input_key: None,
        instructions: None,
        primary_advance_transition_key: advance.map(str::to_owned),
        metadata: None,
    };
    let edge = |key: &str, src: &str, dst: &str, kind: &str| RawTransitionDefinition {
        transition_key: key.into(),
        display_name: key.into(),
        source_node_key: src.into(),
        target_node_key: dst.into(),
        transition_effect: kind.into(),
        submission_schema: None,
        metadata: None,
    };
    let schema = Some(json!({"type":"object"}));
    let mut versions = vec![];
    for n in 1..=9 {
        let v = service
            .create_draft_version(CreateDraftVersion {
                actor_principal_id: actor,
                workflow_definition_id: family,
                context_schema: schema.clone(),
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
                actor_principal_id: actor,
                definition_version_id: v,
                context_schema: schema.clone(),
                nodes: vec![
                    node("start", 0, Some("start_work")),
                    node("work", 1, Some("work_done")),
                    node("done", 2, None),
                ],
                transitions: vec![
                    edge("start_work", "start", "work", "ADVANCE"),
                    edge("work_done", "work", "done", "ADVANCE"),
                    edge("work_return", "work", "start", "RETURN"),
                    edge("work_terminate", "work", "done", "TERMINATE"),
                ],
            })
            .await
            .unwrap();
        service
            .publish_version(
                PublishVersion {
                    actor_principal_id: actor,
                    definition_version_id: v,
                    expected_revision: None,
                },
                common::admitting_gate(),
            )
            .await
            .unwrap();
        if n == 4 || n == 9 {
            assert_eq!(
                sqlx::query_scalar::<_, i32>(
                    "SELECT version_number FROM workflow_definition_versions
                WHERE definition_version_id=$1"
                )
                .bind(v)
                .fetch_one(&s.pool)
                .await
                .unwrap(),
                n
            );
            enrol(s, kind, v, if n == 4 || compatible { 4 } else { 9 }).await;
            versions.push(v);
        }
    }
    (versions[0], versions[1])
}

pub(super) async fn pair_jobs(
    s: &FixtureState,
    budget: i64,
    kind: &'static str,
    versions: (Uuid, Uuid),
) -> (Job, Job) {
    let j = job(s, budget).await;
    let a = Job {
        version: versions.0,
        kind,
        ..j
    };
    let b = Job {
        version: versions.1,
        ..a
    };
    authorize(s, a).await;
    authorize(s, b).await;
    (a, b)
}

pub(super) async fn terminal(s: &FixtureState, instance: Uuid) {
    for (index, edge) in ["start_work", "work_done"].iter().enumerate() {
        let id: Uuid = sqlx::query_scalar(
            "SELECT transition_id FROM workflow_transition_definitions
            JOIN workflow_instances USING(definition_version_id)
            WHERE workflow_instance_id=$1 AND transition_key=$2",
        )
        .bind(instance)
        .bind(*edge)
        .fetch_one(&s.pool)
        .await
        .unwrap();
        execute_workflow_transition(
            &s.pool,
            common::admitting_gate(),
            ExecuteWorkflowTransitionCommand {
                principal_id: PrincipalId(s.f.owner),
                idempotency_key: Uuid::new_v4().to_string(),
                command_schema_version: "v1".into(),
                workflow_instance_id: WorkflowInstanceId(instance),
                expected_workflow_state_version: (index + 1) as i32,
                transition_definition_id: TransitionId(id),
                submission_payload: None,
            },
        )
        .await
        .unwrap();
    }
    assert!(
        !sqlx::query_scalar::<_, bool>("SELECT active FROM m5r_liveness WHERE instance_id=$1")
            .bind(instance)
            .fetch_one(&s.pool)
            .await
            .unwrap()
    );
}

pub(super) async fn native_cancel(
    s: &FixtureState,
    i: Uuid,
    key: &str,
    reason: &str,
) -> Result<bool, String> {
    let actor = PrincipalId(s.f.owner);
    let instance = WorkflowInstanceId(i);
    let hash = compute_cancel_request_hash("v1", &actor, &instance, reason).unwrap();
    cancel_workflow_instance(
        &s.pool,
        CancelWorkflowInstanceCommand {
            principal_id: actor,
            idempotency_key: key.into(),
            command_schema_version: "v1".into(),
            workflow_instance_id: instance,
            expected_workflow_state_version: 0,
            reason: reason.into(),
        },
        &hash,
    )
    .await
    .map(|v| v.replayed)
    .map_err(|e| format!("{e:?}"))
}

pub(super) async fn native_create(
    s: &FixtureState,
    version: Uuid,
    key: &str,
    reference: Option<String>,
    context_payload: Value,
) -> Result<Uuid, String> {
    create_workflow_instance(
        &s.pool,
        common::admitting_gate(),
        CreateWorkflowInstanceCommand {
            principal_id: PrincipalId(s.f.owner),
            idempotency_key: key.into(),
            command_schema_version: "v1".into(),
            execution_class: WorkflowExecutionClass::Business,
            domain_id: DomainId(s.f.domain),
            definition_version_id: DefinitionVersionId(version),
            external_reference: reference,
            external_url: None,
            metadata: json!({}),
            context_payload,
        },
    )
    .await
    .map(|r| r.workflow_instance_id)
    .map_err(|e| format!("{e:?}"))
}
