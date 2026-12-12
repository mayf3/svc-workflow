-- Single database control surface. No HTTP management route. An independent
-- provisioning role approves a specific inventory and mode epoch, one time.
CREATE TABLE m5r_clearance (
    clearance uuid PRIMARY KEY, environment uuid NOT NULL REFERENCES m5r_environment(environment),
    from_epoch bigint NOT NULL, action text NOT NULL CHECK(action IN ('stop','resumeOld','cut','resumeNew')),
    inventory m5r_digest NOT NULL, approved_by uuid NOT NULL REFERENCES principals,
    controller uuid NOT NULL REFERENCES principals CHECK(controller<>approved_by),
    primary_verified boolean NOT NULL, ownership_complete boolean NOT NULL,
    old_disabled boolean NOT NULL, host_verified boolean NOT NULL,
    exclusive_writer boolean NOT NULL, expires_at timestamptz NOT NULL
);
CREATE TABLE m5r_cutovers (
    clearance uuid PRIMARY KEY REFERENCES m5r_clearance, mode_epoch bigint UNIQUE NOT NULL,
    committed_at timestamptz NOT NULL DEFAULT clock_timestamp(), sealed boolean NOT NULL,
    mode text NOT NULL, xid xid8 NOT NULL UNIQUE DEFAULT pg_current_xact_id()
);
CREATE TRIGGER immutable_cut BEFORE UPDATE OR DELETE OR TRUNCATE ON m5r_cutovers
    FOR EACH STATEMENT EXECUTE FUNCTION m5r_protect();
CREATE TRIGGER immutable_approval BEFORE UPDATE OR DELETE OR TRUNCATE ON m5r_clearance
    FOR EACH STATEMENT EXECUTE FUNCTION m5r_protect();
CREATE FUNCTION m5r_environment_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='INSERT' THEN
        IF NEW.mode='paused' AND NOT NEW.sealed AND NEW.mode_epoch=1 THEN RETURN NEW; END IF;
    ELSIF OLD.environment=NEW.environment AND OLD.policy_revision<=NEW.policy_revision
        AND (NOT OLD.sealed OR NEW.sealed) THEN
        IF NEW.mode_epoch=OLD.mode_epoch AND OLD.mode=NEW.mode AND OLD.sealed=NEW.sealed
            AND NEW.authority_epoch=OLD.authority_epoch+1 THEN RETURN NEW; END IF;
        IF NEW.mode_epoch=OLD.mode_epoch+1 AND NEW.authority_epoch=OLD.authority_epoch
            AND OLD.policy_revision=NEW.policy_revision AND EXISTS (
            SELECT FROM m5r_cutovers WHERE xid=pg_current_xact_id() AND mode_epoch=NEW.mode_epoch
            AND sealed=NEW.sealed AND mode=NEW.mode) THEN RETURN NEW; END IF;
    END IF;
    RAISE EXCEPTION 'invalid environment transition';
END $$;
CREATE TRIGGER m5r_environment_guard BEFORE INSERT OR UPDATE ON m5r_environment
    FOR EACH ROW EXECUTE FUNCTION m5r_environment_guard();
CREATE TRIGGER no_loss BEFORE DELETE OR TRUNCATE ON m5r_environment
    FOR EACH STATEMENT EXECUTE FUNCTION m5r_protect();
-- Serialize registration including first roots against inventory and cut.
-- Acquire the global gate before UPDATE can lock the environment row.
CREATE FUNCTION m5r_configuration_fence() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM workflow_m5_writer(NULL);
    PERFORM workflow_m5_invalidate(NULL);
    RETURN NULL;
END $$;
CREATE TRIGGER m5r_config_before BEFORE INSERT OR UPDATE ON m5r_environment
    FOR EACH STATEMENT EXECUTE FUNCTION m5r_configuration_fence();
CREATE TRIGGER m5r_inventory_before BEFORE INSERT ON m5r_roots
    FOR EACH STATEMENT EXECUTE FUNCTION m5r_configuration_fence();
CREATE TRIGGER m5r_root_publish AFTER UPDATE ON m5r_roots
    FOR EACH ROW EXECUTE FUNCTION workflow_m5_changed('domain','');
CREATE FUNCTION m5r_family_inventory() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    -- The BEFORE STATEMENT admin trigger owns the global writer fence.
    -- A sealed book cannot import even terminal history. A genuinely empty
    -- new family is safe, and ON CONFLICT DO NOTHING is not a new family.
    IF EXISTS(SELECT FROM m5r_environment WHERE sealed) AND EXISTS (
        SELECT FROM workflow_instances i JOIN workflow_definition_versions v USING(definition_version_id)
         WHERE v.workflow_definition_id=NEW.family
    ) THEN RAISE EXCEPTION 'sealed family has unaccounted native history'; END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER m5r_family_inventory AFTER INSERT ON m5r_families
    FOR EACH ROW EXECUTE FUNCTION m5r_family_inventory();

