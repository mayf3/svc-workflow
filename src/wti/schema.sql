-- Private, incremental STS-003 installation on an exclusively owned, empty
-- PG16 test cluster. One database is one tenant/environment/domain/root.
-- This file is deliberately outside the production migration runner.
CREATE SCHEMA wti;
REVOKE ALL ON SCHEMA wti FROM PUBLIC;
CREATE ROLE wti_business LOGIN;
CREATE ROLE wti_worker LOGIN;
CREATE ROLE wti_append LOGIN;
CREATE ROLE wti_verify LOGIN;
CREATE ROLE wti_reader LOGIN;
CREATE ROLE wti_peer LOGIN;
CREATE ROLE wti_custodian LOGIN;
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
GRANT USAGE ON SCHEMA wti TO wti_append,wti_verify,wti_reader,wti_peer,wti_custodian;
GRANT SELECT ON ALL TABLES IN SCHEMA public TO wti_business,wti_worker,wti_verify;
GRANT SELECT ON principals,domains,domain_role_bindings,workflow_instances,workflow_definition_versions TO wti_reader;
GRANT SELECT ON workflow_custody_credit,workflow_events,workflow_instances,workflow_forum_bindings,workflow_outbox,
 workflow_definition_versions,workflow_node_definitions,workflow_transition_definitions,
 workflow_command_receipts,workflow_activations,workflow_activation_closures,
 workflow_node_visits,workflow_submissions,workflow_context_revisions TO wti_append;

