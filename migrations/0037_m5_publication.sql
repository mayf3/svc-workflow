-- Version authority survives deletion of a domain. Never cascade a high-water mark.
-- All readers and writers use the same primary and lock order. A hash collision
-- can only add contention. No authorization decision depends on a hash match.
CREATE TABLE workflow_m5_epochs (
    domain_id UUID PRIMARY KEY,
    -- Eligibility changes end all earlier grants. Ordinary mutations such as
    -- adding a second grant only invalidate already issued response snapshots.
    eligibility_epoch BIGINT NOT NULL DEFAULT 1
        CHECK (eligibility_epoch BETWEEN 1 AND 9007199254740991),
    authority_epoch BIGINT NOT NULL DEFAULT 1
        CHECK (authority_epoch BETWEEN 1 AND 9007199254740991)
);

CREATE FUNCTION workflow_m5_writer(target UUID) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF target IS NULL THEN
        PERFORM pg_advisory_xact_lock(51303, 1);
    ELSE
        PERFORM pg_advisory_xact_lock_shared(51303, 1);
        PERFORM pg_advisory_xact_lock(51304, hashtext(target::text));
    END IF;
END $$;

-- Receipt acquisition references the actor. Enter the shared side *before*
-- the FK can take KEY SHARE on principals. Identity writers take the global
-- exclusive barrier before locking a principal, never by upgrading afterwards.
-- This neither locks the target instance nor changes receipt-first semantics.
CREATE FUNCTION workflow_m5_receipt_entry() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_advisory_xact_lock_shared(51303, 1);
    RETURN NULL;
END $$;
CREATE TRIGGER m5_before_receipt BEFORE INSERT ON workflow_command_receipts
FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_receipt_entry();

CREATE FUNCTION workflow_m5_invalidate(target UUID, expire_grants boolean DEFAULT false)
RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    PERFORM workflow_m5_writer(target);
    UPDATE workflow_m5_epochs SET authority_epoch = authority_epoch + 1,
        eligibility_epoch = eligibility_epoch + CASE WHEN expire_grants THEN 1 ELSE 0 END
     WHERE target IS NULL OR domain_id = target;
    IF NOT FOUND AND target IS NOT NULL THEN
        RAISE EXCEPTION 'missing M5 domain generation';
    END IF;
END $$;

CREATE FUNCTION workflow_m5_keep_generation() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'UPDATE' OR OLD.domain_id IS DISTINCT FROM NEW.domain_id
       OR NEW.authority_epoch <= OLD.authority_epoch
       OR NEW.eligibility_epoch < OLD.eligibility_epoch THEN
        RAISE EXCEPTION 'cannot discard or rewind M5 generation';
    END IF;
    PERFORM workflow_m5_writer(OLD.domain_id);
    RETURN NEW;
END $$;

CREATE TRIGGER m5_no_rewind BEFORE UPDATE OR DELETE ON workflow_m5_epochs
FOR EACH ROW EXECUTE FUNCTION workflow_m5_keep_generation();
CREATE TRIGGER m5_no_truncate BEFORE TRUNCATE ON workflow_m5_epochs
FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_keep_generation();

-- Domain creation and re-creation have different epochs. Version activation
-- requires a verified backup high-water mark, never a new row on a failed read.
CREATE FUNCTION workflow_m5_domain_born() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM workflow_m5_writer(NEW.domain_id);
    INSERT INTO workflow_m5_epochs(domain_id) VALUES (NEW.domain_id)
    ON CONFLICT (domain_id) DO UPDATE
        SET authority_epoch = workflow_m5_epochs.authority_epoch + 1,
            eligibility_epoch = workflow_m5_epochs.eligibility_epoch + 1;
    RETURN NEW;
END $$;

CREATE TRIGGER m5_domain_birth AFTER INSERT ON domains
FOR EACH ROW EXECUTE FUNCTION workflow_m5_domain_born();
INSERT INTO workflow_m5_epochs(domain_id) SELECT domain_id FROM domains;

