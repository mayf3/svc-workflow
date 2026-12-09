-- 0036: atomic uniqueness for active-instance external references.
-- Backs stop: two dispatchers racing the client-side "check-then-create"
-- could double-create an active governance order for the same logical key.
-- Partial unique index: only non-cancelled, non-archived instances count,
-- so historical rows never block reuse of a retired reference.
-- Rollback: DROP INDEX IF EXISTS uq_active_external_reference_per_domain;
CREATE UNIQUE INDEX IF NOT EXISTS uq_active_external_reference_per_domain
ON workflow_instances (domain_id, external_reference)
WHERE external_reference IS NOT NULL AND cancelled = FALSE AND archived_at IS NULL;
