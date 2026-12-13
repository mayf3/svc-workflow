# Native Svc exercise

This is the isolated host fixture for ACC-OC-003, ACC-OC-007 and the Svc part of ACC-OC-008. It follows [the controlled plan](../../../docs/reports/obligation-continuity/PLAN.md). It never runs a daemon, connects to a configured DSN, sends an outbox entry or contacts a workbench, platform or person.

## Reproduce

From a short, private macOS checkout with Python 3.15, Rust, Homebrew PostgreSQL 16 and a populated offline Cargo registry in a private `target/cargo` directory, run the following command. The local Git store must contain the accepted Svc base `bac87deb34f6a3c2ba800cdf750134c46d5fa3d0`. The Unix socket path, including the generated directory under `target`, must fit in 103 bytes.

```sh
umask 077
python3 -B -m formal.continuity.native.check > target/oc-native.json
```

The command emits one JSON report. It runs the positive path, two client deaths after native commits, a separate four-case hold, a legal Owner remedy with no predecessor delivery, a partial delivery that must leave all four cases unopened, historical visibility forks and concurrent creation controls. Each group uses a fresh PG cluster. Recovery here keeps the cluster and test supervisor alive while a client dies. An infrastructure outage or a physical PostgreSQL recovery is outside this experiment.

## What runs

- The offline build archives the pinned Svc code, helpers and migrations. It checks the digests of the [redacted fixtures](../../unattended/commitments/definitions.json) and the older harness. The test crate adapts its seed helper for one Domain and shares one published distribution DefinitionVersion across two roots. The original graph, schemas and role descriptors are unchanged. All identities, role grants, recipient scopes, payloads and approval data in this exercise are test data. The stored Git, platform and approval fields in sample submissions are schema controls only.
- A private Unix socket, a non-superuser fixture role and a sandbox isolate each native process. The native admission client can use its own ephemeral loopback directory stub. No production HTTP authentication, real subject, live permission or credential is involved. The exercised boundaries are the Svc application, query, transaction and persistence layers. The PG-only test schema `oc_lab` holds pre-request observations, fixture delivery digests and the separate controlled equivalence-key experiment. No service migration is added.
- The four goals are configuration at `done`, article at `approval`, and distributions `fixture-a` and `fixture-b` at `done`. The distribution creators are distinct. Per the pinned graph, their current executor and authorized Owner coincide. Svc checks the original request, refusal of ordinary progress and stock adoption, Owner action, receipts, Events, current activation, SWEC-010 DTO and each primary transition. An independent read-only SQL transaction checks versions, actor, visit chain, payload digests, platform, command IDs and zero outbox attempts.

## Host interface

`with laboratory(verify) as lab` binds one trusted in-process test verifier. `lab.open(deliver=callback)` records all four original due items and baselines before requesting assistance. The callback receives each planned row and returns a distinct lowercase SHA-256 of its independent test receipt. An invalid callback result stops the batch before any request. `lab.planned()` can reread this checkpoint. Calling `lab.open()` without the callback is a no-delivery control.

`lab.read()` returns the four rows in fixed order. `due` is the original active due item or null. `detail` is a limited projection of the original actor's actual authorized response. Historical readers retain only the public summary. `current_due` and `current_detail` describe the current visit and its assignee when present. SQL separately observes `current_visit`, the original `visit`, `case`, graph identifiers, `request`, `resolution` and the ordered `submissions` trail. The `resume` DTO is present only while the original visit is current and its eligible case has been resolved.

`lab.resolve(i)` and `lab.advance(i)` call `verify(i, phase, row)` for the current original. The trusted verifier owns the external evidence check. It returns the independently verified receipt digest or `None`. The host checks the snapshot again and binds an accepted digest to the native idempotency key. Resolution preserves the original visit. Advancement also requires a recorded delivery and uses the current authorized actor at each graph step. A digest alone cannot establish its issuer, predecessor settlement, Core admission or business acceptance. The standalone test uses a synthetic authority. The integrated experiment supplies its own Core and host checks.