-- Native commands enter under 0037 after acquiring receipt identities. Lock
-- any affected roots, generation histories and tickets before business rows.
CREATE FUNCTION m5r_pin(ids uuid[]) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    PERFORM 1 FROM m5r_roots r WHERE (domain_id,root_id) IN
        (SELECT domain_id,root_id FROM m5r_generations WHERE instance_id=ANY(ids))
        ORDER BY domain_id,root_id FOR UPDATE;
    PERFORM 1 FROM m5r_generations WHERE (domain_id,root_id) IN
        (SELECT domain_id,root_id FROM m5r_generations WHERE instance_id=ANY(ids))
        ORDER BY domain_id,root_id,kind COLLATE "C",generation FOR UPDATE;
    PERFORM 1 FROM m5r_tickets WHERE (domain_id,root_id) IN
        (SELECT domain_id,root_id FROM m5r_generations WHERE instance_id=ANY(ids))
        ORDER BY domain_id,root_id,ticket FOR UPDATE;
END $$;

CREATE FUNCTION m5r_inventory() RETURNS text LANGUAGE sql AS $$
    SELECT encode(sha256(convert_to(jsonb_build_array(
        (SELECT to_jsonb(e) FROM m5r_environment e),
        (SELECT jsonb_agg(to_jsonb(r) ORDER BY domain_id,root_id) FROM m5r_roots r),
        (SELECT jsonb_agg(to_jsonb(g) ORDER BY instance_id) FROM m5r_generations g),
        (SELECT jsonb_agg(ticket ORDER BY ticket) FROM m5r_tickets WHERE state='held')
    )::text,'UTF8')),'hex');
$$;
CREATE FUNCTION m5r_switch(approved uuid) RETURNS bigint LANGUAGE plpgsql AS $$
DECLARE a m5r_clearance; e m5r_environment; pending boolean;
BEGIN
    PERFORM workflow_m5_writer(NULL);
    SELECT * INTO STRICT e FROM m5r_environment FOR UPDATE;
    SELECT * INTO STRICT a FROM m5r_clearance WHERE clearance=approved AND environment=e.environment
        AND from_epoch=e.mode_epoch AND expires_at>clock_timestamp()
        AND (SELECT count(*) FROM principals WHERE enabled AND principal_id IN (approved_by,controller))=2;
    IF a.action='stop' AND e.mode<>'paused' THEN e.mode:='paused';
    ELSIF e.mode='paused' AND a.inventory=m5r_inventory() AND a.primary_verified AND a.ownership_complete
        AND a.old_disabled AND NOT pg_is_in_recovery() THEN
        IF EXISTS (SELECT FROM workflow_instances i JOIN workflow_definition_versions v USING(definition_version_id)
            JOIN m5r_families f ON f.family=v.workflow_definition_id
            LEFT JOIN m5r_generations g ON g.instance_id=i.workflow_instance_id
            WHERE g.instance_id IS NULL OR g.domain_id<>i.domain_id OR g.kind<>f.kind) THEN
            RAISE EXCEPTION 'missing prior inventory';
        END IF;
        IF a.action='cut' AND NOT e.sealed THEN
            SELECT EXISTS(SELECT FROM m5r_delivery_pending) INTO pending;
            IF pending OR EXISTS(SELECT FROM m5r_tickets WHERE state='held') THEN
                RAISE EXCEPTION 'unsettled effects';
            END IF;
            e.sealed:=true;
        ELSIF a.action='resumeNew' AND e.sealed AND a.exclusive_writer AND a.host_verified THEN
            e.mode:='modern';
        ELSIF a.action='resumeOld' AND NOT e.sealed AND a.exclusive_writer THEN e.mode:='legacy';
        ELSE RAISE EXCEPTION 'writer not admitted'; END IF;
    ELSE RAISE EXCEPTION 'invalid cutover'; END IF;
    INSERT INTO m5r_cutovers(clearance,mode_epoch,mode,sealed) VALUES (approved,e.mode_epoch+1,e.mode,e.sealed);
    UPDATE m5r_environment SET mode_epoch=e.mode_epoch+1,mode=e.mode,sealed=e.sealed;
    PERFORM workflow_m5_invalidate(NULL);
    RETURN e.mode_epoch+1;
END $$;
REVOKE EXECUTE ON FUNCTION m5r_switch(uuid) FROM PUBLIC;

