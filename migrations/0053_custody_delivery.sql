-- CTR-CD-001/002. One current relation, derived under the caller's snapshot.
-- A credit is not an execution lease, assignment, timer, or a second queue.
-- Pre-upgrade instances have no counter and therefore no spendable credit.
CREATE TABLE workflow_custody_credit (
    workflow_instance_id uuid PRIMARY KEY REFERENCES workflow_instances ON DELETE CASCADE,
    remaining smallint NOT NULL CHECK (remaining BETWEEN 0 AND 2),
    human_reset_at timestamptz CHECK (isfinite(human_reset_at)),
    resumed_visit_id uuid,
    resumed_at timestamptz CHECK (isfinite(resumed_at)),
    CHECK ((resumed_at IS NULL) = (resumed_visit_id IS NULL)),
    FOREIGN KEY (resumed_visit_id, workflow_instance_id)
        REFERENCES workflow_node_visits(node_visit_id, workflow_instance_id)
);

CREATE FUNCTION wf_custody_credit_on_birth() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO workflow_custody_credit(workflow_instance_id, remaining)
        VALUES (NEW.workflow_instance_id, 2);
    RETURN NEW;
END $$;
CREATE TRIGGER custody_on_birth AFTER INSERT ON workflow_instances
    FOR EACH ROW EXECUTE FUNCTION wf_custody_credit_on_birth();

-- Neither a conversation, an unconsumed answer nor an ordinary owner resolution
-- can replenish credit. Only the canonical successful link in its original tx.
CREATE FUNCTION wf_custody_credit_on_human() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    target_instance uuid;
BEGIN
    IF TG_TABLE_NAME = 'workflow_human_work_item_commands' THEN
        SELECT a.workflow_instance_id INTO STRICT target_instance
        FROM workflow_activations a
        JOIN workflow_activation_closures x USING (activation_id)
        JOIN workflow_events e ON e.event_id=x.event_id AND e.command_id=x.command_id
            AND e.workflow_instance_id=a.workflow_instance_id AND e.source_node_visit_id=a.node_visit_id
        WHERE a.activation_kind='HUMAN_WORK_ITEM' AND x.command_id=NEW.command_id
          AND a.activation_id=NEW.successful_activation_id AND a.owner_principal_id=e.actor_principal_id;
    ELSE
        SELECT c.workflow_instance_id INTO STRICT target_instance
        FROM workflow_assistance_cases c
        JOIN workflow_events e ON e.event_id=NEW.resolve_event_id
            AND e.workflow_instance_id=c.workflow_instance_id AND e.command_id=c.resolution_command_id
        JOIN workflow_decision_answers d ON d.verification_receipt_id=NEW.verification_receipt_id
            AND d.question_id=NEW.question_id
        JOIN workflow_decision_questions q ON q.question_id=d.question_id
            AND q.workflow_instance_id=c.workflow_instance_id AND q.node_visit_id=c.node_visit_id
            AND q.assistance_case_id=c.assistance_case_id AND q.designated_human_principal_id=d.human_principal_id
        WHERE c.assistance_case_id=NEW.assistance_case_id AND e.actor_principal_id=NEW.resolved_by_principal_id AND c.status='RESOLVED'
          AND c.resolution_command_id=NEW.resolve_command_id;
    END IF;
    INSERT INTO workflow_custody_credit(workflow_instance_id, remaining, human_reset_at)
        VALUES (target_instance, 1, clock_timestamp())
    ON CONFLICT (workflow_instance_id) DO UPDATE
        SET remaining=1, human_reset_at=EXCLUDED.human_reset_at;
    RETURN NEW;
END $$;
CREATE TRIGGER custody_signed AFTER UPDATE OF successful_activation_id
    ON workflow_human_work_item_commands FOR EACH ROW
    WHEN (OLD.successful_activation_id IS NULL AND NEW.successful_activation_id IS NOT NULL)
    EXECUTE FUNCTION wf_custody_credit_on_human();
CREATE TRIGGER custody_linked AFTER INSERT ON workflow_decision_resolution_links
    FOR EACH ROW EXECUTE FUNCTION wf_custody_credit_on_human();

