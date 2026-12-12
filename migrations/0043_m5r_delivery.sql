-- One independently approved registration. An approval never grants an
-- external effect by itself. No endpoint here provisions or edits policy.
CREATE TABLE m5r_delivery_plans (
    plan_id uuid PRIMARY KEY CHECK (plan_id <> '00000000-0000-0000-0000-000000000000'),
    domain_id uuid NOT NULL, root_id uuid NOT NULL, kind text NOT NULL,
    generation bigint NOT NULL CHECK (generation > 0),
    source_id uuid NOT NULL, source_revision bigint NOT NULL CHECK (source_revision > 0),
    grant_id uuid NOT NULL REFERENCES m5r_grants, approval_id uuid NOT NULL UNIQUE,
    environment uuid NOT NULL REFERENCES m5r_environment(environment),
    repair_id uuid NOT NULL, repair_visit uuid NOT NULL, repair_state int NOT NULL CHECK(repair_state>0),
    repair_version uuid NOT NULL REFERENCES workflow_definition_versions,
    workflow_id uuid NOT NULL, workflow_visit uuid NOT NULL, workflow_state int NOT NULL CHECK(workflow_state>0),
    workflow_version uuid NOT NULL REFERENCES workflow_definition_versions,
    submission_digest m5r_digest NOT NULL, members jsonb NOT NULL,
    expires_at bigint NOT NULL CHECK(expires_at BETWEEN 1 AND 9007199254740991),
    revoked boolean NOT NULL DEFAULT false,
    CHECK(jsonb_typeof(members)='array' AND jsonb_array_length(members)=2),
    FOREIGN KEY(domain_id,root_id,kind,generation) REFERENCES m5r_generations,
    FOREIGN KEY(domain_id,source_id,root_id) REFERENCES m5r_sources(domain_id,source_id,root_id),
    FOREIGN KEY(repair_visit,repair_id) REFERENCES workflow_node_visits(node_visit_id,workflow_instance_id),
    FOREIGN KEY(workflow_visit,workflow_id) REFERENCES workflow_node_visits(node_visit_id,workflow_instance_id),
    UNIQUE(plan_id,domain_id,root_id,kind,generation,workflow_id)
);
CREATE TRIGGER a_admin BEFORE INSERT OR UPDATE ON m5r_delivery_plans
    FOR EACH STATEMENT EXECUTE FUNCTION m5r_admin();
CREATE TRIGGER no_rebind BEFORE UPDATE ON m5r_delivery_plans
    FOR EACH ROW EXECUTE FUNCTION m5r_authority_change();

CREATE TABLE m5r_delivery_runs (
    plan_id uuid PRIMARY KEY, actor uuid NOT NULL, key text NOT NULL,
    domain_id uuid NOT NULL, root_id uuid NOT NULL, kind text NOT NULL,
    generation bigint NOT NULL, workflow_id uuid NOT NULL,
    plan_digest m5r_digest NOT NULL UNIQUE, released boolean NOT NULL DEFAULT false,
    FOREIGN KEY(actor,key) REFERENCES m5r_requests(actor,key),
    FOREIGN KEY(plan_id,domain_id,root_id,kind,generation,workflow_id)
      REFERENCES m5r_delivery_plans(plan_id,domain_id,root_id,kind,generation,workflow_id),
    UNIQUE(actor,key)
);
CREATE UNIQUE INDEX m5r_single_delivery ON m5r_delivery_runs(domain_id,root_id,kind,generation)
    WHERE NOT released;
CREATE UNIQUE INDEX m5r_single_workflow ON m5r_delivery_runs(workflow_id) WHERE NOT released;

