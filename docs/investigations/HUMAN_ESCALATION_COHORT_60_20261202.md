# 曾升级人工的 60 个业务原任务

本机服务库 `svc_workflow_dogfood_clean` 于 2026-12-02 21:43:29.569851 +08:00 的 PostgreSQL 只读、可重复读快照。按完整原实例 ID 去重，60 个 BUSINESS 实例共关联 93 张曾升级的 Assistance Case。每行的案数只计 `escalated_at IS NOT NULL`。节点与父实例状态取采样时刻，11 月 19 日的核证步骤取历史逐案材料。

可用完整实例 ID 查找原工单。已取消和已归档的记录用于历史核对。表内“第一步”仅表示当时已有依据开展的核证或应认回的真实决定；能否继续执行由原任务状态、授权及验收条款决定。当前 OPEN 数与退出方式见[人工求助统计与治理审查](HUMAN_ASSISTANCE_TASKS_20261202.md)。

前五组对应 11 月 19 日冻结的 49 个业务实例。其后 3 项另列，另有 8 项缺少这份清册的逐案判断。行号指向[11 月 19 日逐案调查](/Users/yanfenma/workspace/project/dsh-agent-core/docs/investigations/ZERO_OPS_HUMAN_GATE_COHORT_REVIEW_20261119.md)，其 SHA-256 为 `3165bc4259524d1afff076d40af0d7311b2c966c40f068e566dd4ef81585b7fd`。

## 12 月 3 日对旧实例处置与业务接手的复核

逐项分析给出了原角色可以先做什么。执行系统另有正式的取消、归档与接单记录。将 60 个原始 ID 与正式库、冻结名单及最终执行回执对齐后，得到以下结果。

| 原实例如何退出或留在工作队列 | 数量 | 能从证据确定的结论 |
|---|---:|---|
| 11 月 30 日批量取消并归档 | 44 | 这 44 个分别命中清理回执的取消列表和归档列表。原决定覆盖 43 项冻结求助及 15 项过期老单，实际共处理 58 个实例，与本清单重合 44 个。执行修订采用先取消原实例、再归档的做法，取消同时作废仍开放的求助。原业务交付需另找成果与验收。 |
| 因其他原因取消 | 5 | 去向各异。例如 `47d25025` 的原决定明确停止采购与找源。`4a43e23f` 的取消理由指向后继 `8661dbc8` 和购物车提交 `ddd7b7ea`，两者在正式库可关联，提交使后继进入 terminal_done。其凭证只支持购物车阶段，原记录保留不得重复采购或付款的限制。 |
| 已进入 done 后归档 | 2 | `8f837da8` 与 `e981c941` 有真实节点流转和提交，两者从未取消。具体业务验收范围以各自的原条款为准。 |
| 仍在办 | 9 | 全是旧模型 1。最近一次原任务流转为 11 月 11 日 14:42 的退回；截至 12 月 3 日 07:58，近 7 天 0 份提交。 |

11 月 29 日登记的 Owner 决定将冻结案和过期旧单作为历史记录归档，对过期 v2 单明确要求停止重派。归档是旧执行实例的永久管理终态，若需重做必须建立新的实例 ID。正式库在 12 月 3 日 08:15 的最后一个新 Workflow 实例创建于 11 月 28 日 16:05，11 月 30 日清理后创建的新实例数为 0。逐项归类、原案例结案和旧实例归档均不能证明另一个执行者已经接手。[原裁决 §1–2、Q2](/Users/yanfenma/workspace/artifacts/goal-svc-workflow-zero-ops-001/systemic-formal-v1/07-OWNER-RULINGS-F2.md:15) · [执行修订](/Users/yanfenma/workspace/artifacts/goal-svc-workflow-zero-ops-001/systemic-formal-v1/specs/SPEC-SAFE-CLEANUP-EPOCH-EXEC-V1.md:129) · [58 项实际回执](/Users/yanfenma/workspace/artifacts/goal-svc-workflow-zero-ops-001/systemic-formal-v1/f11/live/epoch-step-b-receipt.json)

