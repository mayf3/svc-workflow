-- SVC_WORKFLOW_TIMER_ESCALATION_V1 (CTR-WTE-001 / CTR-WTE-003)
--
-- Durable workflow timers + the controlled HR escalation wake outbox kind.
-- Purely additive; existing outbox rows and scheduling semantics remain
-- unchanged. Rollback note: after 0045 is applied, rolling the binary back to
-- a build that expects the 1..=44 migration ledger fails the strict readiness
-- check, so pair any rollback with the standard release-process ledger
-- handling.

CREATE TABLE workflow_timers (
    id                  UUID        NOT NULL PRIMARY KEY,
    timer_kind          TEXT        NOT NULL CHECK (timer_kind IN (
                            'STEP_SLA',
                            'WAITING_RESUME',
                            'OWNER_FOLLOWUP_DEADLINE',
                            'HR_ESCALATION_SLA',
                            'PERIODIC_CHECK'
                        )),
    target_key          TEXT        NOT NULL CHECK (
                            char_length(target_key) >= 1
                            AND char_length(target_key) <= 512
                        ),

    workflow_instance_id UUID       NOT NULL
        REFERENCES workflow_instances(workflow_instance_id),
    node_visit_id        UUID       NOT NULL,

    owner_principal_id   UUID       REFERENCES principals(principal_id),
    target_agent_id      TEXT       CHECK (
                            target_agent_id IS NULL
                            OR (char_length(target_agent_id) >= 1
                                AND char_length(target_agent_id) <= 256)
                        ),
    execution_class      TEXT       NOT NULL CHECK (
                            execution_class IN ('BUSINESS', 'NON_BUSINESS_TEST')
                        ),

    state                TEXT       NOT NULL DEFAULT 'ARMED' CHECK (
                            state IN ('ARMED', 'FIRED', 'CANCELLED', 'EXHAUSTED')
                        ),
    next_fire_at         TIMESTAMPTZ NOT NULL,
    hard_deadline_at     TIMESTAMPTZ,
    lease_until          TIMESTAMPTZ,
    lease_owner          TEXT,
    attempt_count        INT         NOT NULL DEFAULT 0 CHECK (attempt_count >= 0),
    max_attempts         INT         NOT NULL DEFAULT 3 CHECK (max_attempts >= 1),
    last_error_code      TEXT,

    -- Optional explicit escalation reason for HR_ESCALATION_WAKE; the
    -- reconciler derives a closed default from timer_kind when NULL.
    escalation_reason    TEXT        CHECK (
                            escalation_reason IS NULL OR escalation_reason IN (
                                'AGENT_NOT_FOUND',
                                'AGENT_DISABLED',
                                'SLA_EXHAUSTED',
                                'OWNER_UNASSIGNED',
                                'GOV_ESCALATION'
                            )
                        ),
    generation           INT         NOT NULL DEFAULT 1 CHECK (generation >= 1),

    created_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at           TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT uq_workflow_timers_kind_target UNIQUE (timer_kind, target_key),
    CONSTRAINT fk_workflow_timers_visit_same_instance
        FOREIGN KEY (node_visit_id, workflow_instance_id)
        REFERENCES workflow_node_visits (node_visit_id, workflow_instance_id),
    CONSTRAINT ck_workflow_timers_attempt_bound
        CHECK (attempt_count <= max_attempts)
);

-- Stable keyset scan for `state = 'ARMED' AND next_fire_at <= clock_timestamp()`.
CREATE INDEX idx_workflow_timers_due
    ON workflow_timers (timer_kind, next_fire_at, id)
    WHERE state = 'ARMED';

-- Visit-scoped cancellation lookup (execution-unrunnable / visit transitions).
CREATE INDEX idx_workflow_timers_visit_armed
    ON workflow_timers (workflow_instance_id, node_visit_id)
    WHERE state = 'ARMED';

-- CTR-WTE-001: terminal timer states are monotonic. Once FIRED, CANCELLED or
-- EXHAUSTED, a timer can never recover to ARMED (nor move to another state).
CREATE OR REPLACE FUNCTION fn_workflow_timer_state_monotonic()
RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.state IN ('FIRED', 'CANCELLED', 'EXHAUSTED')
       AND NEW.state IS DISTINCT FROM OLD.state THEN
        RAISE EXCEPTION 'workflow timer terminal state % cannot transition to %',
            OLD.state, NEW.state
            USING ERRCODE = '23514';
    END IF;
    IF OLD.hard_deadline_at IS NOT NULL
       AND NEW.hard_deadline_at IS DISTINCT FROM OLD.hard_deadline_at
       AND (NEW.hard_deadline_at IS NULL
            OR NEW.hard_deadline_at > OLD.hard_deadline_at) THEN
        RAISE EXCEPTION 'workflow timer hard_deadline_at cannot be extended'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER trg_workflow_timer_state_monotonic
    BEFORE UPDATE ON workflow_timers
    FOR EACH ROW EXECUTE FUNCTION fn_workflow_timer_state_monotonic();

-- CTR-WTE-003: extend the controlled outbox kind set with HR_ESCALATION_WAKE.
-- Existing rows remain valid; no business table semantics change.
ALTER TABLE workflow_outbox
    DROP CONSTRAINT IF EXISTS workflow_outbox_outbox_kind_check;

ALTER TABLE workflow_outbox
    ADD CONSTRAINT workflow_outbox_outbox_kind_check
    CHECK (outbox_kind IN (
        'FORUM_EVENT',
        'EXECUTION_KICK',
        'OWNER_ASSISTANCE_WAKE',
        'HR_ESCALATION_WAKE'
    ));
