-- CTR-ADH-007 / CTR-OF-002,005. Keep the grant used by a technical
-- proposal, never a caller's claim about it. No inferred historical epochs.
ALTER TABLE workflow_decision_routings ADD COLUMN technical_offer_epoch bigint
    CHECK (technical_offer_epoch BETWEEN 1 AND 9007199254740991);
CREATE TRIGGER preserve_technical_offer_epoch
    BEFORE UPDATE OF technical_offer_epoch ON workflow_decision_routings
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();

-- Both writers already hold publication::case and the original Case lock.
-- Check on INSERT only so an exact, authorized receipt read creates no facts
-- and earlier workers cannot bypass the guard during a rolling rollback.
CREATE FUNCTION workflow_guard_technical_handoff() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    issuing boolean := TG_TABLE_NAME = 'workflow_decision_routings';
    prior workflow_decision_routings%ROWTYPE;
    current_epoch bigint;
    original_domain uuid;
    target text;
BEGIN
    IF issuing THEN
        NEW.technical_offer_epoch := NULL;
        IF NEW.classification <> 'TECHNICAL' THEN RETURN NEW; END IF;
    END IF;

    SELECT * INTO prior FROM workflow_decision_routings
     WHERE assistance_case_id = NEW.assistance_case_id
     ORDER BY decision_revision DESC LIMIT 1 FOR UPDATE;
    IF NOT issuing THEN
        IF prior.decision_revision IS DISTINCT FROM NEW.decision_revision THEN
            RAISE EXCEPTION 'stale custody revision' USING ERRCODE = 'P5H01';
        END IF;
        IF prior.classification <> 'TECHNICAL' THEN RETURN NEW; END IF;
    END IF;

    SELECT w.domain_id, e.eligibility_epoch INTO original_domain, current_epoch
      FROM workflow_assistance_cases c
      JOIN workflow_instances w USING (workflow_instance_id)
      JOIN workflow_m5_epochs e USING (domain_id)
     WHERE c.assistance_case_id = NEW.assistance_case_id
       AND w.current_node_visit_id = c.node_visit_id AND c.status = 'OWNER_PENDING'
       AND NOT w.cancelled AND w.archived_at IS NULL
       FOR UPDATE OF c, w;
    IF current_epoch IS NULL OR EXISTS (
        SELECT FROM workflow_operation_effects
         WHERE case_id = NEW.assistance_case_id AND state IN ('PREPARED','STARTED','UNKNOWN')
    ) THEN
        RAISE EXCEPTION 'technical responsibility requires reconciliation' USING ERRCODE = 'P5H01';
    END IF;

    IF issuing THEN
        IF NEW.domain_id <> original_domain
           OR NEW.decision_revision <> coalesce(prior.decision_revision, 0) + 1
           OR (prior.technical_offer_epoch IS NOT NULL AND prior.technical_offer_epoch <> current_epoch)
        THEN
            RAISE EXCEPTION 'stale technical proposal' USING ERRCODE = 'P5H01';
        END IF;
        target := NEW.disposition->>'responsiblePrincipalId';
        NEW.technical_offer_epoch := current_epoch;
    ELSE
        IF prior.domain_id <> original_domain OR prior.technical_offer_epoch IS DISTINCT FROM current_epoch THEN
            RAISE EXCEPTION 'unverified technical offer generation' USING ERRCODE = 'P5H01';
        END IF;
        target := NEW.responsible_principal_id::text;
    END IF;

    -- A different classification in between cannot erase an older receipt.
    -- v43 has projection-only receipts without a recoverable request key.
    -- Preserve the supported same-holder renewal for those rows only.
    IF EXISTS (
        SELECT FROM workflow_decision_routings r
          LEFT JOIN workflow_decision_custody_commits k
            ON k.assistance_case_id = r.assistance_case_id
           AND k.decision_revision = r.decision_revision AND k.state = 'ACCEPTED'
         WHERE r.assistance_case_id = NEW.assistance_case_id AND r.classification = 'TECHNICAL'
           AND (r.custody_state = 'ACCEPTED' OR k.request_id IS NOT NULL)
           AND (k.request_id IS NOT NULL OR r.publication_key_hash IS NOT NULL
                OR r.custody_responsible_principal_id IS NULL
                OR r.custody_responsible_principal_id::text IS DISTINCT FROM target)
    ) THEN
        RAISE EXCEPTION 'technical custody is already committed' USING ERRCODE = 'P5H01';
    END IF;
    RETURN NEW;
END $$;

CREATE TRIGGER guard_technical_offer BEFORE INSERT ON workflow_decision_routings
    FOR EACH ROW EXECUTE FUNCTION workflow_guard_technical_handoff();
CREATE TRIGGER guard_technical_receipt BEFORE INSERT ON workflow_decision_custody_commits
    FOR EACH ROW EXECUTE FUNCTION workflow_guard_technical_handoff();