CREATE INDEX custody_open_failure ON workflow_responsibility_records
    (workflow_instance_id, node_visit_id, lease_expires_at) WHERE status='open';
CREATE INDEX custody_assistance_history ON workflow_assistance_cases
    (workflow_instance_id, node_visit_id, created_at);
CREATE INDEX custody_live ON workflow_instances(workflow_instance_id)
    WHERE NOT cancelled AND archived_at IS NULL;

CREATE VIEW workflow_custody AS
WITH facts AS (
  SELECT i.workflow_instance_id, i.domain_id, i.definition_version_id, i.current_node_visit_id AS node_visit_id,
         i.semantic_model_version, i.execution_class, dom.enabled AS domain_enabled, v.created_at AS entered, i.created_at AS born, a.activation_id,
         CASE WHEN a.owner_principal_id=v.assignee_principal_id AND p.enabled
                   AND v.workflow_instance_id=i.workflow_instance_id AND n.node_type='TASK'
                   AND n.definition_version_id=i.definition_version_id AND i.semantic_model_version=3
                   AND ((a.activation_kind='HUMAN_WORK_ITEM' AND p.principal_type='HUMAN')
                     OR (a.activation_kind='DISPATCH_INTENT' AND p.principal_type='AGENT'))
                   AND NOT EXISTS (SELECT FROM workflow_identity_successor_lines s
                                   WHERE s.source_principal_id=p.principal_id)
              THEN a.activation_kind END AS valid_kind,
         a.owner_principal_id AS assignee,
         coalesce((SELECT e.new_next_eligible_at FROM workflow_dispatch_eligibility_events e
                   WHERE e.activation_id=a.activation_id
                   ORDER BY e.created_at DESC, e.eligibility_event_id DESC LIMIT 1),
                   a.initial_next_eligible_at) AS eligible,
         c.assistance_case_id, c.status AS assistance, c.created_at AS requested, c.escalated_at,
         ow.principal_id AS domain_owner,
         follow.state AS follow_state, follow.next_check_at, follow.deadline_at,
         coalesce(follow.round,0) AS follow_round, h.used, h.resolved, r.failure_count, r.unproven,
         r.first_failure, r.lease_end, coalesce(b.remaining,0) AS remaining,
         EXISTS (
           SELECT FROM workflow_operation_effects fx
           WHERE fx.managed_instance_id=i.workflow_instance_id
             AND fx.state<>'REJECTED_ZERO_FACTS'
             AND (fx.first_authorizing_visit_id=v.node_visit_id OR fx.node_definition_id=v.node_id)
         ) OR EXISTS (
           SELECT FROM workflow_assistance_cases ac
           JOIN workflow_operation_effects fx ON fx.case_id=ac.assistance_case_id
           WHERE ac.workflow_instance_id=i.workflow_instance_id AND ac.node_visit_id=v.node_visit_id
             AND fx.state IN ('PREPARED','STARTED','UNKNOWN')
         ) AS effect_fence,
         CASE WHEN b.resumed_visit_id=i.current_node_visit_id THEN b.resumed_at END AS resumed
    FROM workflow_instances i
    JOIN domains dom ON dom.domain_id=i.domain_id
    LEFT JOIN workflow_node_visits v ON v.node_visit_id=i.current_node_visit_id
                                      AND v.workflow_instance_id=i.workflow_instance_id
    LEFT JOIN workflow_node_definitions n ON n.node_id=v.node_id
    LEFT JOIN workflow_custody_credit b ON b.workflow_instance_id=i.workflow_instance_id
    LEFT JOIN workflow_activations a ON a.node_visit_id=v.node_visit_id
              AND a.workflow_instance_id=i.workflow_instance_id
              AND NOT EXISTS (SELECT FROM workflow_activation_closures x WHERE x.activation_id=a.activation_id)
    LEFT JOIN principals p ON p.principal_id=a.owner_principal_id
    LEFT JOIN workflow_assistance_cases c ON c.node_visit_id=v.node_visit_id
              AND c.workflow_instance_id=i.workflow_instance_id AND c.status IN ('OWNER_PENDING','HUMAN_REQUIRED')
    LEFT JOIN workflow_owner_followups follow ON follow.assistance_case_id=c.assistance_case_id
              AND follow.workflow_instance_id=i.workflow_instance_id AND follow.node_visit_id=v.node_visit_id
    LEFT JOIN LATERAL (
       SELECT bnd.principal_id FROM domain_role_bindings bnd
       JOIN principals op ON op.principal_id=bnd.principal_id
       WHERE bnd.domain_id=i.domain_id AND dom.enabled AND bnd.enabled AND op.enabled
         AND bnd.role_key='DOMAIN_OWNER' AND c.status='OWNER_PENDING'
         AND NOT EXISTS (SELECT FROM workflow_identity_successor_lines s WHERE s.source_principal_id=op.principal_id)
    ) ow ON true
    LEFT JOIN LATERAL (
       SELECT count(*) FILTER (WHERE b.human_reset_at IS NULL OR ac.created_at>b.human_reset_at) AS used,
              max(ac.resolved_at) FILTER (WHERE ac.status='RESOLVED') AS resolved
       FROM workflow_assistance_cases ac WHERE ac.workflow_instance_id=i.workflow_instance_id
                                           AND ac.node_visit_id=v.node_visit_id
    ) h ON true
    LEFT JOIN LATERAL (
       SELECT count(*) AS failure_count,
              bool_or(f.effect_evidence <> 'trusted_not_executed' OR f.node_visit_id IS NULL
                   OR (f.dispatch_intent_id IS NOT NULL AND f.dispatch_intent_id IS DISTINCT FROM a.activation_id)) AS unproven,
              min(f.created_at) AS first_failure,
              min(coalesce(f.lease_expires_at, f.created_at+interval '300 seconds')) AS lease_end
       FROM workflow_responsibility_records f
       WHERE f.workflow_instance_id=i.workflow_instance_id AND f.status='open'
         AND (f.node_visit_id=v.node_visit_id OR f.node_visit_id IS NULL)
         AND NOT (f.effect_evidence='trusted_not_executed' AND EXISTS (
             SELECT FROM workflow_responsibility_claim_audit au
             WHERE au.responsibility_id=f.responsibility_id AND au.event='eligibility_rewind'))
    ) r ON true
   WHERE NOT i.cancelled AND i.archived_at IS NULL AND n.node_type IS DISTINCT FROM 'TERMINAL'
), classified AS (
  SELECT facts.*,
    CASE WHEN assistance='HUMAN_REQUIRED' THEN 'HU'
         WHEN assistance='OWNER_PENDING' THEN CASE WHEN domain_owner IS NULL THEN 'SY' ELSE 'OW' END
         WHEN valid_kind='HUMAN_WORK_ITEM' THEN 'HU'
         WHEN valid_kind IS NULL OR failure_count>0 OR NOT isfinite(eligible)
           OR effect_fence OR NOT domain_enabled OR execution_class<>'BUSINESS' THEN 'SY'
         ELSE 'AG' END AS role,
    CASE WHEN assistance='HUMAN_REQUIRED' THEN coalesce(escalated_at,requested)
         WHEN assistance='OWNER_PENDING' THEN requested
         WHEN first_failure IS NOT NULL AND valid_kind IS DISTINCT FROM 'HUMAN_WORK_ITEM' THEN first_failure
         ELSE greatest(coalesce(entered,born),resolved,resumed) END AS start_at
  FROM facts
), timed AS (
 SELECT classified.*,
    CASE role WHEN 'AG' THEN greatest(start_at, eligible) + interval '30 minutes'
              WHEN 'OW' THEN least(next_check_at, deadline_at, requested+interval '1 hour')
              WHEN 'SY' THEN CASE WHEN assistance IS NULL AND isfinite(lease_end) THEN lease_end
                                  ELSE start_at+interval '300 seconds' END END AS due
 FROM classified
)
SELECT workflow_instance_id, domain_id, definition_version_id, node_visit_id, activation_id, assistance_case_id,
       role,
       CASE WHEN role='OW' THEN domain_owner WHEN role='SY' THEN workflow_instance_id
            WHEN assistance='HUMAN_REQUIRED' THEN assistance_case_id ELSE assignee END AS holder_id,
       CASE WHEN isfinite(start_at) THEN start_at ELSE 'epoch'::timestamptz END AS since,
       CASE role WHEN 'OW' THEN 'WAKE' WHEN 'SY' THEN 'LEASE' WHEN 'AG' THEN 'SLA' END AS trigger_kind,
       CASE WHEN role='HU' THEN NULL WHEN isfinite(due) THEN due ELSE 'epoch'::timestamptz END AS next_trigger_at,
       CASE WHEN role='HU' THEN NULL
            WHEN assistance='OWNER_PENDING' AND domain_owner IS NULL THEN 'OWNER_MISSING'
            WHEN follow_state='GOV_REQUIRED' THEN 'GOV_REQUIRED'
            WHEN assistance='OWNER_PENDING' THEN 'OWNER_PENDING'
            WHEN valid_kind IS NULL THEN 'ACTIVATION_GAP'
            WHEN NOT domain_enabled THEN 'DOMAIN_DISABLED'
            WHEN execution_class<>'BUSINESS' THEN 'NON_BUSINESS'
            WHEN NOT isfinite(eligible) THEN 'INVALID_ELIGIBILITY'
            WHEN effect_fence THEN 'EFFECT_FENCED'
            WHEN failure_count>1 AND unproven THEN 'COMPETING_FAILURES'
            WHEN unproven THEN 'RECONCILE'
            WHEN remaining=0 THEN 'RECOVERY_EXHAUSTED'
            WHEN failure_count>=1 THEN 'LEASE_RECOVERY'
            ELSE 'CHECK_PROGRESS' END AS reason,
       remaining AS recovery_remaining, used AS assistance_used, follow_round, eligible AS dispatch_eligible_at,
       NULL::smallint AS level, NULL::uuid AS root_matter_id, NULL::uuid AS window_id
