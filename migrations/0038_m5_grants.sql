-- No seeded permissions, no audit-read surface. These relations are only
-- provisioned out of band by the Domain authority. Renewals use new IDs.
CREATE TABLE workflow_m5_grants (
    grant_id uuid PRIMARY KEY,
    domain_id uuid NOT NULL REFERENCES domains,
    actor_principal_id uuid NOT NULL REFERENCES principals,
    channel_id text NOT NULL CHECK (channel_id ~ '^[0-9a-f]{64}$'),
    operation text NOT NULL CHECK (operation IN
        ('snapshot','consume','probe','verify-denial','workflow_instance_detail','fresh-read')),
    instance_id uuid NOT NULL,
    approved_by uuid NOT NULL REFERENCES principals CHECK (approved_by <> actor_principal_id),
    approval_id uuid NOT NULL,
    -- Derived under the publication fence. Never take a generation from
    -- provisioning input or refresh it on revocation.
    eligibility_epoch bigint NOT NULL CHECK (eligibility_epoch BETWEEN 1 AND 9007199254740991),
    valid_from timestamptz NOT NULL,
    expires_at timestamptz NOT NULL CHECK (expires_at > valid_from AND isfinite(expires_at) AND isfinite(valid_from)),
    revoked_at timestamptz,
    version bigint NOT NULL DEFAULT 1 CHECK (version BETWEEN 1 AND 9007199254740991),
    UNIQUE (domain_id, instance_id, grant_id, actor_principal_id)
);
CREATE INDEX m5_exact_grant ON workflow_m5_grants
    (domain_id,actor_principal_id,channel_id,instance_id,operation) WHERE revoked_at IS NULL;

CREATE TABLE workflow_m5_disclosures (
    binding_id uuid PRIMARY KEY,
    domain_id uuid NOT NULL,
    root_instance_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    visit_id uuid NOT NULL,
    issuer_principal_id uuid NOT NULL,
    recipient_principal_id uuid NOT NULL CHECK (recipient_principal_id <> issuer_principal_id),
    snapshot_grant_id uuid NOT NULL,
    consume_grant_id uuid NOT NULL,
    purpose text NOT NULL CHECK (purpose ~ '[^[:space:]]'),
    target_session_id text NOT NULL CHECK (target_session_id ~ '[^[:space:]]' AND lower(btrim(target_session_id)) <> 'main'),
    summary_policy_id uuid NOT NULL,
    sanitized_summary text NOT NULL CHECK (sanitized_summary ~ '[^[:space:]]' AND sanitized_summary !~ '[[:cntrl:]]'),
    approved_by uuid NOT NULL REFERENCES principals CHECK (approved_by NOT IN (issuer_principal_id, recipient_principal_id)),
    approval_id uuid NOT NULL,
    valid_from timestamptz NOT NULL,
    expires_at timestamptz NOT NULL CHECK (expires_at > valid_from AND isfinite(expires_at) AND isfinite(valid_from)),
    revoked_at timestamptz,
    version bigint NOT NULL DEFAULT 1 CHECK (version BETWEEN 1 AND 9007199254740991),
    FOREIGN KEY (domain_id,instance_id,snapshot_grant_id,issuer_principal_id)
        REFERENCES workflow_m5_grants(domain_id,instance_id,grant_id,actor_principal_id),
    FOREIGN KEY (domain_id,instance_id,consume_grant_id,recipient_principal_id)
        REFERENCES workflow_m5_grants(domain_id,instance_id,grant_id,actor_principal_id)
);

-- A probe may target an absent ID. Its registration proves no existence.
CREATE TABLE workflow_m5_probes (
    probe_id uuid PRIMARY KEY,
    domain_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    reader_principal_id uuid NOT NULL,
    verifier_principal_id uuid NOT NULL CHECK (reader_principal_id <> verifier_principal_id),
    probe_grant_id uuid NOT NULL,
    verifier_grant_id uuid NOT NULL,
    approved_by uuid NOT NULL REFERENCES principals CHECK (approved_by NOT IN (reader_principal_id, verifier_principal_id)),
    approval_id uuid NOT NULL,
    valid_from timestamptz NOT NULL,
    expires_at timestamptz NOT NULL CHECK (expires_at > valid_from AND isfinite(expires_at)
        AND expires_at <= valid_from + interval '8760 hours'),
    revoked_at timestamptz,
    version bigint NOT NULL DEFAULT 1 CHECK (version BETWEEN 1 AND 9007199254740991),
    FOREIGN KEY (domain_id,instance_id,probe_grant_id,reader_principal_id)
        REFERENCES workflow_m5_grants(domain_id,instance_id,grant_id,actor_principal_id),
    FOREIGN KEY (domain_id,instance_id,verifier_grant_id,verifier_principal_id)
        REFERENCES workflow_m5_grants(domain_id,instance_id,grant_id,actor_principal_id)
);

