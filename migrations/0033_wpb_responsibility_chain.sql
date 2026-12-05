-- WPB-B2（阶段 1.3）：失败责任链持久面（增量、幂等、非破坏）。
--
-- 跨线编号说明：本候选线（release/prod-59daec04 + C-Wake 1296f20）的 0029 为
-- governance_child_return；zeros 分支上的 0029_failed_isolated_responsibility_budget
-- 属另一编号线、不在本线。故责任表在本线以新号 0033 建立，列集 = 零资产线 0029
-- 责任表语义 ∪ 阶段 0B 契约（wpb-cross-stack-data-contract-v1.json）新增列。
--
-- 回滚边界：DROP TABLE workflow_responsibility_claim_audit; DROP TABLE
-- workflow_responsibility_records;（含索引随表删除）——纯粹新增，不触碰任何历史
-- 迁移与既有读写路径；正向无数据回填。

CREATE TABLE IF NOT EXISTS workflow_responsibility_records (
  responsibility_id   UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  workflow_instance_id UUID NOT NULL,
  node_visit_id       UUID,
  dispatch_intent_id  UUID,
  attempt_id          TEXT,
  generation          INTEGER,
  recovery_owner_role TEXT NOT NULL,
  wait_reason         TEXT NOT NULL,
  -- 契约 effect_evidence 四值（单一真源；CHECK 即 DB 级校验器）
  effect_evidence     TEXT NOT NULL CHECK (effect_evidence IN
    ('trusted_not_executed','effect_observed','effect_unknown','missing_precondition_or_auth')),
  wake_event_id       UUID,
  wake_condition      TEXT,
  original_op_key     TEXT NOT NULL,
  lease_expires_at    TIMESTAMPTZ,
  claim_epoch         BIGINT NOT NULL DEFAULT 0 CHECK (claim_epoch >= 0),
  claimed_by          TEXT,
  next_eligible_at    TIMESTAMPTZ,
  status              TEXT NOT NULL DEFAULT 'open'
    CHECK (status IN ('open','transferred','resolved')),
  created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
  -- 契约：missing_precondition_or_auth 必须携带等待条件（真实外部等待）
  CONSTRAINT chk_wpb_resp_wake_condition CHECK
    (effect_evidence <> 'missing_precondition_or_auth' OR wake_condition IS NOT NULL),
  -- 契约：effect_unknown 必须携带对账责任标记（wait_reason 非空即最简可机检形式）
  CONSTRAINT chk_wpb_resp_unknown_reconcile CHECK
    (effect_evidence <> 'effect_unknown' OR char_length(wait_reason) >= 1)
);

CREATE INDEX IF NOT EXISTS idx_wpb_resp_open_lease
  ON workflow_responsibility_records (status, lease_expires_at)
  WHERE status = 'open';
CREATE INDEX IF NOT EXISTS idx_wpb_resp_discover
  ON workflow_responsibility_records (status, effect_evidence, created_at);

-- 认领/回执审计（契约 late_ack_rejected 审计事件的持久载体；只增不改）
CREATE TABLE IF NOT EXISTS workflow_responsibility_claim_audit (
  audit_id         BIGSERIAL PRIMARY KEY,
  responsibility_id UUID NOT NULL,
  event            TEXT NOT NULL CHECK (event IN
    ('claim','takeover_timeout','ack','late_ack_rejected','eligibility_rewind','ac_closed')),
  actor            TEXT,
  ack_epoch        BIGINT,
  current_epoch    BIGINT,
  detail           TEXT,
  at               TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_wpb_resp_audit
  ON workflow_responsibility_claim_audit (responsibility_id, at);
