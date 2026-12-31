# Investigation Record — Production workflow census (2026-12-28)

Investigation Records preserve durable knowledge when no new governing Spec becomes accepted. They are not governing authority and do not grant implementation permission.

## Identity

```text
INVESTIGATION_ID = INV-2026-001
REPOSITORY = mayf3/svc-workflow
SUBJECT = Live state of workflow definitions, versions, principals, instances, graphs and attribution in the production store
OPENED_AT = 2026-12-28T07:09:23+08:00
CLOSED_AT = OPEN
OWNER = mayf3
DISPOSITION = deferred
```

## Goal

A redesign of the workflow definition model (typed step kinds, immutable releases with a single channel pointer, publish-time verification, meta-level change loops) was proposed. Before any authority is authored, establish what the live store actually contains: how templates, versions, agents and instances behave today, whether executions are attributable to an exact prompt and agent version, and which existing authority text the proposal would touch. This record preserves those observations so later Specs can cite them instead of chat history.

## Authority context

```text
RELATED_AUTHORITIES =
  SVC_WORKFLOW_PRODUCT_BOUNDARY_V18 (accepted; carries DEC-V6-007, CTR-WACI-001, the V6 non-goals)
  SVC_WORKFLOW_ARCHITECTURE_V0_4_12 (accepted; CTR-ARCH-028, CTR-ARCH-029)
  SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3 (accepted; defers cutover to a later Spec)
  SVC_WORKFLOW_HUMAN_EXECUTOR_NORMALIZATION_V2 (accepted 2026-09-15)
  SVC_WORKFLOW_HUMAN_INBOX_ADMISSION_V1 (accepted 2026-12-26)
  SVC_WORKFLOW_PRINCIPAL_SUCCESSOR_MIGRATION_V1 (accepted)
  SVC_WORKFLOW_GOVERNANCE_CHILD_RETURN_V2 (accepted; exactly one layer)
  DEFINITION_SERVICE_CONTRACT_V0_1 §6 (publish requires a DOMAIN_OWNER role binding)
  Development Grammar 2.0.0-rc.12 @ 83844d16 (lock status "proposed" at census time; PR #185 proposes acceptance)
AUTHORITY_CHANGE_PROPOSED = YES   # see ALT-INV-002; nothing is authored by this record
```

## Method

- Store: `svc_workflow_dogfood_clean` (local production service). Every statement ran under the existing read-only harness: `BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY`, `default_transaction_read_only=on`, `statement_timeout=5s`, `lock_timeout=600ms`, one `SELECT` per transaction, then `ROLLBACK`; a result was accepted only when the session reported `on|on`. No HTTP call, no write, no service, `.env` or log access.
- Stamps: 2026-12-28 07:09:23 to 07:58:09 (Asia/Shanghai); the principal target list at 08:01:00.
- Independent re-derivation: a second agent re-computed twenty headline claims with its own SQL (07:27–07:36). Eighteen agreed exactly; two were reading-dependent within a narrow range (OBS-INV-004 and OBS-INV-015 report the ranges).
- Final freeze check: after drafting, headline counts were re-verified at 08:15–08:16; every registry and principal figure reproduced exactly. Instance/case figures had moved because a governance sweep ran inside the census window — recorded as OBS-INV-025.
- Definitions: a *completed* instance is not cancelled and its current visit's node is `TERMINAL`; a *live* instance is not cancelled, not archived, has a current visit and that node is not `TERMINAL`; a published version *never ran* when no instance is pinned to it; an instance *hit the return cap* when one transition carries at least three of its `RETURN` submissions.
- Privacy: aggregates, counts, status values, definition keys, domain keys and system identifiers only. No instance content, assistance text, e-mail address or prompt body was read into this record.

## Observations

### OBS-INV-001 — Registry size and simultaneous publications

- Coordinates: `workflow_definitions`, `workflow_definition_versions` at 07:15:27.
- Method: counts by `version_status` and by `semantic_model_version`; per-definition count of currently `PUBLISHED` versions.
- Result: 177 definitions, 357 versions: 301 `PUBLISHED` (model 1: 133, model 2: 1, model 3: 167), 51 `DRAFT`, 5 `DEPRECATED`. 58 definitions have two or more `PUBLISHED` versions at the same time (one has 13); 30 have none. Only unique constraint: `(workflow_definition_id, version_number)`.
- Provenance: stamp 07:15:27; independently re-derived.

