# Sealed wake rollback and database disaster recovery

Scope is SVC_WORKFLOW_SEALED_WAKE_V1 §12 and CTR-CW-002 through CTR-CW-006. The operator retains existing release and installation controls. This procedure does not enable consumption, create a subscription or replay a command.

## Disable the consumer first

Freeze new source deliveries and subscription changes in scope. Require an idle service, matched live executable, release ledger and migration catalog, an independently verified OFF configuration and a current backup. The OFF configuration must also keep owner follow-up disabled. The database and system of record stay in place.

The installation adapter passes its read-only query and stop observation to the release library. Inventory is a single consistent snapshot. The wake ledger, subscriptions, admission holds and dedicated outbox need not be empty. Every ledger row must pair with its original subscription, acceptance and outbox. Created rows require the original successful command and initial event. Check the snapshot digest before stopping and after the switch, in addition to the existing business coordinates. Never clear, synthesize or requeue a row to make a check pass.

1. Persist the original binding, process identity, target and snapshot before issuing one stop. A timeout, non-zero exit or disconnect goes through the same reconciliation as success.
2. Require the prior process gone, both launch domains detached, no listener and no stray service process twice. If ambiguous retain the stop intent, do not issue another stop or start. A late detach requires a fresh guarded read of the same intent.
3. Revalidate, replace only the configuration with the pre-verified OFF version, record a unique bootstrap intent, and start once. A lost start acknowledgement permits only readback. Verify the new process, configuration, release identity, health, readiness, admission and unchanged original records. Never restore by re-enabling the consumer. A changed ledger is a reconciliation exception, not a reason to undo business data.
4. The same binary with consumption off is the normal safe state. It retains transactional enqueue. Keep source intake frozen until obligations and any new versions are reconciled. If binary rollback is essential, only use a reviewed mainline ancestor with the native wake implementation, identical retained migration history and all required permissions still denied. Use the existing release.sh deploy and verify operations with pinned preimage, service identity and the correct launch domain. Retain any separate runtime rollback dependencies in their required order. A catalog-only rebuild lacking wake support is ineligible.

## Full database disaster recovery

The pre-upgrade **db-53-native.dump** is a full custom archive at migration 53. It predates wake history. It is not a routine binary rollback or a way to rewind a live database. Subsequent writes, roles, filesystem configuration, credentials and external effects are not recovered from it. Keep a current full dump, its checksum and the latest independently available recovery logs. Without continuous WAL archives there is no point-in-time guarantee.

Verify the archive SHA-256 against its original custody record, inspect the archive list and versions, and provision an **empty, isolated** PostgreSQL 16 destination with compatible encoding, locale and extensions. No network listeners, applications, workers, scheduled jobs or external connections may access a restored copy. Supply an explicit private socket directory, port and isolated role. Check the destination identity, absence of listeners and free space. Never restore into the source or use a clean/drop option against a live database.

```sh
pg_restore --list "$ARCHIVE"
createdb -w -h "$PRIVATE_SOCKET" -p "$PORT_TAG" -U "$RESTORE_ROLE" -T template0 "$EMPTY_DB"
pg_restore -w -h "$PRIVATE_SOCKET" -p "$PORT_TAG" -U "$RESTORE_ROLE" --single-transaction --exit-on-error --no-owner --no-privileges -d "$EMPTY_DB" "$ARCHIVE"
psql -XqAtw -h "$PRIVATE_SOCKET" -p "$PORT_TAG" -U "$RESTORE_ROLE" -d "$EMPTY_DB" -v ON_ERROR_STOP=1 -c "BEGIN READ ONLY; SELECT version,success,encode(checksum,'hex') FROM _sqlx_migrations ORDER BY version; ROLLBACK"
```

Require every migration successful and each SHA-384 equal to the corresponding SQL file from the approved archive version. Verify constraints, command/event references, custody, delivery and any wake pairing on the recovered copy. Restore production role grants only from a separately verified authorization source. Discard failed scratch targets. Keep the source intact, reconcile all later commits and external effects against a current snapshot or verified logs, and require separate disaster-recovery authorization before promotion. Use only the native migration runner on an appropriately isolated successor. Never invent a later command or insert migration rows by hand. If reconciliation is incomplete, retain the newer authority and stop promotion.
