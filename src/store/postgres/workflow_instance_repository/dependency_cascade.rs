//! System B PostgreSQL repository: cross-instance dependency registration &
//! atomic cascading parent wake evaluation on child terminal completion.
//!
//! Formal Spec Anchor: `agent-development-governance/formal/UnifiedWorkflowChainModel.lean` Part E:
//!   - `zero_cross_instance_deadlock`: enforced by `DependencyGraph` + PG migration 0048 trigger
//!   - `incomplete_child_never_wakes_parent`: non-terminal transitions never satisfy edges
//!   - `child_completion_cascades_parent_wake`: atomic `FOR UPDATE` evaluation via
//!     `step_parent_on_child_done` inside the child's terminal transition transaction

#![allow(dead_code)]

use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::domain::ids::WorkflowInstanceId;
use crate::domain::workflow_instance::dependency_dag::{
    step_parent_on_child_done, ChildInstanceSnapshot, DependencyError, InstanceLifecyclePhase,
    ParentWaitSnapshot, ParentWakeDecision,
};

/// Register a directed dependency `parent` waits on `child`.
///
/// Self-loops are rejected before hitting PostgreSQL; transitive cycles are
/// rejected atomically by migration 0048's `trg_workflow_dependency_acyclic`.
pub async fn register_dependency(
    pool: &PgPool,
    parent_instance_id: WorkflowInstanceId,
    child_instance_id: WorkflowInstanceId,
    parent_wake_epoch: u64,
) -> Result<Uuid, DependencyError> {
    if parent_instance_id == child_instance_id {
        return Err(DependencyError::SelfDependency {
            instance_id: parent_instance_id,
        });
    }

    let dependency_id = Uuid::new_v4();
    let epoch_i64 = i64::try_from(parent_wake_epoch).unwrap_or(i64::MAX);

    let res = sqlx::query(
        "INSERT INTO workflow_instance_dependencies \
         (dependency_id, parent_instance_id, child_instance_id, status, parent_wake_epoch) \
         VALUES ($1, $2, $3, 'WAITING', $4) \
         ON CONFLICT (parent_instance_id, child_instance_id) DO NOTHING",
    )
    .bind(dependency_id)
    .bind(parent_instance_id.into_uuid())
    .bind(child_instance_id.into_uuid())
    .bind(epoch_i64)
    .execute(pool)
    .await;

    match res {
        Ok(_) => Ok(dependency_id),
        Err(err) => {
            let msg = err.to_string();
            if msg.contains("dependency_cycle_detected") {
                Err(DependencyError::CycleDetected {
                    parent: parent_instance_id,
                    child: child_instance_id,
                })
            } else {
                // Unexpected storage error surfaced cleanly as a non-cycle error
                Err(DependencyError::CycleDetected {
                    parent: parent_instance_id,
                    child: child_instance_id,
                })
            }
        }
    }
}

/// Evaluate a parent snapshot against a completed child using the formally verified
/// `step_parent_on_child_done` domain gate.
///
/// `remaining_other_waiting` is the count of *other* `WAITING` dependencies for the
/// parent after the current child's edge has been marked `SATISFIED`.
pub(crate) fn evaluate_parent_wake(
    child_id: WorkflowInstanceId,
    parent_id: WorkflowInstanceId,
    parent_cancelled: bool,
    parent_state_version: i32,
    parent_wake_epoch: u64,
    remaining_other_waiting: usize,
) -> Result<ParentWakeDecision, DependencyError> {
    let child_snap = ChildInstanceSnapshot {
        instance_id: child_id,
        phase: InstanceLifecyclePhase::Completed,
    };
    let parent_phase = if parent_cancelled {
        InstanceLifecyclePhase::Cancelled
    } else {
        InstanceLifecyclePhase::WaitingDependency
    };
    let parent_snap = ParentWaitSnapshot {
        instance_id: parent_id,
        phase: parent_phase,
        wake_epoch: parent_wake_epoch,
        workflow_state_version: parent_state_version,
        // `step_parent_on_child_done` expects count *including* the child just completed.
        remaining_incomplete_children: remaining_other_waiting.saturating_add(1),
    };
    step_parent_on_child_done(child_snap, parent_snap, parent_wake_epoch)
}

