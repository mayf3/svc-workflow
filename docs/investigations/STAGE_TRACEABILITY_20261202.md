# 需求、数学模型、形式证明与实现的追溯矩阵

审查基线为 `ad24b568503c03266abdca9383be2a81b4661281`。模型列将已有 Contract 写成可检验的关系，解释权归原 Spec。证明列标明具有机器检查的切片，其余格写“开放”代表此次未找到对应机器证明。源码、迁移或测试名称给出可回到实际工程的坐标，只有[执行记录](../reports/STAGE_REFACTOR_VERIFICATION_20261202.md)列出的用例有本轮运行证据。

人工求助的业务目标、跨仓模型和 73 个业务实例的运行截面另见[人工求助任务专项核查](HUMAN_ASSISTANCE_TASKS_20261202.md)。

## 四层如何相接

1. **需求 → 模型**。Goal 表述希望解决的问题；Decision 和 Contract 决定哪些输入、输出及失败结果合法。保留 Spec 写明的角色、数据范围、时钟与版本条件。
2. **模型 → 证明**。将实例、Visit、事件、回执及观察结果映射为集合、关系或状态转移；定理量化模型允许的所有输入或有限历史。前提随定理一起记录。
3. **证明 → 实现**。明确数据从哪些列取得、怎么排序、何时提交、哪个错误标签还原哪种结果；为每个跨层假设找反例。源码哈希固定被比对的版本。编译成功本身不能证明这一步。
4. **实现 → Evidence**。把 Observation 绑定到 Claim、环境与提交，记录反例和正例。比如“重试返回 422”“数据库只有一份完成回执”“调用方能知道提交成功”是三个不同命题。

### 可跟读的三条链

| 契约 | 模型与性质 | 证明链接及前提 | 实现绑定与反例 |
|---|---|---|---|
| WEP V2 §§2–3，当前工作何时可行动？ | 对当前 Visit 的开放 DISPATCH，令 E 是同 activation 的事件，按 (created_at,id) 逆序。t = E 非空时首事件的 newTime，否则为 initial。t > now 返回 WaitingForTime(t)，其余到期分支返回 ActionableNow。无激活、已闭合、HUMAN 都可行动。 | 候选 [Eligibility.lean](../../formal/eligibility/Eligibility.lean) 的 head_is_latest_matching、projection_agrees、waiting_iff、historical_empty_join_loses_future_initial 等共 7 条。输入假定包含全部匹配事件且排序正确，时间在同一有序尺度；不推导查询快照和 READY 准入。 | [共享投影](../../src/application/workflow_instance/eligibility.rs) 的 LEFT JOIN、排序、COALESCE 和 classify。域/全局/详情三条 SQL 使用同一片段，工作清单复用详情基础查询。零事件且初值晚于读时钟的 PG 反例使旧 SQL 失效；写入端的常规初值等于数据库激活时刻。 |
| CTR-VAI-008/014 与 WAKE_ALREADY_DUE V1，重放不得重做已提交业务 | K = (principal,idempotencyKey)，同 hash 的已提交结果固定；异 hash 发生冲突。业务事实、审计、提交及对调用方的可见性分别建模。 | 主线 [WakeReceipt](../../formal/wake/WakeReceipt.lean) 的 run 和有限次 replay 定理；[WakeDurability](../../formal/wake/WakeDurability.lean) 的 arbitrary_replays_preserve_state_and_only_observe_original_or_unavailable 与 unknown_commit_does_not_reveal_durability。只在模型的事务、可达状态和读结果前提下成立。 | [Wake 事务](../../src/store/postgres/workflow_instance_repository/wake_transaction.rs) 的占位、锁、拒绝落账与提交；[PG 回归](../../tests/visit_activation_v1/wake_receipts.rs) 覆盖同键并发、拒绝、提交失败、重试等。JCS 实现和 PG 所有隔离交错缺少全程序精化证明。 |
| CTR-VAI-012，模型 3 的两个旧命令应确定性拒绝 | Fresh(k,h) 写 R[k]=(h,422,label)；若 R[k] 存在且 hash 相同，要求 decode(R[k])=原拒绝，业务事实集不增。 | 本次没有为两个 revise 解码器建立 Lean 精化。Wake 的模型范围限定在 Wake。 | [普通 revise](../../src/application/workflow_instance/revise.rs)、[组合命令](../../src/application/workflow_instance/revise_and_transition.rs)。旧实现把相同标签解成 StorageError；[应用入口及真实回执回归](../../tests/28_visit_activation_v1.rs) 同时检查状态、标签、回执数、实例版本和业务事实。 |