-- Resolve child tables without upgrading the global fence on every transition.
-- Scope lookup uses the old and new foreign keys independently.
CREATE FUNCTION workflow_m5_parent_domain(kind text, parent uuid) RETURNS uuid
LANGUAGE plpgsql STABLE AS $$
BEGIN
    CASE kind
    WHEN 'activation' THEN
        RETURN (SELECT i.domain_id FROM workflow_activations a
                JOIN workflow_instances i USING (workflow_instance_id)
                WHERE a.activation_id=parent);
    WHEN 'definition' THEN
        RETURN (SELECT domain_id FROM workflow_definitions WHERE workflow_definition_id=parent);
    WHEN 'version' THEN
        RETURN (SELECT d.domain_id FROM workflow_definition_versions v
                JOIN workflow_definitions d USING (workflow_definition_id)
                WHERE v.definition_version_id=parent);
    END CASE;
END $$;

-- Both endpoints must be present and belong to one Domain. Otherwise a
-- global invalidation is required. This avoids upgrading a shared global
-- lock in the common case of two unrelated, simultaneous child creations.
CREATE FUNCTION workflow_m5_link_domain(parent uuid, child uuid) RETURNS uuid
LANGUAGE sql STABLE AS $$
    SELECT p.domain_id FROM workflow_instances p JOIN workflow_instances c USING(domain_id)
    WHERE p.workflow_instance_id=parent AND c.workflow_instance_id=child;
$$;

-- For a move, fence both old and new domains. For identities, cross-domain
-- lineage and unresolvable cascades, conservatively invalidate every domain.
CREATE FUNCTION workflow_m5_changed() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    previous_domain UUID;
    current_domain UUID;
    expire_grants boolean;
BEGIN
    expire_grants := TG_OP = 'TRUNCATE' OR
        (TG_TABLE_NAME IN ('domains','principals','domain_role_bindings','global_role_bindings')
            AND TG_OP <> 'INSERT') OR TG_TABLE_NAME='workflow_identity_successor_lines';
    IF TG_OP = 'TRUNCATE' OR TG_ARGV[0] = 'global' THEN
        PERFORM workflow_m5_invalidate(NULL, expire_grants);
        RETURN NULL;
    END IF;
    IF TG_ARGV[0] = 'domain' THEN
        IF TG_OP <> 'INSERT' THEN previous_domain := OLD.domain_id; END IF;
        IF TG_OP <> 'DELETE' THEN current_domain := NEW.domain_id; END IF;
    ELSIF TG_ARGV[0] = 'child' THEN
        IF TG_OP <> 'INSERT' THEN
            previous_domain := workflow_m5_link_domain(OLD.source_instance_id, OLD.governance_child_instance_id);
        END IF;
        IF TG_OP <> 'DELETE' THEN
            current_domain := workflow_m5_link_domain(NEW.source_instance_id, NEW.governance_child_instance_id);
        END IF;
    ELSIF TG_ARGV[0] = 'dependency' THEN
        IF TG_OP <> 'INSERT' THEN
            previous_domain := workflow_m5_link_domain(OLD.parent_managed_instance_id, OLD.created_instance_id);
        END IF;
        IF TG_OP <> 'DELETE' THEN
            current_domain := workflow_m5_link_domain(NEW.parent_managed_instance_id, NEW.created_instance_id);
        END IF;
    ELSIF TG_ARGV[0] IN ('source','managed') THEN
        IF TG_OP <> 'INSERT' THEN
            SELECT domain_id INTO previous_domain FROM workflow_instances
             WHERE workflow_instance_id = (to_jsonb(OLD)->>TG_ARGV[1])::uuid;
        END IF;
        IF TG_OP <> 'DELETE' THEN
            SELECT domain_id INTO current_domain FROM workflow_instances
             WHERE workflow_instance_id = (to_jsonb(NEW)->>TG_ARGV[1])::uuid;
        END IF;
    ELSIF TG_ARGV[0] IN ('activation','definition','version') THEN
        IF TG_OP <> 'INSERT' THEN
            previous_domain := workflow_m5_parent_domain(TG_ARGV[0],
                (to_jsonb(OLD)->>TG_ARGV[1])::uuid);
        END IF;
        IF TG_OP <> 'DELETE' THEN
            current_domain := workflow_m5_parent_domain(TG_ARGV[0],
                (to_jsonb(NEW)->>TG_ARGV[1])::uuid);
        END IF;
    ELSE
        IF TG_OP <> 'INSERT' THEN
            SELECT domain_id INTO previous_domain FROM workflow_instances
             WHERE workflow_instance_id = OLD.workflow_instance_id;
        END IF;
        IF TG_OP <> 'DELETE' THEN
            SELECT domain_id INTO current_domain FROM workflow_instances
             WHERE workflow_instance_id = NEW.workflow_instance_id;
        END IF;
    END IF;
    IF (TG_OP <> 'INSERT' AND previous_domain IS NULL)
        OR (TG_OP <> 'DELETE' AND current_domain IS NULL) THEN
        PERFORM workflow_m5_invalidate(NULL, expire_grants);
    ELSE
        IF previous_domain IS NOT NULL THEN
            PERFORM workflow_m5_invalidate(previous_domain, expire_grants);
        END IF;
        IF current_domain IS NOT NULL AND current_domain IS DISTINCT FROM previous_domain THEN
            PERFORM workflow_m5_invalidate(current_domain, expire_grants);
        END IF;
    END IF;
    RETURN NULL;
