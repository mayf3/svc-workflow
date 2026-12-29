-- Authorized offline Svc copy only. Pipe to observe.py without logging the stream.
\set ON_ERROR_STOP on
\if :{?days}
\else
  \set days 14
\endif
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SET LOCAL search_path = pg_catalog, public;
SET LOCAL statement_timeout = '30s';
SET LOCAL lock_timeout = '1s';

-- Use the copy's recorded cutoff even when replaying it at a later date.
WITH bounds AS (
    SELECT :'cut'::timestamptz - :'days'::int * interval '24 hours' AS lo,
           :'cut'::timestamptz AS hi,
           string_to_array(:'domains', ',')::uuid[] AS scope
), business AS (
    SELECT i.workflow_instance_id AS root, i.current_node_visit_id AS current_visit,
           i.cancelled_at, i.archived_at, d.domain_id, d.definition_key,
           d.workflow_definition_id AS def, v.definition_version_id AS ver, v.version_number AS version
    FROM public.workflow_instances i
    JOIN public.workflow_definition_versions v USING (definition_version_id)
    JOIN public.workflow_definitions d USING (workflow_definition_id, domain_id)
    CROSS JOIN bounds
    WHERE i.execution_class = 'BUSINESS' AND i.domain_id = ANY(scope) AND i.created_at < hi
), activity AS (
    SELECT b.def, b.root, count(*) AS events
    FROM business b JOIN public.workflow_events e ON e.workflow_instance_id = b.root
    CROSS JOIN bounds WHERE e.created_at >= lo AND e.created_at < hi
    GROUP BY b.def, b.root
), ranking AS (
    SELECT def, count(*) AS active, sum(events) AS events
    FROM activity GROUP BY def
), top_five AS (
    SELECT def, row_number() OVER (ORDER BY active DESC, events DESC,
           d.definition_key COLLATE "C", d.domain_id) AS rank
    FROM ranking JOIN public.workflow_definitions d ON d.workflow_definition_id = def
    ORDER BY rank LIMIT 5
), visits AS (
    SELECT t.rank, b.root, b.version, b.definition_key AS template, n.node_key AS node,
           v.node_visit_id AS visit, v.visit_number AS nth, v.created_at AS entered,
           v.node_visit_id = b.current_visit AS is_current, b.cancelled_at, b.archived_at,
           a.root IS NOT NULL AS recent
    FROM top_five t JOIN business b USING (def)
    JOIN public.workflow_node_visits v ON v.workflow_instance_id = b.root
    JOIN public.workflow_node_definitions n ON n.node_id = v.node_id AND n.definition_version_id = b.ver
    LEFT JOIN activity a ON a.root = b.root
    WHERE n.node_type = 'TASK'
), spans AS (
    SELECT v.*, entry.transition_effect AS effect, entry.created_at AS event_at,
           leaving.created_at AS departed,
           least(leaving.created_at, v.cancelled_at, v.archived_at, hi) AS ended
    FROM visits v CROSS JOIN bounds
    LEFT JOIN public.workflow_events entry ON entry.workflow_instance_id = v.root
      AND entry.target_node_visit_id = v.visit AND entry.source_node_visit_id IS DISTINCT FROM v.visit
    LEFT JOIN public.workflow_events leaving ON leaving.workflow_instance_id = v.root
      AND leaving.source_node_visit_id = v.visit AND leaving.target_node_visit_id IS DISTINCT FROM v.visit
      AND leaving.target_node_visit_id IS NOT NULL
), population AS (
    -- Events define the template cohort, even for a later archive with no TASK in the window.
    -- Count only proven prior departures as outside, so missing TASK histories still fail closed.
    SELECT t.rank, b.definition_key AS template, b.version, count(*) AS active,
           count(*) FILTER (WHERE history.last_end < lo) AS outside
    FROM top_five t JOIN business b USING (def) JOIN activity a USING (def, root)
    CROSS JOIN bounds
    LEFT JOIN (SELECT root, max(ended) AS last_end FROM spans WHERE recent GROUP BY root) history
      ON history.root = b.root
    GROUP BY t.rank, b.definition_key, b.version
), facts AS (
    SELECT s.ended > lo OR (s.recent AND s.ended = lo) AS in_projection,
           s.rank, s.template, s.version, s.node, s.root, s.visit, s.nth, s.effect, s.recent,
           s.is_current AND s.cancelled_at IS NULL AND s.archived_at IS NULL AS open,
           s.departed IS NOT NULL AS transitioned,
           s.is_current AND s.cancelled_at >= lo AND s.cancelled_at < hi AS cancelled,
           s.entered = s.event_at AND (s.departed IS NULL) = s.is_current
             AND s.entered < hi AND (s.departed IS NULL OR s.departed < hi)
             AND (s.cancelled_at IS NULL OR s.cancelled_at < hi)
             AND (s.archived_at IS NULL OR s.archived_at < hi) AS paired,
           (extract(epoch FROM s.entered)*1000000)::bigint AS start_us,
           (extract(epoch FROM s.ended)*1000000)::bigint AS end_us,
           a.activation_id AS intent, a.owner_principal_id AS owner,
           c.activation_id IS NULL AND (a.activation_kind = 'HUMAN_WORK_ITEM'
               OR coalesce((SELECT x.new_next_eligible_at FROM public.workflow_dispatch_eligibility_events x
                 WHERE x.activation_id = a.activation_id ORDER BY x.created_at DESC,
                 x.eligibility_event_id DESC LIMIT 1), a.initial_next_eligible_at) > hi) AS waiting,
           (SELECT jsonb_agg(jsonb_build_array(
                (extract(epoch FROM h.created_at)*1000000)::bigint,
                (extract(epoch FROM coalesce(h.resolved_at,h.voided_at))*1000000)::bigint, h.status))
            FROM public.workflow_assistance_cases h
            WHERE h.workflow_instance_id = s.root AND h.node_visit_id = s.visit) AS help
    FROM spans s CROSS JOIN bounds
    LEFT JOIN public.workflow_activations a ON a.workflow_instance_id = s.root AND a.node_visit_id = s.visit
    LEFT JOIN public.workflow_activation_closures c USING (activation_id)
)
SELECT jsonb_build_object(
    'days', :'days'::int, 'cut_us', (extract(epoch FROM hi)*1000000)::bigint,
    'active_templates', (SELECT count(*) FROM ranking),
    'active_instances', (SELECT count(*) FROM activity),
    'selected_instances', (SELECT count(*) FROM activity JOIN top_five USING (def)),
    'population', coalesce((SELECT jsonb_agg(to_jsonb(p) ORDER BY rank,version)
                            FROM population p), '[]'::jsonb),
    -- Do not infer the scope of an old visit from the WAL. Export its join keys
    -- and case intervals from the same authorized snapshot, never its task content.
    'history', coalesce((SELECT jsonb_agg(to_jsonb(h) ORDER BY rank,version,visit)
                           FROM (SELECT rank,version,node,root,visit,intent,owner,paired,help
                                   FROM facts WHERE NOT in_projection) h), '[]'::jsonb),
    'visits', coalesce((SELECT jsonb_agg(to_jsonb(f) - 'in_projection' ORDER BY rank,version,start_us,visit)
                         FROM facts f WHERE in_projection), '[]'::jsonb)
) FROM bounds;
ROLLBACK;
