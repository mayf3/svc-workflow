-- SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1 (accepted 2026-12-05)
-- Pure additive sidecar schema for opt-in pre-escalation 6-way classification,
-- revocable human designation, directed decision questions (Q), single-slot
-- verified answers (|W(Q,v)| <= 1), original-key idempotent readback, and
-- lawful resolution links. Zero alteration to existing assistance/event tables.

CREATE TABLE IF NOT EXISTS workflow_decision_cohorts (
    domain_id UUID PRIMARY KEY REFERENCES domains(domain_id) ON DELETE CASCADE,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    updated_by_principal_id UUID NOT NULL REFERENCES principals(principal_id),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS workflow_decision_human_designations (
    domain_id UUID NOT NULL REFERENCES domains(domain_id) ON DELETE CASCADE,
    human_principal_id UUID NOT NULL,
    designation_epoch BIGINT NOT NULL DEFAULT 1 CHECK (designation_epoch >= 1),
    active BOOLEAN NOT NULL DEFAULT TRUE,
    designated_by_principal_id UUID NOT NULL REFERENCES principals(principal_id),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (domain_id, human_principal_id)
);

CREATE TABLE IF NOT EXISTS workflow_decision_routings (
    assistance_case_id UUID NOT NULL REFERENCES workflow_assistance_cases(assistance_case_id) ON DELETE CASCADE,
    decision_revision INTEGER NOT NULL CHECK (decision_revision >= 1),
    domain_id UUID NOT NULL,
    workflow_instance_id UUID NOT NULL,
    node_visit_id UUID NOT NULL,
    classification TEXT NOT NULL CHECK (classification IN (
        'TECHNICAL',
        'EFFECT_UNKNOWN',
        'THIRD_PARTY_WAIT',
        'EXISTING_DECISION',
        'PERSONAL_DECISION',
        'UNCLASSIFIED'
    )),
    evidence_refs JSONB NOT NULL,
    disposition JSONB NOT NULL,
    question_draft JSONB,
    question_draft_digest TEXT,
    custody_state TEXT NOT NULL DEFAULT 'PENDING_HANDOFF' CHECK (custody_state IN (
        'PENDING_HANDOFF',
        'ACCEPTED',
        'WAITING'
    )),
    custody_responsible_principal_id UUID,
    custody_receipt_ref TEXT,
    created_by_principal_id UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (assistance_case_id, decision_revision),
    CHECK (
        (classification = 'PERSONAL_DECISION' AND question_draft IS NOT NULL AND question_draft_digest IS NOT NULL)
        OR (classification <> 'PERSONAL_DECISION' AND question_draft IS NULL AND question_draft_digest IS NULL)
    )
);

CREATE INDEX IF NOT EXISTS idx_workflow_decision_routings_case_rev
    ON workflow_decision_routings (assistance_case_id, decision_revision DESC);

CREATE TABLE IF NOT EXISTS workflow_decision_questions (
    question_id UUID PRIMARY KEY,
    domain_id UUID NOT NULL,
    workflow_instance_id UUID NOT NULL,
    node_visit_id UUID NOT NULL,
    assistance_case_id UUID NOT NULL UNIQUE REFERENCES workflow_assistance_cases(assistance_case_id) ON DELETE CASCADE,
    escalation_event_id UUID NOT NULL UNIQUE,
    source_decision_revision INTEGER,
    current_revision INTEGER NOT NULL DEFAULT 1 CHECK (current_revision >= 1),
    designated_human_principal_id UUID NOT NULL,
    designation_epoch BIGINT NOT NULL CHECK (designation_epoch >= 1),
    escalation_at TIMESTAMPTZ NOT NULL,
    resolution_due_at TIMESTAMPTZ NOT NULL,
    reminder_count INTEGER NOT NULL DEFAULT 0 CHECK (reminder_count >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (question_id = escalation_event_id),
    CHECK (resolution_due_at = escalation_at + INTERVAL '24 hours')
);

CREATE INDEX IF NOT EXISTS idx_workflow_decision_questions_domain_human_qid
    ON workflow_decision_questions (domain_id, designated_human_principal_id, question_id ASC);

CREATE TABLE IF NOT EXISTS workflow_decision_question_revisions (
    question_id UUID NOT NULL REFERENCES workflow_decision_questions(question_id) ON DELETE CASCADE,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    active BOOLEAN NOT NULL DEFAULT TRUE,
    prompt TEXT NOT NULL,
    options JSONB NOT NULL,
    evidence_summary JSONB NOT NULL,
    question_draft_digest TEXT NOT NULL,
    designated_human_principal_id UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (question_id, source_revision)
);

CREATE TABLE IF NOT EXISTS workflow_decision_answers (
    question_id UUID NOT NULL REFERENCES workflow_decision_questions(question_id) ON DELETE CASCADE,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    verification_receipt_id UUID NOT NULL UNIQUE,
    human_principal_id UUID NOT NULL,
    action TEXT NOT NULL CHECK (action IN ('CHOOSE', 'DECLINE')),
    option_id TEXT,
    answer_text TEXT NOT NULL,
    answer_digest TEXT NOT NULL,
    winning_request_id UUID NOT NULL,
    source_message_id TEXT NOT NULL,
    channel TEXT NOT NULL,
    verifier_authority_jti TEXT NOT NULL,
    verified_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (question_id, source_revision),
    FOREIGN KEY (question_id, source_revision)
        REFERENCES workflow_decision_question_revisions(question_id, source_revision),
    CHECK (
        (action = 'DECLINE' AND option_id IS NULL)
        OR (action = 'CHOOSE' AND option_id IS NOT NULL AND option_id <> 'DECLINE')
    )
);

CREATE TABLE IF NOT EXISTS workflow_decision_answer_requests (
    question_id UUID NOT NULL REFERENCES workflow_decision_questions(question_id) ON DELETE CASCADE,
    request_id UUID NOT NULL,
    source_revision INTEGER NOT NULL CHECK (source_revision >= 1),
    human_principal_id UUID NOT NULL,
    action TEXT NOT NULL CHECK (action IN ('CHOOSE', 'DECLINE')),
    option_id TEXT,
    answer_text TEXT NOT NULL,
    answer_digest TEXT NOT NULL,
    source_message_id TEXT NOT NULL,
    channel TEXT NOT NULL,
    verifier_authority_jti TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK (outcome IN ('VERIFIED', 'CONFLICT', 'REJECTED')),
    verification_receipt_id UUID REFERENCES workflow_decision_answers(verification_receipt_id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (question_id, request_id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_workflow_decision_answer_msg_channel
    ON workflow_decision_answer_requests (channel, source_message_id)
    WHERE outcome = 'VERIFIED';

CREATE TABLE IF NOT EXISTS workflow_decision_resolution_links (
    question_id UUID NOT NULL REFERENCES workflow_decision_questions(question_id) ON DELETE CASCADE,
    verification_receipt_id UUID NOT NULL REFERENCES workflow_decision_answers(verification_receipt_id),
    assistance_case_id UUID NOT NULL REFERENCES workflow_assistance_cases(assistance_case_id) ON DELETE CASCADE,
    resolve_command_id UUID NOT NULL,
    resolve_event_id UUID NOT NULL,
    resolved_by_principal_id UUID NOT NULL,
    resolved_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (question_id, verification_receipt_id)
);
