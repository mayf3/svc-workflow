---
spec_id: SELF_EVOLVING_WORKFLOW_MODEL_V1
title: Self-Evolving Workflow Formal Model, Reverse-Merge SoD Barrier, and Lock-Mode Gate V1
status: accepted
spec_kind: invariant
authority_level: governing_spec
implementation_authority: none
production_apply_authority: none
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_11
scope:
  - mayf3/svc-workflow
  - offline formal model and evaluation gate for workflow definition evolution (formal/SelfEvolvingWorkflowModel.lean, scripts/workflow_evolution_gate.py)
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
external_authorities: []
supersedes: []
superseded_by: null
owners:
  - mayf3
date: "2026-12-25"
accepted_by: mayf3
accepted_date: "2026-12-25"
---

# SELF_EVOLVING_WORKFLOW_MODEL_V1

> **Formal Proof Anchor**: `formal/SelfEvolvingWorkflowModel.lean` (13/13 theorems verified under Lean 4.37.1 `-DwarningAsError=true`, 0 error / 0 warning / 0 `sorryAx`, zero Mathlib, dual-compatible with Lean 4.19.0).
> **Executable Gate**: `scripts/workflow_evolution_gate.py`
> **Unit Tests**: `tests/test_workflow_evolution_gate.py`

## 1. Purpose

Operationalizes self-evolving workflows in `svc-workflow` as a strictly monotone, compression-preserving, host-evaluated optimization loop:

$$W' = \operatorname{Optimize}(W,\; \text{Trace},\; \text{HumanFeedback}) \quad \text{s.t. } \Phi(W) < \Phi(W')$$

where the lexicographic Lyapunov potential is $\Phi(W) = \text{Eval}_{\text{e2e}}(W) \cdot (B_{\max} + 1) + (B_{\max} - \text{Tokens}(W))$ with $B_{\max} = 1200$.

## 2. Four Enforced Laws

1. **Node-Triple & Deterministic Collapse**: Every node `(Model, InitPrompt, AccessibleEnv)` where `AccessibleEnv = RawMemory + CuratedKB + Skills` must collapse its nondeterministic reasoning into a typed artifact verified by deterministic code while staying within `reliableContextCap` and `modelSpan`.
2. **Safe Strong-Model Reverse-Merge vs. SoD Barrier**: Upgrading to a stronger model permits reverse-merging adjacent same-domain nodes to eliminate handoff tax, while strictly prohibiting merges across security domains or independent SoD audit boundaries.
3. **Compression-Preserving Anti-Oscillation Evolution**: Any upgrade proposed through `hr-workflow-definition-upgrade-v1` must carry a host-issued evaluation receipt, zero held-out safety regression, monotone non-decreasing deterministic code guards, static prompt tokens $\le 1200$, and a strictly higher Lyapunov potential $\Phi(W') > \Phi(W)$ (eliminating oscillation cycles).
4. **Pessimistic $\to$ Optimistic Human Lock**: Immature workflows (`verifiedRuns < 10` or `passRatePct < 95`) and meta-workflows stay in `pessimisticPerStage` lock; mature non-meta workflows connected to an accounting dashboard switch to `optimisticFinalOnly` lock for $N\times$ human attention leverage.

## 3. Authority & Lifecycle Gate

```text
STATUS = accepted (Owner mayf3, 2026-12-25)
IMPLEMENTATION_AUTHORITY = none
PRODUCTION_APPLY_AUTHORITY = none
RUNTIME_BEHAVIOR_MODIFIED = NO
```

This document is an **accepted** offline invariant specification only. The accompanying Lean 4 model (`formal/SelfEvolvingWorkflowModel.lean`), Python gate (`scripts/workflow_evolution_gate.py`), and unit test suite (`tests/test_workflow_evolution_gate.py`) modify zero Rust runtime code, zero HTTP endpoints, and zero PostgreSQL migrations or data.

Any future runtime adoption of `optimisticFinalOnly` human locks or automated cross-node reverse-merging in `svc-workflow` requires:

1. a docs-first `SUPERSEDE` of the active Product Boundary and Architecture authorities governing human review and Definition graph immutability; and
2. a separate accepted child `implementation` Spec with `implementation_authority: contracts` present in the implementation PR base.
