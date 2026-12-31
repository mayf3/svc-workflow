-- CTR-CW-001..005. Disabled by default. No scan, backfill, or replacement
-- of existing identities. A subscription never follows a moving release.
CREATE TABLE workflow_subscriptions (
    subscription_id uuid PRIMARY KEY,
    domain_id uuid NOT NULL REFERENCES domains,
    source_definition_id uuid NOT NULL REFERENCES workflow_definitions,
    target_definition_id uuid NOT NULL REFERENCES workflow_definitions,
    source_definition_version_id uuid NOT NULL REFERENCES workflow_definition_versions,
    target_definition_version_id uuid NOT NULL REFERENCES workflow_definition_versions,
    source_digest text NOT NULL CHECK (source_digest ~ '^[0-9a-f]{64}$'),
    target_digest text NOT NULL CHECK (target_digest ~ '^[0-9a-f]{64}$'),
    created_by_principal_id uuid NOT NULL REFERENCES principals,
    eligibility_epoch bigint NOT NULL CHECK (eligibility_epoch > 0),
    payload_template jsonb NOT NULL CHECK (jsonb_typeof(payload_template)='object'),
    enabled boolean NOT NULL DEFAULT false,
    mode text NOT NULL DEFAULT 'SHADOW' CHECK (mode IN ('SHADOW','ACTIVE')),
    generation bigint NOT NULL DEFAULT 1 CHECK (generation BETWEEN 1 AND 9007199254740991),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK (source_definition_id <> target_definition_id),
    UNIQUE (source_definition_id, target_definition_version_id)
);
CREATE INDEX subscriptions_domain ON workflow_subscriptions(domain_id, source_definition_version_id);

CREATE FUNCTION wf_pin_subscription() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'UPDATE' OR
       (to_jsonb(NEW)-ARRAY['enabled','mode','generation']) <>
       (to_jsonb(OLD)-ARRAY['enabled','mode','generation'])
       OR NEW.generation <> OLD.generation+1 OR (OLD.enabled AND NEW.mode <> OLD.mode) THEN
        RAISE EXCEPTION 'invalid subscription change' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER pin_subscription BEFORE UPDATE OR DELETE ON workflow_subscriptions
    FOR EACH ROW EXECUTE FUNCTION wf_pin_subscription();

ALTER TABLE workflow_outbox DROP CONSTRAINT workflow_outbox_outbox_kind_check,
    ADD CONSTRAINT workflow_outbox_outbox_kind_check CHECK (outbox_kind IN (
    'FORUM_EVENT','EXECUTION_KICK','OWNER_ASSISTANCE_WAKE','HR_ESCALATION_WAKE','CROSS_WORKFLOW_WAKE'));

CREATE TABLE workflow_wake_ledger (
    wake_id uuid PRIMARY KEY,
    upstream_instance_id uuid NOT NULL REFERENCES workflow_instances,
    upstream_terminal_event_id uuid NOT NULL REFERENCES workflow_events,
    acceptance_id uuid NOT NULL REFERENCES workflow_acceptances,
    subscription_id uuid NOT NULL REFERENCES workflow_subscriptions,
    subscription_generation bigint NOT NULL CHECK (subscription_generation > 0),
    mode text NOT NULL CHECK (mode IN ('ACTIVE','SHADOW')),
    outbox_id uuid NOT NULL UNIQUE REFERENCES workflow_outbox,
    state text NOT NULL DEFAULT 'ARMED' CHECK (state IN ('ARMED','ESCALATED','CREATED','RETIRED')),
    generation bigint NOT NULL DEFAULT 1 CHECK (generation BETWEEN 1 AND 9007199254740991),
    attempt_count integer NOT NULL DEFAULT 0 CHECK (attempt_count BETWEEN 0 AND 3),
    created_instance_id uuid UNIQUE REFERENCES workflow_instances,
    creation_command_id uuid UNIQUE REFERENCES workflow_command_receipts,
    reason text CHECK (reason IN ('ADMISSION_TEMPORARY','ADMISSION_REJECTED','TARGET_INVALID',
                                  'INELIGIBLE','DISABLED','RETRIES_EXHAUSTED')),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (upstream_instance_id, upstream_terminal_event_id, subscription_id),
    CHECK ((state='CREATED') = (created_instance_id IS NOT NULL)),
    CHECK ((state='CREATED') = (creation_command_id IS NOT NULL)),
    CHECK (state<>'ARMED' OR (attempt_count<3 AND
        ((attempt_count=0 AND reason IS NULL) OR (attempt_count>0 AND reason IS NOT DISTINCT FROM 'ADMISSION_TEMPORARY')))),
    CHECK (state<>'CREATED' OR (attempt_count>0 AND reason IS NULL)),
    CHECK (state NOT IN ('ESCALATED','RETIRED') OR reason IS NOT NULL),
    CHECK (mode='ACTIVE' OR (attempt_count=0 AND generation=1 AND state IN ('ARMED','RETIRED')))
);
CREATE INDEX wake_unsettled ON workflow_wake_ledger(subscription_id,subscription_generation)
    WHERE state IN ('ARMED','ESCALATED');
