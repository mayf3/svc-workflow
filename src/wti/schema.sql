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
GRANT SELECT ON workflow_events,workflow_instances,workflow_forum_bindings,workflow_outbox,
 workflow_definition_versions,workflow_node_definitions,workflow_transition_definitions,
 workflow_command_receipts,workflow_activations,workflow_activation_closures,
 workflow_node_visits,workflow_submissions,workflow_context_revisions TO wti_append;

CREATE TABLE wti.policy(
 singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
 domain_id uuid NOT NULL REFERENCES public.domains,version_id uuid NOT NULL REFERENCES public.workflow_definition_versions,
 actor uuid NOT NULL REFERENCES public.principals,scope_digest text NOT NULL,
 instance uuid UNIQUE REFERENCES public.workflow_instances,
 catalog jsonb NOT NULL,valid_until bigint NOT NULL,stopped boolean NOT NULL DEFAULT false,
 closed boolean NOT NULL DEFAULT false,fenced boolean NOT NULL DEFAULT false
);
CREATE TABLE wti.entry(
 launch uuid PRIMARY KEY, invocation uuid UNIQUE NOT NULL, actor uuid NOT NULL,
 route text NOT NULL, handoff_hash text UNIQUE NOT NULL, encrypted bytea NOT NULL,
 ordinal bigint NOT NULL UNIQUE, received_at timestamptz DEFAULT clock_timestamp() NOT NULL
);
CREATE TABLE wti.outcome(launch uuid PRIMARY KEY REFERENCES wti.entry, code int NOT NULL,
 decision text NOT NULL,response_hash text NOT NULL, resolved_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE wti.consumption(launch uuid PRIMARY KEY REFERENCES wti.entry,tx xid8 NOT NULL UNIQUE);
-- Hash the precise native version inside the committing transaction. Audit
-- contents and idempotency keys are never exported into source documents.
CREATE TABLE wti.delta(
 n bigint PRIMARY KEY,launch uuid NOT NULL,tx xid8 NOT NULL, native_table name NOT NULL,
 operation text NOT NULL,native_key uuid NOT NULL,row_hash text NOT NULL,
 observed_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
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
GRANT SELECT ON wti.policy,wti.entry,wti.delta,wti.member,wti.head,wti.outcome,wti.consumption,
 wti.received,wti.send,wti.answer TO wti_append,wti_verify;
GRANT INSERT ON wti.entry,wti.outcome,wti.member,wti.answer,wti.send,wti.access TO wti_append;
GRANT UPDATE(n) ON wti.head TO wti_append;
GRANT UPDATE(closed,fenced) ON wti.policy TO wti_append;
GRANT INSERT ON wti.received TO wti_peer;
GRANT INSERT ON wti.checkpoint TO wti_custodian;
GRANT SELECT ON wti.policy,wti.checkpoint,wti.seal TO wti_verify;
GRANT SELECT ON wti.policy,wti.snapshot,wti.seal,wti.hold,wti.release,wti.disclosure TO wti_reader;
GRANT INSERT ON wti.request,wti.snapshot,wti.seal,wti.hold,wti.release,wti.disclosure,wti.access TO wti_reader;
GRANT UPDATE(stopped) ON wti.policy TO wti_custodian;
GRANT SELECT ON wti.policy,wti.hold,wti.release,wti.checkpoint TO wti_custodian;

-- One outstanding slot under the domain-wide admission lock. Independent
-- credentials and a protected database make the session GUC irrelevant.
CREATE FUNCTION wti.capture() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
 SET search_path=pg_catalog,wti AS $$
DECLARE
 d jsonb := to_jsonb(NEW); k uuid; l uuid; p wti.policy; a uuid;
BEGIN
 IF TG_NARGS=0 THEN RAISE EXCEPTION 'unregistered writer'; END IF;
 SELECT * INTO STRICT p FROM wti.policy FOR UPDATE;
 IF p.closed OR p.stopped OR p.valid_until <= extract(epoch from clock_timestamp())*1000
 THEN RAISE EXCEPTION 'outside protected epoch'; END IF;
 k := (d->>TG_ARGV[0])::uuid;
 IF session_user='wti_business' THEN
   SELECT e.launch,e.actor INTO STRICT l,a FROM wti.entry e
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
 INSERT INTO wti.delta(n,launch,tx,native_table,operation,native_key,row_hash)
 SELECT coalesce(max(n),0)+1,l,pg_current_xact_id(),TG_TABLE_NAME,TG_OP,k,
   encode(sha256(convert_to(d::text,'UTF8')),'hex') FROM wti.delta;
 RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION wti.capture() FROM PUBLIC;
DO $$ DECLARE t record; keyname text; BEGIN
 FOR t IN SELECT tablename FROM pg_tables WHERE schemaname='public' LOOP
   keyname=CASE t.tablename
    WHEN 'workflow_instances' THEN 'workflow_instance_id'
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
     EXECUTE format('CREATE TRIGGER wti_capture AFTER INSERT OR UPDATE ON public.%I FOR EACH ROW EXECUTE FUNCTION wti.capture(%L)',t.tablename,keyname);
     EXECUTE format('GRANT INSERT ON public.%I TO wti_business',t.tablename);
   ELSE
     EXECUTE format('CREATE TRIGGER wti_fence AFTER INSERT OR UPDATE ON public.%I FOR EACH ROW EXECUTE FUNCTION wti.capture()',t.tablename);
   END IF;
   -- PostgreSQL requires UPDATE privilege even for SELECT ... FOR SHARE.
   EXECUTE format('GRANT UPDATE ON public.%I TO wti_business',t.tablename);
 END LOOP;
END $$;
GRANT UPDATE ON workflow_outbox,workflow_forum_bindings TO wti_worker;
GRANT INSERT ON wti.snapshot TO wti_verify;
GRANT SELECT ON wti.snapshot TO wti_verify;
ALTER TABLE wti.seal ADD COLUMN prior text UNIQUE;
CREATE UNIQUE INDEX wti_no_fork ON wti.seal((coalesce(prior,'')));
CREATE TABLE wti.pages_seen(barrier uuid REFERENCES wti.snapshot,cursor uuid,PRIMARY KEY(barrier,cursor));
GRANT SELECT,INSERT ON wti.pages_seen TO wti_reader;
CREATE TABLE wti.binding(barrier uuid PRIMARY KEY REFERENCES wti.seal,snapshot text NOT NULL,manifest text NOT NULL);
GRANT SELECT,INSERT ON wti.binding TO wti_reader;
