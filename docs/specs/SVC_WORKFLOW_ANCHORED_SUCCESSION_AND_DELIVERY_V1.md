---
spec_id: SVC_WORKFLOW_ANCHORED_SUCCESSION_AND_DELIVERY_V1
title: 跨版修复接替与同锚交付收口
status: accepted
accepted_by: Root
accepted_date: "2026-12-12"
accepted_proposal_head: 1badce7ccbf99fb1f3b88a49f51a7cf4f752f5d2
accepted_proposal_spec_sha256: e0108ca5c042b2da2988a2c1752eb8269df6e331e96eef50f9a1c6ad93493775
acceptance_record: https://github.com/mayf3/svc-workflow/pull/155
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: 8949e0ea9a6675a8d0dc061d665888b22c3e18e3
revision: proposal-2
scope:
  - enrolled-repair-succession
  - root-creation-ledger-and-writer-cutover
  - anchored-two-repository-git-delivery
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V15
  - SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_9
external_authorities: []
external_artifacts:
  - repository: mayf3/primitives
    path: domains/agent-workflow/lean/AgentWorkflow/M5DistributedOracle.lean
    revision: 5a389dc9aa233e8014522565d68321c200d87240
    role: differential_oracle
  - repository: mayf3/agent-development-governance
    path: tools/validate_anchored_delivery.py
    revision: ad0f3ab658755496fb425c1f0878ad15a693e5a5
    role: mandatory_verifier
  - repository: mayf3/workflow-healing-sensors
    path: executor/unattended_pr_closure.py
    revision: 73eadc05d33895d258dc05298c9eb0d71f3c7ba4
    role: protocol_reference
supersedes: []
superseded_by: null
owners:
  - mayf3
---

# M5-04B 跨版修复接替与同锚交付收口

## 1. Goal

同一原始义务跨版本、跨重试只承担一份有限创建预算。合法复用不收费，替换必须能证明原工作安全退出。对明确指定的无人交付，Svc 统一追踪每个 PR 的原意图、远端效果和查回，直到全部核实或明确保留未决。

## 2. Scope and non-goals

仅处理显式纳管的同域修复族及其绑定的双仓交付。Svc 负责授权交集、持久化、原生业务事务、有限出站适配与唯一收口判词。传感器可提供发现和请求，Core 仍按原规则承接 Visit，独立仓库所有者及受信宿主保留合入权限。禁止替任何仓库接受规格、批准自己的 PR、替换现有任务执行器、泛化为调度平台、修改可见性、读取审计、创建协助单、给凭据扩权、授权真实 PR 操作或生产切版。

## 3. Authority and dependencies

基线为头部 `candidate_base`，下列本仓既有权威均按该提交读取。CTR-ARCH-040 要求新的跨仓信任先由上位权威裁决。[Product V15](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V15.md) CTR-P15-001..003 与 [Architecture v0.4.9](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_9.md) CTR-A49-001..005 是整体后继。两份后继和本规格经独立审查、授权接受且合入 main 后，本规格才在后续实施基线内生效。合入前不得以此签署启动实施。

`external_artifacts` 指定冻结外部工件及使用方式。三个坐标均为源文件，不引用外仓治理 Spec，不授予外仓权力。

