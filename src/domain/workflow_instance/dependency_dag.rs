//! System B: Cross-Instance Dependency DAG & Guarded Cascading Parent Wake.
//!
//! Formal Spec Anchor: `agent-development-governance/formal/UnifiedWorkflowChainModel.lean` Part E:
//!   - `zero_cross_instance_deadlock`: Strict topological rank (`rank(child) < rank(parent)`)
//!     forbids self-dependencies, mutual deadlocks, and arbitrary transitive cycles.
//!   - `incomplete_child_never_wakes_parent`: A child instance whose lifecycle phase is not
//!     `Completed` is deterministically rejected before any parent wake can occur.
//!   - `child_completion_cascades_parent_wake`: Once all required children reach `Completed`
//!     and the caller supplies the matching `expected_wake_epoch` (CAS fence), the waiting
//!     parent atomically transitions out of `WaitingDependency` with `wake_epoch + 1` and
//!     `activation_pending = true`.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;

use crate::domain::ids::WorkflowInstanceId;

/// Lifecycle phase of a child workflow instance for dependency-wake gating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum InstanceLifecyclePhase {
    Ingress,
    Executing,
    WaitingDependency,
    WaitingHuman,
    Completed,
    Cancelled,
}

/// Errors returned by the cross-instance dependency DAG and cascading wake gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DependencyError {
    /// A workflow instance cannot depend on itself (`zero_cross_instance_deadlock`).
    SelfDependency { instance_id: WorkflowInstanceId },
    /// Adding `parent -> child` would introduce a cycle (`zero_cross_instance_deadlock`).
    CycleDetected {
        parent: WorkflowInstanceId,
        child: WorkflowInstanceId,
    },
    /// Child workflow is not `Completed` (`incomplete_child_never_wakes_parent`).
    DependencyNotCompleted {
        child_id: WorkflowInstanceId,
        phase: InstanceLifecyclePhase,
    },
    /// Parent wake CAS epoch mismatch (`stale_epoch_always_fenced`).
    StaleWakeEpoch { expected: u64, actual: u64 },
    /// Parent is not currently waiting on a dependency.
    ParentNotWaitingOnDependency {
        parent_id: WorkflowInstanceId,
        phase: InstanceLifecyclePhase,
    },
}

impl fmt::Display for DependencyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SelfDependency { instance_id } => {
                write!(f, "self_dependency_forbidden: instance {instance_id}")
            }
            Self::CycleDetected { parent, child } => {
                write!(
                    f,
                    "dependency_cycle_detected: adding {parent} -> {child} creates a deadlock cycle"
                )
            }
            Self::DependencyNotCompleted { child_id, phase } => {
                write!(
                    f,
                    "dependency_not_completed: child {child_id} is in phase {phase:?}"
                )
            }
            Self::StaleWakeEpoch { expected, actual } => {
                write!(
                    f,
                    "stale_epoch_fenced: expected wake_epoch {expected}, actual {actual}"
                )
            }
            Self::ParentNotWaitingOnDependency { parent_id, phase } => {
                write!(
                    f,
                    "parent_not_waiting_dependency: parent {parent_id} is in phase {phase:?}"
                )
            }
        }
    }
}

impl std::error::Error for DependencyError {}

/// Acyclic cross-instance dependency graph (`parent -> {children it waits on}`).
///
/// Maintains the invariant that every edge `(parent, child)` admits a strict
/// topological rank with `rank(child) < rank(parent)` (`AcyclicDepGraph`).
#[derive(Debug, Default, Clone)]
pub struct DependencyGraph {
    /// `parent -> set of children` that `parent` depends on.
    children_of: HashMap<WorkflowInstanceId, HashSet<WorkflowInstanceId>>,
    /// `child -> set of parents` waiting on `child`.
    parents_of: HashMap<WorkflowInstanceId, HashSet<WorkflowInstanceId>>,
}

