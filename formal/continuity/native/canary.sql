-- One independent post-commit snapshot. No raw article or outline crosses
-- this reader. Body hashes and lengths come from PG, not caller labels.
BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;
WITH article AS (
    SELECT w.domain_id AS domain, w.created_by_principal_id AS owner,
           d.workflow_definition_id AS definition, d.definition_key,
           w.workflow_instance_id AS root, w.workflow_state_version AS version,
           w.definition_version_id AS definition_version, w.current_node_visit_id AS current_visit,
           w.current_context_revision_id AS context, w.external_reference, w.metadata,
           w.execution_class, node.node_key AS goal,
           (SELECT count(*) FROM workflow_instances) AS instances,
           (SELECT count(*) FROM workflow_context_revisions) AS contexts,
           (SELECT count(*) FROM workflow_node_visits) AS visits,
           (SELECT count(*) FROM workflow_assistance_cases) AS cases,
           (SELECT count(*) FROM workflow_events) AS events,
           (SELECT count(*) FROM workflow_submissions) AS submissions,
           (SELECT count(*) FROM workflow_command_receipts) AS commands,
           (SELECT principal_id FROM global_role_bindings WHERE role_key='GLOBAL_SCHEDULER_READ' AND enabled) AS scheduler,
           (SELECT count(*) FROM workflow_outbox) AS queued,
           (SELECT count(*) FROM workflow_outbox WHERE outbox_kind='EXECUTION_KICK') AS kicks,
           (SELECT count(*) FROM workflow_outbox WHERE outbox_kind='FORUM_EVENT') AS forum,
           (SELECT count(*) FROM workflow_outbox WHERE outbox_kind='OWNER_ASSISTANCE_WAKE') AS wakes,
           (SELECT count(*) FROM workflow_outbox WHERE attempt_count<>0) AS attempted,
           (SELECT count(*) FROM workflow_outbox WHERE delivered_at IS NOT NULL) AS delivered,
           (SELECT count(*) FROM workflow_outbox WHERE attempt_count<>0 OR delivered_at IS NOT NULL) AS sent
    FROM workflow_instances w
    JOIN workflow_definition_versions v ON v.definition_version_id=w.definition_version_id
      AND v.version_status='PUBLISHED' AND v.version_number=10 AND v.semantic_model_version=3
    JOIN workflow_definitions d ON d.workflow_definition_id=v.workflow_definition_id
      AND d.domain_id=w.domain_id AND NOT d.archived
    JOIN domains dom ON dom.domain_id=w.domain_id AND dom.enabled
    JOIN domain_role_bindings b ON b.domain_id=w.domain_id AND b.enabled
      AND b.principal_id=w.created_by_principal_id AND b.role_key='DOMAIN_OWNER'
    JOIN workflow_node_visits last_visit ON last_visit.workflow_instance_id=w.workflow_instance_id
      AND last_visit.node_visit_id=w.current_node_visit_id
    JOIN workflow_node_definitions node ON node.node_id=last_visit.node_id
      AND node.definition_version_id=w.definition_version_id
    WHERE current_user='unattended_fixture' AND current_setting('is_superuser')='off'
      AND current_database()='svc_prereq_20261029_impl_unattended' AND inet_server_addr() IS NULL
      AND current_setting('listen_addresses')='' AND current_setting('port')='55439'
      AND current_setting('transaction_read_only')='on' AND to_regnamespace('oc_lab') IS NULL
      AND NOT w.cancelled AND w.archived_at IS NULL AND w.external_url IS NULL
), versions AS (
    SELECT v.definition_version_id AS id, v.version_number AS number, v.version_status AS status,
           v.semantic_model_version AS model, v.definition_digest AS native_digest,
           v.published_by_principal_id AS publisher, v.published_at,
           v.metadata IS NULL AND v.submission_schema IS NULL AS no_extras,
           (SELECT count(*) FROM workflow_instances i WHERE i.definition_version_id=v.definition_version_id) AS roots,
           jsonb_build_object('definition_key',a.definition_key, 'version_number',v.version_number,
               'json_schema_dialect',v.json_schema_dialect,'validator_version',v.validator_version,
               'context_schema',v.context_schema,
               'nodes',(SELECT jsonb_agg(jsonb_build_object(
                   'node_key',n.node_key,'display_name',n.display_name,'order_index',n.order_index,
                   'node_type',n.node_type,'assignee_ref_type',n.assignee_ref_type,
                   'fixed_principal_id',n.fixed_principal_id,'assignee_input_key',n.assignee_input_key,
                   'instructions',n.instructions,'primary_advance_transition_key',t.transition_key,
                   'metadata',n.metadata) ORDER BY n.node_key COLLATE "C")
                   FROM workflow_node_definitions n
                   LEFT JOIN workflow_transition_definitions t ON t.transition_id=n.primary_advance_transition_id
                     AND t.definition_version_id=n.definition_version_id AND t.source_node_id=n.node_id
                   WHERE n.definition_version_id=v.definition_version_id),
               'transitions',(SELECT jsonb_agg(jsonb_build_object(
                   'transition_key',t.transition_key,'display_name',t.display_name,'source_node_key',s.node_key,
                   'target_node_key',e.node_key,'transition_effect',t.transition_effect,
                   'submission_schema',t.submission_schema,'metadata',t.metadata) ORDER BY t.transition_key COLLATE "C")
                   FROM workflow_transition_definitions t
                   LEFT JOIN workflow_node_definitions s ON s.node_id=t.source_node_id
                     AND s.definition_version_id=t.definition_version_id
                   LEFT JOIN workflow_node_definitions e ON e.node_id=t.target_node_id
                     AND e.definition_version_id=t.definition_version_id
                   WHERE t.definition_version_id=v.definition_version_id)) AS doc
    FROM article a JOIN workflow_definition_versions v ON v.workflow_definition_id=a.definition
), receipts AS (
    SELECT r.command_id, r.command_type, r.request_hash, r.response_digest, r.response_body,
           r.response_status, r.receipt_status, r.completed_at, r.principal_id,
           split_part(r.idempotency_key,':',1) AS purpose, split_part(r.idempotency_key,':',2) AS target,
           length(r.idempotency_key)-length(replace(r.idempotency_key,':','')) AS separators
    FROM workflow_command_receipts r WHERE r.command_type IN
      ('DEFINITION_CREATE_DRAFT','DEFINITION_REPLACE_DRAFT','DEFINITION_PUBLISH')
), results AS (
    SELECT e.event_sequence AS sequence, e.event_id AS event, e.event_type,
           e.command_id AS command, e.actor_principal_id AS actor,
           e.source_node_visit_id AS prior, e.target_node_visit_id AS visit,
           e.context_revision_id AS context, e.submission_id AS submission,
           e.event_data, e.event_data_digest AS event_sha256,
           n.node_id, n.node_key AS node, target.assignee_principal_id AS assignee,
           t.transition_id AS transition, t.transition_key AS edge,
           act.activation_id AS activation, kick.outbox_id AS queued_kick,
           r.command_type, r.request_hash AS request_sha256, r.response_digest AS response_sha256,
           r.response_body, encode(sha256(convert_to(r.idempotency_key,'UTF8')),'hex') AS idempotency_sha256,
           coalesce(s.payload_digest,c.payload_digest) AS payload_sha256,
           coalesce(s.payload,c.payload) AS payload
    FROM article a
    JOIN workflow_context_revisions c ON c.workflow_instance_id=a.root AND c.context_revision_id=a.context
      AND c.created_by_principal_id=a.owner AND c.revision_number=1
    JOIN workflow_events e ON e.workflow_instance_id=a.root AND e.context_revision_id=c.context_revision_id
      AND e.new_workflow_state_version=e.event_sequence AND e.old_workflow_state_version=e.event_sequence-1
    JOIN workflow_command_receipts r ON r.command_id=e.command_id AND r.principal_id=e.actor_principal_id
      AND r.completed_at IS NOT NULL AND r.receipt_status='COMPLETED' AND r.response_status=200
    JOIN principals p ON p.principal_id=e.actor_principal_id AND p.enabled AND p.principal_type='AGENT'
    JOIN workflow_node_visits target ON target.node_visit_id=e.target_node_visit_id
      AND target.workflow_instance_id=a.root
    JOIN workflow_node_definitions n ON n.node_id=target.node_id AND n.definition_version_id=a.definition_version
    JOIN workflow_activations act ON act.workflow_instance_id=a.root AND act.node_visit_id=target.node_visit_id
      AND act.activation_kind='DISPATCH_INTENT' AND act.owner_principal_id=target.assignee_principal_id
    LEFT JOIN workflow_outbox kick ON kick.workflow_instance_id=a.root
      AND kick.outbox_kind='EXECUTION_KICK' AND kick.event_key='kick:'||act.activation_id::text
      AND kick.attempt_count=0 AND kick.delivered_at IS NULL
      AND kick.payload=jsonb_build_object('dispatchIntentId',act.activation_id,
                                         'nodeVisitId',target.node_visit_id,'workflowInstanceId',a.root)
    LEFT JOIN workflow_submissions s ON s.submission_id=e.submission_id AND s.workflow_instance_id=a.root
      AND s.author_principal_id=e.actor_principal_id AND s.source_node_visit_id=e.source_node_visit_id
      AND s.context_revision_id=a.context
    LEFT JOIN workflow_node_visits origin ON origin.node_visit_id=e.source_node_visit_id
      AND origin.workflow_instance_id=a.root AND origin.assignee_principal_id=e.actor_principal_id
    LEFT JOIN workflow_transition_definitions t ON t.transition_id=s.transition_id
      AND t.transition_id=target.entered_by_transition_id AND t.definition_version_id=a.definition_version
      AND t.source_node_id=origin.node_id AND t.target_node_id=target.node_id
      AND t.source_node_id=e.from_node_id AND t.target_node_id=e.to_node_id AND t.transition_effect='ADVANCE'
    WHERE (e.event_sequence=1 AND e.source_node_visit_id IS NULL AND e.submission_id IS NULL
           AND target.entered_by_transition_id IS NULL AND e.actor_principal_id=a.owner)
       OR (e.event_sequence IN (2,3) AND t.transition_id IS NOT NULL AND e.transition_effect='ADVANCE'
           AND EXISTS(SELECT 1 FROM workflow_node_definitions start
                       WHERE start.node_id=origin.node_id AND start.primary_advance_transition_id=t.transition_id)
           AND kick.outbox_id IS NOT NULL)
)
SELECT jsonb_build_object(
    'article',(SELECT to_jsonb(a) FROM article a),
    'versions',(SELECT jsonb_agg(to_jsonb(v) ORDER BY number) FROM versions v),
    'receipts',(SELECT jsonb_agg(to_jsonb(r) ORDER BY command_type) FROM receipts r),
    'trail',(SELECT jsonb_agg((to_jsonb(x)-'payload')||jsonb_build_object(
        'transport',(x.payload->'artifactTransport')-'body',
        'body_bytes',octet_length(convert_to(x.payload#>>'{artifactTransport,body}','UTF8')),
        'body_sha256',encode(sha256(convert_to(x.payload#>>'{artifactTransport,body}','UTF8')),'hex'),
        'summary_sha256',encode(sha256(convert_to(x.payload->>'materialSummary','UTF8')),'hex'),
        'outline_sha256',x.payload->>'outlineSha256',
        'reference',coalesce(x.payload->>'sourceArtifactRef',x.payload->>'outlineRef')
    ) ORDER BY sequence) FROM results x));
COMMIT;
