-- CTR-M5B-006..009. No policy change for existing Cases. Missing historical
-- provenance is not evidence of either enrollment or exemption.
CREATE TABLE workflow_m5_case_births (
    assistance_case_id uuid PRIMARY KEY REFERENCES workflow_assistance_cases,
    domain_id uuid NOT NULL REFERENCES domains,
    workflow_instance_id uuid NOT NULL REFERENCES workflow_instances,
    node_visit_id uuid NOT NULL REFERENCES workflow_node_visits,
    request_command_id uuid NOT NULL UNIQUE REFERENCES workflow_command_receipts,
    source text NOT NULL CHECK (source IN ('REQUEST_WORKFLOW_ASSISTANCE','SYSTEM_EXECUTION_ESCALATION')),
    initial_owner_id uuid NOT NULL REFERENCES principals,
    managed boolean NOT NULL,
    rule_version smallint NOT NULL DEFAULT 1 CHECK (rule_version = 1),
    UNIQUE (assistance_case_id,domain_id,workflow_instance_id,node_visit_id)
);

-- Discover classification duty by joining the original OWNER_PENDING Case
-- and the latest routing. The initial owner is historical, never an auth grant.
CREATE INDEX workflow_m5_classification_duty ON workflow_m5_case_births
    (domain_id, initial_owner_id, assistance_case_id) WHERE managed;

CREATE FUNCTION workflow_m5_case_birth() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    scope_id uuid;
    holder uuid;
    is_business boolean;
    opted_in boolean;
    policy_request boolean;
BEGIN
    SELECT domain_id, execution_class = 'BUSINESS' INTO STRICT scope_id, is_business
    FROM workflow_instances WHERE workflow_instance_id = NEW.workflow_instance_id;
    -- Same lock as the switch writer, even before the first configuration row.
    PERFORM workflow_m5_writer(scope_id);
    SELECT b.principal_id INTO holder
    FROM domain_role_bindings b JOIN principals p USING (principal_id)
    WHERE b.domain_id = scope_id AND b.role_key='DOMAIN_OWNER' AND b.enabled AND p.enabled;
    -- The application always verifies the holder. An incomplete externally
    -- imported row cannot be treated as a proven legacy or managed Case.
    IF holder IS NULL THEN RETURN NEW; END IF;
    SELECT enabled INTO opted_in FROM workflow_decision_cohorts WHERE domain_id=scope_id;
    -- The execution-policy path creates a completed synthetic request receipt
    -- inside its outer command. Never infer origin from client payload or key.
    SELECT receipt_status='COMPLETED' AND response_body='{"source":"execution_policy"}'::jsonb
    INTO STRICT policy_request FROM workflow_command_receipts WHERE command_id=NEW.request_command_id;
    INSERT INTO workflow_m5_case_births
        (assistance_case_id,domain_id,workflow_instance_id,node_visit_id,request_command_id,
         source,initial_owner_id,managed)
    VALUES (NEW.assistance_case_id,scope_id,NEW.workflow_instance_id,NEW.node_visit_id,NEW.request_command_id,
            CASE WHEN policy_request THEN 'SYSTEM_EXECUTION_ESCALATION'
                 ELSE 'REQUEST_WORKFLOW_ASSISTANCE' END,holder,is_business AND COALESCE(opted_in,false));
    RETURN NEW;
END $$;

CREATE TRIGGER workflow_m5_pin_birth AFTER INSERT ON workflow_assistance_cases
    FOR EACH ROW WHEN (NEW.status='OWNER_PENDING') EXECUTE FUNCTION workflow_m5_case_birth();

CREATE FUNCTION workflow_m5_fixed_record() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'immutable M5 decision record' USING ERRCODE='23514';
END $$;
CREATE TRIGGER workflow_m5_birth_immutable BEFORE UPDATE OR DELETE ON workflow_m5_case_births
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();

