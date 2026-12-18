# Owner Follow-Up Formal Model (`formal/owner_followup`)

Pinned Lean 4.19.0 model and compiled-environment axiom audit for `OWNER_FOLLOWUP` (`CTR-OF-005`, `CTR-OF-006`, `CTR-OF-007`) bound to `src/domain/workflow_instance/owner_followup.rs`.

## Proved Safety Properties (`OwnerFollowup.lean`)

1. **Irreversible `GOV_REQUIRED` Handoff**: Once solidified, `planProgress` never allocates a new round or returns to `PENDING`/`WAITING`, and `acknowledgeCurrentRound` never reverts `GOV_REQUIRED`.
2. **Fixed Deadline Precedence & Clamping**: `nextCheckAfter` never exceeds `deadlineAt`; at or after `deadlineAt`, both `effectiveObligationAt` and `planProgress` solidify `GOV_REQUIRED/DEADLINE` with `nextCheckAt = none`.
3. **Strict Round Budget (`1..=3`)**: Every round allocated by `planProgress` satisfies `1 ≤ round ≤ 3`.
4. **Unresolved-Delivery Non-Duplication**: While `unresolvedForCurrentOwner = true`, `planProgress` never allocates a new round key.
5. **Owner / `eligibility_epoch` Fence (`A -> B -> A` Non-Revival)**: Epoch mismatch breaks `ownerFenceMatches` and `roundFenceMatches`; frozen rounds never pass the fence and cannot be claimed.
6. **Per-Round Delivery Cap & Lease Cap**: `claimDelivery` enforces `attemptCount ≤ 3` and `lease ≤ 30s`; failing the 3rd attempt transitions strictly to `EXHAUSTED`; unattempted rounds cannot be ACKed and ACK is idempotent.
7. **CTR-OF-006 Projection & Gap Priority**: Mismatched coordinates are invisible; authority mismatch hides `ownerFollowup` and surfaces `AUTHORITY_MISSING`; gap priority strictly enforces `AUTHORITY_MISSING > DELIVERY_UNKNOWN > SOURCE_UNVERIFIED > NO_DISPOSITION`.

## Verification

```bash
python3 formal/owner_followup/verify.py --lean lean --out /tmp/owner-followup-evidence
```

## Explicit Abstraction Boundaries

- Conditional model proofs, not a Rust/SQLx/PostgreSQL refinement theorem.
- Timestamps, coordinates, principals and epochs are modeled as symbolic `Nat` values.
- HTTP transport, JWT/token refresh, JSON canonicalization and SQL lock/MVCC isolation remain implementation obligations covered by unit/integration tests.