CREATE FUNCTION m5r_bind_generation() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM m5r_liveness l JOIN m5r_versions v USING(domain_id,version_id)
        JOIN m5r_families f USING(domain_id,family)
        JOIN workflow_events ev ON ev.workflow_instance_id=l.instance_id AND ev.command_id=NEW.create_command
        JOIN workflow_command_receipts c ON c.command_id=ev.command_id AND c.receipt_status='COMPLETED'
        AND c.response_status BETWEEN 200 AND 299
        WHERE l.instance_id=NEW.instance_id AND l.domain_id=NEW.domain_id AND l.version_id=NEW.version_id
        AND l.active=NEW.active AND f.kind=NEW.kind AND ev.event_sequence=1)
    THEN RAISE EXCEPTION 'missing creation fact'; END IF;
    IF NEW.ticket IS NULL THEN
        PERFORM workflow_m5_writer(NULL);
        IF NOT EXISTS (SELECT FROM m5r_environment WHERE mode='paused' AND NOT sealed)
          OR NOT EXISTS(SELECT FROM m5r_roots WHERE domain_id=NEW.domain_id AND root_id=NEW.root_id
            AND baseline=spent AND inventory=NEW.import_proof)
        THEN RAISE EXCEPTION 'unapproved import'; END IF;
    ELSIF NOT EXISTS(SELECT FROM m5r_permits WHERE ticket=NEW.ticket AND command_id=NEW.create_command
             AND xid=pg_current_xact_id()) THEN RAISE EXCEPTION 'wrong repair receipt'; END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER generation_source BEFORE INSERT ON m5r_generations FOR EACH ROW EXECUTE FUNCTION m5r_bind_generation();

-- A publisher cannot introduce a new responsibility across the stop check.
CREATE FUNCTION m5r_obligation_changed() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE d uuid;
BEGIN
    -- Related workflow children can also block settlement. Use their
    -- authoritative domain, even before a registration becomes visible.
    SELECT domain_id INTO d FROM workflow_instances
        WHERE workflow_instance_id=NEW.workflow_instance_id;
    IF FOUND THEN PERFORM workflow_m5_writer(d); END IF;
    RETURN NEW;
END $$;
-- An existing pending item is already visible to the settlement check.
-- Retiring it cannot introduce new work. Never acquire an earlier lock
-- from a delivery worker which already owns an outbox row.
CREATE TRIGGER m5r_outbox BEFORE INSERT ON workflow_outbox FOR EACH ROW
    WHEN (NEW.delivered_at IS NULL) EXECUTE FUNCTION m5r_obligation_changed();
CREATE TRIGGER m5r_outbox_reopen BEFORE UPDATE ON workflow_outbox FOR EACH ROW
    WHEN (NEW.delivered_at IS NULL AND (OLD.delivered_at IS NOT NULL
        OR NEW.workflow_instance_id IS DISTINCT FROM OLD.workflow_instance_id))
    EXECUTE FUNCTION m5r_obligation_changed();
CREATE TRIGGER m5r_forum BEFORE INSERT ON workflow_forum_bindings FOR EACH ROW
    EXECUTE FUNCTION m5r_obligation_changed();
CREATE TRIGGER m5r_forum_reopen BEFORE UPDATE ON workflow_forum_bindings FOR EACH ROW
    WHEN ((NEW.binding_state<>'BOUND' OR nullif(btrim(NEW.forum_thread_id),'') IS NULL)
        AND ((OLD.binding_state='BOUND' AND nullif(btrim(OLD.forum_thread_id),'') IS NOT NULL)
             OR NEW.workflow_instance_id IS DISTINCT FROM OLD.workflow_instance_id))
    EXECUTE FUNCTION m5r_obligation_changed();
CREATE TRIGGER m5r_responsibility BEFORE INSERT ON workflow_responsibility_records FOR EACH ROW
    WHEN (NEW.workflow_instance_id IS NOT NULL) EXECUTE FUNCTION m5r_obligation_changed();
CREATE TRIGGER m5r_responsibility_reopen BEFORE UPDATE ON workflow_responsibility_records FOR EACH ROW
    WHEN (NEW.workflow_instance_id IS NOT NULL AND
         (NEW.status<>'resolved' OR NEW.effect_evidence NOT IN ('trusted_not_executed','effect_observed'))
        AND ((OLD.status='resolved' AND OLD.effect_evidence IN ('trusted_not_executed','effect_observed'))
             OR NEW.workflow_instance_id IS DISTINCT FROM OLD.workflow_instance_id))
    EXECUTE FUNCTION m5r_obligation_changed();