FROM timed;

-- CTR-CD-003. A proof can refer only to the direct producer of this Visit.
-- No implicit fallback to an older submission or to the instance artifact label.
CREATE VIEW workflow_delivery_sources AS
SELECT i.workflow_instance_id, a.activation_id, a.activation_kind AS review_kind, av.node_visit_id AS review_visit_id,
       a.owner_principal_id AS reviewer_principal_id, p.author_principal_id AS producer_principal_id,
       p.submission_id AS producer_submission_id, p.payload_digest AS artifact_sha256,
       cr.context_revision_id, cr.payload_digest AS input_digest, e.event_id AS producer_event_id
FROM workflow_instances i
JOIN workflow_context_revisions cr ON cr.workflow_instance_id=i.workflow_instance_id
    AND cr.context_revision_id=i.current_context_revision_id
JOIN workflow_activations a ON a.workflow_instance_id=i.workflow_instance_id
JOIN workflow_node_visits av ON av.node_visit_id=a.node_visit_id
    AND av.workflow_instance_id=i.workflow_instance_id AND av.assignee_principal_id=a.owner_principal_id
JOIN workflow_events e ON e.workflow_instance_id=i.workflow_instance_id AND e.target_node_visit_id=av.node_visit_id
    AND e.context_revision_id=cr.context_revision_id AND e.transition_effect='ADVANCE'
    AND e.to_node_id=av.node_id
