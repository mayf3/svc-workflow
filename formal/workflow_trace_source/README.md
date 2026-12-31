# WTI/1 isolated Svc source, catalog version 2

[Scope and acceptance plan](../../docs/reports/WORKFLOW_TRACE_SOURCE_EVOLUTION_V1.md).
This directory checks the concrete premises of the cross-source model.
The offline check has no network, service, database, or Rust dependency.

```sh
python3 -IB formal/workflow_trace_source/verify.py
cargo check --locked --bin svc-workflow
cargo build --locked --features wti-isolated --bin wti-svc-isolated
cargo test --locked --lib --features wti-isolated -- 'wti::storage::tests' 'wti::verify::birth_tests' 'wti::serial::tests' 'application::trace_admission::tests'
```

With dependencies already cached add `--offline` to the Cargo commands.
Only on an approved disposable host with native PG16, the full CI test
invocation is the following. Tests allocate one new private cluster at a
time and discard it. No connection string is consumed.

```sh
cargo test --locked --features wti-isolated --lib -- 'wti::' 'application::trace_admission::tests' --test-threads=1
```

## Evidence and changes

- The reviewed [storage inventory](../../src/wti/storage.json) lists every
  migration byte digest, every public table and each captured key.
  The offline check compares it against DDL, the independent ledger and
  guard installation. Runtime checks separately inspect SQLx's loaded
  bytes, its applied history, actual catalog and grants. The 0053 credit
  insert is captured and paired even though the Rust writer has no SQL
  statement for it.
- `reviewed.json` records the reviewed detector inputs, including the private
  PG16 adapter shared with Auth, and counts of static native SQL write sites
  by table and operation. These counts only flag changes for review. Comments,
  formatting and generated SQL can make static counts ambiguous. The runtime
  fence and independent denominator remain required.
- For any mismatch, review the new operations, including triggers, against
  the accepted scope. Document the disposition, exercise at least one
  success and one refusal, and review the corresponding producer, projection,
  consumer and coverage checks together before advancing the reviewed file.
  Do not automatically refresh digests. A changed wire meaning requires new
  version coordination and governance preflight.
- The `workflow-trace-source` job enforces the offline gate and executes
  the isolated PostgreSQL tests under the normal PR and main triggers.
  Cross-repository creation, model calls and end-to-end release require a
  separate, version-matched run. No activation or access to a shared database
  is granted here.