CREATE INDEX wake_due ON workflow_outbox(next_attempt_at, outbox_id)
    WHERE outbox_kind='CROSS_WORKFLOW_WAKE' AND delivered_at IS NULL AND dead_lettered_at IS NULL;

-- A receipt completed before this transaction is never a new source.
CREATE FUNCTION wf_pin_wake() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='INSERT' THEN
        IF NEW.state='ARMED' AND NEW.attempt_count=0 AND NEW.generation=1 AND EXISTS (
            SELECT FROM workflow_acceptances a
            JOIN workflow_instances i USING(workflow_instance_id)
            JOIN workflow_events e ON e.event_id=a.terminal_event_id
            JOIN workflow_command_receipts r ON r.command_id=e.command_id
            JOIN workflow_subscriptions s ON s.subscription_id=NEW.subscription_id
            WHERE a.acceptance_id=NEW.acceptance_id AND a.workflow_instance_id=NEW.upstream_instance_id
              AND a.terminal_event_id=NEW.upstream_terminal_event_id AND r.receipt_status='PROCESSING'
              AND i.domain_id=s.domain_id AND i.definition_version_id=s.source_definition_version_id
              AND i.execution_class='BUSINESS' AND i.semantic_model_version=3
              AND s.enabled AND s.generation=NEW.subscription_generation AND s.mode=NEW.mode
        ) THEN RETURN NEW; END IF;
    ELSIF TG_OP='UPDATE' AND
        (to_jsonb(NEW)-ARRAY['state','generation','attempt_count','reason','updated_at','created_instance_id','creation_command_id'])
        = (to_jsonb(OLD)-ARRAY['state','generation','attempt_count','reason','updated_at','created_instance_id','creation_command_id'])
        AND ((OLD.state='ARMED' AND NEW.generation=OLD.generation
              AND NEW.attempt_count=OLD.attempt_count+1 AND NEW.state IN ('ARMED','CREATED','ESCALATED'))
          OR (OLD.state IN ('ARMED','ESCALATED') AND NEW.state='RETIRED'
              AND NEW.generation=OLD.generation AND NEW.attempt_count=OLD.attempt_count)
          OR (OLD.state='ESCALATED' AND NEW.state='ARMED'
              AND NEW.generation=OLD.generation+1 AND NEW.attempt_count=0)) THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'invalid wake origin or transition' USING ERRCODE='23514';
END $$;
CREATE TRIGGER pin_wake BEFORE INSERT OR UPDATE OR DELETE ON workflow_wake_ledger
    FOR EACH ROW EXECUTE FUNCTION wf_pin_wake();

-- The inverse change also matters: retiring a generation must not strand its wakes.
CREATE FUNCTION wf_drained_previous_generation() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT FROM workflow_wake_ledger WHERE subscription_id=OLD.subscription_id
                 AND subscription_generation=OLD.generation AND state IN ('ARMED','ESCALATED')) THEN
        RAISE EXCEPTION 'unsettled subscription generation' USING ERRCODE='23514';
    END IF;
    RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER subscription_drained AFTER UPDATE ON workflow_subscriptions
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION wf_drained_previous_generation();