-- Eligibility and the use window are separate. A finite future grant can
-- be configured in advance, but it must remain eligible through first use.
CREATE VIEW workflow_m5_eligible_grants AS
SELECT g.* FROM workflow_m5_grants g
    JOIN workflow_m5_epochs e USING (domain_id,eligibility_epoch)
    JOIN domains d ON d.domain_id=g.domain_id AND d.enabled
    JOIN principals a ON a.principal_id=g.actor_principal_id AND a.enabled
    JOIN principals o ON o.principal_id=g.approved_by AND o.enabled
    JOIN domain_role_bindings r ON r.domain_id=g.domain_id AND r.principal_id=o.principal_id
        AND r.enabled AND r.role_key='DOMAIN_OWNER'
WHERE g.revoked_at IS NULL AND NOT EXISTS (
    SELECT FROM workflow_identity_successor_lines l
    WHERE l.source_principal_id IN (g.actor_principal_id,g.approved_by)
);

CREATE VIEW workflow_m5_current_grants AS
SELECT * FROM workflow_m5_eligible_grants
WHERE valid_from <= clock_timestamp() AND clock_timestamp() < expires_at;

-- Revocation is monotone. Restoration can only create a new relationship.
CREATE FUNCTION workflow_m5_grant_change() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    generation bigint;
    pair uuid[];
BEGIN
    IF TG_OP = 'DELETE' OR (TG_OP = 'UPDATE' AND (
        OLD.revoked_at IS NOT NULL OR NEW.revoked_at IS NULL OR NEW.version <> OLD.version + 1 OR
        (to_jsonb(NEW)-'revoked_at'-'version') <> (to_jsonb(OLD)-'revoked_at'-'version'))) THEN
        RAISE EXCEPTION 'M5 grant is immutable except revocation';
    END IF;
    PERFORM workflow_m5_invalidate(NEW.domain_id);
    IF TG_OP='INSERT' THEN
        SELECT e.eligibility_epoch INTO generation
          FROM workflow_m5_epochs e JOIN domains d USING(domain_id)
          JOIN domain_role_bindings r USING(domain_id) JOIN principals p USING(principal_id)
         WHERE e.domain_id=NEW.domain_id AND d.enabled
           AND r.role_key='DOMAIN_OWNER' AND r.principal_id=NEW.approved_by
           AND r.enabled AND p.enabled AND NOT EXISTS (
               SELECT FROM workflow_identity_successor_lines WHERE source_principal_id=p.principal_id);
        IF generation IS NULL THEN
            RAISE EXCEPTION 'independent M5 approval in enabled domain required';
        END IF;
        IF TG_TABLE_NAME='workflow_m5_grants' THEN
            IF NEW.eligibility_epoch IS NOT NULL OR NOT EXISTS (
                SELECT FROM principals p WHERE p.principal_id=NEW.actor_principal_id AND p.enabled
                AND NOT EXISTS (SELECT FROM workflow_identity_successor_lines WHERE source_principal_id=p.principal_id)
            ) THEN
                RAISE EXCEPTION 'M5 grant requires current actor and derived eligibility';
            END IF;
            NEW.eligibility_epoch := generation;
        ELSE
            IF TG_TABLE_NAME='workflow_m5_disclosures' THEN
                pair := ARRAY[NEW.snapshot_grant_id,NEW.consume_grant_id];
            ELSE
                pair := ARRAY[NEW.probe_grant_id,NEW.verifier_grant_id];
            END IF;
            IF (SELECT count(*) FROM workflow_m5_eligible_grants
                WHERE grant_id=ANY(pair) AND approved_by=NEW.approved_by
                  AND domain_id=NEW.domain_id) <> 2 THEN
                RAISE EXCEPTION 'M5 relationship requires two currently eligible grants';
            END IF;
        END IF;
    END IF;
    RETURN NEW;
END $$;

