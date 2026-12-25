-- Migration 0048: System B — Cross-Instance Dependency DAG & Guarded Cascading Wake
-- Formal Spec Anchor: agent-development-governance/formal/UnifiedWorkflowChainModel.lean (Part E)
--   - zero_cross_instance_deadlock: CHECK (parent <> child) + recursive CTE cycle-rejection trigger
--   - incomplete_child_never_wakes_parent: SATISFIED state requires explicit completion timestamp
--   - child_completion_cascades_parent_wake: child-indexed WAITING lookup + parent wake_epoch CAS

CREATE TABLE workflow_instance_dependencies (
    dependency_id UUID NOT NULL PRIMARY KEY,
    parent_instance_id UUID NOT NULL
        REFERENCES workflow_instances(workflow_instance_id),
    child_instance_id UUID NOT NULL
        REFERENCES workflow_instances(workflow_instance_id),

    status TEXT NOT NULL DEFAULT 'WAITING' CHECK (
        status IN ('WAITING', 'SATISFIED', 'CANCELLED')
    ),

    parent_wake_epoch BIGINT NOT NULL DEFAULT 0 CHECK (parent_wake_epoch >= 0),
    satisfied_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),

    -- Forbid self-dependency (zero_cross_instance_deadlock base case)
    CHECK (parent_instance_id <> child_instance_id),

    -- Idempotent edge registration per (parent, child) pair
    UNIQUE (parent_instance_id, child_instance_id),

    -- Strict status/timestamp coupling
    CHECK (
        (status = 'SATISFIED' AND satisfied_at IS NOT NULL)
        OR (status <> 'SATISFIED' AND satisfied_at IS NULL)
    )
);

-- Fast cascading wake lookup when a child instance reaches terminal Completed
CREATE INDEX idx_wf_dep_child_waiting
    ON workflow_instance_dependencies(child_instance_id, created_at ASC)
    WHERE status = 'WAITING';

-- Fast remaining-incomplete-children count for multi-child fan-in parents
CREATE INDEX idx_wf_dep_parent_waiting
    ON workflow_instance_dependencies(parent_instance_id)
    WHERE status = 'WAITING';

-- Enforce strict DAG acyclicity at the database layer (zero_cross_instance_deadlock)
CREATE OR REPLACE FUNCTION fn_check_workflow_dependency_acyclic()
RETURNS TRIGGER AS $$
DECLARE
    cycle_found BOOLEAN;
BEGIN
    IF NEW.status <> 'WAITING' THEN
        RETURN NEW;
    END IF;

    WITH RECURSIVE reachable(node_id) AS (
        SELECT NEW.child_instance_id
        UNION
        SELECT d.child_instance_id
        FROM workflow_instance_dependencies d
        JOIN reachable r ON d.parent_instance_id = r.node_id
        WHERE d.status = 'WAITING'
    )
    SELECT EXISTS (
        SELECT 1 FROM reachable WHERE node_id = NEW.parent_instance_id
    ) INTO cycle_found;

    IF cycle_found THEN
        RAISE EXCEPTION 'dependency_cycle_detected: adding % -> % creates a cross-instance deadlock cycle',
            NEW.parent_instance_id, NEW.child_instance_id
            USING ERRCODE = '23000';
    END IF;

    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER trg_workflow_dependency_acyclic
    BEFORE INSERT OR UPDATE OF parent_instance_id, child_instance_id, status
    ON workflow_instance_dependencies
    FOR EACH ROW EXECUTE FUNCTION fn_check_workflow_dependency_acyclic();
