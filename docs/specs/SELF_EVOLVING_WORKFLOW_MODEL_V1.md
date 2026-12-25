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
