CREATE TABLE m5r_requests (
    actor uuid NOT NULL REFERENCES principals, key text NOT NULL CHECK(length(key) BETWEEN 1 AND 128),
    request_hash m5r_digest NOT NULL, domain_id uuid NOT NULL, source_id uuid NOT NULL,
    ticket uuid, operation text NOT NULL, status int NOT NULL, body jsonb NOT NULL,
    original_grant uuid NOT NULL REFERENCES m5r_grants, original_plan uuid,
    CHECK ((operation='closure')=(original_plan IS NOT NULL)),
    CHECK (original_plan IS NULL OR ticket IS NULL OR ticket=original_plan),
    PRIMARY KEY(actor,key), FOREIGN KEY(domain_id,source_id) REFERENCES m5r_sources
);
CREATE TABLE m5r_tickets (
    ticket uuid PRIMARY KEY, domain_id uuid NOT NULL, root_id uuid NOT NULL, source_id uuid NOT NULL,
    kind text NOT NULL, generation bigint NOT NULL CHECK(generation BETWEEN 1 AND 9007199254740991),
    revision bigint NOT NULL, mode_epoch bigint NOT NULL, authority_epoch bigint NOT NULL,
    eligibility_epoch bigint NOT NULL, actor uuid NOT NULL, key text NOT NULL, request_hash m5r_digest NOT NULL,
    order_id uuid NOT NULL REFERENCES m5r_orders, version_id uuid NOT NULL,
    reference text NOT NULL, create_key text NOT NULL, cancel_key text,
    create_hash m5r_digest NOT NULL, cancel_hash m5r_digest,
    state text NOT NULL DEFAULT 'held' CHECK(state IN ('held','confirmed','fenced')),
    CHECK((cancel_key IS NULL)=(cancel_hash IS NULL) AND create_key IS DISTINCT FROM cancel_key),
    UNIQUE(actor,key), UNIQUE(actor,create_key), UNIQUE(actor,cancel_key),
    FOREIGN KEY(domain_id,source_id,root_id) REFERENCES m5r_sources(domain_id,source_id,root_id),
    FOREIGN KEY(domain_id,kind) REFERENCES m5r_families,
    FOREIGN KEY(domain_id,version_id) REFERENCES m5r_versions,
    FOREIGN KEY(actor,key) REFERENCES m5r_requests,
    UNIQUE(ticket,domain_id,root_id,kind,generation,version_id)
);
CREATE UNIQUE INDEX m5r_one_hold ON m5r_tickets(domain_id,root_id) WHERE state='held';
CREATE UNIQUE INDEX m5r_consumed_reference ON m5r_tickets(domain_id,reference) WHERE state<>'fenced';
CREATE TABLE m5r_generations (
    domain_id uuid NOT NULL, root_id uuid NOT NULL, kind text NOT NULL,
    generation bigint NOT NULL CHECK(generation BETWEEN 1 AND 9007199254740991),
    instance_id uuid NOT NULL UNIQUE REFERENCES workflow_instances,
    version_id uuid NOT NULL, active boolean NOT NULL, ticket uuid UNIQUE, import_proof m5r_digest,
    create_command uuid UNIQUE NOT NULL REFERENCES workflow_command_receipts,
    cancel_command uuid UNIQUE REFERENCES workflow_command_receipts,
    CHECK(num_nonnulls(ticket,import_proof)=1),
    PRIMARY KEY(domain_id,root_id,kind,generation),
    FOREIGN KEY(domain_id,root_id) REFERENCES m5r_roots,
    FOREIGN KEY(domain_id,kind) REFERENCES m5r_families,
    FOREIGN KEY(domain_id,version_id) REFERENCES m5r_versions,
    FOREIGN KEY(ticket,domain_id,root_id,kind,generation,version_id)
        REFERENCES m5r_tickets(ticket,domain_id,root_id,kind,generation,version_id)
);
CREATE UNIQUE INDEX m5r_active ON m5r_generations(domain_id,root_id,kind) WHERE active;
-- Insert-only authorization for a specific transaction and native receipt.
CREATE TABLE m5r_permits (
    ticket uuid PRIMARY KEY REFERENCES m5r_tickets,
    command_id uuid NOT NULL UNIQUE REFERENCES workflow_command_receipts,
    xid xid8 NOT NULL DEFAULT pg_current_xact_id()
);
CREATE VIEW m5r_liveness AS
SELECT i.workflow_instance_id AS instance_id,i.domain_id,i.definition_version_id AS version_id,
    i.current_node_visit_id AS visit_id,i.workflow_state_version AS state_version,
    NOT i.cancelled AND i.archived_at IS NULL AND n.node_type<>'TERMINAL' AS active
