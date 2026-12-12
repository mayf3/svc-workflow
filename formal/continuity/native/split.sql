-- Test observer only. Hash the full business rows independently of the
-- regular read projection. Do not return any raw case or outbox content.
BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;
WITH scope AS (
    SELECT o.slot, o.root, o.domain_id AS domain, o.owner_id AS owner,
           other.domain_id AS actor_domain, other.owner_id AS actor, c.assistance_case_id AS "case"
    FROM oc_lab.origins o
    JOIN oc_lab.origins other ON other.slot=CASE WHEN o.slot=0 THEN 1 ELSE 0 END
      AND other.domain_id<>o.domain_id AND other.owner_id<>o.owner_id
    JOIN workflow_assistance_cases c ON c.workflow_instance_id=o.root AND c.node_visit_id=o.visit
      AND c.status='OWNER_PENDING' AND c.resolution_command_id IS NULL
    JOIN domain_role_bindings b ON b.domain_id=o.domain_id AND b.principal_id=o.owner_id
      AND b.role_key='DOMAIN_OWNER' AND b.enabled
    WHERE NOT EXISTS (SELECT 1 FROM domain_role_bindings x WHERE x.principal_id=o.owner_id AND x.enabled
                       AND (x.domain_id<>o.domain_id OR x.role_key<>'DOMAIN_OWNER'))
      AND NOT EXISTS (SELECT 1 FROM global_role_bindings g WHERE g.enabled AND g.principal_id=o.owner_id)
      AND NOT EXISTS (SELECT 1 FROM domain_role_bindings x WHERE x.enabled
                      GROUP BY x.principal_id HAVING count(DISTINCT x.domain_id)>1)
      AND current_user='unattended_fixture' AND current_setting('is_superuser')='off'
      AND current_database()='svc_prereq_20261029_impl_unattended' AND inet_server_addr() IS NULL
      AND current_setting('listen_addresses')='' AND current_setting('port')='55439'
      AND current_setting('transaction_read_only')='on'
), denials AS (
    SELECT s.*,r.command_id AS command,r.response_status AS response,
           r.response_body->>'error' AS error,r.request_hash AS request_sha256,r.response_digest AS response_sha256
    FROM scope s JOIN workflow_command_receipts r
      ON r.principal_id=s.actor AND r.idempotency_key='oc-foreign:'||s."case"::text
    WHERE r.command_type='RESOLVE_WORKFLOW_ASSISTANCE' AND r.receipt_status='COMPLETED'
      AND r.completed_at IS NOT NULL AND r.response_status=403 AND r.response_body='{"error":"not_domain_owner"}'::jsonb
      AND NOT EXISTS (SELECT 1 FROM workflow_events e WHERE e.command_id=r.command_id)
), facts AS (
    SELECT jsonb_build_array(
       (SELECT jsonb_agg(to_jsonb(i) ORDER BY workflow_instance_id) FROM workflow_instances i),
       (SELECT jsonb_agg(to_jsonb(c) ORDER BY assistance_case_id) FROM workflow_assistance_cases c),
       (SELECT jsonb_agg(to_jsonb(n) ORDER BY node_visit_id) FROM workflow_node_visits n),
       (SELECT jsonb_agg(to_jsonb(a) ORDER BY activation_id) FROM workflow_activations a),
       (SELECT jsonb_agg(to_jsonb(e) ORDER BY event_id) FROM workflow_events e),
       (SELECT jsonb_agg(to_jsonb(s) ORDER BY submission_id) FROM workflow_submissions s),
       (SELECT jsonb_agg(to_jsonb(o) ORDER BY to_jsonb(o)) FROM workflow_outbox o),
       (SELECT jsonb_agg(to_jsonb(v) ORDER BY definition_version_id) FROM workflow_definition_versions v),
       (SELECT jsonb_agg(to_jsonb(b) ORDER BY binding_id) FROM domain_role_bindings b)
    ) AS snapshot
)
SELECT jsonb_build_object('facts_sha256',encode(sha256(convert_to(snapshot::text,'UTF8')),'hex'),
    'scope',coalesce((SELECT jsonb_agg(to_jsonb(s) ORDER BY slot) FROM scope s),'[]'::jsonb),
    'receipts',(SELECT count(*) FROM workflow_command_receipts),
    'denials',coalesce((SELECT jsonb_agg(to_jsonb(d) ORDER BY slot) FROM denials d),'[]'::jsonb))
FROM facts;
COMMIT;