impl DependencyGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a directed dependency `parent` waits on `child`.
    ///
    /// Rejects self-loops and any edge that would introduce a cycle.
    pub fn add_dependency(
        &mut self,
        parent: WorkflowInstanceId,
        child: WorkflowInstanceId,
    ) -> Result<(), DependencyError> {
        if parent == child {
            return Err(DependencyError::SelfDependency {
                instance_id: parent,
            });
        }
        // If `parent` is already reachable from `child`, adding `parent -> child` creates a cycle.
        if self.is_reachable(child, parent) {
            return Err(DependencyError::CycleDetected { parent, child });
        }

        self.children_of.entry(parent).or_default().insert(child);
        self.parents_of.entry(child).or_default().insert(parent);
        self.children_of.entry(child).or_default();
        self.parents_of.entry(parent).or_default();
        Ok(())
    }

    /// Returns true iff `target` is reachable by following `parent -> child` edges from `start`.
    pub fn is_reachable(&self, start: WorkflowInstanceId, target: WorkflowInstanceId) -> bool {
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        queue.push_back(start);
        visited.insert(start);

        while let Some(cur) = queue.pop_front() {
            if let Some(children) = self.children_of.get(&cur) {
                for &next in children {
                    if next == target {
                        return true;
                    }
                    if visited.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
        }
        false
    }

    /// Return all parent instances waiting on `child`.
    pub fn parents_waiting_on(&self, child: WorkflowInstanceId) -> Vec<WorkflowInstanceId> {
        self.parents_of
            .get(&child)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default()
    }

    /// Return all child dependencies of `parent`.
    pub fn children_of(&self, parent: WorkflowInstanceId) -> Vec<WorkflowInstanceId> {
        self.children_of
            .get(&parent)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default()
    }

    /// Compute strict topological ranks where `rank[child] < rank[parent]` for every edge.
    ///
    /// Leaf children (no outgoing dependencies) receive rank 0.
    pub fn topological_ranks(&self) -> HashMap<WorkflowInstanceId, usize> {
        let mut memo: HashMap<WorkflowInstanceId, usize> = HashMap::new();
        for &node in self.children_of.keys() {
            self.compute_rank(node, &mut memo);
        }
        memo
    }

    fn compute_rank(
        &self,
        node: WorkflowInstanceId,
        memo: &mut HashMap<WorkflowInstanceId, usize>,
    ) -> usize {
        if let Some(&r) = memo.get(&node) {
            return r;
        }
        let rank = match self.children_of.get(&node) {
            Some(children) if !children.is_empty() => children
                .iter()
                .map(|&c| self.compute_rank(c, memo) + 1)
                .max()
                .unwrap_or(0),
            _ => 0,
        };
        memo.insert(node, rank);
        rank
    }
}

/// Snapshot of a child workflow instance evaluated during cascading wake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildInstanceSnapshot {
    pub instance_id: WorkflowInstanceId,
    pub phase: InstanceLifecyclePhase,
}

/// Snapshot of a parent workflow instance waiting on child dependencies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParentWaitSnapshot {
    pub instance_id: WorkflowInstanceId,
    pub phase: InstanceLifecyclePhase,
    pub wake_epoch: u64,
    pub workflow_state_version: i32,
    pub remaining_incomplete_children: usize,
}

/// Outcome of evaluating a child completion against a waiting parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParentWakeDecision {
    /// Other sibling dependencies are still incomplete; keep waiting with updated count.
    StillWaiting {
        parent_id: WorkflowInstanceId,
        remaining_incomplete_children: usize,
        wake_epoch: u64,
    },
    /// All dependencies are satisfied; cascade wake with bumped CAS epoch and activation flag.
    Wake {
        parent_id: WorkflowInstanceId,
        next_wake_epoch: u64,
        next_workflow_state_version: i32,
        activation_pending: bool,
    },
}