-- Check both directions at commit, including an outbox-only mutation.
CREATE FUNCTION wf_wake_pair() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    expected uuid;
BEGIN
    IF TG_TABLE_NAME='workflow_outbox' AND TG_OP='UPDATE' THEN
        IF OLD.outbox_id<>NEW.outbox_id OR OLD.outbox_kind<>NEW.outbox_kind
           OR OLD.delivered_at IS NOT NULL
           OR (OLD.attempt_count=NEW.attempt_count AND NEW.delivered_at IS NULL) THEN
            RAISE EXCEPTION 'wake outbox identity changed' USING ERRCODE='23514';
        END IF;
    END IF;
    expected := NEW.outbox_id;
    IF NOT EXISTS (
        SELECT FROM workflow_wake_ledger w
        JOIN workflow_outbox o ON w.outbox_id=o.outbox_id
        JOIN workflow_subscriptions s ON w.subscription_id=s.subscription_id
        WHERE o.outbox_id=expected AND o.outbox_kind='CROSS_WORKFLOW_WAKE'
          AND o.workflow_instance_id=w.upstream_instance_id AND o.event_key='wake:'||w.wake_id::text
          AND o.payload=jsonb_build_object('wakeId',w.wake_id) AND o.attempt_count=w.attempt_count
          AND o.last_error IS NOT DISTINCT FROM w.reason
          AND (o.delivered_at IS NOT NULL)=(w.state IN ('CREATED','RETIRED'))
          AND (o.dead_lettered_at IS NOT NULL)=(w.state='ESCALATED')
          AND (w.state IN ('RETIRED','CREATED') OR
               (s.enabled AND s.mode=w.mode AND s.generation=w.subscription_generation))
          AND (w.state<>'CREATED' OR EXISTS (
              SELECT FROM workflow_instances i
              JOIN workflow_events e ON e.workflow_instance_id=i.workflow_instance_id
              JOIN workflow_command_receipts r ON r.command_id=e.command_id
              WHERE e.event_type='INSTANCE_CREATED' AND e.event_sequence=1
                AND i.workflow_instance_id=w.created_instance_id AND i.domain_id=s.domain_id
                AND i.definition_version_id=s.target_definition_version_id
                AND i.created_by_principal_id=s.created_by_principal_id AND i.execution_class='BUSINESS'
                AND e.command_id=w.creation_command_id AND e.actor_principal_id=s.created_by_principal_id
                AND r.principal_id=s.created_by_principal_id AND r.command_type='CREATE_WORKFLOW_INSTANCE'
                AND r.idempotency_key='wake:'||w.wake_id::text||':g'||w.generation::text
                AND r.receipt_status='COMPLETED' AND r.response_status BETWEEN 200 AND 299
                AND r.response_body->>'workflowInstanceId'=i.workflow_instance_id::text))
    ) THEN RAISE EXCEPTION 'unpaired wake' USING ERRCODE='23514'; END IF;
    RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER pair_ledger AFTER INSERT OR UPDATE ON workflow_wake_ledger
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION wf_wake_pair();
CREATE CONSTRAINT TRIGGER pair_outbox_insert AFTER INSERT ON workflow_outbox
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.outbox_kind='CROSS_WORKFLOW_WAKE')
    EXECUTE FUNCTION wf_wake_pair();
CREATE CONSTRAINT TRIGGER pair_outbox_update AFTER UPDATE ON workflow_outbox
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
    WHEN (NEW.outbox_kind='CROSS_WORKFLOW_WAKE' OR OLD.outbox_kind='CROSS_WORKFLOW_WAKE')
    EXECUTE FUNCTION wf_wake_pair();

-- Protect the reserved *canonical* key space, even for old HTTP binaries.
-- No legacy receipt is rewritten or inspected. Failed savepoints leave no key.
CREATE FUNCTION wf_wake_receipt() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM workflow_wake_ledger WHERE creation_command_id=NEW.command_id) THEN
        RAISE EXCEPTION 'unpaired wake command' USING ERRCODE='23514';
    END IF;
    RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER native_wake_command AFTER INSERT ON workflow_command_receipts
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
    WHEN (NEW.idempotency_key ~ '^wake:[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}:g[1-9][0-9]*$')
    EXECUTE FUNCTION wf_wake_receipt();

-- No invented instance, owner role or dispatch. A shadow is only a count.
CREATE VIEW workflow_wake_custody AS
SELECT w.wake_id, s.domain_id, w.subscription_id,
       CASE WHEN w.state='ARMED' THEN 'SY' ELSE 'HU' END AS role,
       w.wake_id AS holder_id, w.updated_at AS since,
       CASE WHEN w.state='ARMED' THEN 'LEASE' END AS trigger_kind,
       CASE WHEN w.state='ARMED' THEN o.next_attempt_at END AS next_trigger_at,
       w.reason
  FROM workflow_wake_ledger w JOIN workflow_subscriptions s USING(subscription_id)
  JOIN workflow_outbox o USING(outbox_id)
 WHERE w.state IN ('ARMED','ESCALATED') AND w.mode='ACTIVE';