### OBS-INV-002 — Unused definitions and versions

- Coordinates: all definitions and published versions; instances by `definition_version_id`.
- Method: anti-join definitions/versions against instances.
- Result: 65 of 177 definitions never had an instance (11 have no version at all). 121 of the 301 published versions never ran (64 of them model 3); only 40 published versions ran an instance in the last eight days; 19 published versions carry ten or more instances.
- Provenance: stamps 07:16:47, 07:21:44.

### OBS-INV-003 — Creation and publication cadence

- Coordinates: definitions by `created_at`, versions by `published_at`.
- Result: 52 definitions created in the last 30 days (51 model 3, 1 model 1); 48 of them in the last eight days; 14 on 2026-12-27, of which 12 in two same-day batches (`study-*`, `biz-wb-*`). 88 versions were published in December, 87 of them model 3 — more than half of all model-3 publications ever.
- Provenance: stamps 07:15:27, 07:24:50.

### OBS-INV-004 — What changes between consecutive versions

- Coordinates: 156 consecutive non-`DRAFT` version pairs of the same definition.
- Method: compare node-key sets, `instructions` text and `(source, target, effect)` edge sets.
- Result: 67–68 pairs are identical in nodes, edges and prompts (pure republication); 38–39 differ only in prompt text; 50 change topology. Four `adc-*-dev-v1` definitions each carry five identical published versions.
- Provenance: stamp 07:23:10; re-derivation 67/39/50 when `NULL` and `''` prompts are distinguished.

### OBS-INV-005 — Who publishes and retires

- Coordinates: `published_by_principal_id`, `deprecated_by_principal_id`.
- Result: all 298 publications with a recorded publisher were performed by an `AGENT` principal (293 on `PUBLISHED`, 5 on `DEPRECATED`); 8 published versions have no publisher recorded. Only five versions were ever deprecated; none revoked.
- Provenance: stamps 07:15:27, 07:16:48.

### OBS-INV-006 — Principals and domain ownership

- Coordinates: `principals`, `domain_role_bindings`, `domains`.
- Result: 239 principals — 237 enabled `AGENT`, 1 disabled `AGENT`, 1 `HUMAN`. The single `HUMAN` principal holds no enabled role binding. 42 domains, 30 enabled; 33 enabled `DOMAIN_OWNER` bindings, all `AGENT` (30 of them bound in enabled domains). Of the 237 enabled agents, 107 are referenced by nothing (nodes, visits, instances, submissions, activations, assistance, follow-ups); 16 distinct principals were visit assignees in the last 30 days.
- Provenance: stamps 07:16:48, 07:20:06, 08:01:00.

### OBS-INV-007 — Who executes published nodes

- Coordinates: `workflow_node_definitions` of `PUBLISHED` versions.
- Result: 2068 nodes: 1005 fixed-principal execution nodes, all resolving to `AGENT` (none to `HUMAN`); 276 `DOMAIN_OWNER`-resolved; 108 `WORKFLOW_CREATOR`-resolved; 157 input-resolved; 391 `TERMINAL`; 131 `DRAFT`. Prompts live in `instructions` on the node row and are short (task nodes assigned to agents: median 65 characters); 295 of 543 legacy agent-assigned nodes have no instructions.
- Provenance: stamp 07:16:49.

### OBS-INV-008 — Governance concepts improvised as metadata

- Coordinates: top-level JSON keys of definition, version, node and transition `metadata`.
- Result: 299 distinct keys (definition 133, version 81, node 75, transition 10). Present among them: `channel` (17 versions; free-form labels such as `creation-v1`), `canary` (7 versions, 9 definitions), `parentVersionId` (7), `upgradeReason` (6), `oldVersionsPreserved` (8), `noAutoPublish` (5), `supersedes` (4), `replacesDefinition` (2), `rollbackAvailable` (3 nodes), `noAutomaticPurchase` (2 definitions), `noAutomaticPayment` (2 definitions, 7 versions), `humanAuthorizationRequiredForException` (4), `human_gate` (29 nodes), `humanConfirmationRequired` (15 nodes), `qa_gate_cmd` (5), `template_gate_cmd` (2), `max_returns_per_edge` (5), `sod_must_differ_from` (41 nodes in 29 versions). None of these keys has engine semantics; only `sod_must_differ_from` is read by a hard gate.
- Provenance: stamps 07:17:32, 07:45:33.