JOIN workflow_node_visits pv ON pv.node_visit_id=e.source_node_visit_id AND pv.workflow_instance_id=i.workflow_instance_id
    AND pv.assignee_principal_id=e.actor_principal_id AND pv.node_id=e.from_node_id
JOIN workflow_transition_definitions t ON t.transition_id=av.entered_by_transition_id
    AND t.definition_version_id=i.definition_version_id AND t.source_node_id=pv.node_id
    AND t.target_node_id=av.node_id AND t.transition_effect='ADVANCE'
    AND e.event_data->>'transition_definition_id'=t.transition_id::text
JOIN workflow_submissions p ON p.submission_id=e.submission_id AND p.workflow_instance_id=i.workflow_instance_id
    AND p.source_node_visit_id=pv.node_visit_id AND p.context_revision_id=cr.context_revision_id
    AND p.transition_id=t.transition_id AND p.author_principal_id=e.actor_principal_id
    AND p.payload_digest=e.event_data->>'submission_payload_digest'
JOIN workflow_activations pa ON pa.node_visit_id=pv.node_visit_id
    AND pa.workflow_instance_id=i.workflow_instance_id AND pa.owner_principal_id=p.author_principal_id
JOIN workflow_activation_closures pc ON pc.activation_id=pa.activation_id
    AND pc.event_id=e.event_id AND pc.command_id=e.command_id AND pc.closure_reason='TRANSITIONED'