-- A narrowly scoped, independently provisioned verification permission. Its
-- issuer is the trusted source authority, not membership, a workflow Owner, an
-- HTTP payload or an API in this service. Each permission seals one specific
-- immutable source edition and the actual original question (including every
-- option and consequence). A new edition supersedes the old one permanently.
CREATE TABLE workflow_m5_escalation_authorities (
    authority_ref uuid PRIMARY KEY,
    domain_id uuid NOT NULL,
    assistance_case_id uuid NOT NULL,
    workflow_instance_id uuid NOT NULL,
    node_visit_id uuid NOT NULL,
    decision_revision integer NOT NULL,
    source_type text NOT NULL CHECK (btrim(source_type)<>''),
    source_id text NOT NULL CHECK (btrim(source_id)<>''),
    source_version bigint NOT NULL CHECK (source_version > 0),
    verifier_id uuid NOT NULL REFERENCES principals,
    owner_id uuid NOT NULL REFERENCES principals CHECK (owner_id <> verifier_id),
    eligibility_epoch bigint NOT NULL CHECK (eligibility_epoch > 0),
    request_event_id uuid NOT NULL REFERENCES workflow_events,
    context_revision_id uuid NOT NULL,
    workflow_state_version integer NOT NULL CHECK (workflow_state_version > 0),
    question_draft_digest text NOT NULL CHECK (question_draft_digest ~ '^[0-9a-f]{64}$'),
    human_principal_id uuid NOT NULL,
    designation_epoch bigint NOT NULL CHECK (designation_epoch > 0),
    valid_from timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at timestamptz NOT NULL,
    revoked boolean NOT NULL DEFAULT false,
    CHECK (isfinite(valid_from) AND (expires_at IS NULL OR (isfinite(expires_at) AND expires_at > valid_from))),
    CHECK (verifier_id <> human_principal_id AND owner_id <> human_principal_id),
    UNIQUE (authority_ref,domain_id),
    UNIQUE (assistance_case_id,decision_revision,source_type,source_id,source_version),
    FOREIGN KEY (assistance_case_id,domain_id,workflow_instance_id,node_visit_id)
        REFERENCES workflow_m5_case_births (assistance_case_id,domain_id,workflow_instance_id,node_visit_id),
    FOREIGN KEY (assistance_case_id,decision_revision)
        REFERENCES workflow_decision_routings (assistance_case_id,decision_revision),
    FOREIGN KEY (context_revision_id,workflow_instance_id)
        REFERENCES workflow_context_revisions (context_revision_id,workflow_instance_id)
);

-- Minimal typed attestations, not a copy of any business payload. Each
-- observed result belongs to an independently authorized edition above.
-- The subject digest is checked against the actual request, decision or
-- context at consumption. No text or caller-provided verdict is trusted.
CREATE TABLE workflow_m5_escalation_facts (
    proof_ref uuid PRIMARY KEY,
    authority_ref uuid NOT NULL,
    domain_id uuid NOT NULL,
    kind text NOT NULL CHECK (kind IN ('ACCEPTANCE','ATTEMPT_RESULT','NON_COVERAGE','NECESSITY')),
    subject_digest text NOT NULL CHECK (subject_digest ~ '^[0-9a-f]{64}$'),
    operation text NOT NULL CHECK (operation IN
        ('VERIFY_ORIGINAL_GOAL','EVALUATE_OPTIONS','CHECK_PRIOR_DECISIONS','CHECK_HUMAN_REQUIREMENT')),
    outcome text NOT NULL CHECK (outcome IN
        ('GOAL_CONFIRMED','NO_DELEGABLE_OPTION','NO_APPLICABLE_DECISION',
         'NEW_PERMISSION','NEW_CHOICE','PERSONAL_FACT','UNKNOWN','ALREADY_COVERED','AUTOMATIC_RESULT')),
    valid_from timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at timestamptz,
    revoked boolean NOT NULL DEFAULT false,
    CHECK (isfinite(valid_from) AND (expires_at IS NULL OR (isfinite(expires_at) AND expires_at > valid_from))),
    UNIQUE (authority_ref,kind),
    FOREIGN KEY (authority_ref,domain_id)
        REFERENCES workflow_m5_escalation_authorities (authority_ref,domain_id)
);
REVOKE ALL ON workflow_m5_escalation_authorities, workflow_m5_escalation_facts FROM PUBLIC;

