-- CTR-ADH-002/004/007. No backfill, no new business event or command.
-- An existing escalation is evidence of the original publisher. A new
-- revision can be explicitly issued by a different, then-current Owner.
ALTER TABLE workflow_decision_question_revisions
    ADD COLUMN published_by_principal_id uuid REFERENCES principals(principal_id),
    ADD COLUMN source_versions jsonb,
    ADD COLUMN publication_key_hash text,
    ADD COLUMN publication_request_hash text;

ALTER TABLE workflow_decision_routings
    ADD COLUMN publication_key_hash text,
    ADD COLUMN publication_request_hash text;
CREATE UNIQUE INDEX workflow_decision_routing_key
    ON workflow_decision_routings (assistance_case_id, created_by_principal_id, publication_key_hash)
    WHERE publication_key_hash IS NOT NULL;
CREATE UNIQUE INDEX workflow_decision_revision_key
    ON workflow_decision_question_revisions (question_id, published_by_principal_id, publication_key_hash)
    WHERE publication_key_hash IS NOT NULL;

-- Historical rows keep NULL keys. An old writer cannot create an unbound
-- routing after cutover or silently replace the stored request identity.
CREATE FUNCTION workflow_guard_routing_publication() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.publication_key_hash IS NULL OR NEW.publication_request_hash IS NULL THEN
        RAISE EXCEPTION 'routing requires publication key and request'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER guard_routing_publication BEFORE INSERT ON workflow_decision_routings
    FOR EACH ROW EXECUTE FUNCTION workflow_guard_routing_publication();
CREATE TRIGGER preserve_routing_publication
    BEFORE UPDATE OF publication_key_hash, publication_request_hash ON workflow_decision_routings
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();
CREATE TRIGGER preserve_revision_publication
    BEFORE UPDATE OF publication_key_hash, publication_request_hash, published_by_principal_id,
                     source_versions ON workflow_decision_question_revisions
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();

-- Preserve prior revisions without populating synthetic publisher facts.
-- A rolled-back worker lacking the new checks cannot publish a new version.
CREATE FUNCTION workflow_guard_revision_evidence() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.source_revision > 1 AND
       (NEW.published_by_principal_id IS NULL OR NEW.source_versions IS NULL
        OR NEW.publication_key_hash IS NULL OR NEW.publication_request_hash IS NULL
        OR jsonb_typeof(NEW.source_versions) <> 'array'
        OR jsonb_array_length(NEW.source_versions) = 0)
    THEN
        RAISE EXCEPTION 'question successor requires publisher and current evidence'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;

CREATE TRIGGER guard_revision_evidence BEFORE INSERT ON workflow_decision_question_revisions
    FOR EACH ROW EXECUTE FUNCTION workflow_guard_revision_evidence();

-- The visibility relation is also used for new submissions. An answer is
-- masked only for discovery: it must remain visible to the receipt and
-- conflict paths. resolution_due_at is the original duty, not a new TTL.
CREATE VIEW workflow_live_decision_questions AS
SELECT q.question_id, q.domain_id, q.workflow_instance_id, q.node_visit_id,
       q.assistance_case_id, q.escalation_event_id, q.escalation_at, q.resolution_due_at,
       q.designated_human_principal_id, r.source_revision, r.prompt, r.options,
       r.evidence_summary,
       EXISTS (SELECT FROM workflow_decision_answers a
               WHERE a.question_id = q.question_id
                 AND a.source_revision = r.source_revision) AS answered
FROM workflow_decision_questions q
JOIN workflow_decision_question_revisions r
  ON r.question_id = q.question_id AND r.source_revision = q.current_revision
 AND r.designated_human_principal_id = q.designated_human_principal_id AND r.active
JOIN workflow_decision_human_designations d
  ON d.domain_id = q.domain_id AND d.human_principal_id = q.designated_human_principal_id
 AND d.active AND d.designation_epoch = q.designation_epoch
JOIN workflow_assistance_cases c
  ON c.assistance_case_id = q.assistance_case_id AND c.workflow_instance_id = q.workflow_instance_id
 AND c.node_visit_id = q.node_visit_id AND c.status = 'HUMAN_REQUIRED'
JOIN workflow_instances wi
  ON wi.workflow_instance_id = q.workflow_instance_id AND wi.domain_id = q.domain_id
 AND wi.current_node_visit_id = q.node_visit_id AND NOT wi.cancelled AND wi.archived_at IS NULL
JOIN domains dm ON dm.domain_id = q.domain_id AND dm.enabled
JOIN domain_role_bindings b
  ON b.domain_id = q.domain_id AND b.role_key = 'DOMAIN_OWNER' AND b.enabled
 -- Only revision 1 was issued by the escalation transaction. In v43 a
 -- successor could be issued by an intervening Owner whose identity was
 -- not retained. A return to the original Owner cannot restore that proof.
 AND b.principal_id = CASE WHEN r.source_revision = 1
                           THEN c.escalated_by_principal_id
                           ELSE r.published_by_principal_id END
JOIN principals p ON p.principal_id = b.principal_id AND p.enabled;

-- Keep the immutable key separately from the mutable public routing view.
-- Each transition is a self-confirmation in its original Case and revision.
-- A separate request cannot replace an earlier receipt for the same state.
CREATE TABLE workflow_decision_custody_commits (
    assistance_case_id uuid NOT NULL,
    decision_revision integer NOT NULL,
    request_id uuid NOT NULL,
    state text NOT NULL CHECK (state IN ('WAITING','ACCEPTED')),
    responsible_principal_id uuid NOT NULL REFERENCES principals(principal_id),
    receipt_ref text NOT NULL CHECK (btrim(receipt_ref) <> ''),
    committed_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (assistance_case_id, decision_revision, request_id),
    UNIQUE (assistance_case_id, decision_revision, state),
    FOREIGN KEY (assistance_case_id, decision_revision)
        REFERENCES workflow_decision_routings (assistance_case_id, decision_revision)
);

CREATE TRIGGER preserve_custody_receipt BEFORE UPDATE OR DELETE ON workflow_decision_custody_commits
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();
CREATE TRIGGER preserve_custody_ledger BEFORE TRUNCATE ON workflow_decision_custody_commits
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_fixed_record();

-- Reject legacy projection-only updates even if the worker binary rolls
-- back. Historical ACCEPTED rows are final even without a known request ID.
CREATE FUNCTION workflow_guard_custody_projection() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (OLD.custody_state, OLD.custody_responsible_principal_id, OLD.custody_receipt_ref)
        IS NOT DISTINCT FROM
       (NEW.custody_state, NEW.custody_responsible_principal_id, NEW.custody_receipt_ref)
    THEN
        RETURN NEW;
    END IF;
    IF OLD.custody_state = 'ACCEPTED'
       OR (OLD.custody_state = 'WAITING' AND NEW.custody_state <> 'ACCEPTED')
       OR NOT EXISTS (
            SELECT FROM workflow_decision_custody_commits k
            WHERE k.assistance_case_id = NEW.assistance_case_id
              AND k.decision_revision = NEW.decision_revision
              AND k.state = NEW.custody_state
              AND k.responsible_principal_id = NEW.custody_responsible_principal_id
              AND k.receipt_ref = NEW.custody_receipt_ref
       )
    THEN
        RAISE EXCEPTION 'custody projection requires the original committed transition'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;

CREATE TRIGGER guard_custody_projection
    BEFORE UPDATE OF custody_state, custody_responsible_principal_id, custody_receipt_ref
    ON workflow_decision_routings
    FOR EACH ROW EXECUTE FUNCTION workflow_guard_custody_projection();