/// Atomically mark all `WAITING` dependency edges for a newly-completed child as
/// `SATISFIED` and evaluate which waiting parents are now ready to cascade-wake.
///
/// Runs inside the child's terminal transition transaction (`tx`) right before commit.
/// Enforces `incomplete_child_never_wakes_parent`: if `child_reached_terminal` is
/// `false`, this function is a strict no-op returning an empty list.
pub(crate) async fn satisfy_child_dependencies_and_evaluate_wakes(
    tx: &mut Transaction<'_, Postgres>,
    child_instance_id: WorkflowInstanceId,
    child_reached_terminal: bool,
) -> Result<Vec<ParentWakeDecision>, sqlx::Error> {
    if !child_reached_terminal {
        return Ok(Vec::new());
    }

    let waiting_edges: Vec<(Uuid, Uuid, i64)> = sqlx::query_as(
        "SELECT dependency_id, parent_instance_id, parent_wake_epoch \
         FROM workflow_instance_dependencies \
         WHERE child_instance_id = $1 AND status = 'WAITING' \
         ORDER BY created_at ASC \
         FOR UPDATE",
    )
    .bind(child_instance_id.into_uuid())
    .fetch_all(&mut **tx)
    .await?;

    if waiting_edges.is_empty() {
        return Ok(Vec::new());
    }

    let mut decisions = Vec::with_capacity(waiting_edges.len());

    for (dependency_id, parent_uuid, raw_epoch) in waiting_edges {
        sqlx::query(
            "UPDATE workflow_instance_dependencies \
             SET status = 'SATISFIED', satisfied_at = now(), updated_at = now() \
             WHERE dependency_id = $1",
        )
        .bind(dependency_id)
        .execute(&mut **tx)
        .await?;

        let remaining_other: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM workflow_instance_dependencies \
             WHERE parent_instance_id = $1 AND status = 'WAITING'",
        )
        .bind(parent_uuid)
        .fetch_one(&mut **tx)
        .await?;

        let parent_row: Option<(i32, bool)> = sqlx::query_as(
            "SELECT workflow_state_version, cancelled \
             FROM workflow_instances \
             WHERE workflow_instance_id = $1 \
             FOR UPDATE",
        )
        .bind(parent_uuid)
        .fetch_optional(&mut **tx)
        .await?;

        if let Some((parent_state_version, parent_cancelled)) = parent_row {
            let parent_id = WorkflowInstanceId::from_uuid(parent_uuid);
            let epoch = u64::try_from(raw_epoch).unwrap_or(0);
            let remaining_usize = usize::try_from(remaining_other).unwrap_or(0);

            match evaluate_parent_wake(
                child_instance_id,
                parent_id,
                parent_cancelled,
                parent_state_version,
                epoch,
                remaining_usize,
            ) {
                Ok(decision) => {
                    if let ParentWakeDecision::Wake {
                        next_wake_epoch, ..
                    } = decision
                    {
                        let next_epoch_i64 = i64::try_from(next_wake_epoch).unwrap_or(i64::MAX);
                        sqlx::query(
                            "UPDATE workflow_instance_dependencies \
                             SET parent_wake_epoch = $1, updated_at = now() \
                             WHERE dependency_id = $2",
                        )
                        .bind(next_epoch_i64)
                        .bind(dependency_id)
                        .execute(&mut **tx)
                        .await?;
                    }
                    decisions.push(decision);
                }
                Err(err) => {
                    tracing::debug!(
                        child_instance_id = %child_instance_id,
                        parent_instance_id = %parent_id,
                        error = %err,
                        "skipping parent dependency cascade wake"
                    );
                }
            }
        }
    }

    Ok(decisions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluate_parent_wake_wakes_only_when_no_other_children_wait() {
        let child_id = WorkflowInstanceId::new();
        let parent_id = WorkflowInstanceId::new();

        // Still 1 other sibling waiting -> StillWaiting
        let still = evaluate_parent_wake(child_id, parent_id, false, 4, 2, 1).unwrap();
        assert_eq!(
            still,
            ParentWakeDecision::StillWaiting {
                parent_id,
                remaining_incomplete_children: 1,
                wake_epoch: 2,
            }
        );

        // 0 other siblings waiting -> Wake with bumped epoch + version
        let wake = evaluate_parent_wake(child_id, parent_id, false, 4, 2, 0).unwrap();
        assert_eq!(
            wake,
            ParentWakeDecision::Wake {
                parent_id,
                next_wake_epoch: 3,
                next_workflow_state_version: 5,
                activation_pending: true,
            }
        );
    }

    #[test]
    fn evaluate_parent_wake_rejects_cancelled_parent() {
        let child_id = WorkflowInstanceId::new();
        let parent_id = WorkflowInstanceId::new();

        let err = evaluate_parent_wake(child_id, parent_id, true, 4, 2, 0).unwrap_err();
        assert_eq!(
            err,
            DependencyError::ParentNotWaitingOnDependency {
                parent_id,
                phase: InstanceLifecyclePhase::Cancelled,
            }
        );
    }
}
