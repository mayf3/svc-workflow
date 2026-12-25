# Independent Semantic Review Record — `SVC_WORKFLOW_TIMER_ESCALATION_V1`

```text
SPEC_GOVERNANCE_MODE    = REVIEW
REVIEW_KIND             = SPEC
REPOSITORY              = mayf3/svc-workflow
WORKTREE                = /Users/yanfenma/workspace/project/.worktrees/svc-gov-closure-20261225
REVIEW_TARGET_HEAD      = 9a2c191fc52c48ae8700fdf4251ea286c96b7b49
BASE_HEAD               = 9a2c191fc52c48ae8700fdf4251ea286c96b7b49
TARGET_SPEC             = docs/specs/SVC_WORKFLOW_TIMER_ESCALATION_V1.md
TARGET_SPEC_BLOB_SHA    = d9e58702d507e88000c67c50b156f2a6756e8a30
REVIEWER_ID             = independent-semantic-reviewer-subagent (7804d0da)
AUTHOR_INDEPENDENCE     = PASS
ASSURANCE_LEVEL         = DURABLE
VERDICT                 = FAIL
SPEC_REVIEW             = REVISE
BLOCKER_COUNT           = 1
SPEC_STATUS_AFTER       = proposed (NOT promoted to accepted)
OWNER_DECISION_REQUIRED = YES
NEXT_ACTION             = OWNER_DECISION
```

## 1. Key Answer: Parent Product Boundary Conflict?

**NO.** The bounded `BUSINESS`-only `workflow_timers` / `HR_ESCALATION_WAKE` / `/execution-unrunnable` mechanism does **not** conflict with `SVC_WORKFLOW_PRODUCT_BOUNDARY_V17` (including V6-inherited §2.2 `workflow-syntax timers / SLA orchestration`):

1. No `WAIT_TIMER`, `WAIT_EVENT`, or new node type is added to the definition graph (`TASK | TERMINAL` remains closed).
2. `nextEligibleAt` remains the sole time-eligibility projection for `DISPATCH_INTENT`.
3. Only `TimerKind::HrEscalationSla` has a writer on `main@9a2c191` (`assistance_transaction/write.rs:186`, cancelled on resolve at line 565); `HR_ESCALATION_WAKE` stays within the `workflow_outbox` operational recovery pattern with default-off `WORKFLOW_TIMER_ESCALATION_ENABLED=false`.

## 2. Formal Proof Verification Executed (2026-12-25)

```text
COMMAND = PATH="$HOME/.elan/bin:$PATH" python3 formal/timer_escalation/verify.py --lean "$HOME/.elan/bin/lean" --out /tmp/svc-timer-proof-check-20261225
RESULT  = PASS_CONDITIONAL_MODEL_PROOFS (theorem_count=71, axioms=["Quot.sound", "propext"])
```

## 3. Blocker Preventing Promotion to `accepted`

### Blocker 1 — `REPOSITORY_INVARIANT_VIOLATION`

- **SOURCE**: `.agents/protocol/SPEC_FORMAT_V0.md` §3 (Required sections), §5–§9 (`STATE-*`, `OBS-*`, `CLM-*`, `EVD-*`, `DEC-*`), and §13 (acceptance-readiness block).
- **COUNTEREXAMPLE**: `docs/specs/SVC_WORKFLOW_TIMER_ESCALATION_V1.md` (blob `d9e58702d507e88000c67c50b156f2a6756e8a30`) is a `proposal-1` draft (`## 3. 核心数据模型（草案）`) containing only 6 sections. It omits `Current State`, `Observations`, `Claims and assumptions`, `Evidence relations`, `Decisions`, `Alternatives and disposition`, `Migration, compatibility, and rollback`, `Open questions`, and the §13 readiness block. §5 also still uses future tense referencing `formal/reliability/WorkflowTimer.lean` instead of actual `formal/timer_escalation/WorkflowTimer.lean`.
- **IMPACT**: Promoting this exact blob directly to `status: accepted` violates `SPEC_FORMAT_V0.md`. Per governance rules, the Spec remains **`status: proposed`** pending revision and final-head recheck.
- **MINIMAL_CLOSURE**: Revise `SVC_WORKFLOW_TIMER_ESCALATION_V1.md` in a docs-only commit to (a) remove draft labels (`草案`), (b) add the required `SPEC_FORMAT_V0.md` §3 sections and §13 readiness block, (c) update §5 to cite `formal/timer_escalation/WorkflowTimer.lean` as a conditional symbolic model, and (d) record Owner acceptance metadata (`accepted_by`, `accepted_date`, `status: accepted`) after independent final-head recheck.

## 4. Non-Blocking Findings

### `SPEC_GAP` (3)
1. Narrow broad wording in §1 / `CTR-WTE-001` ("驱动一切 `BUSINESS` 业务定时事件") to *system-side operational watchdog/SLA-escalation timers*.
2. Document which `timer_kind` enum variants are wired (`HR_ESCALATION_SLA`) vs reserved (`STEP_SLA`, `WAITING_RESUME`, `OWNER_FOLLOWUP_DEADLINE`, `PERIODIC_CHECK`).
3. Clarify the separation between `workflow_timers` `EXHAUSTED` cap (`attempt_count <= max_attempts`) and `workflow_outbox` `HR_ESCALATION_WAKE` backoff / deterministic 4xx dead-lettering (`forum_sync.rs:1886-1890`).

### `FOLLOW_UP` (2)
1. Add `architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_11` to frontmatter.
2. Document optional dedicated `WORKFLOW_HR_ESCALATION_WAKE_URL` / `WORKFLOW_HR_ESCALATION_WAKE_*` auth env vars in `CTR-WTE-003`.

### `TOOLING_DEBT` (1)
1. Frontmatter conforms to `.agents/schemas/spec-frontmatter.schema.json`; update §5 example path to `formal/timer_escalation/WorkflowTimer.lean`.

## 5. Disposition

`SVC_WORKFLOW_TIMER_ESCALATION_V1.md` is intentionally kept at **`status: proposed`** in this branch (`docs/governance-closure-20261225`). No lifecycle promotion was performed with `BLOCKER_COUNT = 1`.
