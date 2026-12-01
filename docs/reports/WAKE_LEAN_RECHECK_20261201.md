# Wake Lean recheck — 2026-12-01

## Outcome and exact source

The existing verifier was executed again against a clean, detached snapshot of
the current integration source
`svc-workflow@0c8eca195aafa54b8ae73a0050f26de4dd4fd9f3`.
The result is **PASS_CONDITIONAL_MODEL_PROOFS**. This is fresh executed evidence,
not a copied historical PASS or a new proof of the full workflow system.

The Owner authorized direct fixes and verification following the workflow audit;
root delegated this isolated proof recheck. The source snapshot was read-only.
Generated evidence was written to a separate worktree. No production operation,
database access, source-model edit, central primitives edit, or governance edit
was performed. The evidence records the actual source snapshot, not the later
documentation commit that stores the receipt.

## Executed verification

The machine already had the required toolchain; no download was necessary.
The direct binary was used rather than an elan proxy that could select or fetch
a different version:

```bash
python3 formal/wake/verify.py \
  --lean /Users/yanfenma/.elan/toolchains/leanprover--lean4---v4.19.0/bin/lean \
  --out /Users/yanfenma/workspace/worktrees/svc-workflow-authority-closure-20261201/docs/evidence/wake-lean-recheck-20261201
```

The command ran in the isolated snapshot
`/Users/yanfenma/workspace/worktrees/svc-workflow-lean-recheck-20261201`.
The existing verifier copies only the registered Lean sources into a fresh
temporary build directory, clears ambient Lean paths, builds both modules,
then runs its generated compiled-environment and axiom audit. It does not
reuse repository `.olean` files or run Rust/SQL/runtime tests.

| Observation | Executed result |
| --- | --- |
| Receipt time | 2026-12-01T09:33:32.438232+00:00 |
| Toolchain | Lean 4.19.0, arm64-apple-darwin23.6.0, commit 6caaee842e94, Release |
| Explicit theorem inventory | 44: WakeReceipt 21, WakeDurability 23 |
| Safe compiled logical declarations audited | 828 |
| Compiled theorems audited | 328, including generated declarations |
| Actual transitive axioms | `propext`, `Quot.sound` |
| Module builds and generated audit | All three commands exited 0; no stderr |
| Source binding | Six model/verifier files and eight implementation/authority context files hashed before and after |
| Working tree | Clean at run; source snapshot remained unchanged afterward |

The compiled audit also lists 758 unsafe and two partial compiler helper
declarations separately. These are exclusions from the safe logical-declaration
inventory, not extra proved theorems. The verifier refuses to exclude a theorem
and rejects an unapproved transitive axiom. The 328 compiled theorem declarations
and 44 explicit theorems must not be advertised as that many distinct production
guarantees.

Raw fresh evidence is retained in
[`verification.json`](../evidence/wake-lean-recheck-20261201/verification.json)
and [`axioms.txt`](../evidence/wake-lean-recheck-20261201/axioms.txt).
The prior `formal/wake/evidence/` receipt was not overwritten.

## What the successful check establishes

| Existing formal slice | Implementation context bound by the receipt | Remaining obligation |
| --- | --- | --- |
| Typed Applied / NoOp replay and repeated same-request preservation | `wake_transaction.rs` replay codec and transaction path | Actual JSON parsing, transaction execution and request-scope checks |
| Five typed deterministic rejections, original-cause binding | Wake replay decoder; `application/workflow_instance/idempotency.rs` | Canonical request hashing, collision resistance, real rejection reachability and authorization |
| Rejection staging and commit / rollback / unknown observations | `wake_transaction.rs::deterministic_failure`; HTTP/domain error mapping | SQLx/PostgreSQL commit, crash and network behavior |
| Visit/activation resolution and successful Wake effects | `activation_facts.rs`; Wake application and transaction path | Actual resolved-binding, locking, unique-constraint and MVCC conditions |

The named authority context is the accepted
`SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3` (CTR-VAI-008 / CTR-VAI-014) and
`POSTGRES_STORAGE_CONTRACT_V0_3`; their exact bytes are in the receipt's
implementation-context hashes. Hash equality fixes the reviewed coordinates;
it is not a refinement proof from Rust or SQL into Lean.

The proof assumes one atomic serialized transaction after valid instance /
activation resolution. IDs, times and request hashes are symbolic. The
durability model explicitly distinguishes possible committed and rolled-back
realities behind an unavailable response; it does not discover which reality
occurred in a live database. Scope, roles, visibility, SQL constraints, crash
recovery, cause canonicalization and actual JSON decoding remain implementation
and environment obligations.

These files contain no fairness, scheduler capacity, consumer coverage,
infinite-execution, deployment, or eventual business-completion theorem. The
new Core admission-order repair therefore has a separate conditional
mathematical review and tests; this Wake proof result does not certify that
JavaScript change. No disconnected new Lean model was added to imply otherwise.

## Reuse boundary

The result is bound to the clean source snapshot and its 14 recorded inputs.
A later integration head may reuse this result only after checking the affected
model and implementation-context bytes. A relevant change invalidates that
reuse and calls for the existing verifier and affected implementation evidence
to be run again. A receipt-only commit does not change the proved source.