JOIN workflow_command_receipts r ON r.command_id=e.command_id AND r.principal_id=p.author_principal_id
    AND r.receipt_status='COMPLETED' AND r.response_status BETWEEN 200 AND 299
    AND r.response_body->>'submissionId'=p.submission_id::text
    AND r.response_body->>'currentNodeVisitId'=av.node_visit_id::text
WHERE i.semantic_model_version=3 AND NOT i.cancelled
  AND ((e.event_type='WORKFLOW_TRANSITION_COMMITTED'
       AND ((r.command_type='EXECUTE_WORKFLOW_TRANSITION' AND pa.activation_kind='DISPATCH_INTENT')
         OR (r.command_type='SUBMIT_HUMAN_WORK_ITEM' AND pa.activation_kind='HUMAN_WORK_ITEM'
             AND EXISTS (SELECT FROM workflow_human_work_item_commands h
                         WHERE h.command_id=r.command_id AND h.successful_activation_id=pa.activation_id
                           AND h.transition_id=t.transition_id AND h.domain_id=i.domain_id))))
       OR (e.event_type='WORKFLOW_CONTEXT_REVISED_AND_TRANSITION_COMMITTED'
           AND r.command_type='REVISE_CONTEXT_AND_TRANSITION' AND pa.activation_kind='DISPATCH_INTENT'))
  AND p.author_principal_id<>a.owner_principal_id AND p.payload_digest<>cr.payload_digest
  AND NOT EXISTS (SELECT FROM workflow_identity_successor_lines s
                  WHERE s.source_principal_id IN (p.author_principal_id,a.owner_principal_id));

CREATE TABLE workflow_acceptances (
    acceptance_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    workflow_instance_id uuid NOT NULL UNIQUE REFERENCES workflow_instances,
    activation_id uuid NOT NULL UNIQUE REFERENCES workflow_activations,
    terminal_event_id uuid NOT NULL UNIQUE REFERENCES workflow_events,
    reviewer_submission_id uuid NOT NULL UNIQUE REFERENCES workflow_submissions,
    producer_submission_id uuid NOT NULL REFERENCES workflow_submissions,
    producer_principal_id uuid NOT NULL REFERENCES principals,
    reviewer_principal_id uuid NOT NULL REFERENCES principals,
    input_digest text NOT NULL CHECK (input_digest ~ '^[0-9a-f]{64}$'),
    artifact_sha256 text NOT NULL CHECK (artifact_sha256 ~ '^[0-9a-f]{64}$'),
    sealed_at timestamptz NOT NULL DEFAULT clock_timestamp() CHECK (isfinite(sealed_at)),
    CHECK (reviewer_principal_id <> producer_principal_id AND artifact_sha256 <> input_digest)
);