有些原目标早已有替代实例。按这 60 个原 ID 查询正式库的 `metadata.rebuildOf`，可核对三条关联，包括批量清理组的 `a0c1b8f8 → c7d20ade`、`e1a07d92 → 01af34b4`，以及另行取消的 `4a43e23f → 8661dbc8`。三个后继分别在 11 月 6 日已有两张提交并进入 terminal_done，其中前两例的现场 QA 仍记录了 SKU、数量或材质安全证据缺口。[现场 QA 对账](/Users/yanfenma/workspace/artifacts/goal-svc-workflow-zero-ops-001/R106-case-matrix/R106-M7-semantic-QA-v4.md:32)

另一种关系 `metadata.replacesInstanceId` 查到 6 个原 ID 对应 7 个替代实例。7 个都创建于 11 月 9 日，正式提交为 0，如今均已取消并归档。其中 6 个停在 publishing，另 1 个停在 entry。平台发布结果仍需从原平台读回。此前的六对候选文档另行登记了后续承接的条件。[六对候选及其承接条件](/Users/yanfenma/workspace/project/svc-workflow/docs/R131_LEGACY_SUCCESSOR_HANDOFF.md)

60 个原实例共有 112 张 Assistance Case，其中 93 张曾升级。按原案 ID 核对，治理子单绑定、Owner 接手意图和受管子实例均为 0。上述三个重建后继由实例元数据及其真实提交另行认回，这些渠道的观察不能互相替代。正式库之外可能另有交付记录。

原库另有一组容易误读的数字。12 月 3 日 08:16:11 的只读快照中，上述 44 个清理项里有 9 个在取消后仍反复写入投递失败，累计 3,504 条 `open` 责任记录，全都标为 `delivery_failed:delivery_rejected:AGENT_PROCESS_TURN_FENCED`，零条有领取人。44 个原实例在取消后均无业务节点流转。这 9 个已取消 ID 与表中仍在办的 9 个完全不同。

后续统计应保留全部 60 个原 ID，分别登记原需求的继续或停止决定、接收人的凭证和原验收结果。9 只表示旧实例仍在队列的数量。仍需履行的独立业务目标总数待逐项核定，多个原实例也可能服务于同一目标。

## 内容制作与分发（18 个原任务，35 张升级单）

| 原实例 ID | 定义版本 / 快照节点 | 升级案数 | 父实例状态 | 历史材料支持的第一步 | 依据行 |
|---|---|---:|---|---|---:|
| `c423f9d0-f767-4293-8589-c53bbd384d4b` | `bip_article_pipeline_v5_blog_author_202609` v1 / `distribution` | 1 | 已取消并归档 | 分平台核对子任务、原请求和回执。 | 117 |
| `89f19a8b-da6a-4eed-819b-730b49aa670c` | `bip_article_pipeline_v5_blog_author_202609` v1 / `verification` | 7 | 已取消并归档 | 调度者按原尝试核对实际效果和未知结果。 | 118 |
| `2a5c8a00-8716-4bae-8ac4-a37fea07ab6f` | `bip_article_pipeline_v5_blog_author_202609` v1 / `distribution` | 10 | 已取消并归档 | 分平台核对子任务、原请求和回执。 | 119 |
| `82eb24e6-4a6f-43fa-8840-061e130a5c9b` | `bip_podcast_episode_retrospective_self_acquire_v1_202610` v1 / `acquire_assets` | 1 | 已取消并归档 | 核对原始素材来源、数据及文件摘要。 | 120 |
| `05fd0f3d-aea9-4884-808b-95eab526b062` | `bip_podcast_v1` v1 / `external_intake` | 1 | 在办非终态 | 核对原执行身份、准入结果及外部依赖。 | 121 |
| `a65e1cb2-89c5-415a-8126-8666dbb3ccb0` | `single_platform_dist_v1` v6 / `publishing` | 1 | 已取消并归档 | 核对同平台发布事实、替代子任务及原定义出口。 | 122 |
| `0f960c7f-2542-4b9a-9f7d-fde84a7a0da3` | `single_platform_dist_v1` v6 / `publishing` | 1 | 已取消并归档 | 核对同平台发布事实、替代子任务及原定义出口。 | 123 |
| `5f5fa1e4-4d86-4851-af84-ac1ccf7879c8` | `single_platform_dist_v1` v5 / `waiting_authorization` | 2 | 已取消并归档 | 原发布者核对既有平台决定、范围、时效及效果。 | 124 |
| `8197537d-0f2e-467a-9e0c-8e6e3d670efe` | `single_platform_dist_v1` v4 / `publishing` | 1 | 已取消并归档 | 只读核对既有发布及回执。 | 125 |
| `e266baff-41b4-45d7-9f26-20faf0e98363` | `single_platform_dist_v1` v6 / `publishing` | 1 | 已取消并归档 | 核对同平台发布事实、替代子任务及原定义出口。 | 126 |
| `9975aa98-0c5a-4a24-a312-1df8828327a4` | `single_platform_dist_v1` v5 / `waiting_authorization` | 1 | 已取消并归档 | 原发布者核对既有平台决定、范围、时效及效果。 | 127 |
| `a70577fb-d2e6-4f2f-8a5a-6cea6c5c62d3` | `single_platform_dist_v1` v6 / `publishing` | 1 | 已取消并归档 | 核对同平台发布事实、替代子任务及原定义出口。 | 128 |
| `06905ef3-2073-43ad-8b70-830257dee1ee` | `single_platform_dist_v1` v5 / `waiting_authorization` | 1 | 已取消并归档 | 原发布者核对既有平台决定、范围、时效及效果。 | 129 |
| `0e17efaa-a355-414e-9bfe-7b458d5e261a` | `single_platform_dist_v1` v6 / `publishing` | 1 | 已取消并归档 | 核对同平台发布事实、替代子任务及原定义出口。 | 130 |
| `ead8fc1f-a06d-4856-be8b-dc87f3c78cb2` | `single_platform_dist_v1` v5 / `publishing` | 1 | 已取消并归档 | 核对原请求的准入及定义出口。 | 131 |
| `b08748ff-2e83-4e17-a7fb-b22703c37a48` | `single_platform_dist_v1` v5 / `waiting_authorization` | 2 | 已取消并归档 | 原发布者核对既有平台决定、范围、时效及效果。 | 132 |
| `57f81c18-3eaa-4b06-9709-1356cee75188` | `single_platform_dist_v1` v6 / `publishing` | 1 | 已取消并归档 | 核对同平台发布事实、替代子任务及原定义出口。 | 133 |
| `407141d7-2013-4ec9-b830-bb6297308920` | `single_platform_dist_v1` v5 / `waiting_authorization` | 1 | 已取消并归档 | 原发布者核对既有平台决定、范围、时效及效果。 | 134 |

