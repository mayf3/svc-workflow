-- CTR-OF-003/004. Minimal offline import credential and append-only audit
-- receipt for independently approved M5 escalation source editions. No
-- business payload, question text, credential secret or personal data is
-- stored here. The original tables keep their PKs, FK fences and triggers.
CREATE TABLE workflow_m5_escalation_imports (
    authority_ref uuid PRIMARY KEY,
    domain_id uuid NOT NULL,
    source_version bigint NOT NULL CHECK (source_version > 0),
    approval_digest text NOT NULL CHECK (approval_digest ~ '^[0-9a-f]{64}$'),
    original_digest text NOT NULL CHECK (original_digest ~ '^[0-9a-f]{64}$'),
    disposition text NOT NULL DEFAULT 'PUBLISHED'
        CHECK (disposition IN ('PUBLISHED','REVOKED')),
    disposition_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK (isfinite(disposition_at)),
    UNIQUE (authority_ref, domain_id, source_version),
    FOREIGN KEY (authority_ref, domain_id)
        REFERENCES workflow_m5_escalation_authorities (authority_ref, domain_id)
);

-- Only the first publication transition may be marked revoked. Nothing else
-- in the credential can change, and no record can be deleted or truncated.
CREATE FUNCTION workflow_m5_import_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND NOT (
        OLD.disposition = 'PUBLISHED' AND NEW.disposition = 'REVOKED'
        AND NEW.authority_ref = OLD.authority_ref
        AND NEW.domain_id = OLD.domain_id
        AND NEW.source_version = OLD.source_version
        AND NEW.approval_digest = OLD.approval_digest
        AND NEW.original_digest = OLD.original_digest
    ) THEN
        RAISE EXCEPTION 'only one-way import revocation is permitted'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;

CREATE TRIGGER workflow_m5_import_change BEFORE UPDATE ON workflow_m5_escalation_imports
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_import_change();
CREATE TRIGGER workflow_m5_import_preserve BEFORE DELETE ON workflow_m5_escalation_imports
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();
CREATE TRIGGER workflow_m5_import_no_reset BEFORE TRUNCATE ON workflow_m5_escalation_imports
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_fixed_record();

CREATE TABLE workflow_m5_escalation_import_audits (
    audit_id uuid PRIMARY KEY,
    authority_ref uuid NOT NULL,
    domain_id uuid NOT NULL,
    source_version bigint NOT NULL CHECK (source_version > 0),
    action text NOT NULL CHECK (action IN ('PUBLISH','REVOKE')),
    outcome text NOT NULL CHECK (outcome IN ('PUBLISHED','REVOKED')),
    approval_digest text NOT NULL CHECK (approval_digest ~ '^[0-9a-f]{64}$'),
    original_digest text NOT NULL CHECK (original_digest ~ '^[0-9a-f]{64}$'),
    recorded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK (isfinite(recorded_at))
);

CREATE TRIGGER workflow_m5_import_audit_immutable
    BEFORE UPDATE OR DELETE ON workflow_m5_escalation_import_audits
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_fixed_record();
CREATE TRIGGER workflow_m5_import_audit_no_reset
    BEFORE TRUNCATE ON workflow_m5_escalation_import_audits
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_fixed_record();

REVOKE ALL ON workflow_m5_escalation_imports, workflow_m5_escalation_import_audits
    FROM PUBLIC;
