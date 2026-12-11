# Restore the published workflow authority texts

The [local authority map](../../.agents/local/README.md) names [Product V13](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V13.md) and [Architecture v0.4.7](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_7.md) as current after both lifecycle merges. At base `5d841963ab73887a0f96d7ff5595f9a6e9ab9d89`, both paths and 15 predecessors were missing. [Assistance Decision Handoff V1](../specs/SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1.md) §3 also records the missing parent texts.

## Change brief

- **Route** — REUSE / BRIEF / DURABLE. Restore the indexed parent documents from the published, redacted snapshot. The existing lifecycle declarations govern each file.
- **Scope** — Product V4 through V13 and Architecture v0.4.0, v0.4.1 and v0.4.3 through v0.4.7. The accepted chain links v0.4.1 directly to v0.4.3.
- **Acceptance check** — Verify all 17 blobs against the redacted source, follow both predecessor chains into the base, resolve all seven architecture parents, and require independent review of the exact proposed commit. Stop on source drift or a conflicting lifecycle declaration.
- **Authority limit** — Every restored file declares `implementation_authority: none` and `production_apply_authority: none`. Implementation work requires its own applicable accepted contracts. This check covers the two parent chains only.

## Evidence of the paired lifecycle

GitHub records both merges into `main` on 2026-10-29. The surviving [Svc ACB V2 metadata](../specs/SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V2.md) and [Core owner obligations V2 metadata](https://github.com/mayf3/dsh-agent-core/blob/5d0ef12edd5d718d82eb6c7b1e1ab9d7c8c3e805/docs/specs/AGENT_CORE_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2.md) bind the following reviewed revisions.

| PR | Reviewed revision | Lifecycle commit | Merge commit |
|---|---|---|---|
| [Svc #103](https://github.com/mayf3/svc-workflow/pull/103) | `39587c33c8bcf26ad5689127f5c92a6abc8b562e` | `c3e5d4101a06413a632884d02a6af84b0d340b94` | `e9082f0b67dcd6ec046063da60ce6e0e87704c2a` |
| [Core #584](https://github.com/mayf3/dsh-agent-core/pull/584) | `ac83fe5cea3701eb9436f74d1b5f6ed0013256a9` | `e80c3ace44925ec765bd3b1c5e5fc79694ccddcf` | `60dea2c350ff2342411d896ca53bd6cf77d884e9` |

The Svc base descends from the replayed lifecycle commit `1de66e926e917ef640bfefe2b89a50ec13b703e5`. Its five retained files have the same blobs as their original lifecycle counterparts. This explains why the local map still refers to the missing files. The two repositories record the same external acceptance digest. The external acceptance artifact itself was unavailable for independent verification.

## Redacted source and verification

All restored bytes come from [the published source on #143](https://github.com/mayf3/svc-workflow/tree/b0a6d09e0ddebbdda572c54d3d2fd47e625a4b64/docs). Each file also matched the corresponding blob in both `1b8f807aa09c3ac7ff1b13660acec241fc0e7ecd` and `19d3e37c333f1b11ee0c3f31affceb7808f6dd95`. The historical and published texts differ by a single repeated identifier substitution across 19 lines. For the current pair the substitution occurs at Product line 1564 and Architecture line 840. The old hashes identify historical sources only. Use the right column to verify the restored files.

| Source path | Historical Git blob | Restored Git blob |
|---|---|---|
| [`docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V4.md`](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V4.md) | `84525a2aba7851ebfdd9b125d2c3f805649c055e` | `edceb9182a0847dd8600e26213903ec75336419d` |
| [`docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V5.md`](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V5.md) | `824c7d09c0e376a37d91c26c21f6196dd695b42b` | `f4e544a348c08e4ba2d2fd87fd196bd4bf0e4a80` |
| [`docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V6.md`](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V6.md) | `1601dc078196e5b13febc153abcf56a7af0629ce` | `709e1b6b33f40565a6795159f5bddde9735e89b4` |
| [`docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V7.md`](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V7.md) | `89f8e0f12c40676600b4dbc76d66118630bcfe3b` | `0d955e07ca4463dacb28a1a43b6beaafd604af99` |
| [`docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V8.md`](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V8.md) | `748a8354128b2f4adbd360d45686fe08f05a3b9a` | `447c1d4ba683f4f06080d1c541677c5a18f21d7d` |
| [`docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V9.md`](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V9.md) | `ba49c1f1d356eb6ec000a4881b5e3021b69e756f` | `062d3d105cabb4383e47a0c8fa2ab01aee8b6238` |
| [`docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V10.md`](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V10.md) | `ab135ded39d57d1828c75f5e252ca0448b72bb7b` | `84d0a9136589b025cb20cbb6645f8ab9f1b3717d` |
| [`docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V11.md`](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V11.md) | `d36aba01e83189cb6a955bf363730eb458b01a27` | `4b2a7c753b6c124cc18de63741ca5873609032bb` |
| [`docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V12.md`](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V12.md) | `0635a192c414a6155cf9b5a4315329afce036b3a` | `3fc20940e0db2d4d5e3718e533d8face6145e53f` |
| [`docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V13.md`](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V13.md) | `469eee77102d59b6465764315f0f198c0816d8bb` | `cd169e3cf42bc85bf3517f10b0441aadde051aae` |
| [`docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_0.md`](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_0.md) | `66f39794a8308926238dcd1383fe464ace2b4226` | `e413a339927dbee27481c193925e23f8bda0c9f0` |
| [`docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_1.md`](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_1.md) | `26af0b976392d75565bdb428df9ca749e148ebe4` | `45ed2de5c121a134113e4e060549d8a1e08458bb` |
| [`docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_3.md`](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_3.md) | `10c9c28b4e0f6a22c302d855aad5002d4c851a4c` | `8cd9fd4f35e503d7e276bae4b16286520c134c91` |
| [`docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_4.md`](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_4.md) | `a1579e81092881408a8fa083387874b214e690d3` | `c12abbcedd316c75e97b394fcf74bc944d3ef7a3` |
| [`docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_5.md`](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_5.md) | `859e1c11db2f34807ce9c4b123a71e474323adfd` | `b1f9479009eea0e22e4d5f6f18feb6e4ec819b4e` |
| [`docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_6.md`](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_6.md) | `7106e386ac76c2d199504933d8d4dc028e3e332d` | `c18a34ec2f3e65ab9aa5ec3a9f206f9f23bff537` |
| [`docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_7.md`](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_7.md) | `1dba3853f0d37e8e7a7e8775337096da4b20ab33` | `f98e02ffffa84e90dec98ba65e1730938240bd81` |
