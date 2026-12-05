-- WPB-B3（阶段 1.4）：owner reconcile 公平调度与错误分类退避（增量、幂等、非破坏）。
--
-- 目的：修复 owner_obligation/reconcile.rs 四处 ORDER BY … LIMIT 64 严格序枚举的
-- 第 65+ 项饥饿（Lean N3 / I4）。复用既有 next_eligible_at 语义模式，仅新增可空/
-- 带默认的队列元数据列 + 一个全局扫描游标表（跨调用环转，见 reconcile.rs）。
-- 不改任何历史对象语义；回滚 = 还原 owner_fact_immutable 原文（0031）后
-- DROP 三列与游标表。

ALTER TABLE workflow_owner_obligation_intents
  ADD COLUMN IF NOT EXISTS reconcile_next_eligible_at TIMESTAMPTZ,
  ADD COLUMN IF NOT EXISTS reconcile_error_class TEXT,
  ADD COLUMN IF NOT EXISTS reconcile_attempt_count INTEGER NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS idx_owner_intent_reconcile_queue
  ON workflow_owner_obligation_intents (reconcile_next_eligible_at NULLS FIRST, intent_id)
  WHERE state IN ('PENDING', 'MATERIALIZED');

CREATE INDEX IF NOT EXISTS idx_owner_intent_retired_queue
  ON workflow_owner_obligation_intents (reconcile_next_eligible_at NULLS FIRST, intent_id)
  WHERE state = 'RETIRED';

-- 跨调用环转游标（每个扫描入口一行；页满存尾位、页短复位 NULL 从头再环）。
CREATE TABLE IF NOT EXISTS workflow_reconcile_scan_cursors (
  scan_name      TEXT PRIMARY KEY,
  after_created  TIMESTAMPTZ,
  after_intent   UUID,
  updated_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- 不可变触发器改造（仅队列元数据豁免；业务/身份/状态规则与 0031 逐字相同）：
--   规则1 stopped-restart 豁免 reconcile_* 三列（RETIRED 行的失败计数/退避可写）；
--   规则2 allowlist 追加三列。
CREATE OR REPLACE FUNCTION owner_fact_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$ BEGIN
 IF TG_OP='DELETE' OR TG_TABLE_NAME IN ('workflow_owner_policy_approvals','workflow_owner_managed_instances','workflow_owner_dependency_origins')
 OR (TG_TABLE_NAME='workflow_operation_effects' AND (to_jsonb(OLD)->>'state') IN ('SUCCEEDED','REJECTED_ZERO_FACTS')) THEN
 RAISE EXCEPTION 'owner obligation fact is immutable' USING ERRCODE='23514'; END IF;
 IF TG_TABLE_NAME='workflow_operation_effects' AND
 (to_jsonb(NEW)-ARRAY['state','command_id','result','result_digest','failure','last_outcome_code']) IS DISTINCT FROM
 (to_jsonb(OLD)-ARRAY['state','command_id','result','result_digest','failure','last_outcome_code']) THEN
 RAISE EXCEPTION 'semantic effect identity and input immutable' USING ERRCODE='23514'; END IF;
 IF TG_TABLE_NAME='workflow_owner_obligation_intents' AND (to_jsonb(OLD)->>'state') IN ('STOPPED','RETIRED','COMPLETED') AND (to_jsonb(NEW)-ARRAY['reconcile_next_eligible_at','reconcile_error_class','reconcile_attempt_count']) IS DISTINCT FROM (to_jsonb(OLD)-ARRAY['reconcile_next_eligible_at','reconcile_error_class','reconcile_attempt_count']) THEN
 RAISE EXCEPTION 'stopped obligation cannot restart' USING ERRCODE='23514'; END IF;
 IF TG_TABLE_NAME='workflow_owner_obligation_intents' THEN
 IF (to_jsonb(NEW)-ARRAY['state','outcome','last_command_id','owner_replacement_command_id','node_visit_id','last_attempt_id','origin_event_id','stop_code','updated_at','binding_id','managed_instance_id','reconcile_next_eligible_at','reconcile_error_class','reconcile_attempt_count']) IS DISTINCT FROM (to_jsonb(OLD)-ARRAY['state','outcome','last_command_id','owner_replacement_command_id','node_visit_id','last_attempt_id','origin_event_id','stop_code','updated_at','binding_id','managed_instance_id','reconcile_next_eligible_at','reconcile_error_class','reconcile_attempt_count'])
 OR ((to_jsonb(OLD)->>'binding_id') IS NOT NULL AND (to_jsonb(NEW)->>'binding_id') IS DISTINCT FROM (to_jsonb(OLD)->>'binding_id'))
 OR ((to_jsonb(OLD)->>'managed_instance_id') IS NOT NULL AND (to_jsonb(NEW)->>'managed_instance_id') IS DISTINCT FROM (to_jsonb(OLD)->>'managed_instance_id'))
 OR ((to_jsonb(OLD)->>'state') IN ('MATERIALIZED','BLOCKED_KNOWN','UNKNOWN') AND (to_jsonb(NEW)->>'state')='PENDING') THEN
 RAISE EXCEPTION 'responsibility identity cannot be reset' USING ERRCODE='23514'; END IF; END IF;
 RETURN NEW; END $$;