### OBS-INV-009 — Instance outcomes

- Coordinates: 1025 instances at 07:18:52 and 07:21:04.
- Result: 982 `BUSINESS`: 482 completed, 467 cancelled, 33 neither (29 with a current non-terminal node, 4 legacy instances with no current visit at all). 298 business instances (30%) never received a submission; 270 of the 467 cancellations had no submission. 43 `NON_BUSINESS_TEST`.
- Provenance: independently re-derived.

### OBS-INV-010 — Live work and where it waits

- Coordinates: the 29 live instances.
- Result: all `BUSINESS`; 26 have an `OWNER_PENDING` assistance case on their current visit; ages from under one day to four weeks. The 26 open cases have waited 22–144 hours (median 79). Of the 20 open cases with follow-up records, 11 name the requesting agent itself as the follow-up owner. 36 follow-up rounds on these cases are acknowledged without the case being resolved.
- Provenance: stamps 07:18:53, 07:20:06, 07:24:50.

### OBS-INV-011 — Assistance cases

- Coordinates: `workflow_assistance_cases`.
- Result: 263 cases — 124 `RESOLVED`, 113 `VOIDED`, 26 `OWNER_PENDING`. Every requester, escalator and resolver is an `AGENT`. In 68 of the 124 resolved cases the resolver is the requesting principal. Resolved cases took a median of 5 hours, maximum 298.
- Provenance: stamp 07:20:06; independently re-derived.

### OBS-INV-012 — Why agents ask for help

- Coordinates: keyword classes over `request_payload->>'message'` (counts only; classes overlap; bilingual keywords).
- Result: "needs a human/owner" 117; "permission/authorization/403" 101; "credential/token/login" 93; "something missing" 81; "confirm/clarify/input" 60; tool/schema/parameter 27; "payment/purchase/order" 23; timeout/network 11; loop/stuck 6. The method is crude; it indicates the mix, not exact proportions.
- Provenance: stamp 07:21:04.

### OBS-INV-013 — Meta-level workflows already run

- Coordinates: 21 definitions matching stall|governance|debug|recover|upgrade|improve|definition|repair|factory.
- Result: 182 instances, 94 completed. `hr-workflow-definition-creation-v1` 27/20 (22 in the last eight days, 14 with no submission); `global-stall-governance-recovery-v1` 17/4; `hr-workflow-definition-improvement-v1` 15/5; `hr_bip_agent_governance_repair_v1` 16/15; `cto-workflow-development-v1` 10/10; `hr-rd-workflow-debug-v1` 7/0; `cto_workbench_build_order_v1` 6/0; `intent_to_workflow_factory_v1` 2/0; `hr-rd-definition-repair-v1` 3/0.
- Provenance: stamps 07:21:58; re-derived.

### OBS-INV-014 — Named templates

- Coordinates: `bip_article_pipeline_v5_blog_author_202609`, `personal_lite_v1` (domain `personal`), `personal_make_v1` (domain `hardware-diy`).
- Result: 25 instances = 4 completed + 17 cancelled + 4 live, 40 assistance cases, 11 published versions; 18 = 1 + 16 + 1 live; 3 = 0 completed + 3 live. Both `personal_*` keys also exist in other domains: `personal_make_v1` in `family-home`, `personal_lite_v1` in `workflow-todo-dogfood` with a byte-identical digest; `personal_*` templates are spread over five domains.
- Provenance: stamps 07:15:27, 07:21:58, 07:24:50.

### OBS-INV-015 — Graph shape of published versions