| 权威或参考 | 适用范围 |
|---|---|
| 已接受 [Product V14](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V14.md) 和 [Architecture v0.4.8](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_8.md) | 保留原授权、单 Visit 激活、Cancel/Archive、发布屏障、无审计导出。身份迁移例外不可用于修复接替。 |
| 已接受 [Visit V3](SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3.md)、[Execution V3](SVC_WORKFLOW_EXECUTION_CONTROL_V3.md)、[Prerequisite V4](SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V4.md)、[Storage V0.3](../contracts/POSTGRES_STORAGE_CONTRACT_V0_3.md) | 复用已发布 Version、原生准入与激活、执行分类、前提及原命令/事件约束。新增状态仅覆盖本规格的纳管关系、风险与交付，不修改原命令类型或 Storage 的事件矩阵。 |
| 已接受 [GCR V2](SVC_WORKFLOW_GOVERNANCE_CHILD_RETURN_V2.md)、[Owner V3](SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3.md)、[ADH V1](SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1.md)、[M5-03B](SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1.md) | 不接管 INTAKE、REVIEW、受管 effect、Assistance、指定和投影。保留原键、原责任与未决。复用受信通道和失效写者机制，另行授权本协议。 |
| [Lean 基准](https://github.com/mayf3/primitives/tree/5a389dc9aa233e8014522565d68321c200d87240/domains/agent-workflow/lean/AgentWorkflow) | `M5Dedup, M5Ledger, M5Remote, M5Protocol, M5DistributedOracle` 仅用于精化与差分。 |
| [ADG M5-C](https://github.com/mayf3/agent-development-governance/blob/ad0f3ab658755496fb425c1f0878ad15a693e5a5/tools/validate_anchored_delivery.py) | 必须调用的只读判定器。原文件 SHA-256 `f43b9d0bd3be67f256a18c186df40c8b5de584c45d23d65b3466ee07dbf85688`。 |
| [传感器 #10](https://github.com/mayf3/workflow-healing-sensors/tree/73eadc05d33895d258dc05298c9eb0d71f3c7ba4/executor) | `stall_governance_trigger.py`、`workbench_autoticket_bridge.py`、`unattended_pr_closure.py` 的兼容性与替换前置。外仓部署、写者停用、适配器与实际仓库授权必须分别验证。 |

以下为起草阶段的路由记录。接受状态见头部和第 13 节。

~~~text
SPEC_GOVERNANCE_MODE = AUTHOR
AUTHORITY_ACTION = NEW
PLAN_LEVEL = EXEC_PLAN
ASSURANCE_LEVEL = CONTROLLED
ROUTE_STAGE = AUTHORITY_AUTHORING
AUTHORITY_ACCEPTED_IN_BASE = NO
ATOMIC_SPEC_IMPLEMENTATION_PERMITTED = NO
DOCS_FIRST_REQUIRED = YES
IMPLEMENTATION_ALLOWED = NO
OPERATION_ALLOWED = NO
NEXT_ACTION = REVIEW
~~~

## 4. Current State

**STATE-M504B-001**。2026-12-12 在隔离基线读取 OBS-M504B-001..004 的源码与模型。原生外部引用、命令幂等和传感器本地持久化各自有界，未给出所有写者共用的根账、接替及宿主原子比较证明。此判断仅限固定源码，不推断现场状态。

## 5. Observations

- **OBS-M504B-001**。`migrations/0036_active_external_reference_unique.sql:7–9` 按域和非空外部引用约束未取消且未归档行。`src/store/postgres/workflow_instance_repository/create_transaction.rs:128–197` 按原 Principal、键与请求哈希处理旧结果。`migrations/0037_m5_publication.sql:12–36` 定义全局、域与 receipt 的锁序。
- **OBS-M504B-002**。传感器 #10 的审查头 `602f4acfe9f46fa8e0cde1e1b1abf0f3318891d2` 中，`executor/stall_governance_trigger.py:281–335` 挑首条 open 记录复用。`executor/workbench_autoticket_bridge.py:348–389` 固化请求和比对 root。`executor/unattended_pr_closure.py:464–525,538–713` 约束工作流、外键、路径、CI、进程、意图与合入查回。独立文件锁的范围限于其使用者。实施差分须按第 3 节合入坐标核对实际工件。
- **OBS-M504B-003**。`M5Ledger.historical_shadow` 给出唯一活跃仍会从第 7 代、预算 1 错退至第 2 代、预算 9 的历史。`M5Ledger.two_unfenced_writers` 说明双写可能产生两条活跃记录。`M5Remote.weak_snapshot_passes, stale_check_window, indistinguishable_timeout` 分离弱输入、竞争窗口和不可判定结果。
- **OBS-M504B-004**。固定 ADG 第 104–220、224–312、341–376 行从外部配置访问 Git、ref 和 PR，用集合包含判定策略。必需集、候选集、基线和两个摘要仍需调用方验源。合入后的 PR 已经不符合该事前校验器的 OPEN 前提。

## 6. Claims and assumptions

- **CLM-M504B-001**（SUPPORTED）。客户端排序、非空引用唯一和按请求重放无法独自保护归一义务。须在权威根上串行准入、收费和屏障。
- **CLM-M504B-002**（SUPPORTED）。绿色事前检查不能证明远端效果。全锚宿主条件操作、可信来源与独立效果查回均为必要假设。未验证时关闭对应能力。

## 7. Evidence relations

| ID | 来源与关系 | 适用范围 |
|---|---|---|
| EVD-M504B-001 | OBS-M504B-001..003 SUPPORTS CLM-M504B-001 | 第 3 节固定坐标，静态 SQL、客户端和数学反例。真实 PG 竞争与崩溃待测。 |
| EVD-M504B-002 | OBS-M504B-002..004 SUPPORTS CLM-M504B-002 | 同日固定模型与 Python 路径。模型未证明实际托管方、PG 或传感器具备相应能力。 |

## 8. Decisions

- **DEC-M504B-001**（Root 受权接受）。由 Svc 管理单一域内义务命名、共享根预算与独立于图编号的兼容代次。外部引用继续保留原约束。
- **DEC-M504B-002**（Root 受权接受）。把具有真实业务效果的接替收进原生事务，把对外未知效果保留为持久责任。跨根使用同一不可倒退的切版屏障。
- **DEC-M504B-003**（Root 受权接受）。把双仓收口决定归于 Svc，把远端条件执行留给独立授权的宿主。只有原意图与权威查回一致才有收据。

## 9. Contracts

### CTR-M504B-001 — 有限入口、身份与发布

后续实施须将 `M5RepairV1` 接入实际 Svc 受信服务。新增版本化 JSON 操作 `coordinates, lookup, admit, succeed, result, closure, reconcile`，分别读取比较坐标、查候选、准入、接替、查原键、发起有限收口和按已知票据对账。仅受信 mTLS 通道加独立认证的真实 Actor，通道证书、服务身份、调用 Principal、域、操作、有效窗口、指定源、目标和授权代次必须命中当前独立批准的绑定。现行 Domain、成员、身份、原生读写、命令、准入与 Owner 条件仍须满足。M5-03B 的 grant、全局列表、Service 身份或传感器自报不足以授权。拒绝未授权代理，Actor 不得替换。管理面的登记、导入、停写、封印及恢复只能通过独立授权、受控的内部操作，禁止通用授权 API。

服务端按当前独立配置解析 `environment, domain, cohort, writer, policy_revision, eligibility_epoch`。请求携带 `operation, request_id, source_id`。`lookup, admit, succeed` 必须指定 `kind, target_version, expected_generation`。`admit, succeed` 还须带唯一批准的创建请求引用，接替另带前任实例、Visit、状态版本与接替决定引用。`closure` 绑定对应的 K、工作流、状态版本、确切交付代次与有限计划引用。每个新变更必须附 `expected_generation, expected_revision, expected_mode_epoch, idempotency_key`。原键读与对账只接受原键或相应票据，内部结算从原票绑定取得代次并使用锁内核实的当前修订，不得借此发起新动作。每个操作使用封闭 schema，重复、未知、类型错、溢出或歧义输入拒绝。外部坐标只用作定位或比对，不得指定治理配置、任意命令、主机或凭据。

`coordinates` 仅允许已获该域、来源、种类和目标版本独立读许可的 Actor 按单一精确绑定查询，不要求预先知道代次。服务从主库同一受保护快照返回该绑定的 `generation_high_water, root_revision, mode_epoch` 及来源修订。首次使用时，只有权威证明该 K 从未创设才返回代次 0，缺根账也须独立确认无历史且根和预算来源已获准才允许返回初始修订 0。缺证、错域或历史歧义均不得给出猜测值。首次创建对“未存在”原子比较，后续变化须经该入口重取坐标。无写、无预留、无枚举，不披露实例或核准复用。`lookup` 自身仍须带预期代次。任何变更另行授权且在写点比较，过时代次、修订或模式返回 409，禁止自动补值或追新重试。

对业务读取、结果重放和发布重新核验资格。沿用 0037 同域失效与发布屏障，所有新增许可、配置、来源的撤销和同值恢复也必须改变相应权威代次。受保护读取及已认证拒绝先提交脱敏审计再发布，写入与审计同事务，权限检查至发布期间失效不得遗漏。审计在 Svc 内保留恰好 365 日，到期依既有规则清除，无内容导出。仅回传授权范围内的最小判词、键、版本、票据和可见的目标 ID，不回传私有上下文、审计内容、认证材料或探针详情。普通监听器、原 masked 404 和 `classify_visibility` 均不扩权。

### CTR-M504B-002 — 规范义务、代次和兼容关系

`root = (domain_id, original_obligation_id)`，`K = (root, kind)`。根为原义务的不可变身份，不随修复单、触发器、请求键、外部引用、游标、版本、时间窗、别名或取消而改变。统一登记同域可信来源和其唯一、可回查的原始绑定。工作流源必须核对真实根实例、来源实例、Visit、状态版本、现行适用性与来源修订。外部作业源须独立证明签发方、不可变原作业、域和修订，别名必须唯一指向同一根。不得使用无来源的自由字符串。互相矛盾的 `rootInstanceId/rootId/originWorkflowInstanceId/jobId`、过时来源、无法证实的别名、已消失或不可读的根均禁止新动作。维护根账与原键查回不依赖当前能否新建。命名空间和来源标识按类型精确比较，避免分隔符拼接、截断或名称重用。

仅允许由独立策略明确列举的修复种类和 Definition 家族。目标必须是同域可合法新建的已发布 Version，绑定不可变 ID、图与 schema 摘要。每个纳管 Version 另有同域、同族、独立批准的 `contract_major`。旧版和目标版两条关系均须可验证，只有合约主代相同才兼容。相同图编号、编号递增、指向 latest、标签相等或自报兼容都不构成依据，兼容关系撤销必须封闭旧决定。4→9 可以被独立裁定同代或异代。保留原生旧实例固定版本，不热换图。

### CTR-M504B-003 — 权威去重与接替

每个 K 持久化代次高水位，未创设为 0。只选择权威活跃行并交叉核验真实 Instance、当前 Visit、状态、域、Definition 及原义务关联。活跃指实际未取消、未归档、未终结且仍承担该义务。唯一活跃约束按 K 实施，历史行不可参与排序取首。异常多活、断链、活跃代次落后于高水位、历史缺口或生命周期不一致一律隔离待核。普通终结、取消或归档与纳管状态须在同一事务保持一致，不得借旧快照复活。

同 K 每次再准入必须同时通过独立的前代停结核验。涵盖 `succeed`、先取消再 `admit`、终态/归档后再建、导入后重入和别名重入。预留前及末写均须以权威原义务清点所有相关前代、在途发件、执行、交付、Owner/Assistance 和依赖责任。必须证明旧工作已停止新动作，已发生效果已结清，其余可能迟到的旧尝试均已由相应执行权威证明无效果并永久封禁，且该阻断在写点仍有效。对同义务跨种类的冲突动作适用同一要求。取消、终态或只见历史行均不能单独证明停结。发现任何未决、冲突或不能排除风险时禁止预留和新建，保留对账与原案出口。

| 前提 | 决定与效果 |
|---|---|
| 代次缺失、错域、过旧或未来 | 不复用、不创建，不用服务端最新值替调用者补期望代次。 |
| 当前活跃，同 K、期望代次相同、合约兼容 | `REUSED`，原实例、原代次、零新命令、零收费。能够复用时根剩余预算可以为零。 |
| 当前活跃，同 K、期望代次相同、合约不兼容 | 普通准入返回 `NEEDS_RECONCILIATION`，保留原案，禁止静默抢占。 |
| 无活跃、期望代次等于高水位，原义务仍开放且已通过全部前代停结核验、允许新案 | 通过预留后创建高水位加一的新实例。仅有终结历史不阻止合法再准入。 |
| 明确接替且全条件满足 | 对现行活跃代次精确比较，换到前任加一并保留历史。允许经独立决定重开同合约代，普通查重不能触发。 |

`succeed` 只在已封印且现代写者启用时执行。独立授权的同域现任 Owner 须有原生取消及创建权，并批准确切原义务、旧实例及版本、目标和理由。除上述统一要求外，接替决定必须绑定本次核实的前代停结证据。未决发件、活跃执行、待核效果、未完 Owner/Assistance/依赖义务或证据缺失均禁止接替。服务端不得从超时推断停止。不得接管受管 Owner 实例或绕开旧案合法出口。

### CTR-M504B-004 — 逐根预留与费用守恒

独立权限在根首次准入前固定非负上限 `B`。根下所有 kind、版本、旧新写者共用已确认创建数 `S` 和至多一个未决预留 `H∈{0,1}`。完成、取消、归档、接替、换令牌、改配置、重启、换实例、复查、跨扫描周期均不重置或增加 B，不减少 S。原有扫描限额另取交集，永不充当根预算。仅真实新增修复实例收费。轮换登记本身不收费，伴随接替的实际新建恰收费一次。查重、复用、拒绝、查看及 Git 效果不向创建账扣费。

- 在任何可能创建的写之前先独立提交 `reserve`。要求当前 writer 与模式匹配、未暂停、无在途预留、`S < B`，且根修订和键代次符合期望。服务生成永不复用的 ticket，唯一绑定根、K、修订、代次、授权快照、目标、原命令键、请求哈希与 writer epoch。预留占一格，不先算成功。并发其他 kind 同样受限。接替仅可在没有更早预留时准备，末写只消费本次复合请求自己的预留，禁止跨票轮换。
- `confirmed` 仅凭对应唯一创建事实及原收据，把该 H 转入 S。`absentAndFenced` 仅凭权威原操作无效果且永久阻断该票迟到执行的原子证明清 H。拒绝、进程重启、过期、空读、网络超时、丢 ACK、旧 writer 自称停写或本地文件丢失不能独自释放。查回重复、乱序、错票、旧修订均不得改变费用。
- 设 b 为可证历史已收费基线，E 为此后实际提交创建数，包括回包丢失的效果。每个可见提交点均须有 `b + E ≤ S + H ≤ B`，完全结清时 `S = b + E`。缺历史总量、上限、在途票或源身份则冻结该根和相关切版。拒绝数值回绕。零预算禁止发起创建，任何已失败的可重试尝试仍受同一上限。

### CTR-M504B-005 — 真实业务事务与防绕过

纳管清单覆盖指定域和 Definition 族的全部相关 Version、别名及变更入口。原有其他业务、非纳管 Definition 与历史原键不受影响。普通 CREATE、旧触发器、并发批次、内部创建、导入及后发布 Version 均不得为纳管族另走无票入口。准入无法识别时关闭新增。数据库在实际写点强制精确绑定和完整性，不能仅靠入口名、可伪造标记或调用方遵守。原始 `0036` 索引保留。纳管外部引用使用按不可变 K 和新代次分配的唯一受限值并保留原始引用映射，允许原源引用为空、相同或为别名。原生 409 不构成复用证明。终结历史仍可能占用旧引用，禁止篡改历史解冲突。

每个获准票在一个 PG 事务、同一连接内重验环境闸、授权、根、来源、K、预留身份与最新生命周期。原生 CREATE 保留请求哈希、准入、执行分类、前提、Context、Visit、激活、原生 Event 与 receipt。接替须先执行当前 Owner 的原生 CANCEL，再执行 CREATE，两个稳定且不同的命令键，各自保留原事件基数和结果。CANCEL 必须实际成功关闭旧工作，保留 Visit，禁以 no-op 替代。原取消不需客户端版本的旧契约不变，接替附加条件由外层检查。历史归档、活跃切换、关联、根结算和审计与上述效果同提交。部分失败须整组回滚，不留下取消、新实例、激活、旧命令成功或单边收费。可在同事务保存点回滚业务写后，证明零效果并永久封票，保存外层确定拒绝。不得改写其他合法原命令收据。

### CTR-M504B-006 — 持久性、幂等和失败可查

仅增加本范围的前向存储。持久环境模式及高水位、批准来源/别名/版本/操作关系、逐根账和唯一 hold、K 与代次历史、预留及请求结果、交付计划/成员意图/效果与查回证明。约束同域复合外键、原命令和事实唯一关联、非负界限、单活跃、单票、不可改写历史、不可复用意图或凭空删除高水位。不得清理业务事实来恢复容量。保留最低限度的不可逆业务防重事实和摘要，审计按 001 单独到期。读写权分离，不新增通用管理或原始审计读取入口。

外层协议以 `(authenticated_principal, idempotency_key)` 唯一识别请求，域是授权和完整请求哈希的一部分，不能用换域获得第二次同键写入。按 CTR-ARCH-021 对全部请求语义字段做 JCS 和 SHA-256，覆盖域、操作、来源、预期状态与固定版本，排除临时认证材料与传输追踪号。外层请求记录与原生命令回执分别持久化。原生 CANCEL、CREATE 各自沿用原有 `(authenticated_principal, idempotency_key)` 唯一身份、原生完整请求哈希及重放规则。外层票固定映射到各自独立且不与其他操作复用的原生键。不得将域、K、票据或操作类型加进原生唯一键，遇 `PROCESSING` 不接管。相同键不同请求返回 409 冲突。相同请求重取原决定或未决票据，禁止重算为新动作。原查回保留初始身份与授权检查，撤权后不泄露。查回原结果与重新验证当前可复用性区分。失败回执、成功回执和未决查回各自保留。请求键轮换也不得绕过 K、票据或交付槽。

协议返回 `decision, reason, request_id` 及该决定允许的最小字段。成功或确定复用 200，已登记待核或部分完成 202，输入错误 400，缺认证 401，无权 403，受保护对象不存在或不可见同一 404，陈旧修订、代次、已封写者、在途冲突或需协调 409，预算不足或确定不准入 422，权威或存储不可用 503。提交结果不明只能标记 `OUTCOME_UNKNOWN` 并按原键查询，禁止将 5xx 视为零效果。恢复者在同一写闸下先查原始事实，已确认则归账，能排除效果并原子封死旧尝试才可释放，余者保持未决。既有 native/Owner 命令协议不变。

### CTR-M504B-007 — 跨根切版、顺序与恢复

一个环境内所有纳管域、根、种类、新根、发现、创建和收口写者共用唯一持久屏障 `(mode, sealed, mode_epoch)`。每根另设单调 `revision`，所有状态变化按预期修订 CAS 并严格增加对应修订。切版切换须匹配旧模式及 epoch 并递增 epoch，不能靠变回原值恢复旧请求。本地新准入、预留、实际新建、换代与逐项新发送承诺同时检查当前环境闸，禁止从逐根抽样推断全环境已切。只有一主可写且所有入口共用屏障才可启用。多个独立主库或恢复历史不全时关闭新增能力。

| 操作 | 条件和效果 |
|---|---|
| `stop` | 原子置 `paused`，阻止新预留、实际新建、换代与每个新的本地发送承诺。允许受限读取、清点、验证、对账和永久封票。已经取得 011 唯一承诺的外部操作仍可能在暂停后实际生效，须据实记录并排空。 |
| `resumeOld` | 仅 paused 且未封印、模式资格与未决归属完整。旧写者仅指服从同一根账和环境闸的受控适配器。原始无闸脚本永不由该命令启用。 |
| `cut` | 仅 paused，已完成独立核准的写者与旧效果清点、导入核对、禁用旧路径且无根预留、无未决发送、无未决归属。持排他闸重查全部条件并单向置 `sealed=true`，仍 paused。 |
| `resumeNew` | 仅 paused 且 sealed、现代写者唯一、宿主与源授权前提满足。置 `modern`。任何重启、配置回退或恢复均不得在 sealed 后启用旧写者。 |
| 失效或故障 | 关闭相应新写及发送，保留证据、原键与对账。若不能证明全局模式或外部隔离，环境整体冻结。 |

遵守 `migrations/0037_m5_publication.sql:12–36`、`cancel_transaction.rs:177–230` 和 `create_transaction.rs:112–128` 的原生回执先行语义。切版、配置及全局写者变更先取 0037 全局排他。普通写按以下偏序取得所需锁，跳过无关项，禁止反向补锁。

1. 先取同一全局共享闸。在域闸前，按认证 Principal 的 UUID 字节、幂等键的 UTF-8 字节升序，一次性按序取得本事务全部原生命令回执身份。接替在执行 CANCEL 前已按此序处理 CANCEL 和 CREATE 两个键。冲突、重放、处理中按原身份处理，不得把历史效果拼接为本次接替。若需取得外层防重键，在原生键之后、域闸前以稳定顺序取得。只持外层键的预留事务先独立结束，不跨事务持锁。
2. 再经 `workflow_m5_writer(domain)` 取得域闸，依次串行根、K、票据、业务行。各层多项按规范无歧义身份字节升序，交付成员按 008 固定仓序。新身份同样须受唯一键/等价互斥保护。持有后级锁不得再竞争前级身份。原生状态变更涉及纳管时遵守同一顺序，不能先锁实例再等待根。需要补取未预见的锁时回滚，重新按全序取得并复验，不得在结果不明时重发。
3. 禁止反向升级全局锁、持闸另借池连接或持业务事务等待 Git。冲突安全回滚，不伪造确定业务拒绝。广播、缓存、文件锁和单进程标记均不能替代屏障。已承诺的外部尝试在封印前必须核实效果或取得永久禁止迟到且无效果的证据。

### CTR-M504B-008 — 传感器边界与唯一收口责任

创建与交付分别显式登记。兼容 `global-stall-governance-recovery-v1` 的修复发现和 `cto-workflow-development-v1` 的交付工作流。两者不靠名称、URL 或时间相邻推定关联。交付必须有独立核准的同域原义务、K、已发生代次、实例、Visit、状态版本和有限计划绑定。修复单与交付单不同时，必须分别绑定修复单和交付单的实例、Visit、状态版本，查验原始来源及两者间不可变授权关联。两单均必须独立处于已完成的 `completed` 终态，均未取消、未归档，缺任一事实即拒绝。旧交付只可经 007 受控导入取得完整来源，不得伪造新建或填充历史。一个终态不再是活跃行，但其原代次与未决交付责任继续保留。即使旧实例已终结或取消，任何新代仍须满足 003 停结核验，不得覆盖旧代未决或重复消费同一计划。

- 发现适配器从 `scope, persistentCursor, acceptanceCriteria, definitionVersionId, externalReference` 和原触发请求键定位已核来源，原游标、正文摘要与冻结版本均应精确对应。以 Svc 结果回映 `REUSED`、确认 `CREATED`、`NEEDS_RECONCILIATION`、拒绝及未决。仅首次真实新增产生一次创建增量，同键查回引用原效果，不得二次计数。修复请求不可直接作为收口请求。传感器不可自选兼容代次、伪造 epoch 或从任意 409 推断成功。
- 交付限 `mayf3/mayf3-hybrid-workbench` 和 `mayf3/it-ops-control-plane`，分别记为 A 和 B，各一个规范数字交付 PR。仅允许依 CTR-P15-003 与 CTR-A49-004 向各自独立授权的宿主按 A 后 B 条件请求合入。任何外仓治理、规则、授权或审批变更均排除，`dsh-agent-core` 全部 PR（包括 #87）绝对排除。独立批准的版本化计划与 Svc 查得的已完成、未取消、未归档 `completed` 终态、真实 Visit、工作流状态版本、原提交及所需两条 PR 身份必须完全一致。缺一、重复、额外、非规范 URL、异仓、异版或替换一条即停。必须查验目标差异中引用的域及 Owner 存在且获准，拒绝缺失或悬空，禁止变更 `.github/workflows/` 与 `scripts/ops_inventory/validate.py`（含重命名前后）。保留独立进程基线一致性、业务隔离、授权及分离审查门禁。上述工作流、绑定和门禁须在每次新发送承诺前重取。已合入成员按 012 查回其原锚效果，不套用 OPEN 前提。
- Svc 为唯一持久意图、发起和总判词所有者。传感器可发现、提交、只读查询及展示同一结果。原独立脚本发送、分支更新与自行签发成功回执必须在接管前被排除。旧 `closure-intents.json`、`unattended-pr-closure-receipt-v2` 或本地报表只能作为查找线索，逐项向权威重核，不能直接导入为成功。不得凭本规格给外仓代码或现场脚本赋权。旧写者无法证实停用或仍能独立发送时，不得激活新发送。

### CTR-M504B-009 — 独立来源与同锚快照

每个计划成员持久化唯一 `(host, repository_id, PR_number)` 占用，跨根、代次、别名和并发请求不得重复认领。按固定顺序在同一事务内取得两项。首次发送前冻结完整计划及每项不可变目标 T，并绑定唯一意图 ID。所有字段均须有独立来源、版本、有效期及可查摘要。缺项、重复键、零值替代、失效、来源冲突或不可复核均阻断。请求正文、仓库工作分支、日志和模型输出不能决定授权。

| T 的组成 | 受信来源和核对 |
|---|---|
| 工作流及执行资格 | 008 的权威计划、服务端原始事实与当前授权，含环境、来源、工作流版本、授权和宿主防重代次。每项 `(mode, mode_epoch)` 记录该项取得唯一发送承诺时的历史准入事实。准备时预绑，承诺点必须仍与当前值精确相等。 |
| 仓库与基线 | 独立受控映射给出稳定 repo ID、OWNER/REPO、宿主、指定 main、受信对象库和所需基线 SHA。托管方给出 PR ID、实际目标仓、main 当前 tip、来源仓、完整分支 ref 及头。要求计划指定的 required_base 等于当次指定 main tip 与 PR base OID，实际目标分支为 main。禁止挑选更弱祖先。 |
| 候选和构建 | 来自同一许可来源仓和完整分支的真实 ref、PR 头、candidate_head 和独立 CI 记录 tested_head 必须全等。使用可信对象图验证基线是候选祖先。可接受同一基线的不同合法分叉，不得采信 claimedChain。按批准的构建身份、仓库、头、构建运行和不可变制品 ID 验证测试证明，重算交付制品 SHA-256，与测试证明中非空、非零的 SHA-256 完全一致。 |
| 策略与运行 | 独立审批规则和完整现行分支保护/规则集共同约束。必需检查集非空，按 `(context, provider/app_id)` 无损编码。使用同一仓、确切头、当前有效运行的可信完整分页结果，仅 `SUCCESS` 计通过，歧义、缺页、旧运行顶替、同名异提供者、跳过、待定、失败或缺失均不能满足必需项。原有完整 CI、审查和路径门槛也必须通过。独立审查绑定该头，提交者不得自批。保存审批与策略修订及稳定摘要。 |
| 时序 | 目标包含单调且不可复用的宿主快照代次，覆盖基线、头、检查、审查、资格、策略、制品和授权的失效及同值恢复。记录最早失效时间，执行点须满足 `issued_at ≤ now < expires_at`。上述实时字段任一变化须阻断旧目标。仅本地在承诺后发生的模式切换不属于宿主实时字段，不能掩盖任何授权失效。 |

`canAdvance` 只对 `OPEN`、非 draft、`MERGEABLE`、`CLEAN`、全部门禁通过且快照仍有效成立。候选策略按检查集覆盖，不以版本号比较。过期重取不得改写已有发送意图。A 首次承诺前两项必须各自真实通过 008..010，B 承诺前按 011 的两种互斥条件重核。

### CTR-M504B-010 — 接入冻结 M5-C 判定器

Svc 只读适配器须实际调用第 3 节固定 ADG 文件，核对来源提交和文件 SHA-256。使用受管只读 Python、Git 与 gh 运行环境，固定入口和参数列表，无 shell 拼接、无请求控制的查找路径、仓库配置、凭据或目标。只从 009 验源后的事实生成私有、短存且用后清理的 `--evidence-file`，包含 `required_base, candidate_head, pr_id, tested_head, gate_checks_required, gate_checks_candidate, tested_artifact_digest, delivered_artifact_digest`。独立传入 `--authority` 受信 Git 对象库、`--authoritative-remote` 来源仓、`--target-ref` 完整 `refs/heads/...` 和 `--pr-repository` 目标仓。只允许受控读权限，禁止借该入口写入或向请求方输出原始数据。

须让原校验器执行真实对象类型与祖先核验、`git ls-remote`、`gh pr view` 的 OPEN 及头核验、原生 `set_containment`、tested head 和摘要判定。不得替换为等价重写、布尔传参、改开关或把自报 observed 值填入查询回调。隔离测试可用独立远端和受控 gh 传输夹具。必须交叉核对预先冻结的 T、独立最新观测及输出。仅退出码 0、单一合法 JSON、`can_advance=true`、`CAN_ADVANCE`、六个预期门各一次且全部严格为真、策略关系和 echo 精确匹配时接受。退出 1 按独立可判原因拒绝或不可用，退出 2、超时、异常、超限、未装、错版本或响应不完整均关闭推进。正确区分缺 ref、远端不可用、PR 不存在、旧基线、头漂移、弱策略和摘要失配，保存脱敏原因。不使用部署分类入口判合入。

### CTR-M504B-011 — 条件发送与外部线性化

实施必须交付可执行的受控出站适配器，固定配置且独立验明身份的宿主通道。仅允许 `Snapshot(plan_member)`、`CompareAndMerge(intent_id,T,plan_digest)`、`ReadEffect(intent_id,T)`、`FenceAndRead(intent_id,T)` 四种操作。读写身份隔离。目标宿主必须独立授予确切仓库、PR、动作、执行身份及期限，并证明下述能力，缺任何一项时禁止发送。无通用命令、动态主机、自动重基、更新分支、绕过保护或盲写回退。受控协议的版本、封闭字段、传输认证、严格响应验证、错误分类、超时和大小上界须在实现内固定并验收。

1. 先实调 008..010 核定双仓，继而在同一 PG 事务重验工作流、计划、环境与授权，持久化双仓已核快照及 `PREPARED`。A 先取得承诺，B 须另过下表。每项分别在本项仍满足全部条件且当前模式与预绑值一致时，CAS 置 `UNKNOWN`、写入唯一不可再次领取的发送凭证及审计。该提交为该项发送权承诺点，仅确认提交的原获胜者可发一次。提交不明、重启、重复进程、超时或回包丢失均不得重新发送。尚在 `PREPARED` 的成员只有在原计划未改变且重新通过全部准发检查时才能继续。无人接续须由实际入口或受限恢复执行器触发，禁止仅建表。
2. 宿主在**实际合入的同一线性化点**核实本项承诺、原 T 历史坐标和意图未封禁，原子比较 T 的实时字段与当前事实。须重新核准宿主执行权、当前工作流和计划资格、状态版本、来源、仓库、PR、base/head、制品、审查、策略、检查、授权及其防重代次、有效期与无冲突效果。比较、唯一效果及可回查绑定必须由宿主原子保证。跨侧事实及撤销须通过受信代次同步屏障进入该裁决，或在其变更生效前完成相关意图的宿主封禁/结清。只以历史值核实承诺时的模式和模式代次，暂停本身不撤销该历史事实。其他条件不可冻结为过去的许可。仅有 head CAS、先查后执行、两个独立 API、CLI 返回 0 或本地互斥均不满足。不得声称现行 gh 已提供此能力。
3. `stop` 阻止新的本地发送承诺。已越过承诺点的请求可能迟到，必须作为风险继续处理，不可将本地暂停解释为远端撤销。`FenceAndRead` 须与执行同域串行，返回既有效果或永久封闭该意图且无效果的权威证据。旧意图失效后只有从未发且已原子作废，或全部相关宿主已证明无效果并封禁，才可由新独立审批建立后继计划。已产生单边效果时保留原成员绑定，禁止以另一计划重发或抵销。未知结果只能查回/封禁，不允许重试发送。

**B 的唯一准发条件**。B 在取得本项唯一承诺前必须尚未承诺、仍属原计划、当前模式允许新承诺且 B 自身重新真实通过 008..010。A 还须满足下表两条允许路径之一。宿主接纳 B 时必须核验 B 已取得该唯一承诺及其当前实时条件，并串行复核 A 仍满足一条允许路径。B 的模式按其自身承诺点核定。禁止仅凭本地旧读入队，无法提供该屏障的配置禁止发 B。

| A 的可证状态 | B 的处理 |
|---|---|
| A 已获唯一持久承诺，且 `ReadEffect` 提供独立、可回查、绑定原意图、T 及计划的宿主持久在队证明 `QUEUED`。A 仍 OPEN，未封禁，实时全锚有效且重新实际通过 008..010 | 可按序把 B 的唯一请求也交给宿主。A 入队证明不产生合入收据。宿主可在两项都入队后再逐项执行。 |
| A 已按 012 确认，且发送 B 前再次按 012 验证同一真实效果和 OID，原工作流及双仓绑定仍合法 | 允许 B。无需 A 保持 OPEN，禁止把 A 再送 010 或重发 A。 |
| A 未承诺、仅有本地 `UNKNOWN`、无可核在队证明、失败、封禁、陈旧、缺证，或显示已合却缺 OID/绑定 | 禁止 B 的新承诺与入队，仅按原意图查证或封禁。不得把一次 ACK 当在队证明。 |

若 A 在准发检查后改变，宿主不得凭过时证明接纳 B。A 从在队转为已合须补齐 012 才可走确认路径。B 已承诺但接纳不明时仅查回或封禁，不得重新发送。两项已合法入队后各自仍须满足本条执行条件。单侧失败不得伪造另一侧未生效或总成功。

### CTR-M504B-012 — 独立效果查回与统一判词

`ReadEffect` 按原意图从宿主取得身份、完整执行时 T、执行代次、真实 PR 合入事实与非空有效 `mergeCommit.oid`。另外从独立受信的 PR 和 Git 读面核对确切仓库、PR、原 head、base、执行身份/事件、`MERGED`、同一 OID、提交对象真实存在、绑定原 main 基线且在当前获准 main 历史可达。允许 squash OID 不同于 tested head，仍须有原锚和真实效果关联。不得将分支已删除、当前 main 已前移或事前 OPEN 门失效当作重发理由，不在已合并 PR 上重跑 OPEN 门代替查回。

仅在逐字段一致时原子保存该项 `CONFIRMED`。OPEN、缺 OID、冲突、单一回包、误路由、日志、数据库已写意图、非本意图的手工合入及不可达均不构成确认。`QUEUED` 只证明已入队，不能计入 `CONFIRMED`。结果缺证维持 `UNKNOWN`，已确认同一项重复观察不得增加效果或再发。确定无效果且永久封禁记 `FENCED_ABSENT`。撤权后仅独立授权的查回方可保全原事实，不向已失权调用方披露。

每次发布总判词须重验 008 的全部工作流绑定、两仓原始计划和两项权威效果。效果数取真实宿主提交，已记录数只取 012 确认，二者独立。0 项确认时区分尚未发送、确定拒绝和未知，1 项为 `PARTIAL`，仅 2 项均确认才允许唯一 `GIT_MERGED` 收据与兼容 `merged` 投影，含原工作流及版本、计划摘要、各仓 PR、原 head/base、merge OID 和查回证明引用。历史收据不删除，当前不可复核时停发当前成功声明并标记待核。Git 事实不自动关闭业务义务，不推导 `DEPLOYED`、`PRODUCT_ACCEPTED`、无人值守实测通过或回收创建预算。

## 10. Acceptance

以下是后续实施的硬门禁。所有测试均隔离，使用合成身份、脱敏业务夹具、独立临时 PG 和无生产权限的主机替身。记录精确源码头、依赖 SHA、配置/许可修订、迁移版本、命令、退出码、独立效果计数及脱敏回执。对每条拒绝核对未发生的效果。至少用失活守卫的负控证明关键检查会报错。不得把建表、单纯返回期望枚举、仅调用内存模型或仅比较输入视为实现通过。

| ID | Contracts | Method | Environment | Required evidence | Expected result | Failure condition |
|---|---|---|---|---|---|---|
| ACC-M504B-001 | CTR-M504B-001 | 首次和变更后读取 coordinates，无代次 lookup/变更、坐标过期，替换通道、角色、Actor、域、字段，撤销再恢复，阻断审计 | 双域 mTLS、普通端口、受控时钟 | 认证、发布顺序、到期、兼容快照 | 只给获准单键坐标，无代次不得复用或变更，拒绝无泄露，审计 365 日 | 假身份、过期复活、普通读扩权、无审计发布 |
| ACC-M504B-002 | CTR-M504B-002 | 同一图对分别核准同代和异代，替换源、别名、job、图摘要、修订 | 独立来源和策略，真实已发布图 | 身份解析和批准关系 | 只按权威原义务与合约代作答 | 凭时间、新版号、自报根或弱来源通过 |
| ACC-M504B-003 | CTR-M504B-003 | 并发同键、不同请求、空引用、别名、两根同引用，历史排前、旧代请求，先普通取消再 admit、终态或导入后重入，分别保留未知效果和独立结清/封禁 | 多 PG 会话与真实入口 | 代次、历史、活跃行及原实例 | K 单活，兼容复用，异代待核，未决阻断，结清后 7 只可接到 8 | 取首条、退至 2、复活、吞并不同根 |
| ACC-M504B-004 | CTR-M504B-004 | B=0/1、同根两种、旧行预算 9 当前剩余 1、重复确认、错票、取消重建、预留后崩溃 | 独立清点创建事实与根账 | 每个提交点 b/E/S/H/B 和票据 | 上界始终成立，旧 9 不可恢复，丢回复不免单 | 越额、双扣、无票创建或超时释放 |
| ACC-M504B-005 | CTR-M504B-005 | 正常创建和真实接替，在取消后、激活后和结算前故障，尝试普通/内部/后发版本绕过 | 原生授权、激活和 PG 故障注入 | 原键、实例、Visit、两份 receipt、事件和激活差量 | 成功恰一次新建，失败无半边事实，旧行为不变 | 伪造票、无权取消、半接替或丢失原工作 |
| ACC-M504B-006 | CTR-M504B-006 | 同 Principal 同键同体、异体、跨域、原生 PROCESSING、提交后断连、原键恢复、冲突与故障重启 | 真实 HTTP 与独立持久连接 | 状态码、脱敏响应、唯一性、事实绑定 | 无同键第二份写入，原结果稳定，未知只查，封票后迟到拒绝 | 重发、换键逃逸、清除高水位或误放容量 |
| ACC-M504B-007 | CTR-M504B-007 | 重放 stop、回旧、cut、回新、再次暂停，竞争新根、旧写者和迟到效果。同原生键普通 CANCEL/CREATE 与接替并发，两回执键逆序竞争 | 两域多根、多执行进程和恢复副本 | 跨根闸序列、实际阻塞链、回执先于域闸、根/K/票全序、排空及封印回执 | 未清零不得 cut，封后不可回旧，恢复保持单写，同键只得原结果或合法冲突 | 仅冻结已有根、丢失未决、死锁或双写 |
| ACC-M504B-008 | CTR-M504B-008 | 重放传感器请求、异单双完成正例并逐一撤去一单终态或取消，外仓治理与 #87 禁例、错 Visit、缺 PR、变更工作流、禁路径、外键、进程漂移和未停旧写者 | 两类真实服务入口和传感器固定协议夹具 | 对应原单、触发结果、增量及执行者清单 | 仅有源关联和完整门禁的同一计划可推进 | 凭别名、旧文件、单 409 或双收口器成功 |
| ACC-M504B-009 | CTR-M504B-009 | 变更基线、保护、头、检查提供者、审批、制品和 epoch，置换两仓身份 | 独立 Git 图、CI、制品源及审批夹具 | 每个 T、原始来源引用和实际判词 | 真实分叉可通过，错锚与不完备证据均拒绝 | 自报、空策略、同名伪绿或 ABA 通过 |
| ACC-M504B-010 | CTR-M504B-010 | 端到端调用原文件，构造旧基线、未推送、伪链、缺参、关闭 PR、高版本弱检查、错误摘要及工具故障 | 只读固定 ADG、独立 bare remote、受控 gh 与真实对象图 | 原文件哈希、脱敏 argv、退出码、六门 JSON、Svc 决定 | 六门及来源全部符合才推进 | 未实调、用测试替身绕开门禁、信任自报、解析错仍成功 |
| ACC-M504B-011 | CTR-M504B-011 | 真实适配器访问具备条件比较和防重的状态宿主，在最后一步移动 base/head/策略、撤权、注入不支持条件执行的宿主、暂停后实际提交及失效对照，A 在队与已确认两路、仅未知/缺 OID/失效禁 B | 独立宿主进程、两执行者、断连重启 | 宿主事务、两仓准发依据、发送次数、效果次数、持久意图 | 不符零效果，未知不重发，迟到至多一次 | 仅比较 head、未落盘发送、未结先切或重发 |
| ACC-M504B-012 | CTR-M504B-012 | 双仓全绿、两 OPEN 零效果、两次实际提交未获查回、MERGED 无 OID、错 OID、不在主线、错意图、A 成 B 未决、恢复后 B 迟到 | 真实持久 PG、双 Git 远端与独立 PR 读面 | 两仓事实、实际 OID、重启前后独立回执 | 部分保持，双确认只产一份 Git 判词 | 假 merged、历史误用、重发 A 或声称部署 |

**固定差分**。从第 3 节 `M5DistributedOracle.emit` 独立导出以下完整子集。按场景名和字段名精确双向对齐，保留输入、模型值、实现实测值和差异，不能用期望输出驱动实现。夹具使用确定性同构标识映射。观测值来自实际路由、独立查库与宿主效果计数。

- `M5LedgerCases.vectors` 的 16 组、25 个输出。`ledger.sameRef/sameRequest/alias/nullRef/twoRoots/sharedRef` 各核 `active,distinctRoots`。`identical/clock/compatible/incompatible/stale/foreign` 各核 `reuse`。`history` 核 `reuse,pickedRetired`，`split` 核 `active`，`terminal` 核 `admitted`。`history` 的抽象退役行和活跃行同为第 2 代，实测用已证完整历史 1→2，选择第 2 代活跃行。`terminal` 在模型中直接再提交同代，实测用已结清终态 2→3。只比较各自列出的输出，禁止将模型行直接导入为合法历史。同 K 同代多实例在实现中仍须隔离。`handoff.delayedCommit` 核 `before,after,final = 0,1,1`。先取得发送承诺并超时，本地暂停后宿主尚无效果，随后在暂停期间真正提交一次，查回及重复事件后仍仅一次。用延迟 ACK 代替延迟提交不合格。该组只观察实际效果次数。
- `M5DeliveryCases.vectors` 的 23 组、67 个输出。全部 12 组 `policy.*` 核 `canAdvance`，全部 11 组 `closure.*` 核 `reportedMerged,effectsA,effectsB,recordedA,recordedB`。`openNoOid` 对应 `false,0,0,false,false`。`mergedNoOid` 对应 `false,1,1,false,false`，在 011 合法双入队后宿主分别提交，两次确认均丢失，观测点尚无可用查回。亦可从已有双发送承诺及真实双效果的未决状态独立验证该恢复投影，但必须另证正常双仓准发序列，禁止因 A 缺证而发 B。`partialRetry` 对应 `false,1,0,true,false`，`lateCommitRetry` 对应 `true,1,1,true,true`，恢复只查回，不重发。
- 39/39 场景且 92/92 输出一致，仅能在此投影标记 `IMPLEMENTATION_CONFORMANT`。`M5Ledger.rollout_control` 的纯登记 rotate 与实际接替中另行收费的创建分开核验。`M5Protocol` 为抽象风险模型，不给 Git 合入扣创建费。别名解析、导入与原子接替、PG 锁序、跨根封印、实际授权与制品来源、宿主线性化和恢复均需上述补充实测。`MODEL_PROVEN` 仅限已证命题，隔离宿主不能证明真实宿主的 `ASSUMPTIONS_VERIFIED`，亦不构成 `PRODUCT_ACCEPTED`。

## 11. Alternatives and disposition

- **ALT-M504B-001**。拒绝客户端读首条、单靠引用唯一或回放历史快照。它们无法同时处理同根别名、不同根同引用和已退役的旧预算。
- **ALT-M504B-002**。拒绝先取消后另行建单、超时退款及先恢复旧发送再补核。三者会产生无主工作、免费迟到效果或并发双写。
- **ALT-M504B-003**。拒绝只认 CLI 成功、旧日志、单仓完成及本地比对后直接按 URL 合入。缺少全锚宿主能力时明确保留无法发出的原因。

## 12. Migration, compatibility, and rollback

本次仅两份上位权威声明完整后继。其余已接受规格和命令语义维持不变。先独立审查精确语义头，再由有权维护者裁决。若接受，三份同步登记接受记录、前身反向关联和本地权威地图，独立复核最终头后合入。实施另起后续 PR，先确认接受状态位于基线，附控制计划、迁移约束、真实路由和适配器、验证矩阵及回退演练。不能以提案、实现分支或测试替代接受。

实施只交付默认关闭的源代码和隔离验证。未来另行授权的接管须先覆盖所有写者，核准环境、权限与上限来源，在受控暂停下逐根精确清点旧历史、代次、活跃、已用、未决、源别名、原键和双仓意图，独立对账后才能进入 007。不得以空表推定无历史，未知旧结果保留，禁止改写旧实例或以重建消除冲突。若缺少终端接入、宿主能力或传感器停写证据，记录具体未满足假设并保持相应写入关闭。回退先停新写和发送，保留原键、原判断、不可逆封印、高水位、未决与对账能力。禁止交给无法维持屏障的旧版本。未纳管路径不改变。

## 13. Open questions

无规范性待定义项。两份独立语义复审通过后，用户明确授权的 M5 源码规格维护者 Root 于 2026-12-12 接受三份文档，登记于 PR #155。接受头仍须独立终审。生产配置、宿主能力、迁移执行、现场接管、实际仓库操作与业务验收均须另有独立依据。本规格不授予这些权限。