CREATE FUNCTION workflow_m5_no_rewrite() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' AND TG_TABLE_NAME IN ('workflow_m5_audits','workflow_m5_correlations') THEN
        IF OLD.created_at + interval '8760 hours' <= clock_timestamp() THEN
            RETURN OLD;
        END IF;
    END IF;
    IF TG_OP='DELETE' AND TG_TABLE_NAME NOT IN ('workflow_m5_audits','workflow_m5_correlations')
       AND pg_trigger_depth()>1 THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'M5 record cannot be rewritten';
END $$;

DO $$ DECLARE t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['workflow_m5_grants','workflow_m5_disclosures','workflow_m5_probes'] LOOP
        EXECUTE format('CREATE TRIGGER m5_policy BEFORE INSERT OR UPDATE OR DELETE ON %I
            FOR EACH ROW EXECUTE FUNCTION workflow_m5_grant_change()', t);
        EXECUTE format('CREATE TRIGGER m5_immutable BEFORE TRUNCATE ON %I
            FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_no_rewrite()', t);
    END LOOP;
END $$;

-- Commit once per authenticated, unambiguous coordinate, before any
-- operation authorization. A later abort must not release the number.
CREATE TABLE workflow_m5_correlations (
    domain_id uuid NOT NULL,
    channel_id text NOT NULL CHECK (channel_id ~ '^[0-9a-f]{64}$'),
    correlation_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (domain_id,channel_id,correlation_id)
);
CREATE INDEX m5_correlation_retention ON workflow_m5_correlations(created_at);

-- Authenticated rejections are recorded even with no usable Domain or grant.
-- No bodies, JWTs, arbitrary identifiers, reasons or caller text in the audit.
CREATE TABLE workflow_m5_audits (
    decision_id uuid PRIMARY KEY,
    request_id uuid NOT NULL UNIQUE,
    actor_principal_id uuid NOT NULL,
    domain_id uuid,
    channel_id text CHECK (channel_id ~ '^[0-9a-f]{64}$'),
    instance_id uuid,
    binding_id uuid,
    operation text NOT NULL CHECK (operation IN ('snapshot','probe','consume','workflow_instance_detail',
        'fresh-read','existence','denial','negotiated-read','decisions')),
    verdict text NOT NULL CHECK (verdict IN ('allowed','denied','issued','native','masked','MATCH','UNKNOWN','rejected')),
    reason text NOT NULL CHECK (reason IN ('ok','not_confirmed','invalid_input','forbidden','duplicate','unavailable')),
    authority_epoch bigint,
    correlation_id uuid,
    original_decision_id uuid,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE(domain_id,channel_id,correlation_id),
    UNIQUE(decision_id,request_id,domain_id,instance_id,binding_id,actor_principal_id)
);
CREATE INDEX m5_retention ON workflow_m5_audits(created_at);
CREATE UNIQUE INDEX m5_probe_once ON workflow_m5_audits(binding_id,operation)
    WHERE operation IN ('probe','existence','denial') AND verdict <> 'rejected';

CREATE TABLE workflow_m5_issuances (
    decision_id uuid PRIMARY KEY,
    request_id uuid NOT NULL UNIQUE,
    domain_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    binding_id uuid NOT NULL REFERENCES workflow_m5_disclosures,
    issuer_principal_id uuid NOT NULL,
    authority_epoch bigint NOT NULL,
    workflow_state_version integer NOT NULL,
    binding_version bigint NOT NULL,
    snapshot_version bigint NOT NULL,
    consume_version bigint NOT NULL,
    summary_policy_id uuid NOT NULL,
    issued_at text NOT NULL,
    expires_at text NOT NULL,
    content_digest text NOT NULL CHECK (content_digest ~ '^[0-9a-f]{64}$'),
    FOREIGN KEY(decision_id,request_id,domain_id,instance_id,binding_id,issuer_principal_id)
        REFERENCES workflow_m5_audits(decision_id,request_id,domain_id,instance_id,binding_id,actor_principal_id) ON DELETE CASCADE
);

CREATE TABLE workflow_m5_existence (
    decision_id uuid PRIMARY KEY,
    request_id uuid NOT NULL UNIQUE,
    domain_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    probe_id uuid NOT NULL REFERENCES workflow_m5_probes,
    actor_principal_id uuid NOT NULL,
    operation text NOT NULL CHECK(operation='workflow_instance_detail'),
    creation_event_id uuid NOT NULL,
    version_event_id uuid NOT NULL,
    workflow_state_version integer NOT NULL,
    FOREIGN KEY(decision_id,request_id,domain_id,instance_id,probe_id,actor_principal_id)
        REFERENCES workflow_m5_audits(decision_id,request_id,domain_id,instance_id,binding_id,actor_principal_id) ON DELETE CASCADE
);
CREATE TABLE workflow_m5_denials (
    decision_id uuid PRIMARY KEY,
    request_id uuid NOT NULL UNIQUE,
    domain_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    probe_id uuid NOT NULL REFERENCES workflow_m5_probes,
    actor_principal_id uuid NOT NULL,
    operation text NOT NULL CHECK(operation='workflow_instance_detail'),
    security_audit_id uuid NOT NULL UNIQUE,
    FOREIGN KEY(decision_id,request_id,domain_id,instance_id,probe_id,actor_principal_id)
        REFERENCES workflow_m5_audits(decision_id,request_id,domain_id,instance_id,binding_id,actor_principal_id) ON DELETE CASCADE
);

-- Old security audits retain their existing lifecycle. Deletion or any
-- rewrite permanently breaks their M5 proof, even if a later INSERT restores
-- exactly the same UUID, payload and time. Preserve the original association
-- and its invalidation until expiration of the corresponding M5 audit.
CREATE TABLE workflow_m5_lost_denials (
    decision_id uuid PRIMARY KEY REFERENCES workflow_m5_denials ON DELETE CASCADE
);
CREATE FUNCTION workflow_m5_lose_denial_source() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='TRUNCATE' THEN
        INSERT INTO workflow_m5_lost_denials SELECT decision_id FROM workflow_m5_denials
            ON CONFLICT DO NOTHING;
    ELSE
        INSERT INTO workflow_m5_lost_denials
            SELECT decision_id FROM workflow_m5_denials WHERE security_audit_id=OLD.audit_id
            ON CONFLICT DO NOTHING;
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER m5_lose_denial AFTER UPDATE OR DELETE ON workflow_security_audits
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_lose_denial_source();
CREATE TRIGGER m5_lose_all_denials AFTER TRUNCATE ON workflow_security_audits
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_lose_denial_source();

-- A later transaction cannot attach a witness to an old denial or issuance.
CREATE FUNCTION workflow_m5_same_decision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM workflow_m5_audits a WHERE a.decision_id=NEW.decision_id
      AND a.xmin=pg_current_xact_id()::xid AND
      ((TG_TABLE_NAME='workflow_m5_issuances' AND a.operation='snapshot' AND a.verdict='issued')
      OR (TG_TABLE_NAME<>'workflow_m5_issuances' AND a.operation='probe' AND a.verdict='masked'))) THEN
        RAISE EXCEPTION 'M5 proof must originate in its decision transaction';
    END IF;
    IF TG_TABLE_NAME='workflow_m5_denials' THEN
        IF NOT EXISTS (SELECT FROM workflow_security_audits s WHERE s.audit_id=NEW.security_audit_id
            AND s.xmin=pg_current_xact_id()::xid) THEN
            RAISE EXCEPTION 'M5 denial must originate in its security audit transaction';
        END IF;
    END IF;
    RETURN NEW;
END $$;

DO $$ DECLARE t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['workflow_m5_audits','workflow_m5_correlations','workflow_m5_lost_denials',
                            'workflow_m5_issuances','workflow_m5_existence','workflow_m5_denials'] LOOP
        EXECUTE format('CREATE TRIGGER m5_immutable BEFORE UPDATE OR DELETE ON %I
            FOR EACH ROW EXECUTE FUNCTION workflow_m5_no_rewrite()', t);
        EXECUTE format('CREATE TRIGGER m5_keep BEFORE TRUNCATE ON %I
            FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_no_rewrite()', t);
        IF t IN ('workflow_m5_issuances','workflow_m5_existence','workflow_m5_denials') THEN
            EXECUTE format('CREATE TRIGGER m5_origin BEFORE INSERT ON %I
                FOR EACH ROW EXECUTE FUNCTION workflow_m5_same_decision()', t);
        END IF;
    END LOOP;
END $$;

CREATE FUNCTION workflow_m5_purge_expired() RETURNS void LANGUAGE sql AS $$
    DELETE FROM workflow_m5_audits WHERE created_at <= clock_timestamp() - interval '8760 hours';
    DELETE FROM workflow_m5_correlations WHERE created_at <= clock_timestamp() - interval '8760 hours';
$$;
