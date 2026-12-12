-- No default grant or writer. Provisioning and cutover belong to an
-- independent authority. All tables here are denied to ordinary API clients.
CREATE DOMAIN m5r_number AS bigint CHECK(VALUE BETWEEN 0 AND 9007199254740991);
CREATE DOMAIN m5r_digest AS text CHECK(VALUE ~ '^[0-9a-f]{64}$' AND VALUE <> repeat('0',64));
CREATE TABLE m5r_environment (
    singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
    environment uuid NOT NULL UNIQUE, mode text NOT NULL DEFAULT 'paused'
        CHECK(mode IN ('paused','legacy','modern')),
    sealed boolean NOT NULL DEFAULT false, mode_epoch bigint NOT NULL DEFAULT 1,
    authority_epoch bigint NOT NULL DEFAULT 1, policy_revision bigint NOT NULL,
    CHECK(mode_epoch BETWEEN 1 AND 9007199254740991 AND authority_epoch BETWEEN 1 AND 9007199254740991),
    CHECK(policy_revision BETWEEN 1 AND 9007199254740991),
    CHECK(mode='paused' OR (mode='modern')=sealed)
);

-- Roots are approved independently of discovery aliases. A missing ledger is
-- never interpreted as an unused budget without an attested empty inventory.
CREATE TABLE m5r_roots (
    domain_id uuid NOT NULL REFERENCES domains, root_id uuid NOT NULL,
    budget bigint NOT NULL CHECK (budget BETWEEN 0 AND 9007199254740991),
    baseline bigint NOT NULL CHECK (baseline >= 0), inventory m5r_digest NOT NULL,
    revision bigint NOT NULL DEFAULT 0 CHECK(revision BETWEEN 0 AND 9007199254740991),
    spent bigint NOT NULL, PRIMARY KEY(domain_id,root_id),
    CHECK(baseline <= spent AND spent <= budget)
);
CREATE TABLE m5r_families (
    domain_id uuid NOT NULL REFERENCES domains, family uuid NOT NULL UNIQUE REFERENCES workflow_definitions,
    kind text NOT NULL CHECK(kind ~ '^[a-z][a-z0-9_-]{0,63}$'),
    PRIMARY KEY(domain_id,kind), UNIQUE(domain_id,family)
);
CREATE TABLE m5r_versions (
    domain_id uuid NOT NULL, family uuid NOT NULL,
    version_id uuid NOT NULL REFERENCES workflow_definition_versions,
    graph_digest m5r_digest NOT NULL, schema_digest m5r_digest NOT NULL,
    contract_major m5r_number NOT NULL CHECK(contract_major>0),
    active boolean NOT NULL DEFAULT true,
    PRIMARY KEY(domain_id,version_id), FOREIGN KEY(domain_id,family) REFERENCES m5r_families(domain_id,family)
);
CREATE TABLE m5r_origins (
    domain_id uuid NOT NULL, root_id uuid NOT NULL, issuer uuid NOT NULL,
    origin text NOT NULL CHECK(origin IN ('workflow','job')), original_id uuid NOT NULL,
    PRIMARY KEY(domain_id, root_id), UNIQUE(domain_id,origin,issuer,original_id),
    FOREIGN KEY(domain_id,root_id) REFERENCES m5r_roots,
    CHECK(origin <> 'workflow' OR (root_id=original_id AND issuer=domain_id))
);
CREATE VIEW m5r_current_versions AS
SELECT a.domain_id,f.kind,a.version_id,a.contract_major::bigint AS major,
    (v.version_status='PUBLISHED' AND NOT d.archived) AS published
FROM m5r_versions a JOIN m5r_families f USING(domain_id,family)
JOIN workflow_definitions d ON d.workflow_definition_id=f.family AND d.domain_id=f.domain_id
JOIN workflow_definition_versions v ON v.definition_version_id=a.version_id AND v.workflow_definition_id=f.family
WHERE a.active AND v.definition_digest=a.graph_digest
  AND encode(sha256(convert_to(jsonb_build_array(v.context_schema,v.submission_schema)::text,'UTF8')),'hex')=a.schema_digest;
