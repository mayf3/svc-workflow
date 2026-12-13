-- Independent same-snapshot reader in the fixture role. Nothing in this
-- report requires a raw request, answer, credential or transition body.
BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;
WITH successes AS (
    SELECT e.*, r.command_type, r.response_body, r.response_digest, r.request_hash,
           r.response_status, r.idempotency_key
    FROM workflow_events e JOIN workflow_command_receipts r
      ON r.command_id=e.command_id AND r.principal_id=e.actor_principal_id
    WHERE r.receipt_status='COMPLETED' AND r.response_status BETWEEN 200 AND 299
      AND r.completed_at IS NOT NULL AND e.event_sequence=e.new_workflow_state_version
      AND e.old_workflow_state_version=e.event_sequence-1
), assists AS (
    SELECT c.assistance_case_id, e.command_id, e.event_sequence,
           jsonb_build_object('command',e.command_id,'actor',e.actor_principal_id,
             'event',e.event_id,'sequence',e.event_sequence,'type',e.event_type,
             'response',e.response_status,'response_sha256',e.response_digest,
             'request_sha256',e.request_hash,'visit',c.node_visit_id,
             'idempotency_sha256',encode(sha256(convert_to(e.idempotency_key,'UTF8')),'hex'),
             'test_receipt',CASE WHEN e.command_id=c.resolution_command_id
                THEN c.resolution_payload->'supportingPayload'->>'isolatedReceiptSha256' END) AS proof
    FROM workflow_assistance_cases c JOIN successes e
      ON e.workflow_instance_id=c.workflow_instance_id
     AND e.source_node_visit_id=c.node_visit_id AND e.target_node_visit_id=c.node_visit_id
     AND e.event_data->>'assistanceCaseId'=c.assistance_case_id::text
     AND e.response_body->>'assistanceCaseId'=c.assistance_case_id::text
     AND e.response_body->>'nodeVisitId'=c.node_visit_id::text
     AND e.response_body->>'workflowInstanceId'=c.workflow_instance_id::text
     AND e.response_body->>'workflowStateVersion'=e.event_sequence::text
     AND e.response_body->>'eventSequence'=e.event_sequence::text
    WHERE (e.command_type='REQUEST_WORKFLOW_ASSISTANCE' AND e.event_type='ASSISTANCE_REQUESTED'
        AND e.command_id=c.request_command_id AND e.actor_principal_id=c.requested_by_principal_id
        AND e.event_data->>'newStatus'='OWNER_PENDING' AND e.response_body->>'source' IS NULL
        AND e.event_data->>'payloadDigest'=c.request_payload_digest
        AND c.request_payload->'supportingPayload'->>'source' IS DISTINCT FROM 'execution_policy')
       OR (e.command_type='RESOLVE_WORKFLOW_ASSISTANCE' AND e.event_type='ASSISTANCE_RESOLVED'
        AND e.command_id=c.resolution_command_id AND e.actor_principal_id=c.resolved_by_principal_id
        AND e.event_data->>'newStatus'='RESOLVED'
        AND e.event_data->>'payloadDigest'=c.resolution_payload_digest
        AND e.idempotency_key='oc-resolve:'||c.assistance_case_id::text||':'||
            (c.resolution_payload->'supportingPayload'->>'isolatedReceiptSha256'))
), transitions AS (
    SELECT e.workflow_instance_id AS root, jsonb_agg(jsonb_build_object(
            'command',e.command_id,'event',e.event_id,'sequence',e.event_sequence,
            'actor',s.author_principal_id,'submission',s.submission_id,'sha256',s.payload_digest,
            'platform',coalesce(s.payload->>'platform',s.payload->>'platformReadback'),
            'source_binding',CASE WHEN pin.slot=0 AND n.node_key IN ('step_2','step_3')
               AND s.payload->'testExitCodeZero'='true'::jsonb AND jsonb_array_length(s.payload->'evidenceRefs')=1
               AND (n.node_key='step_2' OR (s.payload->>'acceptanceVerdict'='PASS'
                    AND s.payload->'controlPlaneCheck'='true'::jsonb))
               THEN jsonb_build_object('sha',s.payload->>'gitCommitSha','url',s.payload->>'gitBranchOrPrUrl',
                    'test_receipt',s.payload#>>'{evidenceRefs,0,sha256}') END,
            'evidence_ref',CASE WHEN pin.slot=0 AND n.node_key IN ('step_2','step_3')
               THEN s.payload#>'{evidenceRefs,0}' END,
            'source_visit',sv.node_visit_id,'target_visit',tv.node_visit_id,
            'source',n.node_key,'target',m.node_key,'transition',s.transition_id,
            'response_sha256',e.response_digest,
            'idempotency_sha256',encode(sha256(convert_to(e.idempotency_key,'UTF8')),'hex'),
            'test_receipt',CASE WHEN e.idempotency_key LIKE 'oc-advance:%'
                AND e.idempotency_key='oc-advance:'||e.workflow_instance_id::text||':'||
                    sv.node_visit_id::text||':'||split_part(e.idempotency_key,':',4)
                THEN split_part(e.idempotency_key,':',4) END) ORDER BY e.event_sequence) AS trail
    FROM successes e
    JOIN oc_lab.origins original ON original.root=e.workflow_instance_id
    LEFT JOIN oc_lab.source_inputs pin ON pin.slot=original.slot
    JOIN workflow_submissions s ON s.submission_id=e.submission_id
        AND s.workflow_instance_id=e.workflow_instance_id AND s.author_principal_id=e.actor_principal_id
        AND s.source_node_visit_id=e.source_node_visit_id AND s.context_revision_id=e.context_revision_id
    JOIN workflow_node_visits sv ON sv.node_visit_id=e.source_node_visit_id AND sv.workflow_instance_id=e.workflow_instance_id
        AND sv.assignee_principal_id=e.actor_principal_id AND sv.node_id=e.from_node_id
    JOIN workflow_node_visits tv ON tv.node_visit_id=e.target_node_visit_id AND tv.workflow_instance_id=e.workflow_instance_id
        AND tv.entered_by_transition_id=s.transition_id AND tv.node_id=e.to_node_id
    JOIN workflow_node_definitions n ON sv.node_id=n.node_id AND n.primary_advance_transition_id=s.transition_id
        AND n.definition_version_id=original.definition_version
    JOIN workflow_node_definitions m ON tv.node_id=m.node_id AND n.definition_version_id=m.definition_version_id
    JOIN workflow_transition_definitions t ON t.transition_id=s.transition_id
        AND t.source_node_id=n.node_id AND t.target_node_id=m.node_id AND t.transition_effect='ADVANCE'
    WHERE e.event_type='WORKFLOW_TRANSITION_COMMITTED' AND e.command_type='EXECUTE_WORKFLOW_TRANSITION'
      AND e.response_body->>'submissionId'=s.submission_id::text
      AND e.response_body->>'workflowInstanceId'=s.workflow_instance_id::text
      AND e.response_body->>'sourceNodeVisitId'=sv.node_visit_id::text
      AND e.response_body->>'currentNodeVisitId'=tv.node_visit_id::text
      AND e.response_body->>'workflowStateVersion'=e.event_sequence::text
    GROUP BY e.workflow_instance_id
), denied AS (
    SELECT r.principal_id,r.idempotency_key,r.command_type,r.response_body->>'error' AS error,
           r.command_id
    FROM workflow_command_receipts r
    WHERE r.receipt_status='COMPLETED' AND r.response_status=409 AND r.completed_at IS NOT NULL
      AND NOT EXISTS (SELECT 1 FROM workflow_events e WHERE e.command_id=r.command_id)
), observed AS (
    SELECT o.slot,o.root,o.domain_id AS domain,o.owner_id AS owner,o.actor AS assignee,
           o.visit,o.intent,o.baseline,o.attempt,o.before_submissions,del.digest AS delivery_sha256,
           to_jsonb(pin)-'slot' AS source_binding,
           w.created_by_principal_id AS creator,ctx.payload->>'platform' AS platform,ctx.payload_digest AS context_sha256,
           dv.workflow_definition_id AS definition,o.definition_version,dv.version_number AS graph_version,
           c.assistance_case_id AS "case",c.status,c.requested_by_principal_id AS requester,
           c.resolved_by_principal_id AS resolver,req.proof AS request,res.proof AS resolution,
           w.workflow_state_version AS version,n.node_key AS node,v.node_visit_id AS current_visit,
           n.node_type='TERMINAL' AS terminal,v.assignee_principal_id AS current_assignee,
           -- Independent evidence for both the original visit and later visits.
           -- The fixture performs no dispatch deferrals or reassignments.
           (SELECT jsonb_object_agg(z.node_key, CASE z.assignee_ref_type
               WHEN 'FIXED_PRINCIPAL' THEN z.fixed_principal_id
               WHEN 'DOMAIN_OWNER' THEN o.owner_id
               WHEN 'WORKFLOW_CREATOR' THEN w.created_by_principal_id END)
              FROM workflow_node_definitions z WHERE z.definition_version_id=o.definition_version) AS node_actors,
           (SELECT jsonb_object_agg(t.transition_key,t.transition_id)
              FROM workflow_transition_definitions t WHERE t.definition_version_id=o.definition_version) AS edge_ids,
           CASE WHEN cur.activation_id IS NOT NULL THEN jsonb_build_object(
               'intent',cur.activation_id, 'created',(extract(epoch FROM cur.activation_at)*1000000)::bigint,
               'eligible',(extract(epoch FROM cur.initial_next_eligible_at)*1000000)::bigint,
               'updated',(extract(epoch FROM cur.created_at)*1000000)::bigint) END AS dispatch,
           n0.node_key AS origin_node,
           EXISTS(SELECT FROM workflow_owner_managed_instances m WHERE m.workflow_instance_id=o.root) AS managed,
           CASE WHEN b.assistance_case_id IS NULL THEN 'unproven'
                WHEN NOT b.managed THEN 'legacy' ELSE 'managed' END AS birth,
           b.rule_version,b.source AS ingress,
           block.command_id AS blocked_command, block.error AS blocked_error, stock.command_id AS adoption_command,
           stock.error AS adoption_error, x.trail AS submissions, ac.activation_id IS NULL AS original_active,
           (SELECT count(*) FROM workflow_submissions s WHERE s.workflow_instance_id=o.root
              AND s.source_node_visit_id=o.visit) AS origin_submissions,
           (SELECT count(*) FROM workflow_submissions s WHERE s.workflow_instance_id=o.root) AS submission_count,
           (SELECT count(*) FROM workflow_events e WHERE e.workflow_instance_id=o.root) AS event_count,
           (SELECT count(*) FROM workflow_owner_obligation_intents i WHERE i.case_id=c.assistance_case_id) AS intakes,
           (SELECT count(*) FROM workflow_governance_child_bindings g WHERE g.assistance_case_id=c.assistance_case_id) AS children,
           (SELECT count(*) FROM workflow_owner_policy_approvals a WHERE a.source_definition_version_id=o.definition_version) AS approvals,
           (SELECT count(*) FROM workflow_outbox bo WHERE bo.workflow_instance_id=o.root AND
              (bo.attempt_count<>0 OR bo.delivered_at IS NOT NULL)) AS sent
    FROM oc_lab.origins o
    LEFT JOIN oc_lab.deliveries del ON del.slot=o.slot
    LEFT JOIN oc_lab.source_inputs pin ON pin.slot=o.slot
    JOIN domains d ON d.domain_id=o.domain_id AND d.enabled
    JOIN domain_role_bindings dr ON dr.principal_id=o.owner_id AND dr.domain_id=o.domain_id
       AND dr.enabled AND dr.role_key='DOMAIN_OWNER'
    JOIN principals own ON own.principal_id=o.owner_id AND own.enabled AND own.principal_type='AGENT'
    JOIN principals actor ON actor.principal_id=o.actor AND actor.enabled AND actor.principal_type='AGENT'
    JOIN workflow_instances w ON w.workflow_instance_id=o.root AND w.domain_id=o.domain_id
       AND w.definition_version_id=o.definition_version AND NOT w.cancelled AND w.archived_at IS NULL
       AND w.execution_class='BUSINESS'
    JOIN workflow_context_revisions ctx ON ctx.workflow_instance_id=o.root AND ctx.context_revision_id=w.current_context_revision_id
       AND ctx.revision_number=1 AND ctx.created_by_principal_id=w.created_by_principal_id
       AND (o.slot<2 OR ctx.payload->>'publisher_principal'=o.owner_id::text)
    JOIN workflow_definition_versions dv ON dv.definition_version_id=o.definition_version
       AND dv.version_status='PUBLISHED' AND dv.semantic_model_version=3
    JOIN workflow_definitions wd ON wd.workflow_definition_id=dv.workflow_definition_id
       AND wd.domain_id=o.domain_id AND NOT wd.archived
    JOIN workflow_node_visits v ON v.node_visit_id=w.current_node_visit_id AND v.workflow_instance_id=o.root
    JOIN workflow_node_definitions n ON n.node_id=v.node_id AND n.definition_version_id=o.definition_version
    JOIN workflow_node_visits v0 ON v0.node_visit_id=o.visit AND v0.workflow_instance_id=o.root AND v0.assignee_principal_id=o.actor
    JOIN workflow_node_definitions n0 ON n0.node_id=v0.node_id AND n0.definition_version_id=o.definition_version
    JOIN workflow_activations a ON a.activation_id=o.intent AND a.node_visit_id=o.visit
       AND a.workflow_instance_id=o.root AND a.owner_principal_id=o.actor AND a.activation_kind='DISPATCH_INTENT'
    LEFT JOIN workflow_activation_closures ac ON ac.activation_id=a.activation_id
    LEFT JOIN workflow_activations cur ON cur.node_visit_id=v.node_visit_id AND cur.workflow_instance_id=o.root
       AND cur.activation_kind='DISPATCH_INTENT' AND cur.owner_principal_id=v.assignee_principal_id
       AND cur.initial_next_eligible_at<=now()
       AND NOT EXISTS (SELECT FROM workflow_activation_closures x WHERE x.activation_id=cur.activation_id)
       AND NOT EXISTS (SELECT FROM workflow_dispatch_eligibility_events x WHERE x.activation_id=cur.activation_id)
    JOIN workflow_assistance_cases c ON c.workflow_instance_id=o.root AND c.node_visit_id=o.visit
       AND c.requested_by_principal_id=o.actor AND c.escalation_command_id IS NULL
    LEFT JOIN workflow_m5_case_births b ON b.assistance_case_id=c.assistance_case_id
    JOIN assists req ON req.command_id=c.request_command_id AND req.assistance_case_id=c.assistance_case_id
    LEFT JOIN assists res ON res.command_id=c.resolution_command_id AND res.assistance_case_id=c.assistance_case_id
    JOIN denied block ON block.principal_id=o.actor AND block.idempotency_key='oc-block:'||c.assistance_case_id::text
       AND block.command_type='EXECUTE_WORKFLOW_TRANSITION'
    JOIN denied stock ON stock.principal_id=o.owner_id AND stock.idempotency_key='oc-stock:'||c.assistance_case_id::text
       AND stock.command_type='ADOPT_STOCK_OWNER_INTAKE'
    JOIN transitions x ON x.root=o.root
    WHERE current_user='unattended_fixture' AND current_database()='svc_prereq_20261029_impl_unattended'
      AND inet_server_addr() IS NULL AND current_setting('listen_addresses')=''
      AND current_setting('port')='55439' AND current_setting('transaction_read_only')='on'
      AND NOT EXISTS (SELECT 1 FROM domain_role_bindings f WHERE f.principal_id=o.owner_id AND f.enabled
                       AND (f.domain_id<>o.domain_id OR f.role_key<>'DOMAIN_OWNER'))
      AND NOT EXISTS (SELECT 1 FROM global_role_bindings g WHERE g.principal_id=o.owner_id AND g.enabled)
      AND (b.assistance_case_id IS NULL OR (b.domain_id=o.domain_id AND b.workflow_instance_id=o.root
           AND b.node_visit_id=o.visit AND b.request_command_id=c.request_command_id AND b.initial_owner_id=o.owner_id))
      AND (SELECT count(*) FROM workflow_instances)=4 AND (SELECT count(*) FROM workflow_assistance_cases)=4
)
SELECT coalesce(jsonb_agg(to_jsonb(observed) ORDER BY slot),'[]'::jsonb) FROM observed;
COMMIT;
