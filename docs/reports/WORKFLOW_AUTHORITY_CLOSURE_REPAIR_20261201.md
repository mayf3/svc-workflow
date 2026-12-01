# Workflow authority reference closure repair — 2026-12-01

## Change brief and mandate

```text
GOAL_OR_TARGET = Restore the existing main authority documents and make missing local parent references executable failures.
BASE_HEAD = ad24b568503c03266abdca9383be2a81b4661281
ISOLATED_BRANCH = codex/workflow-authority-closure-20261201
AUTHORITY_ACTION = REUSE
PRIMARY_AUTHORITY = Existing accepted local governance and authority index at BASE_HEAD.
PLAN_LEVEL = BRIEF
ASSURANCE_LEVEL = DURABLE
MUTATION_AUTHORIZATION = User explicitly requested direct fixes following the workflow architecture/alignment audit on 2026-12-01.
ISOLATED_WRITE_SURFACE = YES
SEMANTIC_PRODUCT_CHANGE = NONE
PRODUCTION_OPERATION = NONE
DONE_WHEN = Exact source-byte restoration, readable active-reference closure, negative-control tests, and a source-bound commit.
EXPANSION_TRIGGER = An unresolvable authority conflict or missing exact historical source; do not infer authority from implementation.
```

This is a repair record, not a new acceptance, Product Contract, deployment
permission, or claim of complete Requirement → Lean → Code conformance.

## Observed missing-file lineage

At the base, `.agents/local/README.md` declares Product V13 and Architecture
V0.4.7 as the current authority paths with a paired-merge effectiveness
condition. Both files are absent. Accepted implementation Specs explicitly
refer to those IDs and to earlier Product/Architecture revisions that are
also absent.

The original source commit is
`c3e5d4101a06413a632884d02a6af84b0d340b94`, titled
`docs: accept paired owner context successor authorities` (2026-10-29).
It contains the accepted-lifecycle files, original proposal coordinates,
acceptance-artifact paths and hashes, and complete carried predecessor text.
The base instead contains rewritten lifecycle commit
`1de66e926e917ef640bfefe2b89a50ec13b703e5`. Its five changed surviving files
have exactly the same Git blob IDs as the corresponding original source
files. The original nine-file change additionally contains four Product /
Architecture lifecycle files that the rewritten change omits.

The exact history-rewriting command or actor is not established by this
comparison. The observable defect is the omitted authority-file lineage,
not evidence of a new Product decision. The common-file comparison and
each recovered blob/hash are recorded in
`../evidence/workflow-authority-closure-20261201/restoration-manifest.json`.

## Restored bytes and metadata correction

- Restore 17 missing files directly from the original Git tree: Product
  V4–V13 and Architecture V0.4.0 / V0.4.1 / V0.4.3–V0.4.7. Every restored
  file is byte-identical to its recorded Git blob. Existing older files
  remain unchanged. The large text size is the existing whole-authority
  predecessor bodies, not new requirements.
- Repair two empty `spec_id` fields in `WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1`
  and `WORKFLOW_WRITE_PATH_ENABLED_ENFORCEMENT_V1`. Lifecycle commit
  `92283326c13271991c0778917c36e032f76c658e` put each unchanged ID at the end of
  `accepted_by`; its parent contains the original correct ID. Move that
  token back to `spec_id`, preserving the existing acceptance actor text,
  status, date, receipt reference and complete normative body. Before/after
  hashes and source coordinate are retained in the restoration manifest.

The source's original external `ART/.../ROOT_OWNER_ACCEPTANCE.json` was not
recovered in the bounded search of the known source worktree and Codex
document directory. Its original reference and hash are preserved, not
fabricated or substituted. The current main already contains the matching
accepted lifecycle metadata in the five surviving files. Restoring these
bytes does not independently establish the external artifact's contents or
the paired Core merge condition.

## Executable check

```bash
python3 scripts/check_authority_closure.py
python3 scripts/check_authority_closure.py --spec SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3
python3 scripts/tests/test_check_authority_closure.py
```

`check_authority_closure.py` reads the actual current Product/Architecture
assignments and accepted frontmatter, then traverses explicit `governed_by`,
`architecture_authority`, and same-repository `external_authorities` edges.
It rejects missing files, unresolvable IDs, duplicate IDs or keys, empty
identities, unsupported reference syntax, and paths outside the repository.
Its receipt binds the input bytes with SHA-256.

It intentionally does not traverse every `supersedes` link or every ID in
carried historical prose. An old parent explicitly referenced by an accepted
Spec still must be readable; unrelated superseded documents do not become
roots. External references remain counted as unverified. The exact
effective-after conditions are included in output without promoting them to
effective. Reference availability is not acceptance, semantic precedence,
proof refinement, deployed-version binding, or runtime-assumption coverage.

The local frontmatter extractor recognizes this repository's scalar/list
reference form, including legacy parenthesized annotations. It is not a
general YAML parser or the full shared Spec schema validator.

`.github/workflows/authority-reference-closure.yml` runs the focused tests and
the full local closure check on every pull request and push. It uses a pinned
checkout action, read-only repository permission, and the runner's Python 3;
it requires no repository secrets or runtime services. A failed closure exits
the CI job nonzero. The workflow is an automated check, not a configured
required branch-protection rule. Its first hosted run remains unverified
until the branch is pushed.

## Validation

The committed evidence records real command results, including the failing
base snapshot, the repaired graph, and 13 focused positive/negative tests.
Tests cover absent current roots, missing active and explicitly referenced
historical parents, preservation of conditional status, unrelated historical
exclusion, same-repository versus external references, duplicate identity /
metadata, empty IDs, annotated references and aliases.

The repaired result is `PASS_REFERENCE_CLOSURE_ONLY`. It does not mark the
workflow as production-ready or prove unattended completion. The existing
manual-policy and absent branch-protection declarations remain truthful;
this repair supplies a local and automated CI check, not an unbypassable
merge gate.