CREATE TABLE m5r_sources (
    domain_id uuid NOT NULL, source_id uuid NOT NULL, root_id uuid NOT NULL,
    source_revision bigint NOT NULL CHECK(source_revision BETWEEN 1 AND 9007199254740991),
    proof m5r_digest NOT NULL, source_instance uuid REFERENCES workflow_instances,
    source_visit uuid REFERENCES workflow_node_visits, state_version int,
    expires_at timestamptz NOT NULL, enabled boolean NOT NULL DEFAULT true,
    PRIMARY KEY(domain_id,source_id), UNIQUE(domain_id,source_id,root_id),
    FOREIGN KEY(domain_id,root_id) REFERENCES m5r_origins,
    CHECK(num_nonnulls(source_instance,source_visit,state_version) IN (0,3))
);

CREATE TABLE m5r_grants (
    grant_id uuid PRIMARY KEY, domain_id uuid NOT NULL, source_id uuid NOT NULL, kind text NOT NULL,
    version_id uuid NOT NULL, actor uuid NOT NULL REFERENCES principals,
    channel m5r_digest NOT NULL, service_id text NOT NULL CHECK(length(service_id)>0), cohort uuid NOT NULL,
    writer text NOT NULL CHECK(writer IN ('legacy','modern')),
    operation text NOT NULL CHECK(operation IN ('coordinates','lookup','admit','succeed','result','closure','reconcile')),
    approved_by uuid NOT NULL REFERENCES principals CHECK(actor<>approved_by),
    eligibility_epoch bigint NOT NULL, policy_revision bigint NOT NULL,
    valid_from timestamptz NOT NULL, expires_at timestamptz NOT NULL CHECK(expires_at>valid_from),
    revoked boolean NOT NULL DEFAULT false,
    FOREIGN KEY(domain_id,source_id) REFERENCES m5r_sources,
    FOREIGN KEY(domain_id,kind) REFERENCES m5r_families,
    FOREIGN KEY(domain_id,version_id) REFERENCES m5r_versions
);
-- Independent sensor registration. A grant must match the whole approved
-- service/cohort relation, even if the same channel serves another cohort.
CREATE TABLE m5r_enrollment (
    domain_id uuid NOT NULL, source_id uuid NOT NULL, kind text NOT NULL, version_id uuid NOT NULL,
    cohort uuid NOT NULL, channel m5r_digest NOT NULL, service_id text NOT NULL,
    PRIMARY KEY(domain_id,source_id,kind,version_id,channel,service_id),
    FOREIGN KEY(domain_id,source_id) REFERENCES m5r_sources,
    FOREIGN KEY(domain_id,kind) REFERENCES m5r_families,
    FOREIGN KEY(domain_id,version_id) REFERENCES m5r_versions
);
CREATE TABLE m5r_findings (
    domain_id uuid NOT NULL, source_id uuid NOT NULL, source_revision bigint NOT NULL,
    source_proof m5r_digest NOT NULL, actor uuid NOT NULL REFERENCES principals,
    trigger_key text NOT NULL CHECK(length(trigger_key) BETWEEN 1 AND 128),
    body_digest m5r_digest NOT NULL, PRIMARY KEY(actor,trigger_key),
    FOREIGN KEY(domain_id,source_id) REFERENCES m5r_sources
);
CREATE TABLE m5r_orders (
    order_id uuid PRIMARY KEY, grant_id uuid NOT NULL REFERENCES m5r_grants,
    source_revision bigint NOT NULL, expected_generation m5r_number NOT NULL,
    approved_body jsonb NOT NULL CHECK(jsonb_typeof(approved_body)='object'),
    trigger_key text NOT NULL CHECK(length(trigger_key) BETWEEN 1 AND 128),
    predecessor uuid REFERENCES workflow_instances, predecessor_visit uuid REFERENCES workflow_node_visits,
    predecessor_state integer, predecessor_version uuid REFERENCES workflow_definition_versions,
    decision_id uuid UNIQUE, reason text CHECK(length(btrim(reason)) BETWEEN 1 AND 2000),
    settlement m5r_digest, approved_by uuid NOT NULL REFERENCES principals,
    CHECK(num_nonnulls(predecessor,predecessor_visit,predecessor_state,predecessor_version,
        decision_id,reason,settlement) IN (0,7))
);
-- These are the independent execution authorities' receipts for the entire
-- generation set, not local observations of a cancelled or expired operation.
CREATE TABLE m5r_settlements (
    instance_id uuid NOT NULL REFERENCES workflow_instances, visit_id uuid NOT NULL REFERENCES workflow_node_visits,
    PRIMARY KEY(instance_id,visit_id,state_version,proof),
    state_version int NOT NULL, proof m5r_digest NOT NULL, issuer uuid NOT NULL REFERENCES principals,
    effects_settled boolean NOT NULL, stopped boolean NOT NULL, late_fenced boolean NOT NULL,
    expires_at timestamptz NOT NULL, revoked boolean NOT NULL DEFAULT false
);