FROM workflow_instances i JOIN workflow_node_visits v ON (v.workflow_instance_id,v.node_visit_id)=
        (i.workflow_instance_id,i.current_node_visit_id)
    JOIN workflow_node_definitions n ON n.node_id=v.node_id AND n.definition_version_id=i.definition_version_id;

CREATE FUNCTION m5r_transition() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    CASE TG_TABLE_NAME
    WHEN 'm5r_roots' THEN
        IF NEW.revision=OLD.revision+1 AND NEW.spent BETWEEN OLD.spent AND OLD.spent+1
           AND to_jsonb(OLD)-'revision'-'spent'=to_jsonb(NEW)-'revision'-'spent' THEN RETURN NEW; END IF;
    WHEN 'm5r_tickets' THEN
        IF OLD.state='held' AND NEW.state<>'held' AND to_jsonb(OLD)-'state'=to_jsonb(NEW)-'state'
           AND ((NEW.state='confirmed')=EXISTS(SELECT FROM m5r_generations WHERE ticket=OLD.ticket))
           AND ((NEW.state='confirmed')=EXISTS(SELECT FROM m5r_permits WHERE ticket=OLD.ticket))
        THEN RETURN NEW; END IF;
    WHEN 'm5r_generations' THEN
        IF OLD.active AND NOT NEW.active AND to_jsonb(OLD)-'active'=to_jsonb(NEW)-'active'
           AND EXISTS(SELECT FROM m5r_liveness WHERE instance_id=OLD.instance_id AND NOT active)
        THEN RETURN NEW; END IF;
    WHEN 'm5r_requests' THEN
        IF OLD.status=202 AND to_jsonb(OLD)-'status'-'body'=to_jsonb(NEW)-'status'-'body'
        THEN RETURN NEW; END IF;
    END CASE;
    RAISE EXCEPTION 'nonmonotone repair transition';
END $$;
DO $$
DECLARE n text;
BEGIN
    FOREACH n IN ARRAY ARRAY['m5r_roots','m5r_requests','m5r_tickets','m5r_generations','m5r_permits'] LOOP
        EXECUTE format('CREATE TRIGGER no_loss BEFORE DELETE OR TRUNCATE ON %I FOR EACH STATEMENT EXECUTE FUNCTION m5r_protect()',n);
        EXECUTE format('CREATE TRIGGER monotone BEFORE UPDATE ON %I FOR EACH ROW EXECUTE FUNCTION %I()',n,
            CASE WHEN n='m5r_permits' THEN 'm5r_protect' ELSE 'm5r_transition' END);
    END LOOP;
END $$;
CREATE FUNCTION m5r_check_balance() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE r m5r_roots; h bigint; n bigint; b bigint;
BEGIN
    SELECT * INTO STRICT r FROM m5r_roots WHERE (domain_id,root_id)=(NEW.domain_id,NEW.root_id);
    SELECT count(*) INTO h FROM m5r_tickets WHERE (domain_id,root_id)=(r.domain_id,r.root_id) AND state='held';
    SELECT count(*),count(*) FILTER(WHERE ticket IS NULL) INTO n,b FROM m5r_generations
        WHERE (domain_id,root_id)=(r.domain_id,r.root_id);
    IF r.spent<>n OR r.baseline<>b OR n+h>r.budget OR EXISTS (
        SELECT kind FROM m5r_generations WHERE (domain_id,root_id)=(r.domain_id,r.root_id)
        GROUP BY kind HAVING max(generation)<>count(*) OR max(generation) FILTER (WHERE active)<max(generation)
    ) OR EXISTS (
        SELECT FROM m5r_tickets t LEFT JOIN m5r_generations g USING(ticket)
        WHERE (t.domain_id,t.root_id)=(r.domain_id,r.root_id) AND ((g.instance_id IS NOT NULL)<>(t.state='confirmed'))
    ) THEN RAISE EXCEPTION 'incomplete repair inventory'; END IF;
    RETURN NULL;
