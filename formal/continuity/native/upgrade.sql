-- Reconstruct both versions and the actual Owner's command receipts from
-- one snapshot. Only hashes and coordinates leave the fixture verifier.
BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;
WITH article AS (
    SELECT o.slot, o.root, o.domain_id AS domain, o.owner_id AS owner,
           d.workflow_definition_id AS definition, d.definition_key,
           w.definition_version_id AS original_definition_version,
           old.version_number AS original_graph_version,
           (SELECT count(*) FROM workflow_instances) AS instances,
           (SELECT count(*) FROM workflow_assistance_cases) AS cases,
           (SELECT count(*) FROM oc_lab.origins b
              JOIN workflow_instances i ON i.workflow_instance_id=b.root AND i.domain_id=b.domain_id
                AND i.definition_version_id=b.definition_version AND i.execution_class='BUSINESS'
              JOIN workflow_assistance_cases c ON c.workflow_instance_id=b.root AND c.node_visit_id=b.visit
              JOIN domain_role_bindings ob ON ob.domain_id=b.domain_id AND ob.principal_id=b.owner_id
                AND ob.role_key='DOMAIN_OWNER' AND ob.enabled) AS enrolled,
           (SELECT count(*) FROM oc_lab.origins b WHERE b.domain_id=o.domain_id AND b.owner_id=o.owner_id)
               AS article_enrolled,
           (SELECT owner_id FROM oc_lab.origins WHERE slot=0) AS repair_owner,
           (SELECT domain_id FROM oc_lab.origins WHERE slot=0) AS repair_domain,
           (SELECT count(*)=3 FROM pg_trigger
              WHERE tgenabled IN ('O','A') AND (tgrelid,tgname) IN (
                ('workflow_definition_versions'::regclass,'trg_definition_version_immutable'),
                ('workflow_node_definitions'::regclass,'trg_node_definitions_graph_immutable'),
                ('workflow_transition_definitions'::regclass,'trg_transition_definitions_graph_immutable')
              )) AS immutable
    FROM oc_lab.origins o
    JOIN workflow_instances w ON w.workflow_instance_id=o.root AND w.domain_id=o.domain_id
      AND w.definition_version_id=o.definition_version AND w.execution_class='BUSINESS'
    JOIN workflow_definition_versions old ON old.definition_version_id=w.definition_version_id
    JOIN workflow_definitions d ON d.workflow_definition_id=old.workflow_definition_id
      AND d.domain_id=o.domain_id AND NOT d.archived
    JOIN domains dom ON dom.domain_id=o.domain_id AND dom.enabled
    JOIN domain_role_bindings b ON b.principal_id=o.owner_id AND b.domain_id=o.domain_id
      AND b.role_key='DOMAIN_OWNER' AND b.enabled
    JOIN principals p ON p.principal_id=o.owner_id AND p.enabled
    WHERE o.slot=1 AND current_user='unattended_fixture' AND current_setting('is_superuser')='off'
      AND current_database()='svc_prereq_20261029_impl_unattended' AND inet_server_addr() IS NULL
      AND current_setting('listen_addresses')='' AND current_setting('port')='55439'
      AND current_setting('transaction_read_only')='on'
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
)
SELECT jsonb_build_object('article',(SELECT to_jsonb(a) FROM article a),
    'versions',coalesce((SELECT jsonb_agg(to_jsonb(v) ORDER BY number) FROM versions v),'[]'::jsonb),
    'receipts',coalesce((SELECT jsonb_agg(to_jsonb(r) ORDER BY command_type) FROM receipts r),'[]'::jsonb));
COMMIT;