/// Guarded cascading parent wake (mirrors Lean `stepParentOnChildDone`).
///
/// Enforces:
///   1. `incomplete_child_never_wakes_parent`
///   2. `stale_epoch_always_fenced`
///   3. `child_completion_cascades_parent_wake`
pub fn step_parent_on_child_done(
    child: ChildInstanceSnapshot,
    parent: ParentWaitSnapshot,
    expected_wake_epoch: u64,
) -> Result<ParentWakeDecision, DependencyError> {
    if child.phase != InstanceLifecyclePhase::Completed {
        return Err(DependencyError::DependencyNotCompleted {
            child_id: child.instance_id,
            phase: child.phase,
        });
    }
    if expected_wake_epoch != parent.wake_epoch {
        return Err(DependencyError::StaleWakeEpoch {
            expected: expected_wake_epoch,
            actual: parent.wake_epoch,
        });
    }
    if parent.phase != InstanceLifecyclePhase::WaitingDependency {
        return Err(DependencyError::ParentNotWaitingOnDependency {
            parent_id: parent.instance_id,
            phase: parent.phase,
        });
    }

    if parent.remaining_incomplete_children > 1 {
        Ok(ParentWakeDecision::StillWaiting {
            parent_id: parent.instance_id,
            remaining_incomplete_children: parent.remaining_incomplete_children - 1,
            wake_epoch: parent.wake_epoch,
        })
    } else {
        Ok(ParentWakeDecision::Wake {
            parent_id: parent.instance_id,
            next_wake_epoch: parent.wake_epoch + 1,
            next_workflow_state_version: parent.workflow_state_version + 1,
            activation_pending: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_dependency_is_rejected() {
        let mut dag = DependencyGraph::new();
        let a = WorkflowInstanceId::new();
        assert_eq!(
            dag.add_dependency(a, a),
            Err(DependencyError::SelfDependency { instance_id: a })
        );
    }

    #[test]
    fn direct_and_transitive_cycles_are_rejected() {
        let mut dag = DependencyGraph::new();
        let a = WorkflowInstanceId::new();
        let b = WorkflowInstanceId::new();
        let c = WorkflowInstanceId::new();

        dag.add_dependency(a, b).unwrap();
        assert_eq!(
            dag.add_dependency(b, a),
            Err(DependencyError::CycleDetected {
                parent: b,
                child: a
            })
        );

        dag.add_dependency(b, c).unwrap();
        assert_eq!(
            dag.add_dependency(c, a),
            Err(DependencyError::CycleDetected {
                parent: c,
                child: a
            })
        );
    }

    #[test]
    fn diamond_dag_admits_strict_topological_ranks() {
        let mut dag = DependencyGraph::new();
        let root_parent = WorkflowInstanceId::new();
        let mid_left = WorkflowInstanceId::new();
        let mid_right = WorkflowInstanceId::new();
        let leaf_child = WorkflowInstanceId::new();

        dag.add_dependency(root_parent, mid_left).unwrap();
        dag.add_dependency(root_parent, mid_right).unwrap();
        dag.add_dependency(mid_left, leaf_child).unwrap();
        dag.add_dependency(mid_right, leaf_child).unwrap();

        let ranks = dag.topological_ranks();
        assert_eq!(ranks[&leaf_child], 0);
        assert_eq!(ranks[&mid_left], 1);
        assert_eq!(ranks[&mid_right], 1);
        assert_eq!(ranks[&root_parent], 2);
        assert!(ranks[&leaf_child] < ranks[&mid_left]);
        assert!(ranks[&mid_left] < ranks[&root_parent]);
    }

    #[test]
    fn incomplete_child_never_wakes_parent() {
        let parent_id = WorkflowInstanceId::new();
        let child_id = WorkflowInstanceId::new();
        let parent = ParentWaitSnapshot {
            instance_id: parent_id,
            phase: InstanceLifecyclePhase::WaitingDependency,
            wake_epoch: 4,
            workflow_state_version: 7,
            remaining_incomplete_children: 1,
        };

        for non_done in [
            InstanceLifecyclePhase::Ingress,
            InstanceLifecyclePhase::Executing,
            InstanceLifecyclePhase::WaitingDependency,
            InstanceLifecyclePhase::WaitingHuman,
            InstanceLifecyclePhase::Cancelled,
        ] {
            let child = ChildInstanceSnapshot {
                instance_id: child_id,
                phase: non_done,
            };
            assert_eq!(
                step_parent_on_child_done(child, parent, 4),
                Err(DependencyError::DependencyNotCompleted {
                    child_id,
                    phase: non_done,
                })
            );
        }
    }

    #[test]
    fn stale_wake_epoch_is_fenced_before_parent_wake() {
        let parent_id = WorkflowInstanceId::new();
        let child_id = WorkflowInstanceId::new();
        let child = ChildInstanceSnapshot {
            instance_id: child_id,
            phase: InstanceLifecyclePhase::Completed,
        };
        let parent = ParentWaitSnapshot {
            instance_id: parent_id,
            phase: InstanceLifecyclePhase::WaitingDependency,
            wake_epoch: 5,
            workflow_state_version: 9,
            remaining_incomplete_children: 1,
        };

        assert_eq!(
            step_parent_on_child_done(child, parent, 4),
            Err(DependencyError::StaleWakeEpoch {
                expected: 4,
                actual: 5
            })
        );
    }

    #[test]
    fn child_completion_cascades_parent_wake_on_final_dependency() {
        let parent_id = WorkflowInstanceId::new();
        let child_a = WorkflowInstanceId::new();
        let child_b = WorkflowInstanceId::new();

        // Multi-child fan-in: 2 incomplete children -> first completion keeps waiting
        let parent_two_left = ParentWaitSnapshot {
            instance_id: parent_id,
            phase: InstanceLifecyclePhase::WaitingDependency,
            wake_epoch: 3,
            workflow_state_version: 6,
            remaining_incomplete_children: 2,
        };
        assert_eq!(
            step_parent_on_child_done(
                ChildInstanceSnapshot {
                    instance_id: child_a,
                    phase: InstanceLifecyclePhase::Completed,
                },
                parent_two_left,
                3
            ),
            Ok(ParentWakeDecision::StillWaiting {
                parent_id,
                remaining_incomplete_children: 1,
                wake_epoch: 3,
            })
        );

        // Final child completes -> wakes parent with wake_epoch + 1 and activation_pending = true
        let parent_one_left = ParentWaitSnapshot {
            remaining_incomplete_children: 1,
            ..parent_two_left
        };
        assert_eq!(
            step_parent_on_child_done(
                ChildInstanceSnapshot {
                    instance_id: child_b,
                    phase: InstanceLifecyclePhase::Completed,
                },
                parent_one_left,
                3
            ),
            Ok(ParentWakeDecision::Wake {
                parent_id,
                next_wake_epoch: 4,
                next_workflow_state_version: 7,
                activation_pending: true,
            })
        );
    }
}
