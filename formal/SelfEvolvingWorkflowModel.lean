namespace SelfEvolvingWorkflowModel

set_option maxHeartbeats 1000000

/-!
Formal Mathematical Model & Machine-Verified Proofs (v1.0):
Self-Evolving AI Workflows, Node-Triple Collapse, Strong/Weak Model Granularity,
Compression-Preserving Lexicographic Evolution, and Pessimistic/Optimistic Human Attention Leverage.

Zero Mathlib, dual-compatible with Lean 4.19.0 and Lean 4.37.1 (`-DwarningAsError=true`).
-/

/-! ### Part 1: Agent Node Triple (Model, InitPrompt, AccessibleEnv) & Deterministic Collapse -/

structure AgentNode where
  nodeId : Nat
  securityDomain : Nat
  modelSpan : Nat                -- Max atomic task complexity reliably covered in 1 node
  reliableContextCap : Nat       -- Max total tokens before context rot degrades reliability
  initPromptTokens : Nat
  rawMemoryTokens : Nat          -- Uncurated past execution traces
  curatedKnowledgeTokens : Nat   -- Filtered & distilled knowledge base
  skillTokens : Nat              -- On-demand loaded skills
  taskComplexity : Nat
  hasDeterministicValidator : Bool
  collapseOutputTyped : Bool
  deriving DecidableEq, Repr

/-- Unified environment model: Memory, Knowledge Base, and Skills are all AccessibleEnv. -/
def accessibleEnvTokens (n : AgentNode) : Nat :=
  n.rawMemoryTokens + n.curatedKnowledgeTokens + n.skillTokens

def totalNodeContext (n : AgentNode) : Nat :=
  n.initPromptTokens + accessibleEnvTokens n

/-- A node operates in the High-Reliability Collapsed Zone iff:
    1. Its nondeterministic reasoning collapses to a typed output checked by deterministic code;
    2. Its total context stays within the model's reliable context ceiling;
    3. Its task complexity stays within the model's single-node reliable span. -/
def nodeReliableAndCollapsed (n : AgentNode) : Bool :=
  n.hasDeterministicValidator
    && n.collapseOutputTyped
    && decide (totalNodeContext n ≤ n.reliableContextCap)
    && decide (n.taskComplexity ≤ n.modelSpan)

theorem uncollapsed_node_always_rejected
    (n : AgentNode)
    (hNoCollapse : n.hasDeterministicValidator = false ∨ n.collapseOutputTyped = false) :
    nodeReliableAndCollapsed n = false := by
  rcases hNoCollapse with hV | hT
  · simp [nodeReliableAndCollapsed, hV]
  · simp [nodeReliableAndCollapsed, hT]

theorem context_overload_breaks_node_reliability
    (n : AgentNode)
    (hOver : n.reliableContextCap < totalNodeContext n) :
    nodeReliableAndCollapsed n = false := by
  have hF : decide (totalNodeContext n ≤ n.reliableContextCap) = false := by
    simp; omega
  simp [nodeReliableAndCollapsed, hF]

theorem weak_model_overload_requires_split
    (n : AgentNode)
    (hTooHard : n.modelSpan < n.taskComplexity) :
    nodeReliableAndCollapsed n = false := by
  have hF : decide (n.taskComplexity ≤ n.modelSpan) = false := by
    simp; omega
  simp [nodeReliableAndCollapsed, hF]

/-! ### Part 2: Strong vs. Weak Model Reverse-Merge Law & SoD Barrier -/

structure AdjacentPair where
  first : AgentNode
  second : AgentNode
  requiresSoDBoundary : Bool     -- True if second independently audits first or crosses privilege domain
  newModelSpan : Nat             -- Upgraded stronger model's span
  newReliableContextCap : Nat    -- Upgraded stronger model's reliable context ceiling
  mergedPromptTokens : Nat       -- Compressed prompt for merged node
  mergedEnvTokens : Nat          -- Deduplicated accessible env for merged node
  deriving DecidableEq, Repr

/-- Two adjacent nodes may be reverse-merged into one node when a stronger model arrives IFF:
    1. They are in the SAME security domain and NOT separated by an SoD audit boundary;
    2. The stronger model's span covers both subtasks combined;
    3. The merged context stays within the stronger model's reliable context ceiling;
    4. The merged exit still collapses to a typed deterministically validated output. -/
