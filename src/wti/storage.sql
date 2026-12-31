-- An explicit partition, independent of both the installation CASE and the
-- ledger UNION. Reject any unclassified or missing relation and role drift.
WITH expected AS (
 SELECT key AS tbl,value AS keyname FROM jsonb_each_text($1::jsonb)
 UNION ALL SELECT unnest($2::text[]), NULL::text
), actual AS (
 SELECT oid,relname::text AS tbl FROM pg_class
 WHERE relnamespace='public'::regnamespace AND relkind IN ('r','p')
), guards AS (
 SELECT tgrelid,tgname,tgtype,tgfoid,tgargs,tgenabled,tgdeferrable,tginitdeferred,tgqual
 FROM pg_trigger WHERE NOT tgisinternal AND tgname IN ('wti_capture','wti_fence')
), writers(actor) AS (
 VALUES ('wti_business'::name), ('wti_worker'), ('wti_append'), ('wti_verify'),
        ('wti_reader'), ('wti_peer'), ('wti_custodian')
), installed AS (
 SELECT c.relnamespace::regnamespace::text AS ns, c.relname, t.tgname, t.tgenabled,
        pg_get_triggerdef(t.oid) AS trigger_def, pg_get_functiondef(t.tgfoid) AS proc_def
 FROM pg_trigger t JOIN pg_class c ON c.oid=t.tgrelid
 WHERE NOT t.tgisinternal AND c.relnamespace IN ('public'::regnamespace,'wti'::regnamespace)
)
SELECT (SELECT jsonb_agg(to_jsonb(i) ORDER BY ns,relname,tgname) FROM installed i)
WHERE NOT EXISTS (SELECT FROM expected GROUP BY tbl HAVING count(*)<>1)
 AND NOT EXISTS (
   SELECT FROM actual a FULL JOIN expected e USING(tbl)
   LEFT JOIN guards g ON g.tgrelid=a.oid
   WHERE a.oid IS NULL OR e.tbl IS NULL OR g.tgrelid IS NULL
     OR g.tgfoid<>'wti.capture()'::regprocedure OR g.tgenabled<>'O'
     OR g.tgtype<>21 OR g.tgqual IS NOT NULL
     OR g.tgdeferrable<>(e.keyname IS NOT NULL) OR g.tginitdeferred<>(e.keyname IS NOT NULL)
     OR g.tgname<>CASE WHEN e.keyname IS NULL THEN 'wti_fence' ELSE 'wti_capture' END
     OR g.tgargs<>CASE WHEN e.keyname IS NULL THEN ''::bytea
                        ELSE convert_to(e.keyname,'UTF8') || decode('00','hex') END)
 AND NOT EXISTS (
   SELECT FROM actual a JOIN expected e USING(tbl) CROSS JOIN writers w
   WHERE has_any_column_privilege(actor,a.oid,'INSERT')<>(actor='wti_business' AND e.keyname IS NOT NULL)
      OR has_any_column_privilege(actor,a.oid,'UPDATE')<>
           ((actor='wti_business' AND a.tbl<>'workflow_custody_credit')
             OR (actor='wti_worker' AND a.tbl IN ('workflow_forum_bindings','workflow_outbox')))
      OR has_table_privilege(actor,a.oid,'DELETE,TRUNCATE,TRIGGER')
      OR has_schema_privilege(actor,'public','CREATE'))
 AND NOT EXISTS (SELECT FROM installed WHERE tgenabled<>'O')
 AND EXISTS (SELECT FROM pg_trigger WHERE tgname='custody_on_birth'
     AND tgrelid='public.workflow_instances'::regclass AND tgtype=5 AND tgqual IS NULL
     AND tgfoid='public.wf_custody_credit_on_birth()'::regprocedure AND NOT tgdeferrable)
 AND EXISTS (SELECT FROM pg_trigger WHERE tgname='require_birth'
     AND tgrelid='wti.delta'::regclass AND tgtype=5 AND tgdeferrable AND tginitdeferred
     AND tgfoid='wti.require_birth()'::regprocedure)