END $$;

-- Once in the same transaction as the invalidating operation, row changes
-- cannot become visible until the last earlier publication has finished.
DO $$
DECLARE
    item RECORD;
BEGIN
    FOR item IN SELECT * FROM (VALUES
        ('domains', 'domain'),
        ('domain_role_bindings', 'domain'),
        ('workflow_instances', 'domain'),
        ('workflow_decision_cohorts', 'domain'),
        ('workflow_decision_human_designations', 'domain'),
        ('workflow_decision_routings', 'domain'),
        ('workflow_decision_questions', 'domain'),
        ('workflow_owner_obligation_intents', 'source'),
        ('workflow_operation_effects', 'managed'),
        ('workflow_owner_policy_approvals', 'domain'),
        ('workflow_definitions', 'domain'),
        ('workflow_node_visits', 'instance'),
        ('workflow_context_revisions', 'instance'),
        ('workflow_activations', 'instance'),
        ('workflow_assistance_cases', 'instance'),
        ('workflow_events', 'instance'),
        ('workflow_activation_closures', 'activation'),
        ('workflow_dispatch_eligibility_events', 'activation'),
        ('workflow_definition_versions', 'definition'),
        ('workflow_node_definitions', 'version'),
        ('workflow_transition_definitions', 'version'),
        ('workflow_instance_node_assignees', 'instance'),
        ('workflow_submissions', 'instance'),
        ('workflow_security_audits', 'global'),
        ('principals', 'global'),
        ('global_role_bindings', 'global'),
        ('workflow_identity_successor_lines', 'global'),
        ('workflow_governance_child_bindings', 'child'),
        ('workflow_owner_managed_instances', 'instance'),
        ('workflow_owner_dependency_origins', 'dependency')
    ) AS x(tbl, scope)
    LOOP
        EXECUTE format('CREATE TRIGGER m5_fence AFTER %sUPDATE OR DELETE ON %I
                       FOR EACH ROW EXECUTE FUNCTION workflow_m5_changed(%L,%L)',
                       -- An original masked read inserts its own security audit
                       -- under the publication fence. Only loss of a previous
                       -- witness invalidates decisions already in progress.
                       CASE WHEN item.tbl IN ('domains','workflow_security_audits')
                            THEN '' ELSE 'INSERT OR ' END,
                       item.tbl, item.scope,
                       CASE item.scope WHEN 'activation' THEN 'activation_id'
                           WHEN 'source' THEN 'source_instance_id'
                           WHEN 'managed' THEN 'managed_instance_id'
                           WHEN 'definition' THEN 'workflow_definition_id'
                           WHEN 'version' THEN 'definition_version_id' ELSE '' END);
        EXECUTE format('CREATE TRIGGER m5_clear AFTER TRUNCATE ON %I
                       FOR EACH STATEMENT EXECUTE FUNCTION workflow_m5_changed(''global'')',
                       item.tbl);
    END LOOP;
END $$;
