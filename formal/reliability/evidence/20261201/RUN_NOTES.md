# Verification run notes — 2026-12-01

## Successful evidence

`verification.json` records a complete successful run from clean source commit
`dca74f25ea5d477b5c78eb84bae8a157b4c1bff3`, before this evidence-only commit.
All seven recorded commands exited 0. Lean 4.19.0 runs with `-j1`; the 180-second
per-command timeout and strict axiom policy were not relaxed. The actual Python
and Lean version strings, commands, source identities and all compiled declaration
audits are in the JSON receipt. There are 37 authored model theorems and 9 generated
binding theorems; the previous 44 wake theorems are excluded from those counts.

## Earlier failed attempt, retained honestly

A clean run of superseded local source commit
`e4664a251320e472131cfd01088f3fde60fe626d` compiled the three proof modules, then
failed while executing this final audit command without a thread limit:

```text
/Users/yanfenma/.elan/toolchains/leanprover--lean4---v4.19.0/bin/lean -DwarningAsError=true AxiomAudit.lean
subprocess.TimeoutExpired: ... timed out after 180 seconds
outer command exit code: 1
```

No PASS receipt was emitted for that failed attempt. A read-only process check
observed the audit process still waiting with low CPU; the underlying cause was
not established. The verifier was changed to use one Lean worker (`-j1`), keeping
the same proof source, axiom policy and timeout. The full rerun passed; the source
commit was then finalized, and the clean run recorded here passed again. The
successful receipt does not turn the earlier timeout into a successful run.

## One negative-control label clarification

The JSON test label `active_phase_is_hidden_in_false_branch` describes a purely
structural mutation inserting `if false { return ... }` before the original page
statement. Its accurate interpretation is `inserted_conditional_phase_control_flow`:
the original page remains reachable, so this is a fail-closed token-context
control, not a semantic starvation counterexample. No liveness claim relies on
that mutation. Separate `producer_hidden_after_return` and
`producer_hidden_in_false_branch` controls do make the actual producer unreachable
and are rejected. The proved `restart_every_pass_can_starve_the_tail` theorem is
the model's explicit starvation counterexample.

## Limits

This run proves the stated conditional models and checks the selected source
adapter. It does not prove complete Rust/SQL/PostgreSQL refinement, deployment,
applied production migrations, successful business effects, wall-clock bounds,
or progress through arbitrary repeated restarts or permanently blocked queries.
See `../../README.md` for exact premises and source mapping. No production
operation or new acceptance/termination receipt was performed or fabricated.