`controls()` uses two additional private clusters. One forks the same history and compares actual restricted response bytes after different operations. The other compares the HUMAN-only pool, incomplete filters, an exact-reference race and distinct aliases. Only the controlled provider serializes the full equivalence key across its two writers. Native raw-string uniqueness alone admits both aliases. This grants no production creation authority.

## Optional source-bound repair

Before opening the cohort, the trusted host can call `lab.bind_source(sha, url, test_receipt)` once. It must have verified the exact Svc commit and PR association, remote state, successful tests and the JSON receipt outside the adapter. This offline fixture checks a full local commit object, the exact repository PR URL format and the digest shape. It never queries a remote. An invalid binding blocks opening and cannot silently fall back to structural sample data.

For the repair root only, `source_binding` contains `sha`, `url` and `test_receipt` on the registered plan and all subsequent rows. The existing `step_2` and `step_3` schemas receive these values and one reference bound to the repair root, its original visit, the exact commit and the receipt SHA-256. Before submitting the final step, the driver reads the producer's actual committed Submission, Event and command receipt. Each of the two SQL-derived trail entries exposes its own `source_binding` and `evidence_ref`. Other entries have null fields. The outer `test_receipt` on a trail entry separately records the host's authorization for this simulated advance.

The standalone `source_control` uses the Svc code archived from the local PR 160 merge and the SHA-256 of the report's actual `positive` object, serialized as UTF-8 with Python `json.dumps(sort_keys=True, separators=(",", ":"))`. It exercises source association and substitution refusal. It makes no external PR, release, deployment or business acceptance claim. The separate unbound `positive` graph remains a structural control.

## Optional article upgrade in the same cluster

After `lab.open()`, `lab.upgrade_read()` returns `None` for the original article v9 alone. Call `lab.publish_upgrade()` to publish the pinned article v10. Both methods require an opened cohort. Publication and subsequent reads return the same verified dictionary. Publishing again preserves all three original command IDs. A partial publication, extra version or missing receipt fails verification.

The four business roots use the original test seed. Only slot 1's definition receives a new version. The synthetic Domain Owner uses the pinned Svc application commands `governance_create_draft_version`, `governance_replace_draft_graph` and `governance_publish_version`. The client computes an expected revision from its intended graph before creating the draft. Svc verifies the locked rows and admits the same five fixed principals using the private test directory. No v10 instance is created. No existing instance is rebound and no person, article or external service receives a publication.

The independent read-only SQL observer reconstructs both graphs, checks the actual Owner's three completed command receipts, and verifies the original four instance and case references. `definition`, `domain`, `owner` and `root` tie the result to the original article. `original_definition_version` and `definition_version` identify the two immutable versions. `original_graph_version` is 9, `graph_version` is 10 and `status` is `PUBLISHED`. `instances`, `cases` and `enrolled` stay at four and `new_instances` stays at zero. The returned `immutable` flag checks enabled PostgreSQL guards. Publication additionally exercises six rolled-back attempts to change a context schema, node or transition across both published versions. The native process trace records all six SQLSTATE 23000 denials after matching the exact guard and published status.

| Field | Input and meaning |
| --- | --- |
| `graph_sha256` | `fa7d61b7bce5d9bb6f0d31ec8808a79d38c2de2e06837a644f407e8689b59504` for [graphs.json](../../unattended/commitments/graphs.json) entry `article10`. This topology of node keys, indexed edges and terminals is identical in v9 and v10. |
| `original_definition_sha256` | `092fdbebd0de0b9ca169e86e0d39f5e69ea97bfeba69d60b561de696ea292e47` for the [definitions.json](../../unattended/commitments/definitions.json) v9 projection. |
| `definition_sha256` | `5c6e065afe50eb603006c69b94112411e4d68a24f62fdfa6b1065bcdf641ecd0` for that file's v10 projection. Both projections include principal ordinals, primary edges and schemas. The context and ten ADVANCE schemas differ. |
| `native_digest` | Svc JCS digest for this publication including the fixture's unique definition key, version number and fixed principal UUIDs. The observer recomputes it from PostgreSQL. |

