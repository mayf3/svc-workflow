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
    UNIQUE(plan_id,domain_id,root_id,kind,generation,workflow_id),
    UNIQUE(plan_id,domain_id,source_id,grant_id)
);
ALTER TABLE m5r_requests ADD FOREIGN KEY(original_plan,domain_id,source_id,original_grant)
    REFERENCES m5r_delivery_plans(plan_id,domain_id,source_id,grant_id);
CREATE TRIGGER a_admin BEFORE INSERT OR UPDATE ON m5r_delivery_plans
    FOR EACH STATEMENT EXECUTE FUNCTION m5r_admin();
CREATE TRIGGER no_rebind BEFORE UPDATE ON m5r_delivery_plans
    FOR EACH ROW EXECUTE FUNCTION m5r_authority_change();

-- Independent, login-bound host identity. No role or activation is installed
-- by this migration. Provision its narrow EXECUTE permission separately.
CREATE TABLE m5r_host_principals (
    role_id oid NOT NULL, environment uuid NOT NULL REFERENCES m5r_environment(environment),
    domain_id uuid NOT NULL REFERENCES domains, repo_id bigint NOT NULL CHECK(repo_id>0),
    revoked boolean NOT NULL DEFAULT false,
    PRIMARY KEY(role_id,environment,domain_id,repo_id)
);
CREATE UNIQUE INDEX m5r_unique_host_identity ON m5r_host_principals(environment,domain_id,repo_id)
    WHERE NOT revoked;
CREATE TRIGGER a_admin BEFORE INSERT OR UPDATE ON m5r_host_principals
    FOR EACH STATEMENT EXECUTE FUNCTION m5r_admin();
CREATE TRIGGER no_rebind BEFORE UPDATE ON m5r_host_principals
    FOR EACH ROW EXECUTE FUNCTION m5r_authority_change();
REVOKE ALL ON m5r_host_principals FROM PUBLIC;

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
    claim uuid UNIQUE, claimed_at timestamptz, claim_facts m5r_digest,
    oid text CHECK(oid ~ '^[0-9a-f]{40}$' AND oid<>repeat('0',40)),
    proof m5r_digest, released boolean NOT NULL DEFAULT false,
    PRIMARY KEY(plan_id,slot),
    CHECK(num_nonnulls(claim,claimed_at,claim_facts) IN (0,3)),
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

-- A second, database-local witness of the exact payloads and receipts the
-- sender checked. Never substitute a stored digest for re-reading facts.
CREATE FUNCTION m5r_delivery_facts(delivery uuid) RETURNS text LANGUAGE sql STABLE AS $$
    SELECT encode(sha256(convert_to(jsonb_agg(
         jsonb_build_array(s.submission_id,s.payload,s.payload_digest,s.author_principal_id,
             e.event_id,e.command_id,e.event_data_digest,r.request_hash,r.response_status)
         ORDER BY s.submission_id)::text,'UTF8')),'hex')
    FROM workflow_submissions s
    LEFT JOIN workflow_events e ON e.workflow_instance_id=s.workflow_instance_id
      AND e.submission_id=s.submission_id AND e.source_node_visit_id=s.source_node_visit_id
      AND e.actor_principal_id=s.author_principal_id
    LEFT JOIN workflow_command_receipts r ON r.command_id=e.command_id AND r.principal_id=s.author_principal_id
      AND r.receipt_status='COMPLETED' AND r.response_status BETWEEN 200 AND 299
    WHERE s.workflow_instance_id=delivery
$$;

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
               AND OLD.claim=NEW.claim)) THEN
            IF NEW.phase='UNKNOWN' THEN
                -- This trigger is entered under the domain writer after
                -- full Svc validation. The proof of this commitment is
                -- visible to the host only after this transaction commits.
                SELECT clock_timestamp(),m5r_delivery_facts(p.workflow_id)
                   INTO STRICT NEW.claimed_at,NEW.claim_facts
                  FROM m5r_delivery_plans p JOIN m5r_environment e USING(environment)
                 WHERE p.plan_id=NEW.plan_id AND NOT p.revoked AND e.sealed AND e.mode='modern'
                    AND NEW.target#>>'{member,mode}'=e.mode
                    AND NEW.target#>>'{member,mode_epoch}'=e.mode_epoch::text
                    AND NEW.target#>>'{member,authority_epoch}'=e.authority_epoch::text
                    AND EXISTS (SELECT FROM m5r_host_principals hp WHERE NOT hp.revoked
                      AND (hp.environment,hp.domain_id,hp.repo_id)=(p.environment,p.domain_id,NEW.repo_id));
            END IF;
            RETURN NEW;
        END IF;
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
    FOREACH n IN ARRAY ARRAY['m5r_delivery_plans','m5r_delivery_runs','m5r_host_principals',
       'm5r_delivery_intents','m5r_delivery_receipts'] LOOP
        EXECUTE format('CREATE TRIGGER no_loss BEFORE DELETE OR TRUNCATE ON %I FOR EACH STATEMENT EXECUTE FUNCTION m5r_protect()',n);
    END LOOP;