## 主线治理 Spec 的逐项索引

共 42 份 Spec。下列 24 行对应 frontmatter 的 accepted 值，含一份历史状态漂移；本表按文件名定位，空身份与生效条件见备注。表内文件名从 `docs/specs/` 起算，一般前缀为 `SVC_WORKFLOW_`；最后两项权限文件使用完整文件名。“开放”只描述形式证明；有测试的领域也可能是开放的。

| Spec、要求 | 数学模型 / 待核验不变量 | 形式证明进度 | 代码、测试或证据入口 |
|---|---|---|---|
| ACCEPTANCE_CONTEXT_BINDING_V2 · CTR-ACB-003/005/007 | 选定供应者与绑定一致；Context 修订和 ADVANCE 同一事务 | 开放 | `domain/definition/acceptance_binding.rs`、`combined_transaction.rs`、tests/41_acceptance_context_binding_v1.rs |
| ACTIVE_AGENT_LIST_V2 · CTR-AAL | 活跃执行者集合由当前 Visit 投影，分页后无重复/遗漏的前提需明确 | 开放 | `query_global_instances.rs`、tests/23_global_coordinator.rs |
| CANONICAL_IDENTITY_RECONCILIATION_V2 · CTR-CIR-003 | 迁移限定源与目标，历史主体保留；从唯一 successor 求当前身份 | 开放 | `src/bin/identity_repair_v1.rs`、`src/store/postgres/identity_successor.rs`、tests/34_identity_repair_operator.rs |
| COORDINATOR_CONTROL_PLANE_V1 · CTR-CP | 角色、域、动作的允许关系；权限写与审计共事务 | 开放 | `src/application/coordinator_control_plane.rs`、tests/35_coordinator_control_plane.rs |
| CURRENT_TASK_INPUT_V1 · CTR-CTI-002/004 | 同一快照、同一任务；有界正文与内容摘要绑定 continuation | 开放 | `current_task_input/selection.rs`、`bodies.rs`、tests/current_task_input/snapshot_and_failure.rs |
| DEFINITION_GRAPH_DIAGNOSTICS_V1 · CTR-GD-002 | canonical codes 映射为静态消息，排序去重、上限 32；不改变 validator 决策 | 开放 | `src/application/definition_governance/diagnostics.rs`、tests/30_definition_graph_diagnostics.rs |
| DEFINITION_INPUT_CONTRACT_MEMBER_READ_V1 | 成员、版本状态、投影字段构成有限读关系 | 开放 | `definition_repository/input_contract.rs`、tests/40_definition_input_contract_member_read_tests.rs。该文件用 implementation_authorized_now 记录历史批准；未显式声明 implementation_authority: contracts，独立实施复核栏仍 PENDING。 |
| DEVELOPMENT_GOVERNANCE_ADOPTION_V1 · CTR-ADOPT | accepted lock 与 vendored bytes 匹配，位于权威分支 | 确定性完整性检查 | `.agents/tools/verify_governance.py` 本轮通过；该结果限于治理包。 |
| DISPATCH_INTENT_KEYSET_CONTINUATION_V1 · CTR-DKC-001/002/004 | 当前页游标与排序使用同一复合键；并发写下的承诺弱于冻结全集 | 开放 | `query_dispatch_intents.rs`、tests/29_dispatch_intent_keyset.rs；候选的 OwnerKeyset 涉及另一条生产器路径。 |
| EXECUTION_CONTROL_V1 | V3 文本显式整体接替 V1/V2；原始 V1 frontmatter 仍 accepted | 回链漂移 | V3 的 supersedes、Spec index 与 V1 对读，保留历史记录。 |
| EXECUTION_CONTROL_V3 · CTR-SWEC-002 | 每通道独立结算，有限重试与 dead-letter；幂等键绑定实际效果 | 候选 17c47b5 的 RetryArithmetic 对指数/上限等切片有证明；外部实际交付开放 | `src/store/postgres/outbox.rs`、`src/forum_sync.rs`、0032、tests/48_outbox_three_channels.rs |
| GLOBAL_WORKFLOW_READER_V1 | 只读集合随授予角色扩展；不增加写入动作 | 开放 | `query_visibility.rs`、tests/23_global_coordinator.rs（含 reader_gains_no_write_or_assistance_powers） |
| GOVERNANCE_CHILD_RETURN_V2 | 选定 source、case、child 的不可变关联；按命令结果约束事件基数 | 开放 | `assistance_transaction/governance_child/`、0029/0030、tests/44_governance_child.rs |
| HUMAN_EXECUTOR_NORMALIZATION_V2 · CTR-HEN2-001/003 | 精确计划内的有限映射；通过追加事实修正，无虚构业务动作 | 开放 | `src/bin/human_executor_normalization_v0.rs` 内 SPEC_ID=V2、tests/35_human_executor_normalization_v0.rs；代码、文件名、操作授权需分别核对。 |
| INVALID_RETURN_REFERENCES_HTTP_422_V1 · CTR-1 | 无效 RETURN 引用投影到确定的 422 与受限 detail | 开放 | `src/http/error.rs`、tests/33_return_contract_projection.rs |
| OWNER_OBLIGATION_WORKFLOWS_V3 | 持久责任唯一；有限候选集、跨轮保留游标时才能给出选择上界 | 候选 17c47b5 有 OwnerKeyset 的有界选择证明。V3 中跨服务的 3·T·(1+3·E_RETURN) 完整业务上界开放。 | `owner_obligation/reconcile.rs`、`transition_checks.rs`、0031、tests/46_owner_obligations.rs；Core 的尝试次数前提须在 Core 绑定 |
| PREREQUISITE_ORCHESTRATION_V4 · CTR-SWPO | READY 为 opt-in 普通调度的必要条件；不可恢复的未知保持 UNKNOWN | 开放 | `prerequisite.rs`、`query_ready_intents.rs`、tests/45_workflow_prerequisites.rs |
| PRINCIPAL_SUCCESSOR_MIGRATION_V1 | 单次离线 OLD→NEW 精确迁移，重新执行只能在确切后态下 NOOP | 开放；主线交付物缺口 | Spec § 实现清单（约第 429 行）命名的 `src/bin/one_time_principal_successor_migration_v1.rs` 在 ad24b56 缺失。另一个 identity 工具拥有不同作用域。不能据此判定生产有没有执行过。 |
| VISIT_ACTIVATION_IMPL_V3 · CTR-VAI-004/008/012/014 | 当前 Visit 与 activation 唯一对应；不可变的建立/闭合事实；以语义模型选择命令 | 仅 Wake 子集在主线机证；CTR-VAI-012 在本候选由回归绑定 | `activation_facts.rs`、`wake_transaction.rs`、0023、tests/28_visit_activation_v1.rs |
| WAKE_ALREADY_DUE_SEMANTICS_V1 | 已到期分支的观察和重试在可达状态与提交边界下保持一致 | 主线 Wake 模型及其适用前提见上表 | `wake_transaction.rs`、tests/visit_activation_v1/wake_receipts.rs |
| WORK_ELIGIBILITY_PROJECTION_V2 §§2–3 | 时间投影、初始时刻、最新事件、严格未来与恰好到期 | 本候选 7 条 Lean 定理 | 三个共享 SQL 读取入口，见上表 |
| WORK_EXECUTION_CLASS_V1 · CTR-WEC | BUSINESS 与 NON_BUSINESS_TEST 分区；正常派发只含前者 | 开放 | 0026、`query_dispatch_intents.rs`、tests/35_work_execution_class.rs |
| WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1 · CTR-AA-008 | AVAILABLE ⇔ 可用动作集合非空；动作是读快照投影 | 开放 | `query_authorized_actions.rs`、`sdk/typescript/src/schemas.ts`、tests/67_authorized_actions_r4.rs；主线 spec_id 缺失 |
| WORKFLOW_WRITE_PATH_ENABLED_ENFORCEMENT_V1 · CTR-WPE | 受治理写动作守卫必须在对应写路径内成立 | 开放 | `src/store/postgres/write_path_enabled.rs`、`transition_transaction.rs` 与 tests/authorized_actions_r4/guards.rs；主线 spec_id 缺失 |

