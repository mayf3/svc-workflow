# HTTP Contract Bundle OpenAPI, `SCHEMA_VERSION`, and Model-3 Cutover Census

```text
RECORD_TYPE        = INVESTIGATION (Non-Authoritative)
REPOSITORY         = mayf3/svc-workflow
BASE_COMMIT        = 9a2c191fc52c48ae8700fdf4251ea286c96b7b49
OBSERVED_AT        = 2026-12-25
AUTHOR             = governance-closure-session
```

## Part A — OpenAPI & HTTP Contract Bundle V1.9.0 Gap Census

`contracts/workflow-http/v1/manifest.json` pins:
- `contract_version = "1.9.0"`
- `bundle_digest = "99096b6b5a2f91020c060862e2f3a065344848d6368c1305da78e2544c5f4b0e"`
- `schema_digest = "6fa75957e020692c8a9b80cc7c6c7bbe0f8d3dd0733be84074b9dbf53c7d4e5f"`
- `owner_head_sha = "69ce065c00082c01c3dc03defc72e46a7d0d18a1"`

`sdk/typescript/src/constants.ts` pins the same `BUNDLE_DIGEST` and `OWNER_HEAD_SHA`. Therefore `openapi.yaml` and `manifest.json` MUST NOT be hand-edited without a separately accepted Contract Bundle V1.10 Spec and coordinated SDK pin update.

On `main@9a2c191`:
- **OpenAPI paths covered**: `32`
- **Excluded control-plane routes** (`/internal/v1/admin/*`, explicitly excluded by `contracts/workflow-http/v1/contract.md` L35): `8`
- **Normalized Axum routes outside OpenAPI & outside `/admin/*`**: `41` (grouped below by owning Spec):

| Owning Spec / Subsystem | Count | Routes |
|---|---|---|
| `SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3` | 4 | `POST /.../cancel`, `POST /.../archive`, `POST /.../node-visits/{nodeVisitId}/wake`, `GET /internal/v1/dispatch-intents` |
| `SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V4` | 1 | `GET /internal/v1/dispatch-intents/ready` |
| `SVC_WORKFLOW_COORDINATOR_CONTROL_PLANE_V1` | 5 | `GET/POST /internal/v1/domains`, `GET/PATCH /internal/v1/domains/{domainId}`, `GET/PUT /internal/v1/domains/{domainId}/owner`, `POST /internal/v1/domains/{domainId}/binding-reconcile/{plan,apply}` |
| `SVC_WORKFLOW_EXECUTION_CONTROL_V3` / `OWNER_FOLLOWUP_V1` | 3 | `POST /internal/v1/workflow-instances/{id}/execution-escalations`, `POST /internal/v1/dispatch-intents/{id}/owner-assistance-resume-evidence`, `GET /internal/v1/workflow-instances/{id}/current-task-input` |
| `SVC_WORKFLOW_TIMER_ESCALATION_V1` (proposed -> pending acceptance) | 2 | `POST /internal/v1/workflow-execution/execution-unrunnable`, `GET /internal/v1/workflow-execution/timers` |
| `SVC_WORKFLOW_FAILURE_RESPONSIBILITY_CHAIN_V1` (proposed) | 6 | `POST /internal/v1/responsibilities`, `/{id}/{claim,ack,takeover,rewind,close-ac}` |
| `SVC_WORKFLOW_DEFINITION_INPUT_CONTRACT_MEMBER_READ_V1` / version read | 2 | `GET /internal/v1/definition-versions/{id}/input-contract`, `GET /internal/v1/domains/{domainId}/definitions/{definitionId}/versions/{versionId}` |
| `SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1` / `GOVERNANCE_CHILD_RETURN_V2` / `OWNER_OBLIGATION_WORKFLOWS_V3` | 14 | `decision-questions*`, `decision-routing*`, `decision-cohort`, `decision-designations`, `governance-child*`, `adopt-stock-owner-intake`, `readiness`, `owner-obligation` (note: normalized `{managedInstanceId}` vs `{workflowInstanceId}` accounts for 3 alias duplicates in raw regex extraction) |
| `M5 / M5R` (`ANCHORED_SUCCESSION_AND_DELIVERY_V1` / `DELEGATION_AND_ESCALATION_AUTHORITY_V1`) | 4 | `/internal/v1/m5/decisions`, `/internal/v1/m5/denial-verifications/{denial,existence}`, `/internal/v1/m5/repair` |