END $$;

-- A partial delivery remains a conflict even if its other leg is fenced.
CREATE VIEW m5r_delivery_pending AS
    SELECT domain_id,root_id,kind,generation,plan_id FROM m5r_delivery_runs r
    WHERE NOT r.released AND NOT EXISTS
        (SELECT FROM m5r_delivery_receipts c WHERE c.plan_id=r.plan_id);

-- Re-resolve the same native parent relations used by the Svc sender.
-- A dropped, ambiguous, cyclic or foreign parent breaks the binding.
CREATE FUNCTION m5r_source_matches(d uuid, source_instance uuid, root uuid)
RETURNS boolean LANGUAGE plpgsql STABLE STRICT AS $$
DECLARE cursor_id uuid := source_instance; seen uuid[] := '{}'; parents uuid[];
BEGIN
    WHILE NOT cursor_id=ANY(seen) LOOP
        seen:=array_append(seen,cursor_id);
        IF NOT EXISTS(SELECT FROM workflow_instances i WHERE i.workflow_instance_id=cursor_id
                       AND i.domain_id=d) THEN RETURN false; END IF;
        SELECT array_agg(parent) INTO parents FROM (
            SELECT b.source_instance_id AS parent FROM workflow_governance_child_bindings b
              WHERE b.governance_child_instance_id=cursor_id
            UNION SELECT c.workflow_instance_id FROM workflow_owner_managed_instances m
              JOIN workflow_assistance_cases c ON c.assistance_case_id=m.case_id
              WHERE m.workflow_instance_id=cursor_id
            UNION SELECT o.parent_managed_instance_id FROM workflow_owner_dependency_origins o
              WHERE o.created_instance_id=cursor_id
        ) ancestors;
        IF parents IS NULL THEN RETURN cursor_id=root; END IF;
        IF cardinality(parents)<>1 THEN RETURN false; END IF;
        cursor_id:=parents[1];
    END LOOP;
    RETURN false;
END $$;

-- Dedicated host connection only. The authenticated host takes 0037's
-- session-level shared keys in order, then calls this function in a FRESH
-- READ COMMITTED statement. It retains both keys through its local atomic
-- compare-and-effect, then unlocks in reverse order or closes the connection.
-- No Svc transaction waits for Git. pg_locks verifies the keys; the trusted
-- host must ensure session lifetime and abort on connection loss. This
-- function alone cannot grant atomicity to an ordinary remote Git API.
CREATE FUNCTION m5r_host_enter(intent_id uuid, target jsonb, plan_digest text, stage text)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER
SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE
    member m5r_delivery_intents;
    prior m5r_delivery_intents;
    plan m5r_delivery_plans;
    d uuid; tick timestamptz;