-- CTR-CW-006. First proven rejection per activation and state version. No request body or replay token.
-- The historical observation is not a second dispatch or recovery queue.
CREATE TABLE workflow_wake_admission_holds (
    activation_id uuid NOT NULL REFERENCES workflow_activations,
    workflow_instance_id uuid NOT NULL REFERENCES workflow_wake_ledger(created_instance_id),
    node_visit_id uuid NOT NULL,
    state_version integer NOT NULL CHECK (state_version>0),
    request_digest text NOT NULL CHECK (request_digest ~ '^[0-9a-f]{64}$'),
    reason text NOT NULL CHECK (reason IN ('ADMISSION_TEMPORARY','ADMISSION_REJECTED')),
    admission_code text NOT NULL CHECK (admission_code ~ '^admission_[a-z_]{1,48}$'),
    observed_at timestamptz NOT NULL DEFAULT clock_timestamp() CHECK (isfinite(observed_at)),
    checked_at timestamptz CHECK (isfinite(checked_at)),
    disposition text CHECK (disposition IN ('BLOCKED','SUPERSEDED')),
    PRIMARY KEY(activation_id,state_version),
    UNIQUE(node_visit_id,state_version),
    CHECK ((checked_at IS NULL)=(disposition IS NULL)),
    FOREIGN KEY (node_visit_id,workflow_instance_id)
        REFERENCES workflow_node_visits(node_visit_id,workflow_instance_id)
);
CREATE INDEX wake_unchecked ON workflow_wake_admission_holds(observed_at,activation_id,state_version)
    WHERE checked_at IS NULL;
CREATE FUNCTION wf_pin_wake_hold() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD.checked_at IS NULL AND NEW.checked_at IS NOT NULL
       AND (to_jsonb(OLD)-ARRAY['checked_at','disposition'])=(to_jsonb(NEW)-ARRAY['checked_at','disposition'])
    THEN RETURN NEW; END IF;
    RAISE EXCEPTION 'immutable admission evidence' USING ERRCODE='23514';
END $$;
CREATE TRIGGER pin_wake_hold BEFORE UPDATE OR DELETE ON workflow_wake_admission_holds
    FOR EACH ROW EXECUTE FUNCTION wf_pin_wake_hold();

-- Preserve the complete existing classifier. Only the exact, still-open
-- unassisted machine Visit can acquire the more specific technical hold.
ALTER VIEW workflow_custody RENAME TO workflow_custody_base;
CREATE VIEW workflow_custody AS
SELECT c.workflow_instance_id,c.domain_id,c.definition_version_id,c.node_visit_id,c.activation_id,
       c.assistance_case_id,
       CASE WHEN h.disposition='BLOCKED' THEN 'HU'
            WHEN h.activation_id IS NOT NULL THEN 'SY' ELSE c.role END AS role,
       CASE WHEN h.disposition='BLOCKED' THEN h.activation_id
            WHEN h.activation_id IS NOT NULL THEN c.workflow_instance_id ELSE c.holder_id END AS holder_id,
       coalesce(h.checked_at,h.observed_at,c.since) AS since,
       CASE WHEN h.disposition='BLOCKED' THEN NULL
            WHEN h.activation_id IS NOT NULL THEN 'LEASE' ELSE c.trigger_kind END AS trigger_kind,
       CASE WHEN h.disposition='BLOCKED' THEN NULL
            WHEN h.activation_id IS NOT NULL THEN h.observed_at+interval '300 seconds'
            ELSE c.next_trigger_at END AS next_trigger_at,
       CASE WHEN h.disposition='BLOCKED' THEN 'ADMISSION_BLOCKED' ELSE coalesce(h.reason,c.reason) END AS reason,
       c.recovery_remaining,c.assistance_used,c.follow_round,c.dispatch_eligible_at,
       c.level,c.root_matter_id,c.window_id
  FROM workflow_custody_base c
  LEFT JOIN workflow_wake_admission_holds h
    ON h.activation_id=c.activation_id AND h.node_visit_id=c.node_visit_id
   AND h.workflow_instance_id=c.workflow_instance_id AND c.assistance_case_id IS NULL
   AND c.role<>'HU' AND h.disposition IS DISTINCT FROM 'SUPERSEDED'
   AND EXISTS (SELECT FROM workflow_instances i WHERE i.workflow_instance_id=c.workflow_instance_id
                 AND i.workflow_state_version=h.state_version)
   AND NOT EXISTS (SELECT FROM workflow_activation_closures x WHERE x.activation_id=h.activation_id);