END $$;
DO $$
DECLARE n text;
BEGIN
    FOREACH n IN ARRAY ARRAY['m5r_roots','m5r_tickets','m5r_generations'] LOOP
        EXECUTE format('CREATE CONSTRAINT TRIGGER m5r_account AFTER INSERT OR UPDATE ON %I
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION m5r_check_balance()',n);
    END LOOP;
END $$;

CREATE FUNCTION m5r_enforce_native() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS(SELECT FROM m5r_families f JOIN workflow_definition_versions v
                 ON f.family=v.workflow_definition_id WHERE v.definition_version_id=NEW.definition_version_id)
    THEN RETURN NEW; END IF;
    IF NOT EXISTS (
        SELECT FROM m5r_permits p JOIN m5r_tickets t USING(ticket)
        JOIN workflow_command_receipts c ON c.command_id=p.command_id
        JOIN m5r_roots r USING(domain_id,root_id)
        JOIN m5r_orders o ON o.order_id=t.order_id JOIN m5r_grants g ON g.grant_id=o.grant_id
        CROSS JOIN m5r_environment e
        WHERE p.xid=pg_current_xact_id() AND t.state='held' AND r.revision=t.revision AND r.spent<r.budget
        AND e.mode=g.writer AND e.mode_epoch=t.mode_epoch AND e.authority_epoch=t.authority_epoch
        AND c.receipt_status='PROCESSING' AND c.principal_id=t.actor AND c.idempotency_key=t.create_key
        AND c.request_hash=t.create_hash AND t.domain_id=NEW.domain_id AND t.version_id=NEW.definition_version_id
        AND t.actor=NEW.created_by_principal_id AND t.reference=NEW.external_reference
    ) THEN RAISE EXCEPTION 'missing bound repair reservation'; END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER m5r_native_entry BEFORE INSERT ON workflow_instances FOR EACH ROW EXECUTE FUNCTION m5r_enforce_native();
CREATE FUNCTION m5r_created() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS(SELECT FROM m5r_families f JOIN workflow_definition_versions v ON f.family=v.workflow_definition_id
        WHERE v.definition_version_id=NEW.definition_version_id)
        AND NOT EXISTS(SELECT FROM m5r_generations g JOIN m5r_permits p USING(ticket)
            WHERE g.instance_id=NEW.workflow_instance_id AND p.xid=pg_current_xact_id()
            AND g.create_command=p.command_id) THEN RAISE EXCEPTION 'unsettled native creation'; END IF;
    RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER m5r_native_created AFTER INSERT ON workflow_instances
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION m5r_created();
CREATE FUNCTION m5r_lifecycle() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE g m5r_generations; live boolean;
BEGIN
    SELECT * INTO g FROM m5r_generations WHERE instance_id=OLD.workflow_instance_id;
    IF NOT FOUND THEN RETURN NEW; END IF;
    SELECT active INTO STRICT live FROM m5r_liveness WHERE instance_id=g.instance_id;
    IF (NEW.domain_id,NEW.definition_version_id,NEW.external_reference,NEW.created_by_principal_id)
        IS DISTINCT FROM (OLD.domain_id,OLD.definition_version_id,OLD.external_reference,OLD.created_by_principal_id)
        OR (NOT g.active AND live) THEN RAISE EXCEPTION 'repair identity or retirement changed'; END IF;
    IF g.active AND NOT live THEN
        UPDATE m5r_generations SET active=false WHERE instance_id=g.instance_id;
    END IF;
    -- The owning composite command advances the revision once for both effects.
    IF NOT EXISTS (SELECT FROM m5r_permits p JOIN m5r_tickets t USING(ticket) JOIN m5r_orders o USING(order_id)
        WHERE p.xid=pg_current_xact_id() AND o.predecessor=g.instance_id) THEN
        UPDATE m5r_roots SET revision=revision+1 WHERE (domain_id,root_id)=(g.domain_id,g.root_id);
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER m5r_lifecycle AFTER UPDATE ON workflow_instances FOR EACH ROW EXECUTE FUNCTION m5r_lifecycle();
