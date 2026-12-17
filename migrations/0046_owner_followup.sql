-- CTR-OF-005. Per-Case bounded Owner follow-up responsibility and up to three
-- non-reusable rounds. Additive sidecar only: no business command, Event,
-- outbox row, Case status, allocation or notification is created here.
CREATE TABLE workflow_owner_followups (
    assistance_case_id uuid PRIMARY KEY REFERENCES workflow_assistance_cases(assistance_case_id),
    domain_id uuid NOT NULL REFERENCES domains(domain_id),
    workflow_instance_id uuid NOT NULL REFERENCES workflow_instances(workflow_instance_id),
    node_visit_id uuid NOT NULL REFERENCES workflow_node_visits(node_visit_id),
    owner_principal_id uuid REFERENCES principals(principal_id),
    eligibility_epoch bigint NOT NULL CHECK (eligibility_epoch BETWEEN 1 AND 9007199254740991),
    round smallint NOT NULL CHECK (round BETWEEN 0 AND 3),
    state text NOT NULL CHECK (state IN ('WAITING','PENDING','GOV_REQUIRED')),
    reason text NOT NULL CHECK (reason IN ('RECHECK','OWNER_CHANGED','DEADLINE')),
    deadline_at timestamptz NOT NULL,
    next_check_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK (isfinite(deadline_at) AND isfinite(created_at) AND isfinite(updated_at)),
    CHECK (next_check_at IS NULL OR (isfinite(next_check_at) AND next_check_at <= deadline_at)),
    CHECK ((state = 'GOV_REQUIRED') = (next_check_at IS NULL)),
    CHECK (state <> 'GOV_REQUIRED' OR reason = 'DEADLINE'),
    CHECK (round > 0 OR state <> 'PENDING'),
    CHECK (round < 3 OR (state = 'GOV_REQUIRED' AND reason = 'DEADLINE')),
    UNIQUE (domain_id, workflow_instance_id, node_visit_id, assistance_case_id)
);

CREATE INDEX workflow_owner_followups_due
    ON workflow_owner_followups (deadline_at, assistance_case_id)
    WHERE state IN ('WAITING','PENDING');

CREATE TABLE workflow_owner_followup_rounds (
    assistance_case_id uuid NOT NULL REFERENCES workflow_owner_followups(assistance_case_id),
    round smallint NOT NULL CHECK (round BETWEEN 1 AND 3),
    domain_id uuid NOT NULL REFERENCES domains(domain_id),
    workflow_instance_id uuid NOT NULL REFERENCES workflow_instances(workflow_instance_id),
    node_visit_id uuid NOT NULL REFERENCES workflow_node_visits(node_visit_id),
    owner_principal_id uuid NOT NULL REFERENCES principals(principal_id),
    eligibility_epoch bigint NOT NULL CHECK (eligibility_epoch BETWEEN 1 AND 9007199254740991),
    reason text NOT NULL CHECK (reason IN ('RECHECK','OWNER_CHANGED','DEADLINE')),
    delivery_state text NOT NULL DEFAULT 'UNSENT'
        CHECK (delivery_state IN ('UNSENT','IN_FLIGHT','ACKED','EXHAUSTED')),
    attempt_count smallint NOT NULL DEFAULT 0 CHECK (attempt_count BETWEEN 0 AND 3),
    last_attempt_at timestamptz,
    next_delivery_at timestamptz,
    lease_expires_at timestamptz,
    acked_at timestamptz,
    exhausted_at timestamptz,
    frozen_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (assistance_case_id, round),
    CHECK ((last_attempt_at IS NULL OR isfinite(last_attempt_at))
       AND (next_delivery_at IS NULL OR isfinite(next_delivery_at))
       AND (lease_expires_at IS NULL OR isfinite(lease_expires_at))
       AND (acked_at IS NULL OR isfinite(acked_at))
       AND (exhausted_at IS NULL OR isfinite(exhausted_at))
       AND (frozen_at IS NULL OR isfinite(frozen_at))
       AND isfinite(created_at) AND isfinite(updated_at)),
    CHECK (delivery_state <> 'UNSENT'
           OR (next_delivery_at IS NOT NULL AND attempt_count < 3)),
    CHECK (delivery_state <> 'IN_FLIGHT'
           OR (next_delivery_at IS NULL AND attempt_count >= 1
               AND last_attempt_at IS NOT NULL AND lease_expires_at IS NOT NULL
               AND lease_expires_at > last_attempt_at
               AND lease_expires_at <= last_attempt_at + interval '30 seconds')),
    CHECK (delivery_state <> 'ACKED'
           OR (next_delivery_at IS NULL AND lease_expires_at IS NULL
               AND acked_at IS NOT NULL AND attempt_count >= 1)),
    CHECK (delivery_state <> 'EXHAUSTED'
           OR (next_delivery_at IS NULL AND lease_expires_at IS NULL
               AND exhausted_at IS NOT NULL)),
    CHECK (attempt_count = 0 OR last_attempt_at IS NOT NULL)
);