## 人力与流程维护（14 个原任务，18 张升级单）

| 原实例 ID | 定义版本 / 快照节点 | 升级案数 | 父实例状态 | 历史材料支持的第一步 | 依据行 |
|---|---|---:|---|---|---:|
| `e71ee523-e1ff-4222-95db-903572287d10` | `agent-file-slimming-v1` v1 / `slim` | 1 | 已取消并归档 | 核对原调用者、所需权限及该 Visit 的准入。 | 142 |
| `9142ae31-d051-4330-845a-c3ff89d8cf2f` | `agent-file-slimming-v1` v1 / `slim` | 1 | 已取消并归档 | 核对原调用者、所需权限及该 Visit 的准入。 | 143 |
| `7f25beb5-5f7c-4ec0-827b-b8dff725f89f` | `agent-file-slimming-v1` v1 / `slim` | 1 | 已取消并归档 | 核对原调用者、所需权限及该 Visit 的准入。 | 144 |
| `3ed0e0be-342f-4fd9-b25c-581b523a61e4` | `agent-file-slimming-v1` v1 / `slim` | 1 | 已取消并归档 | 核对原尝试、命令与批准路径下的产物。 | 145 |
| `dea06a04-a393-40d5-857b-dfaf19cc6139` | `agent-file-slimming-v1` v1 / `slim` | 1 | 已取消并归档 | 核对原调用者、所需权限及该 Visit 的准入。 | 146 |
| `f9e8036d-c1cb-4960-a5bc-e0ff005c8442` | `global-stall-governance-recovery-v1` v1 / `step_1` | 2 | 已取消并归档 | 核对原调用者、所需权限及该 Visit 的准入。 | 147 |
| `728b64a6-79de-4c1b-a3e5-ba07ee584098` | `hr-rd-definition-repair-v1` v5 / `step_2` | 1 | 已取消并归档 | 按权威目录版本核对原身份及合法读取范围。 | 148 |
| `2a39d45b-66f0-4211-879d-eab4d55f539f` | `hr-rd-workflow-debug-v1` v1 / `step_1` | 1 | 已取消并归档 | 核对原执行身份、准入结果及外部依赖。 | 149 |
| `63be3e2d-4453-446b-bb95-25eb3a438127` | `hr-workflow-definition-improvement-v1` v2 / `step_5` | 1 | 已取消并归档 | 核对原版本发布回执、节点许可及实际采用样本。 | 150 |
| `cbc576bb-d1bc-4644-9490-367ab7c8cbbd` | `hr-workflow-definition-improvement-v1` v2 / `step_5` | 1 | 已取消并归档 | 核对请求身份、发布版本与效果回执。 | 151 |
| `3a1e74fc-801e-4b25-aa20-43e03516d09b` | `hr-workflow-definition-improvement-v1` v1 / `step_3` | 2 | 已取消并归档 | 调度者按原尝试核对实际效果和未知结果。 | 152 |
| `21207596-48a3-4e2b-8e5f-2782200e2fae` | `hr-workflow-definition-improvement-v1` v1 / `step_1` | 2 | 已取消并归档 | 调度者按原尝试核对实际效果和未知结果。 | 153 |
| `4ac69c1c-9adf-4278-8df2-a5c8f0d94366` | `hr-workflow-definition-improvement-v1` v2 / `step_4` | 2 | 已取消并归档 | 调度者按原尝试核对实际效果和未知结果。 | 154 |
| `97f1940e-16d7-44cc-bea3-d0040e6ee20f` | `hr-workflow-definition-improvement-v1` v2 / `step_5` | 1 | 已取消并归档 | 核对定义发布版本、摘要、回执及采用样本。 | 155 |

