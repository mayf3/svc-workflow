-- ZERO-OPS 2B-1 (night N3, branch feat/zero-ops-2b-overnight @1249ec42)
-- FAILED_ISOLATED persistent responsibility ledger + root budget atomic reservation.
-- 现有表语义不变；纯新增两表。

CREATE TABLE IF NOT EXISTS workflow_responsibility_records (
  responsibility_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  workflow_instance_id UUID NOT NULL,
  node_visit_id UUID,
  recovery_owner_role TEXT NOT NULL,
  wait_reason TEXT NOT NULL,
  wake_event_id UUID,
  original_op_key TEXT NOT NULL,
  lease_expires_at TIMESTAMPTZ,
  status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','transferred','resolved')),
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_responsibility_open_lease
  ON workflow_responsibility_records (status, lease_expires_at)
  WHERE status = 'open';

-- 根预算：单行/root_id；表级 CHECK 作纵深防御（WHERE 守卫是原子预留主通道）
CREATE TABLE IF NOT EXISTS workflow_root_budget (
  root_id TEXT PRIMARY KEY,
  capacity BIGINT NOT NULL CHECK (capacity >= 0),
  consumed BIGINT NOT NULL DEFAULT 0 CHECK (consumed >= 0),
  reserved BIGINT NOT NULL DEFAULT 0 CHECK (reserved >= 0),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  CHECK (consumed + reserved <= capacity)
);
