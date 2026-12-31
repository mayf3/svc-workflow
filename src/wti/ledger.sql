-- Independent denominator for the supported synthetic writers. Do not infer
-- table coverage from wti.delta or the event index. Only the tip leaves SQL.
WITH RECURSIVE
actual(tbl,k,h) AS (
 SELECT 'workflow_instances'::name,workflow_instance_id,wti.fingerprint(to_jsonb(i)) FROM workflow_instances i
 UNION ALL SELECT 'workflow_custody_credit',workflow_instance_id,wti.fingerprint(to_jsonb(t)) FROM workflow_custody_credit t
 UNION ALL SELECT 'workflow_m5_epochs',domain_id,wti.fingerprint(to_jsonb(t)) FROM workflow_m5_epochs t
 UNION ALL SELECT 'workflow_context_revisions',context_revision_id,wti.fingerprint(to_jsonb(t)) FROM workflow_context_revisions t
 UNION ALL SELECT 'workflow_node_visits',node_visit_id,wti.fingerprint(to_jsonb(t)) FROM workflow_node_visits t
 UNION ALL SELECT 'workflow_events',event_id,wti.fingerprint(to_jsonb(t)) FROM workflow_events t
 UNION ALL SELECT 'workflow_submissions',submission_id,wti.fingerprint(to_jsonb(t)) FROM workflow_submissions t
 UNION ALL SELECT 'workflow_command_receipts',command_id,wti.fingerprint(to_jsonb(t)) FROM workflow_command_receipts t
 UNION ALL SELECT 'workflow_command_attempt_audits',audit_id,wti.fingerprint(to_jsonb(t)) FROM workflow_command_attempt_audits t
 UNION ALL SELECT 'workflow_security_audits',audit_id,wti.fingerprint(to_jsonb(t)) FROM workflow_security_audits t
 UNION ALL SELECT 'workflow_activations',activation_id,wti.fingerprint(to_jsonb(t)) FROM workflow_activations t
 UNION ALL SELECT 'workflow_activation_closures',activation_id,wti.fingerprint(to_jsonb(t)) FROM workflow_activation_closures t
 UNION ALL SELECT 'workflow_forum_bindings',workflow_instance_id,wti.fingerprint(to_jsonb(t)) FROM workflow_forum_bindings t
 UNION ALL SELECT 'workflow_outbox',outbox_id,wti.fingerprint(to_jsonb(t)) FROM workflow_outbox t
),
-- Recompute the three independent multisets, including orphan credit rows,
-- by launch, root and native transaction. No reliance on trigger order.
births AS (
 SELECT d.native_table, d.launch, d.tx, coalesce(e.workflow_instance_id,d.native_key) AS root
 FROM wti.delta d LEFT JOIN workflow_events e
   ON d.native_table='workflow_events' AND e.event_id=d.native_key
 WHERE (d.native_table='workflow_instances' AND d.operation='INSERT')
    OR d.native_table='workflow_custody_credit'
    OR (d.native_table='workflow_events' AND e.event_type='INSTANCE_CREATED')
),
history AS (
 SELECT 0::bigint n,native_table,native_key,'BASE' operation,NULL::text prior_hash,row_hash FROM wti.baseline
 UNION ALL SELECT n,native_table,native_key,operation,prior_hash,row_hash FROM wti.delta
),
steps AS (
 SELECT *,lag(row_hash) OVER (PARTITION BY native_table,native_key ORDER BY n) before_hash,
  lead(n) OVER (PARTITION BY native_table,native_key ORDER BY n) next_n FROM history
),
tip(n,digest) AS (
 VALUES(0::bigint,''::text)
 UNION ALL
 SELECT d.n,wti.fingerprint(jsonb_build_array(t.digest,d.n,d.launch,d.tx::text,d.native_table,d.operation,d.native_key,d.prior_hash,d.row_hash))
 FROM tip t JOIN wti.delta d ON d.n=t.n+1
)
SELECT t.digest FROM wti.tip t JOIN tip USING(n,digest)
 WHERE t.n=(SELECT count(*) FROM wti.delta)
 AND NOT EXISTS(SELECT FROM wti.baseline WHERE native_table IN ('workflow_instances','workflow_custody_credit'))
 AND NOT EXISTS(SELECT FROM births GROUP BY root,launch,tx HAVING
   count(*) FILTER(WHERE native_table='workflow_instances')<>1
   OR count(*) FILTER(WHERE native_table='workflow_custody_credit')<>1
   OR count(*) FILTER(WHERE native_table='workflow_events')<>1)
 AND NOT EXISTS(SELECT FROM steps WHERE prior_hash IS DISTINCT FROM before_hash
    OR (n>0 AND operation<>CASE WHEN before_hash IS NULL THEN 'INSERT' ELSE 'UPDATE' END))
 AND NOT EXISTS(SELECT FROM actual a FULL JOIN (SELECT * FROM steps WHERE next_n IS NULL) s
    ON s.native_table=a.tbl AND s.native_key=a.k WHERE a.h IS DISTINCT FROM s.row_hash)
 AND NOT EXISTS(
   SELECT FROM wti.delta d LEFT JOIN wti.entry e USING(launch)
   LEFT JOIN wti.consumption c ON c.launch=e.launch AND c.tx=d.tx
   LEFT JOIN wti.send s ON s.launch=d.launch
   WHERE (s.launch IS NULL)=(e.launch IS NULL)
      OR (s.launch IS NOT NULL AND (s.mother<>d.native_key OR d.operation<>'UPDATE'
         OR d.native_table NOT IN ('workflow_outbox','workflow_forum_bindings')))
      OR (e.launch IS NOT NULL AND c.launch IS NULL
         AND d.native_table NOT IN ('workflow_command_attempt_audits','workflow_security_audits')))
 AND NOT EXISTS(SELECT FROM wti.consumption c WHERE NOT EXISTS(
    SELECT FROM wti.delta d WHERE d.launch=c.launch AND d.tx=c.tx))
 AND NOT EXISTS(SELECT FROM workflow_command_attempt_audits a
    JOIN wti.delta d ON d.native_table='workflow_command_attempt_audits' AND d.native_key=a.audit_id
    JOIN wti.entry e USING(launch)
    JOIN workflow_command_receipts r ON r.command_id=a.command_id
    WHERE a.principal_id<>e.actor OR a.principal_id<>r.principal_id OR a.idempotency_key<>r.idempotency_key)
 AND NOT EXISTS(SELECT FROM workflow_security_audits a
    JOIN wti.delta d ON d.native_table='workflow_security_audits' AND d.native_key=a.audit_id
    JOIN wti.entry e USING(launch) WHERE a.principal_id<>e.actor)
 AND NOT EXISTS(SELECT FROM workflow_context_revisions c WHERE NOT EXISTS(
    SELECT FROM workflow_events e WHERE e.context_revision_id=c.context_revision_id AND e.workflow_instance_id=c.workflow_instance_id))
 AND NOT EXISTS(SELECT FROM workflow_outbox o WHERE delivered_at IS NOT NULL AND NOT EXISTS(
    SELECT FROM wti.send s JOIN wti.delta d USING(launch)
    WHERE s.mother=o.outbox_id AND d.native_key=o.outbox_id AND d.native_table='workflow_outbox'
      AND d.operation='UPDATE' AND d.row_hash=wti.fingerprint(to_jsonb(o))))
 AND NOT EXISTS(SELECT FROM workflow_forum_bindings f WHERE binding_state='BOUND' AND NOT EXISTS(
    SELECT FROM wti.send s JOIN wti.delta d USING(launch)
    WHERE s.mother=f.workflow_instance_id AND d.native_key=f.workflow_instance_id AND d.native_table='workflow_forum_bindings'
      AND d.operation='UPDATE' AND d.row_hash=wti.fingerprint(to_jsonb(f))))