CREATE INDEX workflow_owner_followup_rounds_due
    ON workflow_owner_followup_rounds (next_delivery_at, assistance_case_id, round)
    WHERE delivery_state IN ('UNSENT','IN_FLIGHT') AND frozen_at IS NULL;

-- The deadline is pinned to the original Case creation time and never moves.
-- The obligation row's R must match the original Case/instance and its state
-- may only move forward; in particular GOV_REQUIRED never reopens.
CREATE FUNCTION workflow_owner_followup_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    case_created timestamptz;
    case_instance uuid;
    case_visit uuid;
    case_domain uuid;
BEGIN
    IF TG_OP = 'INSERT' THEN
        SELECT c.created_at, c.workflow_instance_id, c.node_visit_id, w.domain_id
          INTO case_created, case_instance, case_visit, case_domain
          FROM workflow_assistance_cases c
          JOIN workflow_instances w ON w.workflow_instance_id = c.workflow_instance_id
         WHERE c.assistance_case_id = NEW.assistance_case_id
         FOR SHARE OF c, w;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'owner followup requires an existing original Case'
                USING ERRCODE = '23514';
        END IF;
        IF NEW.workflow_instance_id IS DISTINCT FROM case_instance
           OR NEW.node_visit_id IS DISTINCT FROM case_visit
           OR NEW.domain_id IS DISTINCT FROM case_domain THEN
            RAISE EXCEPTION 'owner followup coordinates must match original Case R'
                USING ERRCODE = '23514';
        END IF;
        IF NEW.deadline_at IS DISTINCT FROM case_created + interval '60 minutes' THEN
            RAISE EXCEPTION 'owner followup deadline must equal Case creation + 60 minutes'
                USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    ELSIF TG_OP = 'UPDATE' THEN
        IF NEW.assistance_case_id IS DISTINCT FROM OLD.assistance_case_id
           OR NEW.domain_id IS DISTINCT FROM OLD.domain_id
           OR NEW.workflow_instance_id IS DISTINCT FROM OLD.workflow_instance_id
           OR NEW.node_visit_id IS DISTINCT FROM OLD.node_visit_id
           OR NEW.deadline_at IS DISTINCT FROM OLD.deadline_at
           OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
            RAISE EXCEPTION 'owner followup identity, deadline and history are immutable'
                USING ERRCODE = '23514';
        END IF;
        IF NEW.round < OLD.round THEN
            RAISE EXCEPTION 'owner followup round cannot decrease'
                USING ERRCODE = '23514';
        END IF;
        IF OLD.state = 'GOV_REQUIRED' AND (
            NEW.state IS DISTINCT FROM OLD.state
            OR NEW.reason IS DISTINCT FROM OLD.reason
            OR NEW.next_check_at IS DISTINCT FROM OLD.next_check_at
            OR NEW.round IS DISTINCT FROM OLD.round
            OR NEW.owner_principal_id IS DISTINCT FROM OLD.owner_principal_id
            OR NEW.eligibility_epoch IS DISTINCT FROM OLD.eligibility_epoch
        ) THEN
            RAISE EXCEPTION 'solidified GOV_REQUIRED handoff cannot be reopened'
                USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'owner followup rows cannot be deleted' USING ERRCODE = '23514';
END $$;