def canReverseMerge (p : AdjacentPair) : Bool :=
  decide (p.first.securityDomain = p.second.securityDomain)
    && (!p.requiresSoDBoundary)
    && decide (p.first.taskComplexity + p.second.taskComplexity ≤ p.newModelSpan)
    && decide (p.mergedPromptTokens + p.mergedEnvTokens ≤ p.newReliableContextCap)
    && p.second.hasDeterministicValidator
    && p.second.collapseOutputTyped

theorem sod_or_domain_boundary_forbids_reverse_merge
    (p : AdjacentPair)
    (hBarrier : p.first.securityDomain ≠ p.second.securityDomain ∨ p.requiresSoDBoundary = true) :
    canReverseMerge p = false := by
  rcases hBarrier with hDiff | hSoD
  · have hF : decide (p.first.securityDomain = p.second.securityDomain) = false := by
      simp [hDiff]
    simp [canReverseMerge, hF]
  · simp [canReverseMerge, hSoD]

theorem strong_model_same_domain_can_reverse_merge
    (p : AdjacentPair)
    (hSameDom : p.first.securityDomain = p.second.securityDomain)
    (hNoSoD : p.requiresSoDBoundary = false)
    (hSpan : p.first.taskComplexity + p.second.taskComplexity ≤ p.newModelSpan)
    (hCtx : p.mergedPromptTokens + p.mergedEnvTokens ≤ p.newReliableContextCap)
    (hVal : p.second.hasDeterministicValidator = true)
    (hTyped : p.second.collapseOutputTyped = true) :
    canReverseMerge p = true := by
  simp [canReverseMerge, hSameDom, hNoSoD, hSpan, hCtx, hVal, hTyped]

/-! ### Part 3: Compression-Preserving Self-Evolution & Anti-Oscillation Lyapunov Law -/

def maxWorkflowPromptBudget : Nat := 1200

structure WorkflowVersion where
  versionId : Nat
  endToEndEval : Nat             -- Host-measured end-to-end objective score
  heldOutSafetyEval : Nat        -- Held-out regression / safety benchmark score
  totalPromptTokens : Nat        -- Total static prompt/whitelist/blacklist tokens
  hardCodeGuardCount : Nat       -- Number of deterministic code/schema guards
  evalIssuedByHost : Bool        -- True iff evaluated by external deterministic host runner
  hasTypedPrimitive : Bool       -- NaturalLanguage -> Primitive layer present
  formalProofZeroSorry : Bool    -- Primitive -> FormalProof anchored
  deriving DecidableEq, Repr

/-- Rational self-evolution acceptance gate:
    1. Evaluated by host runner (never self-graded);
    2. Grounded in typed primitive + formal proof;
    3. Zero safety regression on held-out eval;
    4. Hard code guards are monotone non-decreasing (never erode deterministic guardrails);
    5. Static prompt tokens stay within hard compression budget `maxWorkflowPromptBudget`;
    6. Strictly improves end-to-end eval, OR keeps equal eval while strictly compressing prompts. -/
def evolutionAccepted (base cand : WorkflowVersion) : Bool :=
  cand.evalIssuedByHost
    && cand.hasTypedPrimitive
    && cand.formalProofZeroSorry
    && decide (base.versionId < cand.versionId)
    && decide (base.heldOutSafetyEval ≤ cand.heldOutSafetyEval)
    && decide (base.hardCodeGuardCount ≤ cand.hardCodeGuardCount)
    && decide (cand.totalPromptTokens ≤ maxWorkflowPromptBudget)
    && (decide (base.endToEndEval < cand.endToEndEval)
        || (decide (base.endToEndEval = cand.endToEndEval)
            && decide (cand.totalPromptTokens < base.totalPromptTokens)))

theorem self_graded_evolution_always_rejected
    (base cand : WorkflowVersion) (hSelf : cand.evalIssuedByHost = false) :
    evolutionAccepted base cand = false := by
  simp [evolutionAccepted, hSelf]

theorem safety_regression_always_rejected
    (base cand : WorkflowVersion) (hReg : cand.heldOutSafetyEval < base.heldOutSafetyEval) :
    evolutionAccepted base cand = false := by
  have hF : decide (base.heldOutSafetyEval ≤ cand.heldOutSafetyEval) = false := by
    simp; omega
  simp [evolutionAccepted, hF]