## 研发与部署（12 个原任务，13 张升级单）

| 原实例 ID | 定义版本 / 快照节点 | 升级案数 | 父实例状态 | 历史材料支持的第一步 | 依据行 |
|---|---|---:|---|---|---:|
| `ddd39781-b2d9-40ce-8e16-05a75e1de3f8` | `adc-backend-dev-v1` v6 / `dev_self_check` | 1 | 已取消并归档 | 核对原 RETURN 的构建、canary、健康与故障注入证据。 | 163 |
| `38b715b4-a3c6-4ce1-a1c3-fb5c80261317` | `adc-backend-dev-v1` v7 / `dev_self_check` | 2 | 在办非终态 | 按批核对修复制品、发布回滚证据与实际效果。 | 164 |
| `36403d46-4208-45dc-b9f8-946c6f1d2104` | `adc-backend-dev-v1` v6 / `dev_self_check` | 1 | 已取消并归档 | 核对原 RETURN 的终态、失败出口、CAS 与发布回执。 | 165 |
| `7c9d6969-9f43-473a-a7b2-efa1e6d399a1` | `adc-backend-dev-v1` v6 / `dev_self_check` | 1 | 已取消并归档 | 核对定义图修复、存量处理与发布读回。 | 166 |
| `0e31f767-366e-47b6-9b1e-fee86f3736ad` | `adc-backend-dev-v1` v6 / `dev_self_check` | 1 | 已取消并归档 | 核对准入解耦、健康切换及隔离 canary。 | 167 |
| `7532c470-2cbe-46ef-b4b3-73417cbe1b37` | `adc-backend-dev-v1` v7 / `dev_self_check` | 1 | 在办非终态 | 核对成功启动会话及五实例原恢复回执。 | 168 |
| `7cd02846-67e1-4458-a096-297a7c8fd32f` | `adc-backend-dev-v1` v6 / `deploying` | 1 | 在办非终态 | 核对原部署制品、已有许可、环境效果和验收。 | 169 |
| `e6b49415-dc3c-42ab-9364-41f45d5022d8` | `adc-backend-dev-v1` v7 / `qa_review` | 1 | 在办非终态 | 按原验收条款复查配置、请求效果与提交。 | 170 |
| `e086d50e-40a3-47c0-90c7-964a3504cc8d` | `adc-backend-dev-v1` v7 / `dev_self_check` | 1 | 在办非终态 | 核对三方版本、真实子进程接纳与合法提交。 | 171 |
| `023a28ff-d46d-4bd0-bc38-a55f681a9bb4` | `adc-backend-dev-v1` v6 / `dev_self_check` | 1 | 已取消并归档 | 核对当前输入、父责任接纳及未知效果。 | 172 |
| `3cdff891-07fb-43bb-87dd-5d978163d255` | `adc-backend-dev-v1` v6 / `dev_self_check` | 1 | 在办非终态 | 核对构建、身份回归及从送达到业务提交的回执。 | 173 |
| `480b6dd9-b1d1-4570-aec6-f8d4962f0da2` | `adc-backend-dev-v1` v6 / `test_env_deploy` | 1 | 已取消并归档 | 核对原测试环境、部署事实及授权。 | 174 |

