-- Continue the independent original-row query in its read-only snapshot.
-- The "observed" rows retain the four unproven cases. Count every case
-- separately, including any that cannot be joined to the original visit.
, cases AS (
    SELECT o.slot, o.root, o.visit, c.assistance_case_id AS "case", c.status,
        c.requested_by_principal_id AS requester, c.resolved_by_principal_id AS resolver,
        c.request_command_id AS requested, c.resolution_command_id AS resolved,
        c.request_payload_digest AS request_digest, c.resolution_payload_digest AS resolution_digest,
        c.escalation_command_id AS escalation, (extract(epoch FROM c.created_at)*1000000)::bigint AS created,
        to_jsonb(b) AS birth, x.enabled AS opted,
        (SELECT count(*) FROM workflow_owner_obligation_intents i
           WHERE i.case_id=c.assistance_case_id) AS intakes,
        (SELECT count(*) FROM workflow_governance_child_bindings g
           WHERE g.assistance_case_id=c.assistance_case_id) AS children
    FROM oc_lab.origins o JOIN workflow_assistance_cases c
      ON c.workflow_instance_id=o.root AND c.node_visit_id=o.visit
    JOIN workflow_decision_cohorts x ON x.domain_id=o.domain_id AND x.updated_by_principal_id=o.owner_id
    LEFT JOIN workflow_m5_case_births b ON b.assistance_case_id=c.assistance_case_id
), commands AS (
    SELECT split_part(r.idempotency_key,':',1) AS purpose, r.command_id AS command,
        r.principal_id AS actor, r.command_type AS type, r.request_hash AS request_sha256,
        encode(sha256(convert_to(r.idempotency_key,'UTF8')),'hex') AS idempotency_sha256,
        r.receipt_status AS status, r.response_status AS response, r.response_digest AS response_sha256,
        r.response_body AS body, (extract(epoch FROM r.completed_at)*1000000)::bigint AS completed,
        CASE WHEN e.event_id IS NOT NULL THEN jsonb_build_object(
            'id',e.event_id,'sequence',e.event_sequence,'actor',e.actor_principal_id,
            'root',e.workflow_instance_id,'visit',e.source_node_visit_id,'target',e.target_node_visit_id,
            'type',e.event_type,'before',e.old_workflow_state_version,'after',e.new_workflow_state_version,
            'submission',e.submission_id,'data',e.event_data,'sha256',e.event_data_digest) END AS event
    FROM workflow_command_receipts r LEFT JOIN workflow_events e ON e.command_id=r.command_id
    WHERE r.idempotency_key LIKE 'reentry-%' OR r.idempotency_key LIKE 'oc-resolve:%'
), queued AS (
    SELECT o.outbox_kind AS kind,o.outbox_id AS id,o.workflow_instance_id AS root,o.event_key AS key,
           o.payload,o.attempt_count AS attempts,o.delivered_at AS delivered
    FROM workflow_outbox o JOIN workflow_m5_case_births b
      ON o.workflow_instance_id=b.workflow_instance_id AND o.payload->>'assistanceCaseId'=b.assistance_case_id::text
)
SELECT jsonb_build_object(
    'database',(SELECT oid::bigint FROM pg_database WHERE datname=current_database()),
    'pid',(extract(epoch FROM pg_postmaster_start_time())*1000000)::bigint,
    'observed',(extract(epoch FROM transaction_timestamp())*1000000)::bigint,
    'readOnly',current_setting('transaction_read_only'),
    'isolated',inet_server_addr() IS NULL AND current_setting('listen_addresses')=''
             AND current_setting('port')='55439' AND current_setting('is_superuser')='off'
             AND current_user='unattended_fixture' AND current_database()='svc_prereq_20261029_impl_unattended',
    'originals',(SELECT jsonb_agg(to_jsonb(observed) ORDER BY slot) FROM observed),
    'cases',(SELECT jsonb_agg(to_jsonb(cases) ORDER BY slot,created) FROM cases),
    'commands',(SELECT jsonb_agg(to_jsonb(commands) ORDER BY completed) FROM commands),
    'queued',(SELECT jsonb_agg(to_jsonb(queued) ORDER BY kind) FROM queued),
    'counts',jsonb_build_object(
        'roots',(SELECT count(*) FROM workflow_instances),
        'domains',(SELECT count(DISTINCT domain_id) FROM workflow_instances),
        'cases',(SELECT count(*) FROM workflow_assistance_cases),
        'unresolved',(SELECT count(*) FROM workflow_assistance_cases WHERE status='OWNER_PENDING'),
        'events',(SELECT count(*) FROM workflow_events),
        'visits',(SELECT count(*) FROM workflow_node_visits),
        'submissions',(SELECT count(*) FROM workflow_submissions),
        'births',(SELECT count(*) FROM workflow_m5_case_births),
        'managed',(SELECT count(*) FROM workflow_owner_managed_instances),
        'intakes',(SELECT count(*) FROM workflow_owner_obligation_intents),
        'children',(SELECT count(*) FROM workflow_governance_child_bindings),
        'approvals',(SELECT count(*) FROM workflow_owner_policy_approvals),
        'routing',(SELECT count(*) FROM workflow_decision_routings),
        'questions',(SELECT count(*) FROM workflow_decision_questions),
        'custody',(SELECT count(*) FROM workflow_decision_custody_commits),
        'deliveries',(SELECT count(*) FROM oc_lab.deliveries),
        'attempted',(SELECT count(*) FROM workflow_outbox WHERE attempt_count<>0),
        'delivered',(SELECT count(*) FROM workflow_outbox WHERE delivered_at IS NOT NULL),
        'receipts',(SELECT count(*) FROM workflow_command_receipts),
        'migrations',(SELECT count(*) FROM _sqlx_migrations WHERE success))
);
COMMIT;