**Recommended next step (separate PR)**: Author `WORKFLOW_HTTP_CONTRACT_V1_10` Spec designating which runtime routes join the external bundle (vs explicitly excluded internal-only routes), regenerate `openapi.yaml` + `manifest.json` + digests, and update `sdk/typescript/src/constants.ts`.

## Part B — `SCHEMA_VERSION` Semantic Reconciliation

Three distinct version coordinates currently coexist on `main@9a2c191`:

| Coordinate | Location | Value | Meaning |
|---|---|---|---|
| Frozen bundle schema note | `contracts/workflow-http/v1/contract.md` | `0021` | Historical Assistance V1 wire contract snapshot date |
| Runtime `/version` label | `src/http/mod.rs` (`SCHEMA_VERSION`) | `"0023"` | Visit-Activation wire schema compatibility tag |
| Readiness DB ledger gate | `src/http/mod.rs` (`EXPECTED_MIGRATION_VERSION`) | `47` | Exact highest `_sqlx_migrations` version required by `/readyz` |

**Finding**: `EXPECTED_MIGRATION_VERSION = 47` accurately matches `migrations/0047_workflow_timer_escalation_v1.sql`. The `"0023"` label in `/version` and `"0021"` in `contract.md` are **not** bugs in `/readyz`, but should be documented distinctly as `wireSchemaTag` vs `dbMigrationLedgerVersion` in the next Contract Bundle update (ref: open PR #51).

## Part C — Semantic Model `1/2 -> 3` Cutover Readiness (`CTR-WACI-001` / `CTR-ARCH-028`)

### Observed Code Entrypoints on `main@9a2c191`
- `src/domain/definition/model.rs`: `SemanticModelVersion::DEFAULT` is still `Self::Legacy` (`1`).
- `src/http/handlers/definitions.rs` (lines 451–474): Draft creation defaults omitted `semanticModelVersion` to `1` and still accepts explicit `2` (`Minimal`).
- `CTR-ARCH-028` (`SVC_WORKFLOW_ARCHITECTURE_V0_4_11.md`) and `SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3.md` explicitly reserve production new-traffic cutover to a separately authorized mandate — changing `DEFAULT` alone without a live-traffic census would break existing callers omitting `semanticModelVersion`.

### Required Read-Only Live Census Before Cutover Mandate
Run against production read-only replica/session (`default_transaction_read_only = on`):

```sql
SELECT dv.semantic_model_version,
       dv.version_status,
       COUNT(DISTINCT dv.definition_version_id) AS versions,
       COUNT(wi.workflow_instance_id) FILTER (
         WHERE wi.cancelled = FALSE AND wi.archived_at IS NULL
       ) AS active_instances,
       MAX(wi.created_at) AS latest_instance_at
FROM workflow_definition_versions dv
LEFT JOIN workflow_instances wi
  ON wi.definition_version_id = dv.definition_version_id
GROUP BY dv.semantic_model_version, dv.version_status
ORDER BY dv.semantic_model_version, dv.version_status;
```

**Cutover Preconditions**:
1. Confirm zero unmigrated ordinary callers still create `semantic_model_version = 1` (except frozen WACI identity-corrected successors) or `2`.
2. Obtain explicit Owner cutover mandate authorizing Model-3 default (`definitions.rs` + `SemanticModelVersion::DEFAULT`) and retirement of `Minimal (2)` creation/publish.
3. Preserve read/drain support for historical active Model-1/Model-2 instances per `SVC_WORKFLOW_ARCHITECTURE_V0_4_11`.
