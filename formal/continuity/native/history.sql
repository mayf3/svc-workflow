-- Capture one committed prefix without creating an xid, contact or workflow.
BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;
WITH original AS (
    SELECT o.slot,o.root,o.domain_id AS domain,o.owner_id AS owner,o.actor,o.intent,o.attempt,
           o.visit,o.baseline,o.definition_version,w.workflow_state_version AS version,
           n.node_key AS node,c.assistance_case_id AS "case",c.status,c.request_command_id AS requested,
           ev.event_id AS event,r.response_status AS response,r.response_digest AS response_sha256,
           r.request_hash AS request_sha256,encode(sha256(convert_to(r.idempotency_key,'UTF8')),'hex') AS idempotency_sha256,
           (extract(epoch FROM o.registered_at)*1000000)::bigint AS registered,
           (extract(epoch FROM d.acknowledged_at)*1000000)::bigint AS acknowledged,d.digest AS delivery_sha256,
           (extract(epoch FROM c.created_at)*1000000)::bigint AS requested_at,
           block.command_id AS blocked_command,stock.command_id AS adoption_command,
           (SELECT count(*) FROM workflow_owner_obligation_intents t WHERE t.case_id=c.assistance_case_id) AS adopted,
           (SELECT count(*) FROM workflow_owner_managed_instances m WHERE m.workflow_instance_id=o.root) AS managed,
           (SELECT count(*) FROM workflow_governance_child_bindings g WHERE g.assistance_case_id=c.assistance_case_id) AS children,
           (SELECT count(*) FROM workflow_node_visits y WHERE y.workflow_instance_id=o.root) AS visits,
           (SELECT count(*) FROM workflow_events e WHERE e.workflow_instance_id=o.root) AS events,
           (SELECT count(*) FROM workflow_submissions s WHERE s.workflow_instance_id=o.root) AS submissions,
           (SELECT count(*) FROM workflow_submissions s WHERE s.workflow_instance_id=o.root
                AND s.source_node_visit_id=o.visit) AS origin_submissions,
           (SELECT count(*) FROM workflow_outbox b WHERE b.workflow_instance_id=o.root
                AND (b.attempt_count<>0 OR b.delivered_at IS NOT NULL)) AS sent
    FROM oc_lab.origins o LEFT JOIN oc_lab.deliveries d USING(slot)
    JOIN workflow_instances w ON w.workflow_instance_id=o.root AND w.domain_id=o.domain_id
       AND w.definition_version_id=o.definition_version AND NOT w.cancelled AND w.archived_at IS NULL
    JOIN workflow_node_visits v ON v.node_visit_id=w.current_node_visit_id
       AND v.node_visit_id=o.visit AND v.assignee_principal_id=o.actor
    JOIN workflow_node_definitions n ON n.node_id=v.node_id AND n.definition_version_id=o.definition_version
    JOIN workflow_activations a ON a.activation_id=o.intent AND a.node_visit_id=o.visit
       AND a.workflow_instance_id=o.root AND a.owner_principal_id=o.actor
    JOIN workflow_assistance_cases c ON c.workflow_instance_id=o.root AND c.node_visit_id=o.visit
       AND c.requested_by_principal_id=o.actor AND c.escalation_command_id IS NULL AND c.resolution_command_id IS NULL
    JOIN workflow_command_receipts r ON r.principal_id=o.actor AND r.command_id=c.request_command_id
       AND r.receipt_status='COMPLETED' AND r.response_status=201 AND r.command_type='REQUEST_WORKFLOW_ASSISTANCE'
    JOIN workflow_events ev ON ev.command_id=r.command_id AND ev.event_type='ASSISTANCE_REQUESTED'
       AND ev.workflow_instance_id=o.root AND ev.event_sequence=o.baseline+1 AND ev.actor_principal_id=o.actor
       AND ev.source_node_visit_id=o.visit AND ev.target_node_visit_id=o.visit
    JOIN workflow_command_receipts block ON block.principal_id=o.actor
       AND block.idempotency_key='oc-block:'||c.assistance_case_id::text AND block.response_status=409
       AND block.receipt_status='COMPLETED' AND block.response_body->>'error'='assistance_open'
    JOIN workflow_command_receipts stock ON stock.principal_id=o.owner_id
       AND stock.idempotency_key='oc-stock:'||c.assistance_case_id::text AND stock.response_status=409
       AND stock.receipt_status='COMPLETED' AND stock.response_body->>'error'='assistance_status_conflict'
    JOIN domain_role_bindings b ON b.principal_id=o.owner_id AND b.role_key='DOMAIN_OWNER'
       AND b.enabled AND b.domain_id=o.domain_id
)
SELECT jsonb_build_object(
    'roots',(SELECT jsonb_agg(to_jsonb(original) ORDER BY slot) FROM original),
    'migrations',(SELECT jsonb_agg(jsonb_build_array(version,encode(checksum,'hex'),success)
                                  ORDER BY version) FROM _sqlx_migrations),
    'database',(SELECT oid::bigint FROM pg_database WHERE datname=current_database()),
    'pid',(extract(epoch FROM pg_postmaster_start_time())*1000000)::bigint,
    'observed',(extract(epoch FROM transaction_timestamp())*1000000)::bigint,
    'readOnly',current_setting('transaction_read_only'),
    'isolated',inet_server_addr() IS NULL AND current_setting('listen_addresses')=''
             AND current_setting('port')='55439' AND current_setting('is_superuser')='off'
             AND current_user='unattended_fixture' AND current_database()='svc_prereq_20261029_impl_unattended',
    'relation',to_regclass('workflow_m5_case_births') IS NOT NULL,
    'cut',to_regclass('m5r_cutovers') IS NOT NULL,'clearance',to_regclass('m5r_clearance') IS NOT NULL,
    'birth',/*BIRTH*/,'routes',(SELECT count(*) FROM workflow_decision_routings),
    'questions',(SELECT count(*) FROM workflow_decision_questions),
    'cohort',(SELECT count(*) FROM workflow_decision_cohorts WHERE enabled),
    'designated',(SELECT count(*) FROM workflow_decision_human_designations WHERE active),
    'late',coalesce((SELECT jsonb_agg(jsonb_build_array(c.domain_id,c.updated_by_principal_id,
            d.human_principal_id,d.designation_epoch) ORDER BY c.domain_id)
            FROM workflow_decision_cohorts c JOIN workflow_decision_human_designations d USING(domain_id)
            WHERE c.enabled AND d.active AND c.updated_by_principal_id=d.designated_by_principal_id),'[]'::jsonb),
    'denials',coalesce((SELECT jsonb_agg(jsonb_build_array(o.slot,r.command_id,r.principal_id,
            r.response_status,r.response_body->>'error',r.request_hash,r.response_digest) ORDER BY o.slot)
            FROM original o JOIN workflow_command_receipts r ON r.idempotency_key='past-stock:'||o."case"::text
            WHERE r.command_type='ADOPT_STOCK_OWNER_INTAKE' AND r.receipt_status='COMPLETED'
              AND NOT EXISTS(SELECT FROM workflow_events e WHERE e.command_id=r.command_id)),'[]'::jsonb),
    'escalations',(SELECT count(*) FROM workflow_command_receipts r
                    JOIN original o ON r.idempotency_key='past-ask:'||o."case"::text),
    'instances',(SELECT count(*) FROM workflow_instances),'cases',(SELECT count(*) FROM workflow_assistance_cases)
);
COMMIT;