## 家庭材料核证（2 个原任务，2 张升级单）

| 原实例 ID | 定义版本 / 快照节点 | 升级案数 | 父实例状态 | 历史材料支持的第一步 | 依据行 |
|---|---|---:|---|---|---:|
| `a0c1b8f8-6b9c-4da7-85f7-ddb39e2e3204` | `family-shopping-evidence-v1` v2 / `step_3` | 1 | 已取消并归档 | 只读采集精确 SKU 及可复核证据。 | 182 |
| `e1a07d92-d2d0-4e58-a9a5-e715df276435` | `family-shopping-evidence-v1` v2 / `step_3` | 1 | 已取消并归档 | 核对原取证回执，补齐规格、库存及价格证据。 | 183 |

## 构想初审（3 个原任务，3 张升级单）

| 原实例 ID | 定义版本 / 快照节点 | 升级案数 | 父实例状态 | 历史材料支持的第一步 | 依据行 |
|---|---|---:|---|---|---:|
| `d48929d4-9a40-4c11-afbd-426766e7ff42` | `idea_pool_v1` v2 / `tier1_review` | 1 | 已取消并归档 | 核对原主体及合法继承，并在同版本验证准入。 | 191 |
| `938ecac8-8955-404f-b1d9-33b502cb10ba` | `idea_pool_v1` v2 / `tier1_review` | 1 | 已取消并归档 | 核对原主体及合法继承，并在同版本验证准入。 | 192 |
| `f55ec699-faaa-443d-afdb-9f7c9db852d9` | `idea_pool_v1` v2 / `tier1_review` | 1 | 已取消并归档 | 核对原主体及合法继承，并在同版本验证准入。 | 193 |

## 11 月 19 日单列（3 个原任务，11 张升级单）

| 原实例 ID | 定义版本 / 快照节点 | 升级案数 | 父实例状态 | 历史材料支持的第一步 | 依据行 |
|---|---|---:|---|---|---:|
| `97cbc554-a290-499b-8b95-cfbb082d4b90` | `family-education-activities-v1` v1 / `conduct` | 1 | 在办非终态 | 认回参与者对实际开展或暂缓的回复，缺失时向当事人确认。 | 197 |
| `a8f3db80-1e76-4c61-bbe8-04dacd1564da` | `bip_article_pipeline_v5_blog_author_202609` v1 / `publishing` | 4 | 已取消并归档 | 核对发布身份与配置，查明新发布阻塞。 | 199 |
| `db6f0a74-3a59-469a-904e-a8d73327c937` | `bip_article_pipeline_v5_blog_author_202609` v1 / `publishing` | 6 | 已取消并归档 | 核对是否向真人呈送终稿，并认回该渠道的真实答复。 | 201 |

## 11 月 19 日附录未覆盖（8 个原任务，11 张升级单）

| 原实例 ID | 定义版本 / 快照节点 | 升级案数 | 父实例状态 | 历史材料支持的第一步 | 依据行 |
|---|---|---:|---|---|---:|
| `16e829c2-af21-435a-b756-ae8749052f79` | `journal_section_production` v3 / `translate` | 1 | 已取消 | 11 月 19 日缺项，见下表同实例。 | — |
| `47d25025-a5f7-4760-b45e-6742403c4afb` | `oxford-tree-level-5-authorized-audio-download` v1 / `step_1` | 1 | 已取消 | 11 月 19 日缺项，见下表同实例。 | — |
| `4a43e23f-5640-4dae-af95-c8b6fb560bcd` | `family-shopping-evidence-v1` v2 / `step_8` | 4 | 已取消 | 11 月 19 日缺项，见下表同实例。 | — |
| `4d12e419-6939-443e-aca6-e22b92205d6b` | `adc-backend-dev-v1` v5 / `test_env_deploy` | 1 | 已取消并归档 | 11 月 19 日缺项，见下表同实例。 | — |
| `59e59f65-4eac-40ba-9d42-f0ea65b70e3e` | `adc-backend-dev-v1` v6 / `dev_self_check` | 1 | 在办非终态 | 11 月 19 日缺项，见下表同实例。 | — |
| `8f837da8-348d-468c-b47f-7384ca1fc7fe` | `biz-explore-v1` v1 / `done` | 1 | 已归档 | 11 月 19 日缺项，见下表同实例。 | — |
| `e6ab4027-9fc3-43d5-a104-9a44b7136136` | `single_platform_dist_v1` v4 / `publishing` | 1 | 已取消 | 11 月 19 日缺项，见下表同实例。 | — |
| `e981c941-d1f1-42c1-8271-5bf48915cebd` | `assistance-def-dd87e30b-e555-4dfe-9e80-4f0cf69aa97b` v1 / `done` | 1 | 已归档 | 11 月 19 日缺项，见下表同实例。 | — |