-- Independent, scoped source references supplied by the authorized evidence
-- authority. There is deliberately no API to mint these from decision-routing.
-- Stored facts are references and digests, never the original private content.
CREATE TABLE workflow_m5_escalation_sources (
    assistance_case_id uuid NOT NULL,
    domain_id uuid NOT NULL,
    workflow_instance_id uuid NOT NULL,
    node_visit_id uuid NOT NULL,
    decision_revision integer NOT NULL,
    source_type text NOT NULL CHECK (btrim(source_type)<>''),
    source_id text NOT NULL CHECK (btrim(source_id)<>''),
    source_version bigint NOT NULL CHECK (source_version > 0),
    authority_ref uuid NOT NULL,
    verified_by uuid NOT NULL REFERENCES principals,
    owner_id uuid NOT NULL REFERENCES principals CHECK (owner_id <> verified_by),
    workflow_state_version integer NOT NULL CHECK (workflow_state_version > 0),
    question_draft_digest text NOT NULL CHECK (question_draft_digest ~ '^[0-9a-f]{64}$'),
    human_principal_id uuid NOT NULL,
    designation_epoch bigint NOT NULL CHECK (designation_epoch > 0),
    need text NOT NULL CHECK (need IN ('NEW_PERMISSION','NEW_CHOICE','PERSONAL_FACT')),
    acceptance_ref uuid NOT NULL,
    attempt_result_ref uuid NOT NULL,
    non_coverage_ref uuid NOT NULL,
    necessity_ref uuid NOT NULL,
    valid_from timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at timestamptz,
    revoked boolean NOT NULL DEFAULT false,
    CHECK (isfinite(valid_from) AND (expires_at IS NULL OR (isfinite(expires_at) AND expires_at > valid_from))),
    CHECK ('00000000-0000-0000-0000-000000000000'::uuid NOT IN
        (authority_ref,acceptance_ref,attempt_result_ref,non_coverage_ref,necessity_ref)),
    CHECK (verified_by <> human_principal_id AND owner_id <> human_principal_id),
    PRIMARY KEY (assistance_case_id,decision_revision,source_type,source_id),
    FOREIGN KEY (assistance_case_id,domain_id,workflow_instance_id,node_visit_id)
        REFERENCES workflow_m5_case_births (assistance_case_id,domain_id,workflow_instance_id,node_visit_id),
    FOREIGN KEY (assistance_case_id,decision_revision)
        REFERENCES workflow_decision_routings (assistance_case_id,decision_revision)
);
CREATE FUNCTION workflow_m5_source_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND (OLD.revoked OR NEW.revoked IS NOT TRUE OR
                           (to_jsonb(NEW)-'revoked') <> (to_jsonb(OLD)-'revoked')) THEN
        RAISE EXCEPTION 'only revocation is permitted' USING ERRCODE='23514';
    END IF;
    PERFORM workflow_m5_invalidate(NEW.domain_id);
    IF TG_OP='INSERT' AND TG_TABLE_NAME='workflow_m5_escalation_authorities' THEN
        -- Never pre-approve a future generation or revive an old approval
        -- when an Owner or verifier is disabled and then restored.
        IF NOT EXISTS (
            SELECT 1 FROM workflow_m5_epochs e
            JOIN domain_role_bindings v ON v.domain_id=e.domain_id AND v.enabled
                AND v.principal_id=NEW.verifier_id AND v.role_key='DOMAIN_MEMBER'
            JOIN principals p ON p.principal_id=v.principal_id AND p.enabled
            JOIN domain_role_bindings o ON o.domain_id=e.domain_id AND o.enabled
                AND o.principal_id=NEW.owner_id AND o.role_key='DOMAIN_OWNER'
            JOIN principals op ON op.principal_id=o.principal_id AND op.enabled
            WHERE e.domain_id=NEW.domain_id AND e.eligibility_epoch=NEW.eligibility_epoch
        ) THEN
            RAISE EXCEPTION 'invalid M5 verification permission' USING ERRCODE='23514';
        END IF;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workflow_m5_source_epoch BEFORE INSERT OR UPDATE ON workflow_m5_escalation_sources
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_source_change();
CREATE TRIGGER workflow_m5_source_preserve BEFORE DELETE ON workflow_m5_escalation_sources
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();

CREATE TRIGGER workflow_m5_permission_epoch BEFORE INSERT OR UPDATE ON workflow_m5_escalation_authorities
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_source_change();
CREATE TRIGGER workflow_m5_permission_preserve BEFORE DELETE ON workflow_m5_escalation_authorities
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();
CREATE TRIGGER workflow_m5_fact_epoch BEFORE INSERT OR UPDATE ON workflow_m5_escalation_facts
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_source_change();
CREATE TRIGGER workflow_m5_fact_preserve BEFORE DELETE ON workflow_m5_escalation_facts
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();
CREATE TRIGGER workflow_m5_no_permission_reset BEFORE TRUNCATE ON workflow_m5_escalation_authorities
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_fixed_record();
CREATE TRIGGER workflow_m5_no_fact_reset BEFORE TRUNCATE ON workflow_m5_escalation_facts
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_fixed_record();
CREATE TRIGGER workflow_m5_no_source_reset BEFORE TRUNCATE ON workflow_m5_escalation_sources
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_fixed_record();