CREATE TABLE wti.policy(
 singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
 domain_id uuid NOT NULL REFERENCES public.domains,version_id uuid NOT NULL REFERENCES public.workflow_definition_versions,
 actor uuid NOT NULL REFERENCES public.principals,scope_digest text NOT NULL,
 instance uuid UNIQUE REFERENCES public.workflow_instances,
 catalog jsonb NOT NULL,
 principal_scope jsonb NOT NULL, field_classes text[] NOT NULL,permissions text[] NOT NULL,
 policy_version bigint NOT NULL,valid_from bigint NOT NULL,revoked_at bigint,
 verifier name NOT NULL, verifier_permissions text[] NOT NULL,rule_version bigint NOT NULL,
 valid_until bigint NOT NULL,stopped boolean NOT NULL DEFAULT false,
 closed boolean NOT NULL DEFAULT false,fenced boolean NOT NULL DEFAULT false
);
-- The preapproved boot policy has exactly two distinct principals:
-- the dedicated source client and the internal verification role. Never
-- expand a set of permissions from an OAuth scope or an inbound parameter.
CREATE TABLE wti.policy_audit(
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(), actor name NOT NULL, domain_id uuid NOT NULL,
 root uuid,policy_version bigint NOT NULL,revoked_at bigint, stopped boolean NOT NULL, at_time timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE FUNCTION wti.note_change() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
 SET search_path=pg_catalog,wti AS $$
BEGIN
 INSERT INTO wti.policy_audit(actor,domain_id,root,policy_version,revoked_at,stopped)
 VALUES(session_user,NEW.domain_id,NEW.instance,NEW.policy_version,NEW.revoked_at,NEW.stopped);
 RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION wti.note_change() FROM PUBLIC;
CREATE TRIGGER note_policy AFTER INSERT OR UPDATE OF revoked_at,instance,stopped ON wti.policy
 FOR EACH ROW EXECUTE FUNCTION wti.note_change();
CREATE TABLE wti.entry(
 launch uuid PRIMARY KEY, invocation uuid UNIQUE NOT NULL, actor uuid NOT NULL,
 route text NOT NULL, handoff_hash text UNIQUE NOT NULL, sender_hash text UNIQUE NOT NULL, binding_hash text NOT NULL, input_hash text NOT NULL,
 ordinal bigint NOT NULL UNIQUE, received_at timestamptz DEFAULT clock_timestamp() NOT NULL
);
CREATE TABLE wti.payload(launch uuid PRIMARY KEY REFERENCES wti.entry,encrypted bytea NOT NULL);
CREATE TABLE wti.inspection(
 id uuid PRIMARY KEY,domain_id uuid NOT NULL,root uuid NOT NULL,barrier uuid NOT NULL,
 verifier name NOT NULL,rule_version bigint NOT NULL,expires bigint NOT NULL
);
CREATE TABLE wti.outcome(launch uuid PRIMARY KEY REFERENCES wti.entry, code int NOT NULL,
 decision text NOT NULL,response_hash text NOT NULL, resolved_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE wti.consumption(launch uuid PRIMARY KEY REFERENCES wti.entry,tx xid8 NOT NULL UNIQUE);
-- Hash the precise native version inside the committing transaction. Audit
-- contents and idempotency keys are never exported into source documents.
CREATE TABLE wti.delta(
 n bigint PRIMARY KEY,launch uuid NOT NULL,tx xid8 NOT NULL, native_table name NOT NULL,
 operation text NOT NULL,native_key uuid NOT NULL,prior_hash text,row_hash text NOT NULL,
 observed_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
-- The immutable native ledger is committed in trigger order. Only the
-- SECURITY DEFINER trigger advances its independent tip.
CREATE TABLE wti.tip(singleton boolean PRIMARY KEY CHECK(singleton),n bigint NOT NULL,digest text NOT NULL);
INSERT INTO wti.tip VALUES(true,0,'');
CREATE TABLE wti.baseline(native_table name NOT NULL,native_key uuid NOT NULL,row_hash text NOT NULL,PRIMARY KEY(native_table,native_key));
CREATE FUNCTION wti.fingerprint(d jsonb) RETURNS text LANGUAGE sql IMMUTABLE STRICT
 SET search_path=pg_catalog AS $$ SELECT encode(sha256(convert_to(d::text,'UTF8')),'hex') $$;
REVOKE ALL ON FUNCTION wti.fingerprint(jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION wti.fingerprint(jsonb) TO wti_verify;
CREATE TABLE wti.send(
 launch uuid PRIMARY KEY, invocation uuid UNIQUE NOT NULL, mother uuid NOT NULL, ordinal int NOT NULL,
 route text NOT NULL,input_hash text NOT NULL,input bytea NOT NULL, UNIQUE(mother,ordinal)
);
CREATE TABLE wti.received(
 launch uuid PRIMARY KEY,route text NOT NULL,input_hash text NOT NULL, output_hash text NOT NULL,
 status int NOT NULL, processed_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE wti.answer(launch uuid PRIMARY KEY REFERENCES wti.send,status int NOT NULL,body bytea NOT NULL,output_hash text NOT NULL);
CREATE TABLE wti.head(stream text PRIMARY KEY, n bigint NOT NULL DEFAULT 0 CHECK(n>=0));
CREATE TABLE wti.member(
 stream text NOT NULL REFERENCES wti.head, seq bigint NOT NULL, kind text NOT NULL, stage text NOT NULL,
 record uuid NOT NULL, content bytea NOT NULL, digest text NOT NULL, PRIMARY KEY(stream,seq),
 UNIQUE(kind,stage,record)
);
CREATE TABLE wti.checkpoint(singleton boolean PRIMARY KEY CHECK(singleton),proof jsonb NOT NULL);
CREATE TABLE wti.request(request uuid PRIMARY KEY, release uuid UNIQUE NOT NULL);
CREATE TABLE wti.access(id uuid PRIMARY KEY, request uuid, principal uuid, action text NOT NULL,
 decision text NOT NULL, at_time timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE wti.snapshot(barrier uuid PRIMARY KEY,token uuid UNIQUE NOT NULL, scope text NOT NULL,
 expires bigint NOT NULL,manifest text NOT NULL,prev text, data bytea NOT NULL);
CREATE TABLE wti.seal(barrier uuid PRIMARY KEY REFERENCES wti.snapshot, vector text NOT NULL,
 digest text UNIQUE NOT NULL, closure text NOT NULL,data bytea NOT NULL);
CREATE TABLE wti.hold(id uuid PRIMARY KEY,barrier uuid NOT NULL REFERENCES wti.seal,
 snapshot text NOT NULL,scope text NOT NULL, slice text NOT NULL,expires bigint NOT NULL);
CREATE TABLE wti.release(id uuid PRIMARY KEY REFERENCES wti.hold,outcome text NOT NULL);
CREATE TABLE wti.disclosure(barrier uuid NOT NULL REFERENCES wti.snapshot, range_hash text NOT NULL,PRIMARY KEY(barrier,range_hash));
GRANT SELECT ON wti.policy,wti.entry,wti.payload,wti.delta,wti.member,wti.head,wti.outcome,wti.consumption,
 wti.received,wti.send,wti.answer TO wti_append,wti_verify;
GRANT SELECT ON wti.tip,wti.baseline TO wti_verify;
GRANT INSERT,SELECT ON wti.inspection TO wti_verify;
GRANT INSERT ON wti.entry,wti.payload,wti.outcome,wti.member,wti.answer,wti.send,wti.access TO wti_append;
GRANT UPDATE(n) ON wti.head TO wti_append;
GRANT UPDATE(closed,fenced) ON wti.policy TO wti_append;
GRANT INSERT ON wti.received TO wti_peer;
GRANT INSERT ON wti.checkpoint TO wti_custodian;
GRANT SELECT ON wti.policy,wti.checkpoint,wti.seal TO wti_verify;
GRANT SELECT ON wti.policy,wti.snapshot,wti.seal,wti.hold,wti.release,wti.disclosure TO wti_reader;
GRANT INSERT ON wti.request,wti.snapshot,wti.seal,wti.hold,wti.release,wti.disclosure,wti.access TO wti_reader;
GRANT UPDATE(stopped,revoked_at) ON wti.policy TO wti_custodian;
GRANT SELECT ON wti.policy,wti.hold,wti.release,wti.checkpoint TO wti_custodian;

-- Restricted failures do not retain input. All readers and writers stop
-- without granting the capture role an update permission on the policy.
CREATE FUNCTION wti.quarantine() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
 SET search_path=pg_catalog,wti AS $$
BEGIN
 UPDATE wti.policy SET stopped=true;
 RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION wti.quarantine() FROM PUBLIC;
CREATE TRIGGER seal_incident AFTER INSERT ON wti.access FOR EACH ROW
 WHEN (NEW.decision IN ('CONFLICT_QUARANTINE','UNCLASSIFIED','UNRESOLVED'))
 EXECUTE FUNCTION wti.quarantine();

-- One outstanding slot under the domain-wide admission lock. Independent
-- credentials and a protected database make the session GUC irrelevant.
CREATE FUNCTION wti.capture() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
 SET search_path=pg_catalog,wti AS $$
DECLARE
 d jsonb := to_jsonb(NEW); k uuid; l uuid; p wti.policy; a uuid; next_n bigint; old_hash text; new_hash text;
BEGIN
 IF TG_NARGS=0 THEN RAISE EXCEPTION 'unregistered writer'; END IF;
 SELECT * INTO STRICT p FROM wti.policy FOR UPDATE;
 IF p.closed OR p.stopped OR p.revoked_at IS NOT NULL OR p.valid_from>extract(epoch from clock_timestamp())*1000 OR p.valid_until <= extract(epoch from clock_timestamp())*1000
 THEN RAISE EXCEPTION 'outside protected epoch'; END IF;
 k := (d->>TG_ARGV[0])::uuid;
 IF session_user='wti_business' THEN
   SELECT e.launch,e.actor INTO STRICT l,a FROM wti.entry e JOIN wti.payload USING(launch)
    WHERE NOT EXISTS(SELECT FROM wti.outcome o WHERE o.launch=e.launch);
   IF TG_TABLE_NAME NOT IN ('workflow_command_attempt_audits','workflow_security_audits') THEN
     INSERT INTO wti.consumption VALUES(l,pg_current_xact_id()) ON CONFLICT DO NOTHING;
     IF NOT EXISTS(SELECT FROM wti.consumption WHERE launch=l AND tx=pg_current_xact_id())
     THEN RAISE EXCEPTION 'already consumed'; END IF;
   END IF;
   IF TG_TABLE_NAME='workflow_m5_epochs' THEN
      IF TG_OP<>'UPDATE' OR k<>p.domain_id THEN RAISE EXCEPTION 'domain epoch'; END IF;
   ELSIF TG_TABLE_NAME='workflow_instances' AND TG_OP='INSERT' THEN
      IF p.instance IS NOT NULL OR (d->>'domain_id')::uuid<>p.domain_id
       OR (d->>'definition_version_id')::uuid<>p.version_id OR (d->>'created_by_principal_id')::uuid<>a
       THEN RAISE EXCEPTION 'unapproved root'; END IF;
      UPDATE wti.policy SET instance=k;
   ELSIF TG_TABLE_NAME='workflow_custody_credit' THEN
      -- 0053 fires inside the instance INSERT. Do not depend on the order
      -- of its deferred row events. Check both sides at the end of the tx.
      IF TG_OP<>'INSERT' OR d IS DISTINCT FROM jsonb_build_object(
          'workflow_instance_id',k,'remaining',2,'human_reset_at',null,
          'resumed_visit_id',null,'resumed_at',null)
      THEN RAISE EXCEPTION 'unregistered credit change'; END IF;
   ELSIF d ? 'workflow_instance_id' AND p.instance IS DISTINCT FROM (d->>'workflow_instance_id')::uuid
     THEN RAISE EXCEPTION 'wrong root';
   END IF;
   IF TG_TABLE_NAME='workflow_events' AND (d->>'actor_principal_id')::uuid<>a
     THEN RAISE EXCEPTION 'wrong actor'; END IF;
   IF TG_TABLE_NAME='workflow_outbox' AND d->>'outbox_kind' NOT IN ('FORUM_EVENT','EXECUTION_KICK')
     THEN RAISE EXCEPTION 'unregistered worker'; END IF;
 ELSIF session_user='wti_worker' AND TG_TABLE_NAME IN ('workflow_outbox','workflow_forum_bindings') AND TG_OP='UPDATE' THEN
   SELECT launch INTO STRICT l FROM wti.send WHERE mother=k ORDER BY ordinal DESC LIMIT 1;
   IF (d->>'delivered_at' IS NOT NULL OR d->>'binding_state'='BOUND') AND NOT EXISTS(
    SELECT FROM wti.answer a1 JOIN wti.received r USING(launch) WHERE a1.launch=l
    AND r.status=a1.status AND r.output_hash=a1.output_hash AND r.status BETWEEN 200 AND 299)
   THEN RAISE EXCEPTION 'missing disposition'; END IF;
 ELSE RAISE EXCEPTION 'unregistered actor'; END IF;
 old_hash := CASE WHEN TG_OP='UPDATE' THEN wti.fingerprint(to_jsonb(OLD)) END;
 new_hash := wti.fingerprint(d);
 UPDATE wti.tip SET n=n+1,digest=wti.fingerprint(jsonb_build_array(digest,n+1,l,pg_current_xact_id()::text,TG_TABLE_NAME,TG_OP,k,old_hash,new_hash))
 RETURNING n INTO STRICT next_n;
 INSERT INTO wti.delta(n,launch,tx,native_table,operation,native_key,prior_hash,row_hash)
 VALUES(next_n,l,pg_current_xact_id(),TG_TABLE_NAME,TG_OP,k,old_hash,new_hash);
 RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION wti.capture() FROM PUBLIC;

-- This trigger is enqueued by the deferred native captures, after the
-- original writes. A missing native trigger must not yield a partial birth.
CREATE FUNCTION wti.require_birth() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
 SET search_path=pg_catalog,wti AS $$
BEGIN
 IF NOT EXISTS(
   SELECT FROM wti.delta i
   JOIN wti.delta c USING(launch,tx,native_key)
   JOIN wti.consumption u USING(launch,tx)
   JOIN public.workflow_events e ON e.workflow_instance_id=i.native_key
   JOIN wti.delta ev ON ev.native_key=e.event_id AND ev.tx=i.tx AND ev.launch=i.launch
   JOIN wti.policy p ON p.instance=i.native_key
   WHERE i.native_table='workflow_instances' AND c.native_table='workflow_custody_credit'
     AND ev.native_table='workflow_events' AND e.event_sequence=1 AND e.event_type='INSTANCE_CREATED'
     AND i.operation='INSERT' AND c.operation='INSERT' AND ev.operation='INSERT'
     AND i.native_key=NEW.native_key AND i.launch=NEW.launch AND i.tx=NEW.tx)
 THEN RAISE EXCEPTION 'unpaired instance birth'; END IF;
 RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION wti.require_birth() FROM PUBLIC;
CREATE CONSTRAINT TRIGGER require_birth AFTER INSERT ON wti.delta
 DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
 WHEN (NEW.operation='INSERT' AND NEW.native_table IN ('workflow_instances','workflow_custody_credit'))
 EXECUTE FUNCTION wti.require_birth();
DO $$ DECLARE t record; keyname text; BEGIN
 FOR t IN SELECT tablename FROM pg_tables WHERE schemaname='public' LOOP
   keyname=CASE t.tablename
    WHEN 'workflow_instances' THEN 'workflow_instance_id'
    WHEN 'workflow_custody_credit' THEN 'workflow_instance_id'
    WHEN 'workflow_m5_epochs' THEN 'domain_id'
    WHEN 'workflow_context_revisions' THEN 'context_revision_id'
    WHEN 'workflow_node_visits' THEN 'node_visit_id'
    WHEN 'workflow_events' THEN 'event_id'
    WHEN 'workflow_submissions' THEN 'submission_id'
    WHEN 'workflow_command_receipts' THEN 'command_id'
    WHEN 'workflow_command_attempt_audits' THEN 'audit_id'
    WHEN 'workflow_security_audits' THEN 'audit_id'
    WHEN 'workflow_activations' THEN 'activation_id'
    WHEN 'workflow_activation_closures' THEN 'activation_id'
    WHEN 'workflow_forum_bindings' THEN 'workflow_instance_id'
    WHEN 'workflow_outbox' THEN 'outbox_id' END;
   IF keyname IS NOT NULL THEN
     EXECUTE format('INSERT INTO wti.baseline SELECT %L,%I,wti.fingerprint(to_jsonb(t)) FROM public.%I t', t.tablename,keyname,t.tablename);
     EXECUTE format('CREATE CONSTRAINT TRIGGER wti_capture AFTER INSERT OR UPDATE ON public.%I DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION wti.capture(%L)',t.tablename,keyname);
     EXECUTE format('GRANT INSERT ON public.%I TO wti_business',t.tablename);
   ELSE
     EXECUTE format('CREATE TRIGGER wti_fence AFTER INSERT OR UPDATE ON public.%I FOR EACH ROW EXECUTE FUNCTION wti.capture()',t.tablename);
   END IF;
   -- PostgreSQL requires UPDATE privilege even for SELECT ... FOR SHARE.
   IF t.tablename<>'workflow_custody_credit' THEN
     EXECUTE format('GRANT UPDATE ON public.%I TO wti_business',t.tablename);
   END IF;
 END LOOP;
END $$;
GRANT UPDATE ON workflow_outbox,workflow_forum_bindings TO wti_worker;
GRANT INSERT ON wti.snapshot TO wti_verify;
GRANT SELECT ON wti.snapshot TO wti_verify;
ALTER TABLE wti.seal ADD COLUMN prior text UNIQUE REFERENCES wti.seal(digest);
ALTER TABLE wti.seal ADD CONSTRAINT previous_not_self CHECK (prior IS DISTINCT FROM digest);
CREATE UNIQUE INDEX wti_no_fork ON wti.seal((coalesce(prior,'')));
CREATE TABLE wti.pages_seen(barrier uuid REFERENCES wti.snapshot,cursor uuid,PRIMARY KEY(barrier,cursor));
GRANT SELECT,INSERT ON wti.pages_seen TO wti_reader;
CREATE TABLE wti.binding(barrier uuid PRIMARY KEY REFERENCES wti.seal,snapshot text NOT NULL,manifest text NOT NULL);
GRANT SELECT,INSERT ON wti.binding TO wti_reader;

-- The pending hold can be addressed only by its own acknowledgement or
-- the act of delivering that hold. Every other request sees the stop.
CREATE FUNCTION wti.authorized(at_ms bigint, settling uuid)
 RETURNS SETOF wti.policy LANGUAGE sql STABLE SECURITY INVOKER
 SET search_path=pg_catalog,wti AS $$
 SELECT p.* FROM wti.policy p
 WHERE current_user='wti_reader' AND NOT p.stopped AND p.revoked_at IS NULL
    AND p.policy_version=1 AND p.field_classes=ARRAY['CONTROLLED']
    AND p.permissions=ARRAY['projection','raw'] AND p.valid_from<=at_ms AND p.valid_until>at_ms
    AND p.verifier='wti_verify' AND p.verifier_permissions=ARRAY['verify'] AND p.rule_version=1
    AND NOT EXISTS(SELECT FROM wti.hold h LEFT JOIN wti.release r USING(id)
      WHERE (r.id IS NULL OR r.outcome='UNKNOWN') AND h.id IS DISTINCT FROM settling)
$$;
REVOKE ALL ON FUNCTION wti.authorized(bigint,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION wti.authorized(bigint,uuid) TO wti_reader;