### 12 月 2 日补核清册外的 8 项

于 2026-12-02 21:57:00（北京时间）复读并核对这 8 个原实例的 11 张升级单。先核对请求节点及升级、解答字段，再按实例与命令回执关联，并按事件顺序检查结案后有无带 Submission 的正式转换。下表的实例前缀与上表完整 ID 一一对应。业务权限、购买、发布以及参与者意思表示，均须在原授权范围内查独立记录。历史理由记录的是发起方的判断。

| 实例前缀 | 这次查到的案件与后续事实 | 证据支持的判断 |
|---|---|---|
| `59e59f65` | 在 `test_env_deploy` 的升级案记录了指派问题及 409。11-05 20:57 以 `RESOLVE_WORKFLOW_ASSISTANCE` 返回 200，解答附有根因及核证字段。随后依次前进至 testing、退回自检、前进至架构与 QA、再次退回自检，五次转换都带提交。后来在自检节点另开一张普通求助，11-26 作废。 | **可先技术核证。** 对账最后一次 QA 退回的提交及自检验收条款。11-05 升级的问题已有后续业务进展，当前自检的完成条件尚待原责任方核实。 |
| `16e829c2` | 翻译节点的求助与升级均提到指派不匹配。升级单随父实例取消作废，未观察到此后转换。 | **可先技术核证。** 核对原定义所设受派主体、此次 Visit 与实际指派。内容是否合格以及取消原因仍需原验收材料。 |
| `47d25025` | 请求涉及音频来源、获取路径及费用，升级说明要求核对授权来源。案件随实例取消，未见随后转换。 | **技术与许可分开核对。** 可查既有授权来源或已许用素材。若候选涉及新许可或费用，需要原权利人或有权者决定。该案缺少获许可或已采购的回执。 |
| `4a43e23f` | 四张升级单均有解决回执，早期案件涉及商品证据与规格，后续有多次带提交的正式推进至 step_8。末张升级单提出确认要求，结案后父实例取消。 | **可先技术核证，部分步骤涉及人。** 核对已有规格、取证及收件记录；实际购买、交付或本人确认需相应独立证据。已有闭案记录不足以确认这三项。 |
| `4d12e419` | 测试环境部署案件的请求、升级材料均涉及执行身份、环境凭据与阻塞。8-26 有解决回执，此后有身份迁移、取消和归档，无业务转换。 | **可先技术核证。** 由原环境维护方核对凭据配置与原部署结果。该回执对再次部署的许可及原业务验收均不足。 |
| `8f837da8` | 方案草拟节点的求助、升级均提出决策问题，解决回执含 `decision`。此后技术、产品、业务评审及 done 均有带提交的前进事件。 | **有决定记录及后续履行证据。** 可先认回既有决定。由哪位获权真人作出原决定，需要可追溯的原授权或答复。 |
| `e6ab4027` | 求助涉及账户授权，升级说明要求核对平台发布结果。案件随实例取消，未见随后转换。 | **先查已有发布事实。** 核对原账户授权、平台链接或外发回执。新的授权或发布效果仍未知。 |
| `e981c941` | 草稿节点的升级记为人工审阅，解决说明记有确认。之后发生一次带提交的前进，目标为 done，并有归档事件。 | **可核到流程完成。** 若原验收要求特定真人签收，仍须核对真实答复及权限。单凭 case 或转换回执无法认定签收主体。 |

这 8 项的升级单中，8 张由解决命令结案（5 个原实例），3 张随实例取消作废（3 个原实例）。表中所列第一步供原工单查证。清单保留 60 个父实例的统计单位。
