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
    valid_from timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at timestamptz,
    revoked boolean NOT NULL DEFAULT false,
    CHECK (expires_at IS NULL OR expires_at > valid_from),
    CHECK ('00000000-0000-0000-0000-000000000000'::uuid NOT IN
        (authority_ref,acceptance_ref,attempt_result_ref,non_coverage_ref)),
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
    RETURN NEW;
END $$;
CREATE TRIGGER workflow_m5_source_epoch BEFORE INSERT OR UPDATE ON workflow_m5_escalation_sources
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_source_change();
CREATE TRIGGER workflow_m5_source_preserve BEFORE DELETE ON workflow_m5_escalation_sources
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();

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