- Coordinates: 301 published versions (nodes and edges pulled at 07:23:10).
- Result: only 10 versions have any forward branch (a node with two `ADVANCE` out-edges); 95 are linear chains without a `RETURN`. 143–148 versions contain a run of three or more consecutive agent-assigned nodes with no owner-, creator- or human-resolved node and no branch in between (84 with five or more); `game_dev_flow_v1` and `family-shopping-v1` reach ten. All 503 `RETURN` edges target a strict ancestor.
- Provenance: re-derivation gave 143/145/148 under three readings of the degree constraint.

### OBS-INV-016 — Cycles made only of `ADVANCE` edges

- Coordinates: published versions.
- Method: depth-first search over `ADVANCE` edges only, confirmed with a recursive CTE.
- Result: exactly four — `family-trip-planner` v6 and v7, `single_platform_dist_v1` v5 (model 3), `family-shopping-evidence-v1` v1. The model-3 validator checks acyclicity of the *primary* path only (`visit_activation_validator.rs:207-221`), so an `ADVANCE`-labelled back edge is publishable and is not covered by the `RETURN` budget.
- Provenance: stamps 07:23:10, 07:24:13; independently re-derived.

### OBS-INV-017 — Failure exits

- Coordinates: `NORMAL`/`TASK` nodes of published versions.
- Result: 959 of 1546 execution nodes have no outgoing `RETURN` or `TERMINATE` edge and no `readyContractExempt`; 660 of them sit in versions that do have such an edge elsewhere. The rule `NO_FAILURE_EXIT` tests whether the *whole graph* has any such edge (`validation.rs:116-119`), is wired only into the legacy validator, and has no authority text: its only citation is a code comment referencing an owner decision in issue #84. One node in the whole store uses `readyContractExempt`.
- Provenance: independently re-derived (959/660).

### OBS-INV-018 — Rework long tail

- Coordinates: submissions per transition, visits per node, `workflow_state_version`.
- Result: 43 business instances returned three or more times on one transition (32 legacy, 11 model 3). One instance of `single_platform_dist_v1` v3 reached state version 93 with 92 visits and 45 returns on a single edge.
- Provenance: stamps 07:18:53, 07:20:05.

### OBS-INV-019 — What an execution can be attributed to

- Coordinates: triggers on definition tables; JSON key sets of `workflow_outbox.payload`, `workflow_context_revisions.payload`, `workflow_submissions.payload`; columns of activations and visits.
- Result: node, transition and version rows are immutable once published (`trg_*_immutable` triggers), so a submission can be traced to the exact definition version, node and prompt text through the instance's pinned `definition_version_id`. No runtime record carries a model, prompt-hash or agent-version identifier: 0 of 4437 outbox payloads, 0 of 1026 context revisions, 12 of 2987 submissions (nested `instructions`/`model` keys); activations and visits have no such column.
- Provenance: stamps 07:24:13; re-derivation 0/4439, 0/1027.

### OBS-INV-020 — Machinery activity

- Coordinates: `workflow_outbox`, `workflow_events`, daily instance creation.
- Result: `FORUM_EVENT` 2939 rows, none delivered, oldest 2026-09-25; `EXECUTION_KICK` 1176 rows, 1101 delivered, 150 dead-lettered; last delivery 2026-12-27 22:39:02. Business instance creation was about one per day until 2026-12-20 and 16–37 per day afterwards.
- Provenance: stamps 07:20:06, 07:21:04.

### OBS-INV-021 — Legacy traffic after the no-new-Legacy rule

- Coordinates: `bip_article_pipeline_v6_shadow` (created and published 2026-12-07, model 1, 0 instances); model-1 instances since 2026-12-01.
- Result: the wording forbidding new Legacy definitions is present in every accepted Product Boundary since V7 (accepted 2026-09-06); a Legacy definition was nevertheless created and published on 2026-12-07. Eight Legacy instances were created in December on existing templates. The one-way barrier that would stop new Legacy instances is deferred to a later cutover Spec and is not applied; the create default is still Legacy.
- Provenance: stamps 07:43, 07:47.

### OBS-INV-022 — Owner-resolved automatic execution