BEGIN
    IF $4 IS NULL OR $4 NOT IN ('execute','admit_queued','admit_confirmed')
       OR pg_is_in_recovery() OR pg_current_xact_id_if_assigned() IS NOT NULL
       OR current_setting('transaction_isolation')<>'read committed'
       OR current_setting('transaction_read_only')<>'on'
       OR NOT EXISTS (SELECT FROM pg_roles u WHERE u.rolname=session_user
          AND u.rolcanlogin AND NOT u.rolsuper AND NOT u.rolcreaterole AND NOT u.rolbypassrls
          AND NOT has_schema_privilege(u.oid,'public','CREATE')) THEN RETURN false; END IF;
    SELECT i.* INTO member FROM m5r_delivery_intents i JOIN m5r_delivery_runs r USING(plan_id)
     JOIN m5r_requests q ON (q.actor,q.key)=(r.actor,r.key)
     WHERE i.intent_id=$1 AND i.target=$2 AND r.plan_digest=$3
       AND i.phase='UNKNOWN' AND i.claim IS NOT NULL AND NOT i.released AND NOT r.released
       AND q.ticket=i.plan_id AND q.operation='closure' AND q.status=202;
    IF NOT FOUND THEN RETURN false; END IF;
    SELECT p.* INTO plan FROM m5r_delivery_plans p JOIN m5r_host_principals h USING(domain_id,environment)
     JOIN pg_roles u ON u.oid=h.role_id AND u.rolname=session_user
     WHERE p.plan_id=member.plan_id AND NOT p.revoked AND NOT h.revoked AND h.repo_id=member.repo_id;
    IF NOT FOUND THEN RETURN false; END IF;
    d:=plan.domain_id;
    IF (SELECT count(*) FROM pg_locks l WHERE l.pid=pg_backend_pid() AND l.granted
           AND l.locktype='advisory' AND l.mode='ShareLock' AND l.objsubid=2
           AND ((l.classid=51303 AND l.objid=1)
               OR (l.classid=51304 AND l.objid::bigint=(hashtext(d::text)::bigint & 4294967295))))<>2
       THEN RETURN false; END IF;

    -- The mode is a historical admission fact. A later stop is not a
    -- revocation. Every other authorization is required at execution.
    IF NOT EXISTS (
        SELECT FROM m5r_environment e JOIN m5r_cutovers c ON c.mode='modern' AND c.sealed
          AND c.mode_epoch::text=$2#>>'{member,mode_epoch}' AND c.committed_at<=member.claimed_at
        JOIN m5r_generations g ON (g.domain_id,g.root_id,g.kind,g.generation)=
           (d,plan.root_id,plan.kind,plan.generation)
        JOIN m5r_current_versions cv ON cv.domain_id=d AND cv.kind=plan.kind
          AND cv.version_id=g.version_id AND cv.published
        JOIN workflow_events ce ON ce.workflow_instance_id=plan.repair_id AND ce.event_sequence=1
          AND ce.command_id=g.create_command AND ce.event_type='INSTANCE_CREATED'
        JOIN workflow_command_receipts cr ON cr.command_id=ce.command_id AND cr.receipt_status='COMPLETED'
          AND cr.response_status BETWEEN 200 AND 299
        JOIN m5r_sources s ON (s.domain_id,s.source_id,s.root_id,s.source_revision)=
             (d,plan.source_id,plan.root_id,plan.source_revision)
        JOIN m5r_origins o ON (o.domain_id,o.root_id)=(s.domain_id,s.root_id)
        JOIN m5r_grants a ON (a.grant_id,a.domain_id,a.source_id,a.kind,a.version_id)=
             (plan.grant_id,d,plan.source_id,plan.kind,plan.repair_version)
        JOIN m5r_delivery_runs r ON r.plan_id=plan.plan_id AND r.actor=a.actor
        JOIN workflow_m5_epochs ep ON ep.domain_id=d AND ep.eligibility_epoch=a.eligibility_epoch
        JOIN domains dom ON dom.domain_id=d AND dom.enabled
        JOIN principals u ON u.principal_id=a.actor AND u.enabled
        JOIN principals v ON v.principal_id=a.approved_by AND v.enabled
        WHERE e.environment=plan.environment AND e.sealed AND e.policy_revision=a.policy_revision
          AND e.authority_epoch::text=$2#>>'{member,authority_epoch}'
          AND e.policy_revision::text=$2#>>'{member,policy_revision}'
          AND d::text=$2#>>'{member,domain_id}' AND a.actor::text=$2#>>'{member,owner}'
          AND $2#>>'{member,mode}'='modern'
          AND $2->'member'=plan.members->(CASE member.slot WHEN 'A' THEN 0 ELSE 1 END)
          AND g.instance_id=plan.repair_id AND g.version_id=plan.repair_version AND NOT g.active
          AND s.enabled AND s.expires_at>clock_timestamp()
          AND to_timestamp(($2->>'expires_at')::bigint) <=
              least(s.expires_at, a.expires_at, to_timestamp(plan.expires_at))
          AND ((o.origin='job' AND s.source_instance IS NULL AND o.issuer<>a.actor
                AND EXISTS (SELECT FROM principals WHERE principal_id=o.issuer AND enabled)
                AND NOT EXISTS (SELECT FROM workflow_identity_successor_lines WHERE source_principal_id=o.issuer))
            OR (o.origin='workflow' AND m5r_source_matches(d,s.source_instance,plan.root_id)
                AND EXISTS(SELECT FROM m5r_liveness l WHERE l.domain_id=d AND l.instance_id=s.source_instance
                     AND l.visit_id=s.source_visit AND l.state_version=s.state_version)))
          AND a.operation='closure' AND a.writer='modern' AND NOT a.revoked
          AND a.valid_from<=member.claimed_at AND a.expires_at>clock_timestamp()
          AND EXISTS(SELECT FROM domain_role_bindings b WHERE b.domain_id=d AND b.enabled
               AND b.principal_id=a.actor AND b.role_key='DOMAIN_OWNER')
          AND EXISTS(SELECT FROM domain_role_bindings b WHERE b.domain_id=d AND b.enabled
               AND b.principal_id=a.approved_by AND b.role_key IN ('DOMAIN_OWNER','DOMAIN_MEMBER'))
          AND NOT EXISTS(SELECT FROM workflow_identity_successor_lines WHERE source_principal_id IN(a.actor,a.approved_by))
    ) THEN RETURN false; END IF;

    IF EXISTS(SELECT FROM (VALUES
             (plan.repair_id,plan.repair_version,plan.repair_visit,plan.repair_state,false),
             (plan.workflow_id,plan.workflow_version,plan.workflow_visit,plan.workflow_state,true)
         ) pair(instance,version,visit,state,delivery)
         WHERE NOT EXISTS(
            SELECT FROM workflow_instances i JOIN workflow_node_visits nv
              ON (nv.workflow_instance_id,nv.node_visit_id)=(i.workflow_instance_id,i.current_node_visit_id)
            JOIN workflow_node_definitions n ON n.node_id=nv.node_id AND n.definition_version_id=i.definition_version_id
            JOIN workflow_definition_versions v ON v.definition_version_id=i.definition_version_id
            JOIN workflow_definitions f ON f.workflow_definition_id=v.workflow_definition_id
            JOIN workflow_events ev ON ev.workflow_instance_id=i.workflow_instance_id
              AND ev.target_node_visit_id=nv.node_visit_id AND ev.to_node_id=n.node_id
              AND ev.new_workflow_state_version=i.workflow_state_version AND ev.event_type='WORKFLOW_TRANSITION_COMMITTED'
            JOIN workflow_command_receipts rc ON rc.command_id=ev.command_id AND rc.principal_id=ev.actor_principal_id
            WHERE i.workflow_instance_id=pair.instance AND i.definition_version_id=pair.version
              AND nv.node_visit_id=pair.visit AND i.workflow_state_version=pair.state
              AND NOT i.cancelled AND i.archived_at IS NULL AND n.node_key='completed' AND n.node_type='TERMINAL'
              AND i.domain_id=d AND f.domain_id=d AND NOT f.archived AND v.version_status='PUBLISHED'
              AND (NOT pair.delivery OR f.definition_key='cto-workflow-development-v1')
              AND rc.receipt_status='COMPLETED' AND rc.response_status BETWEEN 200 AND 299
         )) OR member.claim_facts IS DISTINCT FROM m5r_delivery_facts(plan.workflow_id)
        THEN RETURN false; END IF;

    IF $4<>'execute' THEN
        IF member.slot<>'B' THEN RETURN false; END IF;
        SELECT i.* INTO prior FROM m5r_delivery_intents i
          WHERE i.plan_id=plan.plan_id AND i.slot='A' AND i.claim IS NOT NULL
            AND NOT i.released AND i.claimed_at<=member.claimed_at
            AND i.target->'member'=plan.members->0 AND i.claim_facts=member.claim_facts;
        IF NOT FOUND THEN RETURN false; END IF;
        IF $4='admit_confirmed' THEN
            IF prior.phase<>'CONFIRMED' OR prior.oid IS NULL OR prior.proof IS NULL THEN RETURN false; END IF;
        ELSIF prior.phase<>'UNKNOWN' OR to_timestamp((prior.target->>'expires_at')::bigint)<=clock_timestamp()
            THEN RETURN false; END IF;
    END IF;
    tick:=clock_timestamp();
    RETURN coalesce(member.claimed_at<=tick AND tick<to_timestamp(plan.expires_at)
        AND to_timestamp(($2->>'issued_at')::bigint)<=member.claimed_at
        AND tick<to_timestamp(($2->>'expires_at')::bigint),false);
END $$;
REVOKE ALL ON FUNCTION m5r_host_enter(uuid,jsonb,text,text) FROM PUBLIC;
REVOKE ALL ON FUNCTION m5r_source_matches(uuid,uuid,uuid),m5r_delivery_facts(uuid) FROM PUBLIC;