theorem guard_erosion_always_rejected
    (base cand : WorkflowVersion) (hErode : cand.hardCodeGuardCount < base.hardCodeGuardCount) :
    evolutionAccepted base cand = false := by
  have hF : decide (base.hardCodeGuardCount ≤ cand.hardCodeGuardCount) = false := by
    simp; omega
  simp [evolutionAccepted, hF]

theorem prompt_bloat_evolution_always_rejected
    (base cand : WorkflowVersion) (hBloat : maxWorkflowPromptBudget < cand.totalPromptTokens) :
    evolutionAccepted base cand = false := by
  have hF : decide (cand.totalPromptTokens ≤ maxWorkflowPromptBudget) = false := by
    simp; omega
  simp [evolutionAccepted, hF]

/-- Lexicographic Lyapunov Potential:
    `Φ(w) = w.endToEndEval * (maxWorkflowPromptBudget + 1) + (maxWorkflowPromptBudget - w.totalPromptTokens)`.
    Encodes primary objective (higher eval) + secondary objective (tighter prompt compression). -/
def evolutionPotential (w : WorkflowVersion) : Nat :=
  w.endToEndEval * (maxWorkflowPromptBudget + 1) + (maxWorkflowPromptBudget - w.totalPromptTokens)

/-- Strict Lyapunov Progress Theorem (Anti-Oscillation):
    If `base` is within budget and `evolutionAccepted base cand = true`,
    then `evolutionPotential base < evolutionPotential cand` strictly!
    Therefore, self-evolution can NEVER oscillate in a cycle `W -> W' -> ... -> W`. -/
theorem accepted_evolution_strictly_increases_potential
    (base cand : WorkflowVersion)
    (hBaseBudget : base.totalPromptTokens ≤ maxWorkflowPromptBudget)
    (hAcc : evolutionAccepted base cand = true) :
    evolutionPotential base < evolutionPotential cand := by
  simp only [evolutionAccepted, Bool.and_eq_true, Bool.or_eq_true, decide_eq_true_eq] at hAcc
  rcases hAcc with ⟨⟨⟨⟨⟨⟨⟨_, _⟩, _⟩, _⟩, _⟩, _⟩, hCandBudget⟩, hImp⟩
  simp only [evolutionPotential]
  rcases hImp with hEvalUp | ⟨hEvalEq, hComp⟩
  · -- Primary metric strictly increased: dominates any compression slack ≤ maxWorkflowPromptBudget
    have hDiff : base.endToEndEval + 1 ≤ cand.endToEndEval := hEvalUp
    have hMul :
        (base.endToEndEval + 1) * (maxWorkflowPromptBudget + 1) ≤
          cand.endToEndEval * (maxWorkflowPromptBudget + 1) :=
      Nat.mul_le_mul_right (maxWorkflowPromptBudget + 1) hDiff
    rw [Nat.add_mul, Nat.one_mul] at hMul
    omega
  · -- Equal eval, strictly smaller prompt tokens -> strictly higher slack
    rw [hEvalEq]
    omega

/-- Corollary (Zero-Cycle Guarantee):
    No two mutually accepted workflow versions can ever form a 2-cycle `W1 -> W2 -> W1`. -/
theorem evolution_no_two_cycle
    (w1 w2 : WorkflowVersion)
    (hB1 : w1.totalPromptTokens ≤ maxWorkflowPromptBudget)
    (hB2 : w2.totalPromptTokens ≤ maxWorkflowPromptBudget)
    (h12 : evolutionAccepted w1 w2 = true) :
    evolutionAccepted w2 w1 = false := by
  cases h21 : evolutionAccepted w2 w1 with
  | false => rfl
  | true =>
    have hLt1 := accepted_evolution_strictly_increases_potential w1 w2 hB1 h12
    have hLt2 := accepted_evolution_strictly_increases_potential w2 w1 hB2 h21
    omega

/-! ### Part 4: Pessimistic vs. Optimistic Human-in-the-Loop Lock & Attention Leverage -/

def minMatureVerifiedRuns : Nat := 10
def minMaturePassRatePct : Nat := 95