-- Both slots are durable before A can obtain a claim. A claim is never
-- returned, leased, reset or reused, even if its holder crashes before I/O.
CREATE TABLE m5r_delivery_intents (
    plan_id uuid NOT NULL REFERENCES m5r_delivery_runs, slot text NOT NULL CHECK(slot IN ('A','B')),
    host text NOT NULL DEFAULT 'github.com' CHECK(host='github.com'),
    repo_id bigint NOT NULL CHECK(repo_id>0), pr bigint NOT NULL CHECK(pr>0),
    intent_id uuid NOT NULL UNIQUE, target jsonb NOT NULL,
    phase text NOT NULL DEFAULT 'PREPARED',
    claim uuid UNIQUE, oid text CHECK(oid ~ '^[0-9a-f]{40}$' AND oid<>repeat('0',40)),
    proof m5r_digest, released boolean NOT NULL DEFAULT false,
    PRIMARY KEY(plan_id,slot),
    CHECK((phase='PREPARED' AND num_nonnulls(claim,oid,proof)=0)
       OR (phase='UNKNOWN' AND claim IS NOT NULL AND oid IS NULL AND proof IS NULL)
       OR (phase='CONFIRMED' AND num_nonnulls(claim,oid,proof)=3)
       OR (phase='FENCED_ABSENT' AND proof IS NOT NULL AND oid IS NULL)),
    CHECK(NOT released OR phase='FENCED_ABSENT'),
    CHECK(jsonb_typeof(target)='object' AND
          (target#>>'{member,repo_id}')::bigint IS NOT DISTINCT FROM repo_id AND
          (target#>>'{member,pr}')::bigint IS NOT DISTINCT FROM pr AND
          (target#>>'{member,repo}') IS NOT DISTINCT FROM CASE slot
             WHEN 'A' THEN 'mayf3/mayf3-hybrid-workbench' ELSE 'mayf3/it-ops-control-plane' END)
);
CREATE UNIQUE INDEX m5r_occupied_pr ON m5r_delivery_intents(host,repo_id,pr) WHERE NOT released;
CREATE UNIQUE INDEX m5r_occupied_name ON m5r_delivery_intents(slot,pr) WHERE NOT released;
CREATE TABLE m5r_delivery_receipts (
    plan_id uuid PRIMARY KEY REFERENCES m5r_delivery_runs,
    receipt jsonb NOT NULL CHECK(jsonb_typeof(receipt)='object'),
    digest m5r_digest NOT NULL UNIQUE
);

CREATE FUNCTION m5r_delivery_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.released AND NOT OLD.released
       AND to_jsonb(NEW)-'released'=to_jsonb(OLD)-'released'
       AND (SELECT count(*) FROM m5r_delivery_intents WHERE plan_id=OLD.plan_id
            AND phase='FENCED_ABSENT')=2 THEN RETURN NEW; END IF;
    IF TG_TABLE_NAME='m5r_delivery_intents' THEN
        IF to_jsonb(NEW)-ARRAY['phase','claim','oid','proof']
           =to_jsonb(OLD)-ARRAY['phase','claim','oid','proof']
          AND ((OLD.phase='PREPARED' AND (NEW.phase='UNKNOWN'
               OR (NEW.phase='FENCED_ABSENT' AND NEW.claim IS NULL)))
            OR (OLD.phase='UNKNOWN' AND NEW.phase IN ('CONFIRMED','FENCED_ABSENT')
               AND OLD.claim=NEW.claim)) THEN RETURN NEW; END IF;
    END IF;
    RAISE EXCEPTION 'immutable delivery evidence';
END $$;
CREATE TRIGGER no_reset BEFORE UPDATE ON m5r_delivery_intents
    FOR EACH ROW EXECUTE FUNCTION m5r_delivery_change();
CREATE TRIGGER no_reset BEFORE UPDATE ON m5r_delivery_runs
    FOR EACH ROW EXECUTE FUNCTION m5r_delivery_change();
CREATE TRIGGER no_reset BEFORE UPDATE ON m5r_delivery_receipts
    FOR EACH ROW EXECUTE FUNCTION m5r_protect();
DO $$
DECLARE n text;
BEGIN
    FOREACH n IN ARRAY ARRAY['m5r_delivery_plans','m5r_delivery_runs',
       'm5r_delivery_intents','m5r_delivery_receipts'] LOOP
        EXECUTE format('CREATE TRIGGER no_loss BEFORE DELETE OR TRUNCATE ON %I FOR EACH STATEMENT EXECUTE FUNCTION m5r_protect()',n);
    END LOOP;
END $$;

-- A partial delivery remains a conflict even if its other leg is fenced.
CREATE VIEW m5r_delivery_pending AS
    SELECT domain_id,root_id,kind,generation,plan_id FROM m5r_delivery_runs r
    WHERE NOT r.released AND NOT EXISTS
        (SELECT FROM m5r_delivery_receipts c WHERE c.plan_id=r.plan_id);