-- The caller supplies a single fresh write-point clock sample. No time is
-- inferred from transaction start, response delivery or receipt completion.
CREATE FUNCTION workflow_m5_witness_current(issued timestamptz, cutoff timestamptz, sampled timestamptz)
RETURNS boolean LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT issued <= sampled AND sampled < cutoff AND cutoff <= issued + interval '60 seconds'
$$;

-- One admitted write bound to one existing command and one existing Q.
-- Q remains the discoverable HUMAN_GATE delivery responsibility.
CREATE TABLE workflow_m5_escalation_witnesses (
    assistance_case_id uuid PRIMARY KEY REFERENCES workflow_m5_case_births,
    command_id uuid NOT NULL UNIQUE REFERENCES workflow_command_receipts,
    request_hash text NOT NULL CHECK (request_hash ~ '^[0-9a-f]{64}$'),
    question_id uuid NOT NULL UNIQUE REFERENCES workflow_decision_questions,
    owner_id uuid NOT NULL REFERENCES principals,
    workflow_state_version integer NOT NULL CHECK (workflow_state_version > 0),
    decision_revision integer NOT NULL,
    question_draft_digest text NOT NULL CHECK (question_draft_digest ~ '^[0-9a-f]{64}$'),
    human_principal_id uuid NOT NULL,
    designation_epoch bigint NOT NULL CHECK (designation_epoch > 0),
    source_versions jsonb NOT NULL CHECK (jsonb_array_length(source_versions) > 0),
    authority_epoch bigint NOT NULL CHECK (authority_epoch > 0),
    issued_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    evaluated_at timestamptz NOT NULL,
    CHECK (issued_at <= evaluated_at AND evaluated_at < expires_at
           AND expires_at <= issued_at + interval '60 seconds'),
    FOREIGN KEY (assistance_case_id,decision_revision)
        REFERENCES workflow_decision_routings (assistance_case_id,decision_revision)
);
CREATE TRIGGER workflow_m5_witness_immutable BEFORE UPDATE OR DELETE ON workflow_m5_escalation_witnesses
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();

-- A pre-upgrade writer must not be able to commit a managed escalation by
-- satisfying only the previous receipt checks. Do not re-evaluate wall time
-- here: the guarded Case UPDATE is the unique deadline decision point.
CREATE FUNCTION workflow_m5_require_witness() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    protected boolean;
BEGIN
    SELECT managed INTO protected FROM workflow_m5_case_births
     WHERE assistance_case_id=NEW.assistance_case_id
       AND workflow_instance_id=NEW.workflow_instance_id AND node_visit_id=NEW.node_visit_id
       AND request_command_id=NEW.request_command_id;
    IF protected IS FALSE THEN RETURN NEW; END IF;
    IF protected IS NULL OR NOT EXISTS (
        SELECT FROM workflow_m5_escalation_witnesses w
        JOIN workflow_command_receipts r ON r.command_id=w.command_id AND r.request_hash=w.request_hash
        JOIN workflow_decision_questions q ON q.question_id=w.question_id
            AND q.assistance_case_id=w.assistance_case_id AND q.source_decision_revision=w.decision_revision
        JOIN workflow_events e ON e.event_id=q.escalation_event_id AND e.command_id=w.command_id
            AND e.workflow_instance_id=NEW.workflow_instance_id
            AND e.event_type='ASSISTANCE_ESCALATED_TO_HUMAN'
        WHERE w.assistance_case_id=NEW.assistance_case_id AND w.command_id=NEW.escalation_command_id
          AND w.owner_id=NEW.escalated_by_principal_id AND w.evaluated_at=NEW.escalated_at
          AND q.escalation_at=w.evaluated_at AND q.resolution_due_at=w.evaluated_at+interval '24 hours'
    ) THEN
        RAISE EXCEPTION 'missing M5 escalation proof' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END $$;
CREATE CONSTRAINT TRIGGER m5_require_witness AFTER UPDATE ON workflow_assistance_cases
DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
WHEN (OLD.status='OWNER_PENDING' AND NEW.status='HUMAN_REQUIRED')
EXECUTE FUNCTION workflow_m5_require_witness();

CREATE TRIGGER m5_keep_birth BEFORE TRUNCATE ON workflow_m5_case_births
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_fixed_record();
CREATE TRIGGER m5_keep_witness BEFORE TRUNCATE ON workflow_m5_escalation_witnesses
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_fixed_record();