- Coordinates: visits whose node resolves through `DOMAIN_OWNER` or `WORKFLOW_CREATOR`, last 30 days.
- Result: 28 templates had such visits; in nearly all, the visit resolved to the domain-owner agent and most received a submission automatically (for example `cto_workbench_build_order_v2` 112 of 123, `study-inquiry-v1` 9 of 10 with `notice`/`pose`/`plan` all `DOMAIN_OWNER`). `personal_lite_v1`: 6 of 32. The 12 domains active in the last 30 days each have exactly one owner, all agents; `adc-v2-dogfood` is owned by `agentcore-workflow-recover…` and `hardware-diy` by `agent-30ac76f5`. No live instance currently waits on an owner-resolved node.
- Provenance: stamp 07:57.

### OBS-INV-023 — Cleanup targets and their dependencies

- Coordinates: target list file sha256 `b53ad68dbd3121f9a185e91306f42e2c4e3f53cfa67d672eae124fdc16060e1f` (08:01:00).
- Result: 107 never-referenced enabled agents and 24 fixture principals (six generic names × four, created 2026-08-13/14). None is the current assignee of a live instance, owns an enabled non-`assistance-*` domain, or holds an open activation. 48 dead agents and 11 fixtures hold some enabled role binding (mostly `DOMAIN_MEMBER` in fleet domains, roles in auto-created `assistance-*` domains). Six role-named duplicate pairs each consist of a stale principal (July–August, no roles) and a canonical one (2026-08-25, nine roles); three stale ones are still referenced by 14 published nodes in dormant templates. The repository has no operator or endpoint that disables a principal; successors can be recorded with `identity_repair_v1`.
- Provenance: stamps 07:58:09, 08:01:00.

### OBS-INV-024 — Conformance drift noticed during the census

- `docs/specs/SELF_EVOLVING_WORKFLOW_MODEL_V1.md` on `main` has 20 lines and no frontmatter; the accepted 60-line version exists only at `7b08b3c` and was overwritten by the conflict resolution in `4f73f09`. Its Lean model and gate script are on `main` and unwired. Its anti-oscillation theorem holds by construction of the acceptance predicate and leaves no place for rollback.
- `formal/Liveness/UnifiedLiveness.lean`: of eight theorems, T1, T2, T4, T5 and T8 are proved by `rfl` or `exact h` (a hypothesis returned unchanged); none is a liveness proof over a transition system.
- `SVC_WORKFLOW_FAILURE_RESPONSIBILITY_CHAIN_V1` is accepted but listed in neither `docs/specs/README.md` nor `.agents/local/README.md`.
- `.worktrees/publish-linter` shares no merge base with `main`; branch `feat/s2s-workflow-execution-ingress-v1` exists only locally.
- Provenance: direct file reads at `main` `d37aefb`.

### OBS-INV-025 — The stuck backlog drained while it was being measured

- Coordinates: instances with `cancelled_at >= 2026-12-28 07:21:00`, assistance cases with `voided_at` in the same window; freeze re-check at 08:15:31–08:16:03.
- Result: between 07:54:08 and 07:58:14 two domain owners cancelled 14 of the 29 live instances and voided 14 of their 26 open `OWNER_PENDING` cases, each in their own domain — HR助手 (`dc702687-6515-4a2a-91ae-e572a9bbd766`, `hr-onboarding`, 11) and 文章发布管家 (`8b44befd-934e-48cd-afac-31ed981fb732`, `build-in-public-dogfood`, 3). At 08:15 the store read: live 15, open `OWNER_PENDING` 11, `VOIDED` 127, cancelled instances 481, open-case age median 22 h; one new instance, one new case, two resolutions, no new publications in the window. OBS-INV-010's waiting times are pinned to its 07:18–07:24 stamps and describe the pre-sweep state.
- Provenance: stamps 08:15:31, 08:15:57, 08:16:03.

## Claims

### CLM-INV-001 — Version growth is caused by publishing without retirement

- Support state: SUPPORTED.
- Supported by: OBS-INV-001..005.
- Statement: 298 publications by agents, five deprecations ever, and 44% of version bumps changing nothing in nodes, edges or prompts. The unit of change is the whole version and nothing retires it.

### CLM-INV-002 — The human checkpoint is not instantiated in the identity model