另有 **15 份 superseded**，按族为 ACB V1、Active Agent V1、Canonical Identity V1、Execution Control V2、Governance Child V1、Human Executor V0/V1、Owner Obligation V1/V2、Prerequisite V1/V2/V3、Visit Activation V1/V2、WEP V1。**3 份 proposed** 为 DANGLING_INSTANCE_CANCEL_V1、DOMAIN_CREATE_CANONICAL_CONTRACT_V1、INSTANCE_UPDATED_AT_MAINTENANCE_V1；测试或实现已存在时，单靠 proposed 文件无法扩大授权。主线 Spec README 的发现表尚未覆盖全部 42 份。

当前工作目录有 21 份 Spec（14 accepted / 4 superseded / 3 proposed），其中 20 个文件名也出现在主线。VAI V1、WEP V1 在该线的文本仍为 accepted；另外一份只在该线出现的 TRUSTED_FLEET_PRINCIPAL_CUTOVER_V1 是 proposed。主线 conformance 脚本还请求缺失的测试目标 `27_trusted_fleet_principal_cutover_v1`。部署清单应固定 Ref 和制品，避免同名功能跨历史拼装。

## 本地失败责任线的原语

这一线的蓝图、纯函数和运行回执分处不同提交。下面标明可重建的数学关系和代码事实，其中的候选不提升为 main 的 governing Spec。