The first three digests use UTF-8 JSON with sorted keys, compact separators and unescaped Unicode. Synthetic submission examples in the compiled test input are excluded. `draft_command`, `graph_command` and `publish_command` identify the three native receipts. `publish_request_sha256` and `publish_response_sha256` verify the command's expected revision and the returned version.

The standalone `upgrade_control` kills the caller after the Rust process commits, then independently reads and replays all three commands in the same PG. It rejects ten altered observations and continues the same v9 article to its original approval boundary under separate synthetic authorization. Neither the publication nor its receipt authorizes an assistance resolution, user approval or production rollout.

## Independent repair and publishing Owners

The default `laboratory(verify)` keeps the single-Domain control. With `laboratory(verify, split=True)`, slot 0 has an independent repair Domain and Owner. The article and both distribution roots share a different Domain and Owner in slots 1 through 3. No principal has a role in both Domains. Neither Owner has a global role. Only the private test supervisor compares the four rows. The test Scheduler has the existing global read role. The adapter adds no Svc endpoint, combined Owner identity or cross-Domain permission. Delivery and verification callbacks receive one row at a time. The standalone `split_control` keeps separate test authorizations per Domain and Owner. It completes the repair before admitting any resolution in the other Domain.

In split mode `lab.open()` runs a fixed refusal check before returning. Each current Owner can read its own case. The other Owner cannot see that instance detail or case. A resolution attempt with the correct case and state version returns `not_domain_owner` (403). Repeating that command returns the same refusal. The native code persists four failed receipts. A separate SQL transaction verifies their actors, command IDs, request and response hashes, and absence of associated Events. The observer compares both the usual four-row view and a digest of the complete instance, assistance, visit, activation, Event, Submission, outbox, definition version and Domain binding rows before and after the probes. `lab.provenance["cross_domain"]` records these two SQL digests as `before` and `after`, the count of `added_receipts` and the four `denials`. Failed receipts are expected audit evidence and do not count as business progress.

Split-mode publication also checks that the repair Owner cannot publish the article draft. The application returns `definition_not_found` (404) for that actor and leaves the draft untouched. The article Owner then publishes the same expected revision using its own authority. Independent SQL verifies both receipts. The result adds `article_enrolled` (three), `foreign_publish_command`, `foreign_publish_response` and `foreign_publish_error`. The global test denominator `enrolled` remains four. All cross-Domain controls are hard-coded in the disposable fixture and accept no caller-selected foreign principal or target.

## Cases created before migration 0036

The [historical case plan](../../../docs/reports/obligation-continuity/pre-upgrade/PLAN.md) adds a separate test mode. The same local Git store must also contain Svc commit `bec3aebe5f11aa6545ab957b554791a8adabc291`. Run the two additional private cohorts independently of the ordinary suite.

```sh
umask 077
python3 -B -S -m formal.continuity.native.check_history > target/oc-history.json
```

Use `laboratory(verify, split=True, historical=True)` for these two-Domain tests. The existing `bind_source` and `open(deliver=...)` calls preserve the original graph, dispatch and receipt checks. The older executable plans and opens all four cases after its 35 migrations. Both builds use the pinned local socket admission helpers. The older crate excludes the independent HUMAN census unavailable at that revision. Only test code is assembled. The build checks the archived Cargo inputs, build script, Svc sources and migrations before and after compilation. The current binary remains the one used in the independent article canary.

Before returning from `open`, the current SQLx migrator encounters an uncommitted relation-name conflict on migration 42. The private test expects SQLSTATE `55P03`, rolls back the blocking transaction and checks a complete prefix through 41 with neither new relation visible. The old migrator must report `VersionMissing` at 41 and again at 44. Fresh processes resume the current migrator, then verify an idempotent run. Each observation uses the same guarded PostgreSQL process, database and four original keys. This exercises transactional migration recovery with the database still running. It makes no claim about a production incident, process crash or storage recovery.