- Support state: SUPPORTED (structure); OPEN_ASSUMPTION (whether persons act behind agent principals).
- Supported by: OBS-INV-006, 007, 010, 011.
- Statement: every domain owner, every fixed executor and every assistance actor is an agent; more than half of resolved assistance cases were resolved by the requesting agent. The store cannot show whether a person stands behind an agent.

### CLM-INV-003 — The proposed primitives are already being improvised without semantics

- Support state: SUPPORTED.
- Supported by: OBS-INV-008, 014, 015, 022.
- Statement: channels, canaries, lineage, rollback, human confirmation, payment prohibitions and script gates exist only as free-form metadata; human-versus-agent is expressed by who owns the domain.

### CLM-INV-004 — The domain-owner role conflates accountability with default execution

- Support state: INFERRED.
- Supported by: OBS-INV-022, 010.
- Uncertainty: intent of each template author is not recorded.

### CLM-INV-005 — Agent runtime versions are not attributable

- Support state: SUPPORTED.
- Supported by: OBS-INV-019.
- Statement: prompts are frozen per definition version; the model, tools and skills behind an agent are recorded nowhere a workflow can read.

### CLM-INV-006 — "Completed" is the wrong success measure for creation-type meta workflows

- Support state: INFERRED.
- Supported by: OBS-INV-002, 003, 013.
- Statement: 20 completed creation runs in eight days coincided with 48 new definitions, of which most have never run.

### CLM-INV-007 — DEC-V6-007's closed set is too small by exactly one kind

- Support state: SUPPORTED.
- Supported by: OBS-INV-007, 008, 015, 017.
- Statement: the derivation "executor kind = owner principal type" already yields human and agent; what it cannot express is a deterministic check, which is why validators are improvised as metadata or performed by agents.

## Alternatives considered

### ALT-INV-001 — Keep DEC-V6-007 unchanged

- Benefits: no authority change.
- Costs/risks: leaves 959 nodes without failure exits, 145 long agent relays, and every gate as unenforced metadata.
- Evidence: OBS-INV-008, 015, 017.

### ALT-INV-002 — Narrow supersession: `TASK | TERMINAL` becomes `TASK | SCRIPT | TERMINAL`

- Benefits: adds only the missing kind. Human versus agent stays derived from the owner principal, which is what DEC-V6-007 decided and what V8 argued ("executor type is already a canonical two-value Principal fact"; no synthetic classifier). TERMINAL stays ownerless; `SCRIPT` is ownerless and content-addressed.
- What is superseded exactly: (a) the clause "new Definition Versions use exactly `TASK | TERMINAL`" (DEC-V6-007, carried at V18:1237 and V18:2157); (b) the non-goal "arbitrary script guards", narrowed to: routing on a closed output type of a `SCRIPT` step is permitted, arbitrary predicate expressions remain forbidden; (c) the non-goal "dynamic forward branching", narrowed the same way.
- What is retained: no `HUMAN_TASK`/`AGENT_TASK`/`SERVICE_TASK`; no `WAIT_*` nodes (timers stay outside workflow syntax); no parallel nodes; no in-flight template replacement; no handoff or delegation; `SERVICE` is not a task owner.
- Argument: DEC-V6-007 rejected typed kinds to avoid duplicating a fact already carried by the principal. That reason does not apply to deterministic steps: no principal type produces a decidable result. Production confirms the gap (CLM-INV-007). The split of `SCRIPT` into in-transaction validators and effectful runners is an implementation question for the Spec, not a product decision.
- Costs/risks: a new node kind needs an executor contract in the owning execution repository and a cutover under CTR-ARCH-028/029.
- Evidence: OBS-INV-007, 008, 015, 017; CLM-INV-007.

### ALT-INV-003 — Four-type model `SCRIPT | AGENT | HUMAN | TERMINAL`

- Benefits: explicit human nodes.
- Costs/risks: re-introduces the node-kind/principal duplication that DEC-V6-007 rejected, without adding expressive power beyond ALT-INV-002; the uninstantiated human is an identity and role problem (OBS-INV-006), which a node kind does not solve.
- Evidence: OBS-INV-006, 007.

### ALT-INV-004 — Anti-oscillation by a strictly increasing potential

