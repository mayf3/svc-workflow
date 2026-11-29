# Wake PR #142 final evidence index (2026-11-29)

This directory makes the final execution receipts and the future-defer regression assets retrievable from the repository. Raw PostgreSQL logs are intentionally not copied here; the hash table below binds the exact local files, and every runner needed to reproduce a run is committed in this directory.

Source coordinates: PR #142 base `c50ab2ac98decceaa26138a282c34dd92ede0ddc`; reviewed code head `a22a0180ebf0775d42f9e54f09eed33a2de9ed25` (tree `937755be87f9b0fe7e8319c4649067e9c13a8b99`); final documentation head `56bbd1bba4bc26beea966dce37e75744b7ef8a04` (tree `2b32e3ede655bc848f93434eaa07328599ba1af1`). All runs used a disposable loopback-only PostgreSQL 16.16 (Homebrew) cluster created by the committed runner; cargo 1.98.1, rustc 1.98.1.

## Attribution table

| Run | When (local) | Source coordinate | Overlay / patch | Result | Committed evidence | Raw logs (local, hash-bound) |
|---|---|---|---|---|---|---|
| Historical execution | 2026-11-27 | execution checkout `c50ab2a`; 470-input manifest `8d9b0917…` matches final head 470/470 | none (candidate tree) | codec 2/2, PG 17/17 | `docs/evidence/wake-formal-20261127/candidate/` (pre-existing) | local bundle `svc-wake-pr142-20261128.we8KZl/binding/` |
| Exact-head rerun | 2026-11-28 23:24-23:26 | clean checkout `a22a0180`; same 470-input manifest `8d9b0917…` | none | codec 2/2, PG 17/17 | `exact-head-rerun/` | `svc-wake-pr142-20261128.we8KZl/binding/candidate/` |
| HTTP 403 supplement | 2026-11-28 23:26-23:28 | `a22a0180` + test-only overlay | one test file modified (469/470 identical) | 1/1: one rejection audit, zero receipts, counts `[1,1,0]` | `denial-403/` | `svc-wake-pr142-20261128.we8KZl/binding/denial/` |
| Lock-wait window 1 | 2026-11-28 23:27 | `a22a0180` + test-only overlay `e099fe4a…` | lock-wait probe test file | 3/3 (already-due control, still-future control, crossed case) | `lock-wait/` | `svc-wake-pr142-20261128.we8KZl/lock/run-1/` |
| MVCC window 2, run 1 (superseded) | 2026-11-29 06:48 | `a22a0180` + earlier overlay `b5132346…` | 4 probe tests | 4/4; retained only as provenance | `mvcc/run-1-regression-receipt.superseded.json` | `svc-wake-pr142-final-20261129.NDfQsD/mvcc/run-1/` |
| MVCC window 2, run 2 (authoritative) | 2026-11-29 06:49-06:52 | `a22a0180` + final overlay `7640ea7c…`; runner `8ba41d5d…`; verifier `13977784…` | 4 probe tests | 4/4 verifier pass; both `cross-before-commit` cases show key regression | `mvcc/` | `svc-wake-pr142-final-20261129.NDfQsD/mvcc/run-2/` |
| Final-head regression | 2026-11-29 08:43-08:46 | final head `56bbd1b`; same 470-input manifest `8d9b0917…` | none | codec 2/2, PG 17/17, sources unchanged | `final-head/` | `svc-wake-pr142-finalhead-20261129/` |

## Hash bound to the raw logs and the current files

Raw logs (not committed; exact files at the local bundles above):

| Artifact | SHA-256 |
|---|---|
| Window 1 `run-1/wake-lock.stdout.log` | `4f72d20b478446ce65e287828eb29ac465cf46d1a7cdd2fb6eb2a82ffb6b4f0b` |
| Window 1 `run-1/postgres.log` | `c186e6f87a713b53333d9d61063473e8e70358a4ed24d0e6bed6cbde007b95e5` |
| Window 1 `run-1/regression-receipt.json` (copy committed) | `759cc8030b4fd48be8992eeba104ffb2a252c93fac14f1ed4f427eae4778dced` |
| Window 2 `run-2/wake-mvcc.stdout.log` | `801d2c66c08cac61da7ab19dacad1ca9125a7f31fd9a75d0752cc0517a2c20ce` |
| Window 2 `run-2/postgres.log` | `37d094ac97346fa8ce72906bd3c8e6eda2d8d0730faf81d7cb7ede9f3eed0b30` |
| Window 2 `run-2/regression-receipt.json` (copy committed) | `e5b921a0e7e951381b5a5e7803aecdac442bfbe869fc467c4cbfdf86b8b17307` |
| Window 2 `verified-mvcc-observations.json` (copy committed) | `b8913c9e84bc90d72ba6f1191d27730243c082a63fcbd0a3a64020d82e919c72` |
| 403 `denial/regression-receipt.json` (copy committed) | `bf2c5b2334802264e19258f1891f7e393d40cf85e1b12ab6398da124ac1e71d0` |
| 403 `denial/postgres.log` | `c4b7817381cf28e6dde33e65672da70f640a302f6fd997844042b98fa0bd7eb6` |
| Exact-head rerun `candidate/regression-receipt.json` (copy committed) | `6b88f810ea69843a28ef280386b388a953ec053896260e6e422628517bd7e416` |
| Final-head `regression-receipt.json` (copy committed) | see `SHA256SUMS` |

The final-head receipt's `source_manifest_sha256` is `8d9b091703e4157dcc6c408e5e2e1588bb2e2cbcdd7146bfc618cab6cd329452` — the same manifest as the historical execution and the exact-head rerun, because no code/compile input changed across those heads.

## Reproduction

- Wake codec + Visit Activation regressions: `python3 scripts/run_formal_regressions.py --postgres-bin <pg16>/bin --cargo <cargo> --suite wake --out-dir <new-empty-dir>`.
- Lock-wait window: `python3 lock-wait/run-lock.py` with that runner's interface (see the committed script); verifier `lock-wait/verify-observations.py`.
- MVCC window: `python3 mvcc/run-mvcc.py` (runner interface in the script); verifier `mvcc/verify-mvcc-observations.py <out-dir>`.
- 403 probe: `python3 denial-403/run-observed-denial.py` (runner interface in the script); compiled provenance in `denial-403/compiled-provenance.json`.

## Boundaries

- Test overlays are test-only; production SQL and the product tree are unchanged. The MVCC "post-lock wall clock" variant is a writer-session-only shadow; production `now()` is unchanged.
- Feed response bodies are evidenced by harness stdout plus PostgreSQL statement-log ordering; PostgreSQL logs statements, not result sets.
- The future eligibility values in window 1 and window 2 are labeled test fixtures; no production `SCHEDULER_DEFER` writer is claimed.
- No production database, service, scheduler state, or deployment was touched.
