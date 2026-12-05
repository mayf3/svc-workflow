# Reliability proof slice

This directory proves the retry arithmetic and the Owner obligation producer's
bounded keyset traversal introduced by the unattended reliability work. It adds
verification only: no service behavior, authority acceptance, production action,
or completion receipt is introduced here.

## Scope and authority

The implementation reviewed by the adapter is Svc PR143 source
`d7f76817f7f5248a3da4907d841fc1efcc3f1f34`. The task is the user's explicit
continuation to repair formal proof and implementation alignment. Its route is
REUSE / BRIEF / DURABLE / IMPLEMENTATION verification, under the existing local
governance. The governing context is
`SVC_WORKFLOW_EXECUTION_CONTROL_V3` (including CTR-SWEC-002's retained backoff)
and `SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3`; the storage contract provides
schema context. Their existing acceptance and effectiveness conditions are
preserved. Neither this README nor a verifier PASS supplies a missing authority
acceptance or proves a production obligation completed.

The models cover two narrow claims:

1. For the entire signed-i32 input domain, the actual retry increment, saturated
   persisted counter, clamped exponent, and delay remain within their intended
   numeric bounds. For nonnegative prior counts the delay equals the uncapped
   exponential followed by a 600-second cap.
2. A target continuously present in independently sampled candidate sets from a
   fixed finite ordered key universe is selected within a bounded number of
   **completed successful page transitions**, provided the cursor continues from
   the previous transition. Each transition takes at most two bounded pages.

These are conditional mathematical proofs with a restricted source adapter.
They are not a full refinement proof of Rust, SQLx, Tokio, PostgreSQL, business
authorization, or successful materialization. The existing 44 wake proofs are
not part of this directory's new theorem count.

## Reproduce

Use Python 3.10 or newer (stdlib only) and Lean **4.19.0**:

```sh
python3 formal/reliability/verify.py --lean /path/to/lean --out /tmp/reliability-proof-evidence
```

On the reviewed development Mac the Lean path is:

```text
/Users/yanfenma/.elan/toolchains/leanprover--lean4---v4.19.0/bin/lean
```

The single command checks the source binding, runs positive and negative
controls, generates Lean definitions from the actual SQL arithmetic AST, makes
a clean temporary Lean build with warnings as errors and one worker (`-j1`), and audits transitive
axioms of every safe compiled declaration in all three modules. It also audits
every named theorem individually. `sorry`, `admit`, `native_decide`, source
axioms, unsafe/partial source definitions and proof-source metaprogramming are
rejected. Only `propext`, `Quot.sound` and `Classical.choice` are permitted axiom
dependencies; compiler-generated unsafe/partial helpers are listed separately,
and no theorem can be excluded. The audit metaprogram belongs to the reviewed
verifier, not the proof modules.

Outputs include `verification.json` (exact commands, exit codes, tool versions,
theorem inventory and source hashes), `source-binding.json`,
`negative-controls.json`, `SourceBindings.lean`, `AxiomAudit.lean`, and
`axioms.txt`. Proof, implementation, and authority-context hashes must remain
unchanged before and after a run. Hashes identify inputs; they are not used as a
substitute for the structural and mathematical checks below.

## Retry arithmetic

For prior counter `a`, the model defines:

```text
widenedIncrement(a) = a + 1
nextCounter(a)      = min(a + 1, 2147483647)
clampedExponent(a)  = min(max(a + 1, 0), 10)
delay(a)            = min(2 ^ clampedExponent(a), 600)
capReached(a, cap)  = cap <= a + 1
```

`RetryArithmetic.lean` proves that signed-i32 input implies the widened
increment fits signed i64, the persisted counter fits signed i32, and the counter
never decreases. Below INT_MAX it increments exactly; at INT_MAX it saturates.
For every mathematical integer, the exponent lies in 0..10, the power *before*
the outer clamp lies in 1..1024, and the delay lies in 1..600. Thus the outer cap
is not being used to justify evaluating an unbounded intermediate power.

For negative legacy counters the delay is one second. For nonnegative counts
0..8 it is exactly `2^(a+1)`; from prior count 9 onward it is 600. A theorem for
all nonnegative `a` establishes equality to `min(2^(a+1), 600)`, not just equality
at sampled boundaries. Cap comparison before saturation is equivalent to
comparison against the persisted counter for every representable signed-i32
cap. The adapter also protects the no-cap `ELSE dead_lettered_at` branch and the
pending-row guard in the complete UPDATE.

The model deliberately proves `nextCounter(INT_MAX) < INT_MAX + 1`: the stored
counter is a saturated lower bound at that point, not an exact unbounded attempt
count. Proving numeric safety does not decide the acceptance meaning of that
telemetry. The proof covers the actual implementation's arithmetic without
rewriting the governing requirement to conceal this distinction.

The reviewed schema source `migrations/0027_execution_control_v1.sql` declares
`workflow_outbox.attempt_count INT NOT NULL DEFAULT 0`; the repository migration
search found no later alteration of that column at the reviewed head. Its bytes
are retained as supporting context in the receipt. Application of migrations to
any live database is not established by this proof run.

The source adapter parses both actual `mark_attempt_failed` and
`mark_dead_lettered` UPDATE statements, checks the widened/saturated counter AST
and the retry delay/cap AST, and checks the exact update target, write set,
parameter bindings and surrounding async function structure. It evaluates the
actual AST at INT_MIN, -2, -1, 0, 8, 9, 1023, INT_MAX-1 and INT_MAX. It then emits
mathematical Lean definitions from that parsed AST and kernel-checks equality to
the proved model for all inputs. SQL casts are erased in this mathematical
projection; the separate full-domain range theorems justify those particular
casts on signed-i32 inputs. PostgreSQL's numeric implementation, overload
resolution, time arithmetic and transaction semantics remain trusted execution
semantics. This run does not invoke a database.

## Owner page transition and progress proof

Keys are order-preserving natural-number ranks in a fixed finite UUID universe
`0..B`. Each candidate list represents the matching rows of one SQL read before
applying the cursor and LIMIT, in nondecreasing key order. Duplicates are allowed:
`ORDER BY` is not incorrectly treated as a uniqueness proof. For the tracked
intent, selecting its key is the theorem's observable event.

The actual transition has two independently sampled inputs:

```text
firstPage = take(limit, filter(key > cursor, firstRead))
page      = if firstPage is empty and cursor exists
            then take(limit, wrapRead)
            else firstPage
next      = last(page), or None for an empty page
```

With no cursor the filter accepts all keys. The first query and optional wrap
query are independent PgPool reads; the proof makes **no common-snapshot
assumption**. If no wrap is performed, the unused second sample can be chosen
arbitrarily to satisfy the model premises and imposes no extra database read.

For target `t`, define the positive rank:

```text
R(None)   = t + 1
R(Some c) = t - c                 when c < t
            B - c + t + 1         otherwise
```

`missed_target_strictly_decreases_rank` derives `R(next) < R(cursor)` from the
defined transition, positive limit, sorted/bounded candidate samples, target
presence, and the fact that the returned page missed the target. Rank decrease
is a conclusion, never an assumed scheduler-fairness premise.

For a nonempty first page, the last key is strictly above the cursor. If the
cursor is below the target and the prefix missed the target, ordering plus the
missing-target fact makes the last key strictly below the target. If the first
page is empty, target presence in the first sample implies the cursor is at or
above the target; target presence in the independent wrap sample then gives a
nonempty prefix whose last key is below the target when it misses. Each case
strictly lowers the positive rank. This reasoning works with nondecreasing
lists, even if a query produces duplicate keys.

`target_selected_within_initial_rank` proves an occurrence before the initial
rank number of completed transitions by induction on the actual cursor
recurrence. `target_selected_within_finite_universe` uses `R <= B+1` to obtain a
selection in the first `B+1` completed transitions. If an N-key universe is
ranked 0..N-1, this is at most N transitions. The bound is deliberately
conservative and is not asserted to be `ceil(N/64)` for changing candidates.

Candidate membership may change between reads and passes, and new low keys may
appear within the chosen finite universe. The target must remain eligible in
each used read. Additional model vectors cover a failing first 64 rows followed
by row 65, low-key insertion followed by wrap, and different first/wrap samples.
A separate proved counterexample shows that resetting the cursor on every pass
can forever omit row 65; restart fairness is not silently claimed.

## Actual source mapping

| Slice | Executable binding |
|---|---|
| Failure/dead-letter settlement | Complete active functions and both UPDATE ASTs in `src/store/postgres/outbox.rs`; bigint before addition, int after saturation, exponent clamp before POWER, 600-second cap, cap comparison and no-cap retention |
| Shared page helper | Entire `page` body; first read with current cursor, one optional read with None, awaited errors, last-row cursor assignment before return |
| Actor mismatches | `i.intent_id > $2`, actor then after bindings, ascending `i.intent_id`, LIMIT 64, `cursor.actor_mismatches`, tuple key `row.0` |
| Retirement intents | `i.intent_id > $1`, after binding, ascending `i.intent_id`, LIMIT 64, `cursor.retirements`, tuple key `row.0` |
| Retired children | `i.intent_id > $2`, actor then after bindings, ascending `i.intent_id`, LIMIT 64, `cursor.retired_children`, tuple key **`row.1`** (not the workflow ID) |
| Pending intents | `intent_id > $1`, after binding, ascending `intent_id`, LIMIT 64, `cursor.pending`, scalar UUID key |
| Phase/caller wiring | All four active page calls, returned variables consumed by their processing loops, exact reviewed surrounding phase bodies, four independent cursor fields, configured wrappers |
| Production loop | Actual Owner producer block and complete surrounding `main` body in `src/main.rs`; one cursor initialized outside the repeated loop, mutable with-cursor call inside, interval/error handling retained |

`binding-contract.json` stores the reviewed complete token context of selected
functions, with SQL slots abstracted; opaque eligibility/projection prefixes are
also retained. Verification never regenerates this contract automatically.
Changing business context requires reviewing it and explicitly updating the
contract; accepting a new hash cannot make an unparsed arithmetic or keyset
change pass. The restricted lexer distinguishes actual code from comments and
strings, locates the active top-level functions and page calls, and rejects
unsupported structure. It is trusted adapter code, not a general Rust parser.

The executed negative controls remove widening, change saturation/exponent/delay
bounds, remove retention/row guards, change each of the four keyset predicates,
orders and limits, swap bindings and cursor tuple keys, reuse cursors, add
unbounded wrap, suppress cursor advancement, reuse the old cursor on wrap,
change phase control flow, move the cursor inside the production loop, and call
the fresh-cursor API. Additional controls disable a selected function through
conditional compilation or place the producer after a return/in a false branch.
Correct SQL in a comment or unused constant does not make
bad active SQL pass. A whitespace-only SQL change remains a positive control.

## Premises that remain operational obligations

- PostgreSQL must execute the checked comparison/order/LIMIT semantics over
  signed-i32 counters and the same ordered UUID keys represented by the model.
  Full SQL, Rust, module resolution, build configuration and dependency semantics
  have not been proved in Lean.
- A particular target must remain eligible in each used read. The finite key
  universe used for a useful bound must contain all keys observed during the
  proof interval. There is no fixed useful N bound for unrestricted arrivals
  outside that universe.
- The process must continue completing successful page queries, and must retain
  the resulting cursor between those transitions. An error before cursor update
  contributes no transition. Item/phase errors after cursor update can coexist
  with progress; the theorem claims selection, not successful side effects.
- The production block retains state across iterations of one process, not
  across restarts. Dependency hangs, permanent query failure, scheduler stoppage
  and repeated restart before the tail are outside the progress conclusion.
- Actor selection, ownership, atomic/idempotent materialization and preserved
  responsibility remain their existing implementation/spec obligations. Their
  reviewed token context is bound here but their semantics are not newly proved.

The earlier isolated PostgreSQL Owner 45/45, outbox 9/9 and pagination 1/1 results
belong to the implementation review recorded in
`docs/reports/UNATTENDED_RELIABILITY_20261201.md` and its evidence manifest. They
support those concrete cases; they are not claimed as fresh tests by this
verifier and do not replace the universal conditional proofs above.