| 所属快照、原语 | 模型与要证明的事 | 实现与现有证据 |
|---|---|---|
| dd25d2f 的预算与失败责任 | 根预算 C、已耗 u、已留 r ≥ 0，约束 u+r≤C。该不等式只证明容量安全；还需另证同键 replay 不占新额度、失败能释放责任。 | `migrations/0029_failed_isolated_responsibility_budget.sql:23–30` 的 CHECK；`responsibility_repository.rs:91,114,136` 的预留、确认、释放；transition 的回执前预留是具体反例。该树无跟踪 Lean 源。 |
| 64f021a 的领取、转交和 ACK | 令 e 为 claim_epoch，接管后 e′=e+1；只有 ACK.e=当前 e 才可按当前领取入账。effect_unknown 与 trusted_not_executed 分属不同动作，未知不能推出可重发。 | `responsibility_decision.rs:69,86,94,104` 的纯转移；`responsibility_chain.rs:137,175,231` 的数据库调用；`tests/wpb_b2/responsibility_chain.rs`、决策表和轨迹 fixture。模型到 SQL 的全状态精化仍开放。 |
| 64f021a 的后台扫描 | 进展命题必须量化“持续可处理”的目标；先取固定页再跳过无法处理的责任，可能永远取不到目标。 | `responsibility_worker.rs:27–68`；两轮 256+1 PG 选页反例见 EVD-STAGE-10。该分支另有 0034_owner_reconcile_fairness，须区分 worker 入口和 Owner reconciliation。 |
| dd25d2f 的 NOTIFY 快路径 | 唤醒是提示，delivered 是对外效果的持久声明；要证明的是 markDelivered ⇒ 获得对应消费者的真实成功。 | `src/main.rs:70–82`、`outbox_notify.rs:54–57` 构成“回调无条件成功”的静态反例。主线与该实验线的触发、领取和结算机制需独立验收。 |

## 冻结合同与其他工程面

- **定义与图**：分别定位 Legacy、model 2、model 3 validator；可达性、唯一 entry、primary 和 RETURN 边的约束依语义模型不同。代码在 `src/domain/definition/graph/`，发布与存储在 `application/definition/lifecycle/`、`definition_repository/`。图有穷、存在验证器与“所有合法事务均保持图性质”的机证之间仍缺映射。
- **实例与事件**：创建、流转、修订、取消、归档、Assistance、导入、管理恢复分属 `docs/contracts/`、相关 accepted 子 Spec、`workflow_instance_repository/`、`legacy_import_repository/`、`admin_recovery_repository/`。核心待证关系为 apply(facts, command)、回执重放、replay(events) 与业务投影是否一致。优先补确定拒绝矩阵、复合命令事件基数与恢复路径，勿把全部命令统一成“恰好一个事件”。
- **鉴权与隔离**：验证身份、Domain membership、Owner、assignee、global read 与 write gate 分别在 `src/auth/`、`src/http/` 和事务层读取。后续证明需写清角色生效时点、读/写快照和撤销时点；仅看签名或 SDK 类型不能推出权限正确。
- **构建与操作**：`build.rs`、迁移清单、`scripts/release.sh`、`contracts/workflow-http/`、SDK 及历史部署回执分别证明构建输入、接口形状或一轮执行。运行态版本与业务成功仍需相同制品、环境和命令的 Observation。

## 应该长期沉淀什么

保留原 Spec 的 Decision、Contract 与稳定 ID。数学定义、前提和定理与可执行模型放在一起；实现文件只维护可调用的唯一规则。在 investigation 中维护跨层索引与开放命题；在 conformance record 中记录本轮的坐标、命令、反例、效果和边界。以后若改变计数上限、故障语义或授权范围，先修订或接替拥有该决定的 Spec；若仅履行既有要求，给现有矩阵补一条证明或反例及其实现坐标即可。