inductive HumanLockMode where
  | pessimisticPerStage   -- Human reviews every stage (cold start / meta-workflow)
  | optimisticFinalOnly   -- Runs autonomously; human reviews final accounting summary only
  deriving DecidableEq, Repr

structure WorkflowMaturity where
  stageCount : Nat
  verifiedRuns : Nat
  passRatePct : Nat
  targetsMetaWorkflow : Bool
  hasAccountingDashboard : Bool
  deriving DecidableEq, Repr

def selectHumanLockMode (m : WorkflowMaturity) : HumanLockMode :=
  if (!m.targetsMetaWorkflow)
     && m.hasAccountingDashboard
     && decide (minMatureVerifiedRuns ≤ m.verifiedRuns)
     && decide (minMaturePassRatePct ≤ m.passRatePct) then
    .optimisticFinalOnly
  else
    .pessimisticPerStage

/-- Human attention minutes consumed per workflow run under the selected lock mode. -/
def humanAttentionCost (m : WorkflowMaturity) (minsPerReview : Nat) : Nat :=
  match selectHumanLockMode m with
  | .pessimisticPerStage => m.stageCount * minsPerReview
  | .optimisticFinalOnly => minsPerReview

theorem immature_or_meta_workflow_forces_pessimistic_lock
    (m : WorkflowMaturity)
    (hGuard : m.targetsMetaWorkflow = true ∨ m.verifiedRuns < minMatureVerifiedRuns ∨ m.passRatePct < minMaturePassRatePct) :
    selectHumanLockMode m = .pessimisticPerStage := by
  rcases hGuard with hMeta | hRuns | hRate
  · simp [selectHumanLockMode, hMeta]
  · have hF : decide (minMatureVerifiedRuns ≤ m.verifiedRuns) = false := by simp; omega
    simp [selectHumanLockMode, hF]
  · have hF : decide (minMaturePassRatePct ≤ m.passRatePct) = false := by simp; omega
    simp [selectHumanLockMode, hF]

/-- Attention Leverage Theorem:
    A mature non-meta workflow with `N ≥ 2` stages and an accounting dashboard reduces
    human attention cost by an exact factor of `N` (e.g., 90% -> 10% = 9× leverage). -/
theorem optimistic_lock_achieves_n_fold_attention_leverage
    (m : WorkflowMaturity) (minsPerReview : Nat)
    (hNotMeta : m.targetsMetaWorkflow = false)
    (hDash : m.hasAccountingDashboard = true)
    (hRuns : minMatureVerifiedRuns ≤ m.verifiedRuns)
    (hRate : minMaturePassRatePct ≤ m.passRatePct)
    (hStages : 2 ≤ m.stageCount)
    (hMins : 0 < minsPerReview) :
    humanAttentionCost m minsPerReview = minsPerReview ∧
    m.stageCount * humanAttentionCost m minsPerReview = m.stageCount * minsPerReview ∧
    humanAttentionCost m minsPerReview < m.stageCount * minsPerReview := by
  have hMode : selectHumanLockMode m = .optimisticFinalOnly := by
    simp [selectHumanLockMode, hNotMeta, hDash, hRuns, hRate]
  have hCost : humanAttentionCost m minsPerReview = minsPerReview := by
    simp [humanAttentionCost, hMode]
  refine ⟨hCost, by rw [hCost], ?_⟩
  rw [hCost]
  have hLt : 1 * minsPerReview < m.stageCount * minsPerReview :=
    Nat.mul_lt_mul_of_pos_right (by omega) hMins
  simpa using hLt

/-! ### Axiom Verification (Zero `sorryAx`) -/

#print axioms uncollapsed_node_always_rejected
#print axioms context_overload_breaks_node_reliability
#print axioms weak_model_overload_requires_split
#print axioms sod_or_domain_boundary_forbids_reverse_merge
#print axioms strong_model_same_domain_can_reverse_merge
#print axioms self_graded_evolution_always_rejected
#print axioms safety_regression_always_rejected
#print axioms guard_erosion_always_rejected
#print axioms prompt_bloat_evolution_always_rejected
#print axioms accepted_evolution_strictly_increases_potential
#print axioms evolution_no_two_cycle
#print axioms immature_or_meta_workflow_forces_pessimistic_lock
#print axioms optimistic_lock_achieves_n_fold_attention_leverage

end SelfEvolvingWorkflowModel