CREATE FUNCTION wf_verify_delivery_seal() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    -- The command must be live at insertion, then complete at commit. A
    -- historical terminal cannot be retroactively turned into a delivery.
    IF NOT EXISTS (
      SELECT FROM workflow_delivery_sources src
      JOIN workflow_instances i USING (workflow_instance_id)
      JOIN workflow_events e ON e.workflow_instance_id=i.workflow_instance_id
        AND e.event_id=NEW.terminal_event_id AND e.source_node_visit_id=src.review_visit_id
        AND e.target_node_visit_id=i.current_node_visit_id AND e.actor_principal_id=src.reviewer_principal_id
        AND e.context_revision_id=src.context_revision_id AND e.event_type='WORKFLOW_TRANSITION_COMMITTED'
        AND e.transition_effect='ADVANCE' AND e.event_sequence=i.workflow_state_version
      JOIN workflow_command_receipts cmd ON cmd.command_id=e.command_id AND cmd.principal_id=e.actor_principal_id
      JOIN workflow_activation_closures x ON x.activation_id=src.activation_id AND x.event_id=e.event_id
        AND x.command_id=e.command_id AND x.closure_reason='TRANSITIONED'
      JOIN workflow_submissions review ON review.submission_id=e.submission_id
        AND review.workflow_instance_id=i.workflow_instance_id AND review.source_node_visit_id=src.review_visit_id
        AND review.author_principal_id=e.actor_principal_id AND review.context_revision_id=src.context_revision_id
        AND review.payload_digest=e.event_data->>'submission_payload_digest'
      JOIN workflow_node_visits tv ON tv.node_visit_id=e.target_node_visit_id
        AND tv.workflow_instance_id=i.workflow_instance_id AND tv.node_id=e.to_node_id
      JOIN workflow_node_definitions tn ON tn.node_id=tv.node_id AND tn.node_type='TERMINAL'
        AND tn.definition_version_id=i.definition_version_id
      JOIN workflow_node_visits rv ON rv.node_visit_id=e.source_node_visit_id AND rv.node_id=e.from_node_id
      JOIN workflow_node_definitions rn ON rn.node_id=rv.node_id AND rn.node_type='TASK'
        AND rn.definition_version_id=i.definition_version_id
      JOIN workflow_transition_definitions edge ON edge.transition_id=review.transition_id
        AND edge.transition_id=rn.primary_advance_transition_id AND edge.transition_id=tv.entered_by_transition_id
        AND edge.source_node_id=rv.node_id AND edge.target_node_id=tv.node_id
        AND edge.definition_version_id=i.definition_version_id AND edge.transition_effect='ADVANCE'
        AND edge.submission_schema->'x-workflow-delivery'='1'::jsonb
        AND edge.transition_id::text=e.event_data->>'transition_definition_id'
      WHERE src.workflow_instance_id=NEW.workflow_instance_id AND src.activation_id=NEW.activation_id
        AND review.submission_id=NEW.reviewer_submission_id
        AND src.producer_submission_id=NEW.producer_submission_id AND src.producer_principal_id=NEW.producer_principal_id
        AND src.reviewer_principal_id=NEW.reviewer_principal_id
        AND src.input_digest=NEW.input_digest AND src.artifact_sha256=NEW.artifact_sha256
        AND review.payload->'deliveryAttestation'=jsonb_build_object(
             'producerSubmissionId',src.producer_submission_id,'inputDigest',src.input_digest,
             'artifactSha256',src.artifact_sha256,'verdict','PASS')
        AND ((cmd.command_type='EXECUTE_WORKFLOW_TRANSITION' AND src.review_kind='DISPATCH_INTENT')
          OR (cmd.command_type='SUBMIT_HUMAN_WORK_ITEM' AND src.review_kind='HUMAN_WORK_ITEM'))
        AND ((TG_WHEN='BEFORE' AND cmd.receipt_status='PROCESSING') OR
             (TG_WHEN='AFTER' AND cmd.receipt_status='COMPLETED' AND cmd.response_status BETWEEN 200 AND 299
              AND cmd.response_body->>'submissionId'=review.submission_id::text
              AND cmd.response_body->>'currentNodeVisitId'=tv.node_visit_id::text
              AND (cmd.command_type<>'SUBMIT_HUMAN_WORK_ITEM' OR EXISTS(
                   SELECT FROM workflow_human_work_item_commands h
                   WHERE h.command_id=cmd.command_id AND h.successful_activation_id=src.activation_id))))
    ) THEN
        RAISE EXCEPTION 'unbound delivery seal' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER verify_delivery_command BEFORE INSERT ON workflow_acceptances
    FOR EACH ROW EXECUTE FUNCTION wf_verify_delivery_seal();
CREATE CONSTRAINT TRIGGER verify_delivery_completion AFTER INSERT ON workflow_acceptances
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION wf_verify_delivery_seal();

CREATE FUNCTION wf_preserve_delivery_seal() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'immutable delivery seal' USING ERRCODE='23514';
END $$;
CREATE TRIGGER preserve_delivery_seal BEFORE UPDATE OR DELETE OR TRUNCATE ON workflow_acceptances
    FOR EACH STATEMENT EXECUTE FUNCTION wf_preserve_delivery_seal();