CREATE TRIGGER workflow_owner_followup_guard
    BEFORE INSERT OR UPDATE OR DELETE ON workflow_owner_followups
    FOR EACH ROW EXECUTE FUNCTION workflow_owner_followup_guard();

CREATE FUNCTION workflow_owner_followup_round_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    parent workflow_owner_followups%ROWTYPE;
BEGIN
    IF TG_OP = 'INSERT' THEN
        SELECT * INTO parent FROM workflow_owner_followups
         WHERE assistance_case_id = NEW.assistance_case_id FOR SHARE;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'followup round requires its obligation row'
                USING ERRCODE = '23514';
        END IF;
        IF NEW.domain_id IS DISTINCT FROM parent.domain_id
           OR NEW.workflow_instance_id IS DISTINCT FROM parent.workflow_instance_id
           OR NEW.node_visit_id IS DISTINCT FROM parent.node_visit_id THEN
            RAISE EXCEPTION 'followup round coordinates must match obligation R'
                USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    ELSIF TG_OP = 'UPDATE' THEN
        IF NEW.assistance_case_id IS DISTINCT FROM OLD.assistance_case_id
           OR NEW.round IS DISTINCT FROM OLD.round
           OR NEW.domain_id IS DISTINCT FROM OLD.domain_id
           OR NEW.workflow_instance_id IS DISTINCT FROM OLD.workflow_instance_id
           OR NEW.node_visit_id IS DISTINCT FROM OLD.node_visit_id
           OR NEW.owner_principal_id IS DISTINCT FROM OLD.owner_principal_id
           OR NEW.eligibility_epoch IS DISTINCT FROM OLD.eligibility_epoch
           OR NEW.reason IS DISTINCT FROM OLD.reason
           OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
            RAISE EXCEPTION 'followup round identity and history are immutable'
                USING ERRCODE = '23514';
        END IF;
        IF NEW.attempt_count < OLD.attempt_count
           OR NEW.attempt_count > OLD.attempt_count + 1 THEN
            RAISE EXCEPTION 'followup round attempt count must advance monotonically'
                USING ERRCODE = '23514';
        END IF;
        IF OLD.frozen_at IS NOT NULL AND NEW.frozen_at IS DISTINCT FROM OLD.frozen_at THEN
            RAISE EXCEPTION 'frozen followup round cannot be unfrozen'
                USING ERRCODE = '23514';
        END IF;
        IF OLD.delivery_state = 'ACKED' AND NEW.delivery_state <> 'ACKED' THEN
            RAISE EXCEPTION 'ACKED followup round is terminal'
                USING ERRCODE = '23514';
        END IF;
        IF NEW.delivery_state <> OLD.delivery_state AND NOT (
            (OLD.delivery_state = 'UNSENT'
             AND NEW.delivery_state IN ('IN_FLIGHT','ACKED','EXHAUSTED'))
            OR (OLD.delivery_state = 'IN_FLIGHT'
                AND NEW.delivery_state IN ('UNSENT','ACKED','EXHAUSTED'))
            OR (OLD.delivery_state = 'EXHAUSTED' AND NEW.delivery_state = 'ACKED')
        ) THEN
            RAISE EXCEPTION 'invalid followup round delivery transition'
                USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'followup round rows cannot be deleted' USING ERRCODE = '23514';
END $$;

CREATE TRIGGER workflow_owner_followup_round_guard
    BEFORE INSERT OR UPDATE OR DELETE ON workflow_owner_followup_rounds
    FOR EACH ROW EXECUTE FUNCTION workflow_owner_followup_round_guard();

CREATE FUNCTION workflow_owner_followup_no_truncate() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'owner followup history cannot be truncated' USING ERRCODE = '23514';
END $$;

CREATE TRIGGER workflow_owner_followup_no_reset
    BEFORE TRUNCATE ON workflow_owner_followups
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_owner_followup_no_truncate();
CREATE TRIGGER workflow_owner_followup_round_no_reset
    BEFORE TRUNCATE ON workflow_owner_followup_rounds
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_owner_followup_no_truncate();

REVOKE ALL ON workflow_owner_followups, workflow_owner_followup_rounds FROM PUBLIC;