CREATE UNIQUE INDEX m5r_current_settlement ON m5r_settlements(instance_id,visit_id,state_version) WHERE NOT revoked;
CREATE FUNCTION m5r_admin() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM workflow_m5_writer(NULL);
    UPDATE m5r_environment SET authority_epoch=authority_epoch+1;
    IF NOT FOUND THEN RAISE EXCEPTION 'repair environment missing'; END IF;
    PERFORM workflow_m5_invalidate(NULL);
    RETURN NULL;
END $$;
CREATE FUNCTION m5r_protect() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'immutable repair evidence'; END $$;
CREATE FUNCTION m5r_authority_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='m5r_sources' THEN
        IF NEW.domain_id=OLD.domain_id AND NEW.source_id=OLD.source_id AND NEW.root_id=OLD.root_id
        AND NEW.source_revision>OLD.source_revision AND NEW.proof<>OLD.proof THEN RETURN NEW; END IF;
    ELSIF TG_TABLE_NAME='m5r_versions' THEN
        IF OLD.active AND NOT NEW.active AND to_jsonb(OLD)-'active'=to_jsonb(NEW)-'active' THEN RETURN NEW; END IF;
    ELSIF NOT OLD.revoked AND NEW.revoked AND to_jsonb(OLD)-'revoked'=to_jsonb(NEW)-'revoked' THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'authority identity changed';
END $$;
DO $$
DECLARE n text;
BEGIN
    FOREACH n IN ARRAY ARRAY['m5r_families','m5r_versions','m5r_sources','m5r_origins',
        'm5r_grants','m5r_orders','m5r_settlements','m5r_enrollment','m5r_findings'] LOOP
        EXECUTE format('CREATE TRIGGER a_admin BEFORE INSERT OR UPDATE ON %I FOR EACH STATEMENT EXECUTE FUNCTION m5r_admin()', n);
        EXECUTE format('CREATE TRIGGER no_loss BEFORE DELETE OR TRUNCATE ON %I FOR EACH STATEMENT EXECUTE FUNCTION m5r_protect()', n);
        EXECUTE format('CREATE TRIGGER no_rebind BEFORE UPDATE ON %I FOR EACH ROW EXECUTE FUNCTION %I()',n,
            CASE WHEN n IN ('m5r_families','m5r_orders','m5r_origins') THEN 'm5r_protect' ELSE 'm5r_authority_change' END);
    END LOOP;
END $$;

CREATE TABLE m5r_audits (
    audit_id uuid PRIMARY KEY DEFAULT gen_random_uuid(), created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    request_id uuid NOT NULL, actor uuid NOT NULL, domain_id uuid, operation text NOT NULL,
    decision text NOT NULL CHECK(length(decision) BETWEEN 1 AND 80)
);
CREATE OR REPLACE FUNCTION workflow_m5_purge_expired() RETURNS void LANGUAGE sql AS $$
    DELETE FROM workflow_m5_audits WHERE created_at <= clock_timestamp() - interval '8760 hours';
    DELETE FROM workflow_m5_correlations WHERE created_at <= clock_timestamp() - interval '8760 hours';
    DELETE FROM m5r_audits WHERE created_at <= clock_timestamp() - interval '8760 hours';
$$;