- Benefits: simple statement.
- Costs/risks: holds by construction of the acceptance predicate and forbids rollback; a measured score is time-varying, so it is not a well-founded order on releases.
- Preferred: monotone in generation only; rollback restores old bytes at a new generation and freezes automatic promotion until an authorized unfreeze.
- Evidence: OBS-INV-024 (first bullet).

### ALT-INV-005 — Batch-deprecate old published versions now

- Costs/risks: deprecation is irreversible; whether clients pin specific version ids was not verified.
- Disposition: deferred until a single-channel-pointer model makes "no longer eligible for new instances" representable.

### ALT-INV-006 — Disable never-referenced principals now

- Benefits: list hygiene.
- Costs/risks: no governed deprovisioning operation exists; 59 targets hold role bindings.
- Disposition: split — record the six successor lines with the existing operator first; disabling deferred to a controlled runbook or a future Spec.

## Disposition

```text
DISPOSITION = deferred
REASON = the alternatives depend on an accepted governance lock (PR #185) and on a Product successor; this record only preserves evidence
IMPLEMENTATION_ALLOWED = NO
```

## What would reopen the question

- new evidence: a client found to pin an old version id; a domain whose owner-resolved nodes are confirmed to be genuine human decisions; a later upstream governance snapshot.
- changed parent authority: acceptance of a Product successor to DEC-V6-007; the cutover/migration Spec anticipated by VISIT_ACTIVATION_IMPL_V3.
- changed operational constraint: a governed principal deprovisioning operator; a human principal holding a domain role.

## Stable links

- issue / investigation PR: this record's docs-only PR.
- related Spec: none accepted; ALT-INV-002 is input to a future Product successor.
- evidence/report: independent re-derivation summarised under Method; governance acceptance PR #185.

## Appendix — principal queries (as run, read-only)

```sql
-- state of an instance
CASE WHEN i.cancelled THEN 'cancelled'
     WHEN n.node_type = 'TERMINAL' THEN 'completed'
     WHEN i.archived_at IS NOT NULL THEN 'archived_nonterminal'
     ELSE 'active' END
-- from workflow_instances i
-- left join workflow_node_visits v on v.node_visit_id = i.current_node_visit_id
-- left join workflow_node_definitions n on n.node_id = v.node_id
--   and n.definition_version_id = i.definition_version_id

-- published versions that never ran
SELECT count(*) FROM workflow_definition_versions v
WHERE v.version_status = 'PUBLISHED'
  AND NOT EXISTS (SELECT 1 FROM workflow_instances i
                  WHERE i.definition_version_id = v.definition_version_id);

-- self-resolved assistance
SELECT count(*) FILTER (WHERE resolved_by_principal_id = requested_by_principal_id)
FROM workflow_assistance_cases WHERE resolved_at IS NOT NULL;

-- versions with a cycle made only of ADVANCE edges
WITH RECURSIVE e AS (
  SELECT definition_version_id dv, source_node_id s, target_node_id t
  FROM workflow_transition_definitions
  WHERE transition_effect = 'ADVANCE'),
walk AS (SELECT dv, s start, s, t FROM e
         UNION
         SELECT w.dv, w.start, e.s, e.t FROM walk w JOIN e ON e.dv = w.dv AND e.s = w.t
         WHERE w.t <> w.start)
SELECT count(DISTINCT dv) FROM walk WHERE t = start;

-- execution nodes without a failure exit
SELECT count(*) FILTER (WHERE h.definition_version_id IS NOT NULL)
FROM workflow_node_definitions n
JOIN workflow_definition_versions v ON v.definition_version_id = n.definition_version_id
LEFT JOIN (SELECT DISTINCT definition_version_id FROM workflow_transition_definitions
           WHERE transition_effect IN ('RETURN','TERMINATE')) h
       ON h.definition_version_id = v.definition_version_id
WHERE v.version_status = 'PUBLISHED' AND n.node_type IN ('NORMAL','TASK')
  AND NOT EXISTS (SELECT 1 FROM workflow_transition_definitions t
                  WHERE t.source_node_id = n.node_id
                    AND t.transition_effect IN ('RETURN','TERMINATE'))
  AND coalesce(n.metadata->>'readyContractExempt','false') <> 'true';
```