`birth` distinguishes a verified `legacy` row from `unproven` history. Missing birth leaves `rule_version` and `ingress` null. The separate `managed` field comes from the actual managed-instance relation. The original scoped Owner operations, actor detail and missing-execute-scope view are checked independently. A later test opt-in and designation in each Domain cannot supply birth evidence. The harness observes routing and stock adoption refusals, a retryable 503 on attempted escalation and no question, escalation receipt or business transition. The Owner remedy still requires the original authorization callback. The held cohort gets no such approval. The other cohort checks resolution and advancement separately.

The private supervisor retains the two builds, original request and delivery coordinates, scoped native observations, individual refusal results, SQLx checksums, committed snapshots and process order under `build["historical"]`. Use `native.history.verify_history(batch)` on the saved batch after exit. It returns true for verified pre-0036 evidence, false for verified ordinary cases and raises on inconsistent records. The supervisor must compare that classification with the scenario requested and independently verify the complete sealed batch. The fixture creates no production privileges, user contact, managed authority or delivery claim.

## Reconcile each read and each native action

The independent SQL reader returns the current open activation, three scheduling instants in microseconds, assignments and transition IDs from the original definition. The fixture has no deferrals or reassignments. [The view checker](views.py) projects the expected seven due fields, exact actor and Owner operations, visibility and eligibility from these facts and the pinned graph. The pre-request plan and the resolved bridge share the original visit and dispatch. The subsequent article approval has its own visit, actor and dispatch. A former participant may see only the instance. A terminal visit has no current dispatch. These checks apply to the ordinary and historical cohorts.

[The journal checker](runs.py) replays the prescribed observation order in memory. Each process has a phase, exit status, source or binary identity and a canonical result digest. The fixed publication record keeps its original wire shape, with its index, binary and digest in `build.upgrade_process`. Every resolution and advance also binds its slot, root, case, current visit, state version and test receipt. The verifier reconstructs each SQL and Rust four-row result from the relevant checkpoint. It checks the resolution and each submission against the assigned actor, transition and original command key. The private supervisor must still verify the external seal and the independent publication snapshot.

Only the standalone loss controls in `native.check` record the wait status of a killed test client and the committed original-key readback in `build.loss_control`. The end-to-end exercise cannot use that exception. Its withheld path has no successful remedy process. Its successful paths require the prescribed observation and command order for each authorized slot. Run `native.check_history` to exercise substituted due fields, mixed sibling views, stale visits, scope changes, missing and unexpected commands, and displaced readbacks.

## A second request on the same visit

The following standalone control uses a new private cluster and the existing two-Domain migration fixture. No original dispatch was delivered. Run from the checkout root, using a fresh private report path.

```sh
umask 077
python3 -B -S -m formal.continuity.native.check_reentry > target/oc-reentry.json
python3 -B -S - <<'PY'
import json
from pathlib import Path
from formal.continuity.native.check_reentry import probes
from formal.continuity.native.reentry import verify_reentry
report = json.loads(Path("target/oc-reentry.json").read_bytes())
print(verify_reentry(report))
print(len(probes(report)))
PY
```

The synthetic repair Owner authorizes resolution of the old case only. The actor executes the original transition with no submission and receives a durable rejection. With that refusal in hand, the same actor requests assistance on the same visit under a fresh key, then retries that exact command. This is a deliberate fixture action to reproduce a failure. It gives the continuity component no authority to create another case.

The observer records five assistance cases on four original roots. The former repair case is resolved and lacks birth evidence. The new case has its own managed decision-routing birth. The separate managed-instance, intake, governance and delivery counts remain zero. The new Owner wake and forum entry remain queued in the private database. Neither is delivery. The old command can return its original response. Reusing its key against the new case fails. The missing submission, stale state version, foreign Owner and missing routing evidence are checked against service responses and committed receipts.

`verify_reentry(report)` independently checks the original migration evidence, distinct command and event identities, exact birth, scoped native views, SQL snapshots before and after the denial controls, and a fresh read from a separate process. It returns a newly computed summary or raises on a mismatch. `probes(report)` edits private copies, including repeated facts and their process digests. In the summary, `residual` counts original roots still owing work, and `old_receipt_reused` refers specifically to applying the old resolution to the new case. The isolated experiment proves no real delivery, deployment, approval or operational recovery.
