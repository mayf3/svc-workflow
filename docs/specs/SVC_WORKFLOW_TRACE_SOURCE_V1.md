---
spec_id: SVC_WORKFLOW_TRACE_SOURCE_V1
title: 工作流执行事实、请求来源和可验证历史快照
status: proposed
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: ecac11c2a986d4e16546edcc19a4d5a278398523
scope:
  - svc-workflow-source-capture
  - svc-workflow-instance-snapshots
  - svc-workflow-source-verification
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
  - SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_GOVERNANCE_CHILD_RETURN_V2
  - SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3
  - SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V4
  - SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1
  - SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_11
storage_authority: POSTGRES_STORAGE_CONTRACT_V0_3
external_authorities: []
pending_external_dependencies:
  - repository: mayf3/dsh-agent-core
    proposal: AGENT_CORE_WORKFLOW_TRACE_INFRASTRUCTURE_V1
    revision: a34dc67dc4bf2ca732c2a1b00929c598e038f25b
    relation: interoperates_with
    status: pending_independent_acceptance
supersedes: []
superseded_by: null
owners:
  - mayf3
---

# SVC_WORKFLOW_TRACE_SOURCE_V1

> **待评审实施提案。** 只规定 svc-workflow 如何证明自己接收了什么请求、发生了哪些业务事实、哪些尝试没有改变状态，以及允许谁看到哪些证据。现行产品和架构不授权新增这条受保护通道。§3 所列前置缺一，禁止接受本提案、开工实现或上线。

## 1. Goal

对给定实例和一致截点，Svc 能逐项交代从原始创建到最后一次善后的全部工作流事实。一个治理 Workflow 应能分清“没有触发”“已经触发但没有被消费”“重复调用取回上次结果”“请求完成但业务无变化”和“还无法证明发生了什么”。形式化目标是每一条允许披露的事实均能追到原生键，每一条应有边均有独立来源可查，缺一项就不能签发该范围的完整证明。

## 2. Scope and non-goals

覆盖 Svc 的原生业务事实、命令入口、读取依赖、授权结果的最小证明、内部执行者、发送尝试、来源准入、跨实例关联、封存和分页。在本文中“全部”始终指被请求根的执行闭包，含其执行所消费的外部结果。独立查阅、探测及后续调查归各自访问审计，不递归进入被查执行。

原始渠道消息、Agent 会话、模型与工具、调度尝试由其来源保管。Svc 不复制会话、不决定 Agent 做了几轮、不授予 Trace 全局权限、不创建业务调度或补偿命令。签封存证明不得推动状态、复活任务、投递消息或证明业务验收通过。

## 3. Authority and dependencies

本仓所有相对路径固定到 frontmatter 的 `candidate_base`，权威分支为 `main`。所属仓库为 `mayf3/svc-workflow`。本轮为 `NEW / EXEC_PLAN / CONTROLLED / AUTHORITY_AUTHORING`，`AUTHORITY_ACCEPTED_IN_BASE=NO`。实施权限字段仅表明被合法接受并进入主线后可覆盖的契约。本文没有修改任何已有权威。

| 现行约束 | 必须先完成的决定 |
|---|---|
| [Product V17](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V17.md) 的 CTR-V6-006..010、024..028、§13 和 CTR-P14-002，及 [Architecture V0.4.11](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_11.md) 的 CTR-ARCH-032..040、042 | 产品与架构各自走整份继任及原子反链，明确批准受保护模式的入口阻断、新的单域来源通道、逐对象权限、最小证明及其存储期限。保持原有两个全局权限、原调用者可见性和审计读出禁令。不得以本提案创造第三个全局角色。 |
| [存储 V0.3](../contracts/POSTGRES_STORAGE_CONTRACT_V0_3.md)、[激活 V3](SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3.md)、[执行控制 V3](SVC_WORKFLOW_EXECUTION_CONTROL_V3.md) | 先由存储权威接纳新表、事务配对、写者隔离与滚动恢复。凡改变既有写入失败、投递、预算或重试语义，须对相应权威整份继任。现行命令、Event、版本、幂等键与回执个数不变。 |
| [前置 V4](SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V4.md)、[委派 V1](SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1.md) | 保留原调用者限定、当前可见性复验和 M5 单次探测边界。`admissionObservation`、`prerequisiteReadiness` 等仅限专道的内容不得复制进通用 Trace。若要另授再披露权，先对对应上下层权威整份继任，否则有此需求的包始终受限。 |
| [治理子流程 V2](SVC_WORKFLOW_GOVERNANCE_CHILD_RETURN_V2.md)、[Owner V3](SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3.md)、[接替 V1](SVC_WORKFLOW_ANCHORED_SUCCESSION_AND_DELIVERY_V1.md)、[连续性 V1](SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1.md) | 保留原生关联、身份、证明及唯一效果。跨域遍历、接替审批和新的执行因果均不由 Trace 推断。 |

跨仓输入为 `mayf3/dsh-agent-core` 的 `docs/specs/AGENT_CORE_WORKFLOW_TRACE_INFRASTRUCTURE_V1.md` 提案 CTR-WTI-002..005、008..015，精确版本见头部。配套 `AGENT_CORE_WORKFLOW_TRACE_IMPLEMENTATION_V1`、`AUTH_WORKFLOW_TRACE_ACCESS_V1`、`DSH_WORKFLOW_TRACE_CAPTURE_V1` 目前仅是拟议互操作方，不具备本仓权威。先冻结四仓候选修订、协议版本、共同测试向量与互审结论。各仓在满足本仓上位约束后独立接受自己的确切版本，不互相等待对方已接受。只有对应版本均已获准并进入各自主线后才可启动联合实现验证。共同字段或失败判定变化须重新冻结与审查。

## 4. Current State

**STATE-STS-001**　2026-12-26 UTC 在上述本地干净基线只读检查。可见事件与提交能按实例续页。业务版本、队列当前值和调用者视图均没有提供受保护的全历史截点。依据 OBS-STS-001..004、CLM-STS-001。此结论不等同于部署或历史数据普查。

## 5. Observations

以下观察均为该基线的源代码、DDL 与路由静态核对。下文 `R/` 指 [src/store/postgres/workflow_instance_repository/](../../src/store/postgres/workflow_instance_repository/)。

| ID | 可复核观察与位置 |
|---|---|
| OBS-STS-001 | [HTTP 路由](../../src/http/mod.rs#L215) 有 timeline、submissions、current-task-input。[query_detail](../../src/store/postgres/workflow_instance_repository/query_detail.rs#L281) 的两类历史各请求独立取快照，默认 50、上限 100。另有未挂通用 HTTP GET 的 revisions 和 visits 函数。 |
| OBS-STS-002 | [query_visibility](../../src/store/postgres/workflow_instance_repository/query_visibility.rs#L308) 依调用者区分 full 与历史参与者。实现中可识别 GLOBAL_WORKFLOW_AUDITOR，这个代码分支不能授予新的 Trace 权限。R/query_dispatch_intents.rs:97–134 过滤已关闭、不满足当前条件的激活。 |
| OBS-STS-003 | [命令存储](../../migrations/0005_command_audit.sql#L8) 保存请求摘要、响应和尝试审计。[创建事件](../../src/store/postgres/workflow_instance_repository/create_transaction/facts.rs#L411) 未写 causation_id/correlation_id。[Wake](../../src/store/postgres/workflow_instance_repository/wake_transaction.rs#L3) 允许产生回执但不增加事件。 |
| OBS-STS-004 | [发送器](../../src/forum_sync.rs#L1524) 先认领再外呼并结算。[outbox](../../src/store/postgres/outbox.rs#L414) 更新计数与最近错误，成功可清空错误。[复合命令约束](../../migrations/0031_owner_obligation_workflows.sql#L144) 允许同一成功命令关联两个实例上的事件。 |

## 6. Claims and assumptions

- **CLM-STS-001 · SUPPORTED**　只用业务 Event 序列不能证明所有请求、失败与重试均已读取。由 EVD-STS-001 支持。没有发现相反的路由证据，不能由此断言每个部署缺少其他日志。
- **CLM-STS-002 · OPEN_ASSUMPTION**　未来可隔离全部业务写者、外呼与后台入口，且独立检查点可信。EVD-STS-002 只定位需证明的路径。任一入口无法受控即按 CTR-STS-002 禁用受保护资格。

## 7. Evidence relations

| ID | 来源 → 目标 | 关系、强度与局限 |
|---|---|---|
| EVD-STS-001 | OBS-STS-001..004 → CLM-STS-001 | SUPPORTS。上述源码坐标足以构成同版本不同调用历史的反例。未执行业务请求。 |
| EVD-STS-002 | OBS-STS-002..004 → CLM-STS-002 | SUPPORTS 仅限已定位的受控点候选。不能证明没有旁路。独立部署清册与负例挑战为启用条件。 |

## 8. Decisions

均由仓库 Owner 或其明确授权的维护者决定，现均待定。

- **DEC-STS-001**　采用来源旁证、事务配对和独立入口计数，保留原业务权威。否则无状态变化的尝试会被漏掉。放弃 ALT-STS-001。
- **DEC-STS-002**　采用 Svc 域内验证和按资源投影。禁止将服务账户变成通读者。放弃 ALT-STS-002。
- **DEC-STS-003**　采用可重读快照、独立封印和可撤销的证明。不能通过长事务跨客户端续页。放弃 ALT-STS-003。

## 9. Contracts

下列 MUST 是待批准的目标约束。原生记录指业务事实或入口、队列、接收方各自生成的记录。派生索引从任何方向命中都不能充当独立来源。

### CTR-STS-001 · 边界与现有材料

Svc MUST 保持已有端点、响应与错误语义。新增权限获批前，有限历史视图只按调用者原有可见性读取 `GET /internal/v1/workflow-instances/{id}` 和以下两类分页历史。该读法只有 `BEST_EFFORT` 资格。

| 读取 | 有效续读 | 不足 |
|---|---|---|
| `/timeline` | `nextCursor` 非空时原值传 `after`，核验返回事件序号递增 | 受限参与者能合法看到不连续序号 |
| `/submissions` | `next_cursor.created_at,id` 原样组成 `afterCreatedAt,afterId` | 只有已提交内容，不能证明未提交的失败 |
| 已有创建和流转结果 | [响应坐标](../../src/http/dto.rs#L24) 中 `workflowInstanceId,eventSequence` 与 timeline 反查，按有值的 Visit、Context、Submission 和命令类型复核 | 即使匹配也不能据此确认收到首次响应，或恢复原始对话 |

每次读取单独记录观察时刻、调用者可见性、读取版本及停止原因。游标异常、未读尽、权限改变、来源不可见或前后版本不同均标明。版本相同也不合成一致快照。不得从当前任务输入、待办清单、到期队列或数据库直读弥补权限。历史窗口、未登记流或无法重放的格式带 `LEGACY_UNSEALED`，不得补造封印。

### CTR-STS-002 · 来源身份与生产者清册

受保护模式 MUST 采用 `wireProfile=WTI/1`。根为 `tenantId,environmentId,workflowInstanceId,rootRevision`。Svc 从受信部署绑定和原生实例解析 `domainId`，每条边核验域。跨 Domain 只可由各域对获准资源分别出证，禁止单域读取器跨域遍历。UUID 使用规范小写，原生非 UUID 保持原值。协议序数为无前导零十进制字符串，`rootRevision,writerEpoch,sourceSeq` 从 1 起，`itemOrdinal` 从 0 起。业务版本、根修订、写者任期互相独立。协议序数编码只作用于 WTI/1 封套，不修改原生负载、数值类型或规范请求摘要。

- 受信入口封套含 `rootSet,parentEventIds[],launchId,operationId,invocationId,attemptOrdinal,producerEpoch,schemaVersion`。每次物理交接新 launchId，重读同一已存交接保持原 ID。operationId 保留逻辑命令，invocationId 标记实际调用。入口验证签发身份、接收者、用途、时效、上游父事件和精确负载绑定。模型参数、请求里的业务 UUID、`x-request-id` 和外部 Trace 头均不能授予身份或强制关联。
- 部署控制面在准入前登记所有 API、原生 RPC、后台作业、管理修复、导入、幂等重试、定时、人工与队列写者。每一代清册独立列 `routeId,sourceId,streamId,writerEpoch,allowedFactKinds,ruleVersion,effectiveRange,predecessorSeal,signerKeyId`。每个写者仅能使用当前任期的受限数据库和发送权限。切换先阻断旧写者、核验旧端末尾与新端起点，再启用新代。中止写者必须有隔离及未结义务交接证据。
- 受保护实例在首次发起时固定模式。直连 SQL、脚本、未登记 worker 或跨服务调用仍可产生影响时，该域不得启用 `PROTECTED`。运行时检测到旁路立即阻断新受保护动作、标记受影响区间 `UNFENCED_ROUTE`、撤销依赖的可信结论。对外业务依照原权威恢复，不能静默转入降级执行。

### CTR-STS-003 · 入口、原始请求与事务

以下为来源的逻辑存储，由 Svc 独占，物理表名可调整。所有键包含租户、环境及来源命名空间。业务对象引用限定同域复合外键。一个来源事件只能追加更正及其原因，不得改写或重用其键。

| 逻辑集合 | 键与强制约束 |
|---|---|
| `entry` | launchId 唯一。登记 route、任期、来源、父引用、接收序号、允许的原始输入/摘要、目标类型、期望阶段和截止点。处理结果另追加 |
| `binding` | launchId、关系种类与原生目标键联合唯一。受信实例、命令、尝试、回执、事件及输出阶段逐项关联。原创建事件只允许一个原始创建绑定 |
| `facts` | `eventKey=[sourceId,streamId,writerEpoch,sourceSeq,itemOrdinal]`，`sourceId=svc`。事件含原生主键与修订、事务组、根集合、父事件集合、规则版本、阶段、原生发生时间与单位、可验证提交点和内容引用。相同键不同字节为 CONFLICT |
| `streamHeads, obligations, objects, seals` | 分区头按流和任期唯一，义务以触发事件及后继种类、序数定位。对象按不透明 ID 和版本，封印按 barrierId、分区和修订定位，引用不可悬空 |

一个原始请求可产生多项实际操作，但每个 launchId 只归属一个受信发送事实和一个逻辑接收。传输层重放同一已签封套时按该 ID 比较原字节及完整身份，同值返回原受理状态，异值拒绝并隔离冲突。重放探测自身另有原生接入记录。主动重发仍须新 launchId 和父调用引用。原生事务写入对 `entry` 的一次性消费事实，防止两个副本重复进入。因崩溃遗留的预留须由该入口的执行权威根据原生事务结果作出明确处置。

写入 MUST 按以下次序进行。

1. 在 [HTTP 入口](../../src/http/mod.rs#L464) 的请求体解析、canary 拒绝和实际 handler 之前，或内部调用等价位置，先独立提交入口预留。预留失败不执行，向上游返回阻断事实，无法留证则该区间失去健康证明。只接收已分离凭据的业务字节。未认证消息和伪造目标只记安全边界允许的拒绝，不能把任意传入实例号挂到真实根上。已认证的拒绝关联须由可信目标解析或上游经证实的执行义务建立。
2. 原始来源为渠道消息、人工 API、计划 occurrence、上游命令或系统入口。保存类型、签发源、原生请求和消息键、允许的原始字节引用及转换关系。原文归外部时只承接其签名引用。创建前允许空 rootSet，保留 launchId。系统起点有原生依据时标 SYSTEM，缺桥记 ORIGIN_UNRESOLVED。禁止从标题、externalReference、时间或同名操作者补因果。
3. 原生事务内验证预留、任期和本次动作准入，和实际业务修改、原生回执、必要审计、出站义务一并提交来源事实。创建时以同一 launchId 绑定原命令和 `instanceId,eventSequence,eventId`。绑定失败整个业务事务回滚。覆盖 R/create_transaction、transition_transaction、combined_transaction、各自 receipt 实现、wake、assistance、admin 和所有内部写者，不能只在 HTTP 成功返回时采集。存储层提交前反查每个受保护变更是否存在同事务的类型正确配对。不存在即中止。
4. 原生事务未开始、已知回滚或被拒时，在入口流另记带证据处置。若原生契约需要持久失败回执，随该失败事务配对。提交连接丢失保留 `OUTCOME_UNKNOWN`，以同一命令、入口、幂等关系和对端证明只读核验，不再发起变更。仅查不到一行不能宣布回滚。
5. 允许的实际响应和错误按阶段在首次可见前持久留证。区分服务生成、已发和对端收到。服务已提交但上游超时时保留两个观察，不制造对端响应。故障发生在发出后且无法重建字节时列 OUTPUT_LOST 并禁止完整签发。

### CTR-STS-004 · 业务事实的完整分母

Svc MUST 在同一原生一致读内从下列来源列出清单，再与入口预留和来源事实双向比对。每一族都要给出适用的写者、历史分区、应有对象、原生键、修订与字段分类。未启用的功能须有版本化配置证明。仅存在迁移或代码不能证明功能已启用。清册外的新表、后台路径或事件种类需先分类，未识别则不得出具全量证明。

| 分区 | 原生分母与核验规则 |
|---|---|
| `instance` | [0003](../../migrations/0003_runtime.sql) 的实例、定义和所用版本的图、发布依据、后续影响本次执行的版本生命周期，Context 全部修订及前序、Visit 全部实例和 Submission。校验 tenant、Domain、definitionVersion、instance 复合归属及各阶段真实输入。Visit 以 nodeVisitId 为准。visitNumber 只在同一节点内递增。 |
| `events` | [0004](../../migrations/0004_workflow_events.sql) 的原生 eventId、实例内 eventSequence、命令、actor、源/目标 Visit、Context、Submission 与完整原生版本跃迁。核验首序 1、连续、末序和本次快照中该实例状态版本一致、跨表引用同实例。创建无源 Visit，绑定可同源同目标，收到 RETURN 会产生新 Visit。每个源 Visit 可有零或一项已提交 Submission，不能由此推断尝试数。 |
| `activation` | [0023](../../migrations/0023_visit_activation_v1.sql#L84) 的激活、全部资格变化、关闭与原因。模型 3 TASK 每 Visit 恰有一项激活，终点与 Legacy 按版本判定不适用。HUMAN_WORK_ITEM 仅连接人类执行。DISPATCH_INTENT 的 activationId 才是 dispatchIntentId。核验实际关闭命令、实例和 Visit，closure.eventId 可空。保留历史负责人、当时解析依据、Principal 接替链、实际 actor 及接收 Agent 的独立来源。管理员移动创建新 Visit，不改旧指派。 |
| `command` | [0005](../../migrations/0005_command_audit.sql)、入口与原生处理结果。独立列实际命令、每次提交/重放/冲突、请求/响应阶段以及源内必要审计匹配结果。原幂等键只在本域原有存储核验。禁止把安全审计表内容输出。 |
| `collaboration` | Assistance 请求、升级、决定、版本、人工答复、保管/换人、解除、作废、治理绑定与终态证明、Owner intent、managed instance、操作效果、依赖、交接及后续追办。每次原生修订分别留证。涉及受限资料按 CTR-STS-008 执行。 |
| `execution` | 资格判断、实际调度读取所消费的结果、阻断与暂停、责任认领、计时器、过期、修复、取消、归档、导入、接替、外部证明、通知与 outbox 各通道。按适用版本覆盖 [责任记录](../../migrations/0033_wpb_responsibility_chain.sql)、0035、0037–0049 及独立运行的 worker。未生效的提案不能据此获取写权。 |
| `handoff` | 创建前入口、每次入站和出站操作、分支、跨端回执与失联。没有业务行的请求也按原预留归属查找。多根读取只投影本根获准部分，不可拆分则保留受限信号。 |

使用原生幂等回执的命令按 `principalId,idempotencyKey` 查找唯一回执，再核验命令类型与原生规范请求摘要，保持每个入口的原始比较规则和错误优先级。没有幂等键的读取或预检拒绝不得伪造回执。重放关联原命令和原始响应，新 launchId 通过 `replays` 边回接，不能生成第二条 creates。相同键不同请求记录冲突和零新增业务事实，不修改原回执。命令→事件的数量按原生类型核验。拒绝、确定性失败、`wakeApplied=false` 可有零个事件。Applied wake 改资格，不代表已执行。普通流转以实际已提交事件为准，不能从 HTTP 2xx 推断。具体复合例外见 CTR-STS-005。

### CTR-STS-005 · 关联方向与跨实例效果

WTI/1 每条边 MUST 以 `[fromRoot,fromKey,toRoot,toKey,kind,launchId,invocationId,edgeOrdinal]` 为有向键，另携带 `sourceEventIds,ruleVersion,grade`。两端分别使用完整根 `[tenantId,environmentId,workflowInstanceId,rootRevision]` 和事件键 `[sourceId,streamId,writerEpoch,sourceSeq,itemOrdinal]`。发端按 `(fromRoot,fromKey,kind)` 在创建边或交接预留时持久分配 edgeOrdinal，从 `"0"` 起连续，使用无前导零的十进制字符串。接收端原样核对。仅原生事实可证明无物理交接时，launchId 和 invocationId 均为 JSON null。缺少身份、序号或端点证据时记录缺口，禁止查询时生成、补号或用 null 代替未知。

只有完整原生联合键、两个端点、方向、作用域、基数均验证才可 `EXACT`。经固定规则唯一复算才可 `DERIVED_EXACT`。其他分别为 UNRESOLVED、CONFLICT 或 SYNTHETIC。节点按完整根与事件键缓存，原生事件另按 `instanceId,eventSequence` 与 eventId 双向校验，同一 commandId 不能折叠多个事件。

- [请求与绑定](../../src/store/postgres/workflow_instance_repository/assistance_transaction/governance_child/binding.rs#L179) 按原实例、源 Visit、请求 Context、定义版本、case、requestCommandId、原请求事件和请求摘要，连到 bindingId、绑定事件、子实例、绑定时 Context 与验收转换。绑定已有子实例不等于创建它。CREATE_AND_BIND_GOVERNANCE_CHILD 与 AUTO_CREATE_AND_BIND_OWNER_INTAKE 成功各为一命令一回执两事件，分别是子 INSTANCE_CREATED 和源 GOVERNANCE_CHILD_BOUND，原求助事件另计。失败没有该对业务事实。保留 ONE_TIME_MIGRATE 原有专属规则，不由此启用迁移。
- [子终态证明](../../src/store/postgres/workflow_instance_repository/assistance_transaction/governance_child/terminal.rs#L80) 复核 terminalEventId、转换、Visit、提交原值及摘要、判定。终态、验收、产生 REVIEW 责任、执行 REVIEW、父恢复及最终结果各自独立。AUTO_CREATE_OWNER_REVIEW 只有一次创建，不是新的 GCR 绑定。恢复可续接旧计划、独立唤醒或产生新计划，以 Core 原生回执为准。
- [Owner 关系](../../migrations/0031_owner_obligation_workflows.sql#L20) 以 case → intent → managed instance、effect → dependency origin 绑定实际 createCommandId。按 [原生父关系](../../src/http/m5/decision.rs#L3) 证明来源。仅显式执行委托才下钻，反查父边不授予兄弟实例内容。[等待关系](../../migrations/0048_workflow_instance_dependencies.sql#L7) 可有多父，只列等待和实际消费的结果。接替、依赖、委托和相同业务对象不得互换。
- 正反向逐条核对完整边键，仅同键同值可去重。同组同序号异值冲突，缺号不得签发完整证明。即使端点和类型均相同，也须分别核验不同序号的边、保留多父并重算新增义务与权限交集。原生唯一来源出现歧义、环、跨租户或跨环境时拒绝合并。子实例和父实例各自重新授权。对端不在本仓时交付精确依据及未结义务，外部证明缺失不能推断零执行。

### CTR-STS-006 · 发送与后台执行

在 [queue 系列](../../src/store/postgres/outbox.rs#L92) 与原生事务同写待发送义务。在 [通道处理](../../src/forum_sync.rs#L1402) 的资格检查、准备、占用、每次真实传输和结果结算处分开取证。包括 FORUM_EVENT、EXECUTION_KICK、OWNER_ASSISTANCE_WAKE、HR_ESCALATION_WAKE 及绑定线程的预备请求。计时器、责任 worker、Owner 追办与其他直发路径使用同等规则。

1. 每次评估保存触发原因、原生 eventKey、outboxId、通道、计划、门控结论和处置。暂停、过期跳过、失去占用、准备失败、死信与手工重排分别记录。原生 `delivered_at` 或 attempt_count 均不能证明物理发送数。
2. 每次物理外呼前 MUST 有已独立提交的 `sendReservation(outboxId或原生义务键,sendOrdinal,launchId,invocationId,targetRef,inputRef,expectedReceipt)`。在原占用事务内部尚未提交的 INSERT 无效。独立预留使用已提交义务键和专有序列，不等待调用者持有的行锁，不改变原通道并发控制。对端按 launchId 留存独立收件记录。客户端库的自动重试和重定向也要逐次记账。
3. 原生投递状态与结算事实同事务。已预留但无可信终止的尝试保持开放。收到远端确认后本地事务回滚时仍保留预留和对端证据。发送成功、接收、消费、已产生效果须分别验证。不存在对端协议或结果无法确定时为 UNKNOWN。Trace 不负责重发。操作方的下一次尝试保留原幂等含义，获得新的物理序号。

### CTR-STS-007 · 快照、分区与封印协议

下列为 WTI/1 的 Svc 内部逻辑操作，不向模型暴露 SQL、任意过滤器或直接存储句柄。传输绑定已验证的 Svc 请求者、受信调用会话、目的和接收环境。所有请求携带 wireProfile 和 barrierId，所有返回绑定相同根、来源和协议。字段缺失、额外控制参数、未知必需类型及复用不同参数的同一操作身份必须拒绝。相同请求重读不产生新业务行为。

| 操作 | 必需输入 | 成功结果 |
|---|---|---|
| `openInstanceSnapshot` | 可信域、实例、修订选择、模式 LIVE 或 FINAL、请求视图 FULL / CAUSAL / SUMMARY、受信协调器签发的屏障种子及已知上游预留 | 确定的根、不透明 `sourceSnapshotId`、冻结的策略和清册版本、本地前缀、分区目录、到期点、首个页句柄。带签本地候选证明可随本次响应或同一快照的冻结读取取得 |
| `readPartition` | sourceSnapshotId、服务发出的分区/对象句柄和原封不动的 cursor | 同一快照的 partition、firstOrdinal、itemCount、items 或片、pageDigest、nextCursor。结束为 null。未校验总长与清单前不得视为完整 |
| `seal` | sourceSnapshotId、barrierVectorDigest、向量及候选核验依据、请求模式、预期清册和清单摘要、跨源义务核对证明 | 返回经来源认证的版本、分区承诺、未结项、覆盖状态、签发键版本、截止及有效性引用。不能代替最终消费者回执 |

**首次解析。** 外部调用者只提供实例 ID 与可选视图。协调器初次向 Svc 打开该实例时可选择 CURRENT。它只是内部解析指令，不是 rootRevision 的值。Svc 在同一一致读中核验域、原始主体的根可见性和当前修订，首次即固定正整数修订。根隐藏或不存在同回 NOT_FOUND_OR_DENIED。后续请求和其他来源只使用已固定的根。显式修订与当前权威冲突、同一屏障请求重读时修订已变，均不得自动改指新修订。已获准者收到 CONFLICT，另起屏障重新核验。首开不等待任何上游封印。

- Svc 按隔离域、原生实例或创建前入口、生产者和事实族分配不可复用的 streamId。多根命令沿用原始来源流，只用受信引用关联各根，名称空间内不因共享而重复计数。清册列出各写者代次与零记录流。一个流任期内通过事务行锁递增 streamHead，回滚不耗序。多流按稳定的域、流顺序锁定，原子事务组全入或全出。sourceSeq 每次追加递增，组内 itemOrdinal 连续。不得以数据库序列最大值、墙钟或 workflowStateVersion 代替提交前缀。写者停机不免除交接。
- 同一 barrierId 在 Svc 端以单一 PostgreSQL REPEATABLE READ 一致视图固定原生历史、入口、回执、各分区高水位、授权观察版本和封印引用。将原生键、对象版本与不可变段的固定清单持久化后结束该事务。禁止分请求重新选最新行。撤销、到期和强制删除永远优先。多实例扩展必须从同一固定可重读切点补入，不能补则放弃该屏障重新打开。跨源子结果在内而其父预留在外时不能签名。已发未收到需在途证明。不能稳定返回 CUT_UNSTABLE。
- 每个分区按 streamId 与 writerEpoch 固定，记录 `firstSeq,lastSeq,count,membersDigest,previousSealDigest`。count 为成员数，序号以数值比较，空分区为 `"1","0","0"` 及空数组摘要。首代首封 previousSealDigest 为 null，后续引用经验证的前封摘要，任期交接绑定最后封印。索引外的 Svc 检查点持有者独立保存签名、签发者和密钥版本，拒绝回退、分叉、缺代或伪造的空分区。
- `eventDigest=sha256(JCS(event))`，不含自身摘要或签名。`membersDigest=sha256(JCS([[eventKey,eventDigest],...]))`，按 sourceSeq、itemOrdinal 数值升序。SHA-256 用小写 hex，JCS 用 UTF-8。空数组摘要为 `4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945`。页摘要覆盖不含自身摘要与签名的页体。正文按原始应用字节另验，不以解析后的 JSON 替代。
- 页框最大 1 MiB，正文分片最大 256 KiB。大记录也分片。cursor 绑定主体、会话、用途、接收端、授权版本、视图、根、屏障、快照、投影摘要、位置和截止。重读同一游标应同字节，重新审计。禁止静默限总页数。游标跳位、重复异值、交叠异值、提前 EOF 或对象长度错误不得通过。
- 源内独立扫描按事实键和版本对照部署清册、预留、原生记录、必要审计见证、对象与对端收据，逐项派生预期后继至闭包。逐键、值、方向和基数核验，双向列缺失、孤儿、冲突、在途、已证明不适用及已履行。未知分母为 `denominatorKnown=false, expected=null`，已确认空集另有封印。受限视图按 CTR-STS-008 重新投影，禁止泄露全量清单。源端仅证明自身分区，不能签发跨仓 complete。

**最小摘要向量。** 以下是只验证编码的合成对象，不具有业务事实资格。空数组和单成员摘要均须跨语言复算，不能把十进制字符串转换成 JSON 数值。

```text
event = {"eventKey":["svc","activation","1","1","0"],"kind":"TEST"}
eventDigest = 61b6d801e594919e333efa9a40b9de85189505d6e77207ea83edd8ca1ed05036
membersDigest = f45673b5b5e039097a99f58f5f6447fcdc26dc67405708eaf4240fe035299d3f
```

**本地候选。** 明确区分候选签名与最终封印的用途。来源先签本地候选，至少绑定 `wireProfile,sourceId,barrierId,sourceSnapshotId,mode,view,purpose,catalogDigest,cutDigest,manifestDigest,policyVersion,signerKeyId,issuedAt,expiresAt`、完整根归属与 domainId、接收权限范围及关闭状态。清册、本地各分区前缀、全部义务和获准对象目录须被上述摘要覆盖且可由有权核验方逐项复核。对同一 sourceSnapshotId 固定候选原字节，不随续读重签。候选不能作为跨源证明。

**联合向量。** 以 `localProofDigest=sha256(JCS(signedLocalProof))` 计算已签本地候选整体摘要，含本地签名，不含任何最终跨源签章。协调器在闭包核验后构造下列向量。两份列表分别对完全相同的元组去重，按各元组 JCS 的 UTF-8 字节字典升序排列。

```text
roots      = [[tenantId,environmentId,workflowInstanceId,rootRevision],...]
candidates = [[sourceId,sourceSnapshotId,localProofDigest],...]
vector     = ["WTI/1",barrierId,roots,candidates]
barrierVectorDigest = sha256(JCS(vector))
```

**最终封印。** 同源分片按 sourceSnapshotId 区别。相同来源和快照对应不同摘要、同一根混入两个修订均为 CONFLICT。Svc 核验本地候选确在向量中，复算摘要，核对所辖根、切点和义务覆盖，并验证受信协调器出具的全体候选验签与闭包核对证明。无权核验必要范围即停止，不能为签封提权。首次签封前按屏障原子登记唯一向量摘要。最终 seal 的认证输入在本地候选所绑定各字段外还 MUST 包含用途标记、localProofDigest 和 **barrierVectorDigest**。同一 barrierId 换向量一律 CONFLICT，即使本地前缀不变。匹配重取只在授权和有效性复验后返回原封印。验签方须逐来源、逐分片重算相同向量摘要，比对完整签署集合，禁止移用其他向量的签名。

**断点与独立证据。** 检查点独立于派生索引及读取进程。验签采用已登记的来源公钥与密钥版本，未登记、已撤销或过期一律无效。读侧重启只能从可校验的原清单和原对象继续。只传回清单摘要无法代替验证。

**切点算法。** 如果实例内业务事件最后为 7，先发生一次无变化唤醒，再发生一次通知重投，此时可出现 `events=7, entry=11, outbox-send=4` 的高水位向量。再一次重放将入口流推进到 12，而 events 仍为 7。前一个屏障的所有页面必须排除 12。若 12 的处理效果已经进入该屏障，就必须连同入口 12 一起重新固定截点。跨屏障拼页为 CONFLICT。

### CTR-STS-008 · Svc 授权与最小披露

1. Svc MUST 使用本仓现有验证链，验证 `aud=svc-workflow`、真实主体、所需 `workflow.read` 及原服务权限，另核对经批准的单域受信通道和逐资源授权。Svc 不接收 `aud=workflow-trace` 票据，不从 Trace scope、Core 的 authEpoch、调用方提供的 agentId 或运行服务账号推导 Svc 权限。反向也不成立。新通道的 Svc 本地许可记录至少绑定 `actorPrincipalId,clientId,recipient,channelId,domainId,workflowInstanceId,definitionVersionId,purpose,fieldClasses,permissions,policyVersion,validFrom,expiresAt,revokedAt`。允许操作分为核验、读投影、读原文，每项单独判断，核验不可读原文。仅在经批准的来源管理流程预置，缺项默认拒绝，本接口不提供授权变更。调用链对原请求者身份、用途、消费端或资源绑定无法举证时拒绝，禁止代用更高权限身份。
2. 权限为原生可见集合、批准的 Trace 用途与定义版本、对象字段策略、受管接收环境和有效时间的交集。先核实根，再逐实例、边、内容分类、对象版本及片复核。原生历史参与者只有筛选子集。Domain Owner、当前 assignee 或实现中的 full 分支均不能自动读取原始命令、审计、外部会话或相邻实例。专属 readback、故障探针、原始决策证明仍仅能由原契约使用。旧 M5 头不能启用新模式。
3. 仅经单独授权且隔离的 Svc 域内验证器可针对该根在域内检查必要完整性。其核验上下文绑定 `domainId,root,barrierId,verifier,ruleVersion,expiresAt`，不提供通用查询、身份替换、跨根复用或审计读出。Core 最多取得经批准的逐项证据与本次最小核验判定。不能证明全集或某项不获披露时使用 RESTRICTED 或 UNKNOWN。不得向受限接收方输出隐匿项的标识、计数、摘要、位置、关系、错误差异或可比较游标。获准部分以本次独立编号、投影摘要和签名交付，缺失的原始封印不得改为验证成功。
4. 每次打开、重读、续租、签封、消费与缓存命中均须使用当前授权。比照 [现有发布屏障](../../src/http/m5_channel.rs#L187) 的跨副本串行原则，在权威主存获取共享屏障后新鲜检查，必要脱敏审计提交后复验。授权检查及保护数据交付还须满足以下联锁。

   - Svc 到 Core 和 Core 到受管最终接收端是两次独立放行。每次实际发出前通过双向认证的控制通道申请当次来源发布屏障。绑定原始主体、客户、真实使用者、用途、运行、资源与分类、接收端、最早到期、来源策略代、屏障、视图及当次已确定的清单、对象与字节范围。首跳只绑定当次已解析的根和来源快照 sourceSnapshotId 等本地坐标，不等待全局快照。最终出口还必须绑定已核验的全局 snapshotId 及其来源映射。Core 同时绑定其 authEpoch、整包 deliveryId 和单次 releaseId。Svc 校验这些关联的连续性，不能据此替代本源鉴权。临界区只覆盖一次交付，禁止持锁跨页。
   - 跨源按域、来源和资源键的稳定顺序取得各来源屏障，再进入 Core 出口。全部持有至对应受管接收端首次不可撤回的交付点，记录结果再释放。预取完成不代表可以继续展示。缓存命中、重取、签收和旧回执再消费同样须新 releaseId 和新屏障。提交放行前失联、屏障丢失或过期时废弃未交付缓冲。结果不明不得出具成功凭据。
   - 撤销、角色/域/Owner 变更、对象失效和通道变更先持久停发，隔离旧出口与授权代，取消未交付缓冲，不持排他锁反向等待其他来源。证明全部相关出口停止且在途交付排清后，权威方才在同一屏障排他推进来源权限。仅有超时、断线或异步通知不能证明撤权完成。紧急停用需同步隔离，不得被 Trace 延误。无法约束全部变更路径则禁用该域受保护披露。重新开放必须重验来源，以新票、新授权代、新快照和新交付开始。
5. 每次保护读成功与已认证拒绝的审计 MUST 先行持久化。保护写所需审计随写原子提交。只记录原契约允许的主体、目标、动作、目的、时间、决定、版本及服务生成的关联号。必要审计精确保留 365 日。审计不可用不发布。禁止复制原文、凭据、令牌、审计行、读取句柄、原始错误或对象路径至公开诊断、遥测和普通记忆。Trace 读取只进入自身访问审计，不被算成目标业务执行。

### CTR-STS-009 · 执行封口、修订与失效

Svc MUST 以根修订为单位验证下列条件。受信协调器请求取证不能自行驱动业务关闭。状态只由原生执行权威产生。

1. **LIVE** 保留截点内的未结预留、所有已产生后继、最后已持久位置和对端在途证据。活跃租约不替代具体证据。跨源前驱缺失、不明去向或未纳入的写者不能签发已核验前缀。
2. **Close** 仅由所属执行权威在合法业务终态后建立本修订的新任务准入关闭坐标。入口准入和关闭在同一行锁边界串行，覆盖已接受但未绑定实例的预留。跨实例命令须原子覆盖涉及的全部根。关闭后独立查询、后续重放读取及新拒绝另留出处，不得改写旧执行。已准入链的迟到响应仍属原修订。
3. **Drain** 仅允许有既存义务支持的后继，必须保留其父边。反复核对每次入口、每项已派生工作、后台任务、outbox、死信、人工交接和受托子执行，至义务为空或有明确合法终止证据。每次新增义务与父项结算原子衔接，禁止出现先清零后派生的间隙。仅等候的外部依赖核验本次消费结果。未证实的远端影响不能靠超时冲销。
4. **Fence / seal** 各写者确认无未决输入和在途消息，阻止该修订内继续追加，再冻结终值并签封。本地隔离证明独立签出。跨源关闭须见协调器核验的所有成员候选结束证明。按 CTR-STS-007 对同一 barrierVectorDigest 分别签发最终 seal，不等待其他来源的最终签名。全部签名集齐、向量匹配且当前有效才可作跨源终值证明。任一步失联保留未结状态，取消或失败也须完成以上步骤。签封后依法重开产生更大 rootRevision 和 supersedesSnapshot。原证据被推翻时追加失效记录，通知依赖方并阻止继续使用。新证据不能覆盖旧包。
5. 在已授权的根内，来源操作返回一致的失败类型。未知协议或非法参数 INVALID_ARGUMENT，根不存在或无权 NOT_FOUND_OR_DENIED，授权失效或策略不可用立即停止披露。超期 SNAPSHOT_EXPIRED，来源不可证明 UNKNOWN，权限不足 RESTRICTED，屏障不稳定 CUT_UNSTABLE，同键异值或被篡改 CONFLICT，资源不足 RESOURCE_LIMIT。跨仓出口可将冲突映射为 EVIDENCE_CONFLICT。只读中断仅在原许可、原快照和原游标仍有效时重读，任何失败都不重放业务写。

### CTR-STS-010 · 内容、留存与恢复

Svc MUST 为每个允许对象保留 `objectId,sourceVersion,stage,mediaType,encoding,byteLength,sha256,chunkMap,classification,expiresAt`。实际输入、解析结果、规范请求、错误、原生回执、输出各自保存。空字节、缺值、未产生、禁存、脱敏、已删除和超期各自有独立状态。对象不可用时不得将摘要、当前状态或后续重放作为原文。凭据、私钥和认证材料永不进入采集。策略要求排除的业务内容标 POLICY_EXCLUDED，不能通过 FULL。

在来源允许时，新增 Trace 内容目标为活动期加最终封口后 90 天。接入前公布实际最短期限、责任人、收集起点和允许销毁范围。原审计、原生业务事实及专属受限资料各按原授权保留，Trace 不延长其期限。默认读取租期 30 分钟，同一绑定下可重验续租，单次会话不超过 24 小时，且不越过任何来源到期点。授权或删除优先于租期。主体绑定和许可不变时可以在实际发布前换取同一身份的新凭据，不能延用失效凭据。

分域加密和隔离备份，引用分别到期。先禁读，再按许可清理对象、副本、缓存和备份。最后一个合法保管理由消失才可销毁，留存证明受同样限制。恢复先重放撤销、到期和删除清册。迁移先逐项验证源与目标、任期连续性及对象字节，原子切换后再按许可清理。索引丢失可从原生清单和独立封印重建，不能用重建时间重置期限或补签旧历史。

## 10. Acceptance

以下为待执行的拒错条件。共同环境为独立 PostgreSQL、两副本 Svc、固定时钟与可控故障，使用合成租户、两域及有权和无权主体。配对环境还须固定实际候选 Core、Auth、Harness 版本，模拟器只用于故障注入。每项保留源与实现 SHA、迁移号、清册、身份类别、时序、原生键集合、预期差集及脱敏的实测结果。未执行不算通过。

| Acceptance | Contracts | Method / Inputs | Environment | Required evidence | Expected result | Failure condition |
|---|---|---|---|---|---|---|
| ACC-STS-001 | CTR-STS-001 | 2,001 个事件、101 次提交、相同时刻不同 ID，翻页中权限切换 | 兼容读 | 页序和可见集合、前后版本 | 已授权稳定读取逐页至末尾，旧接口始终 BEST_EFFORT | 首 50、100 或 2,000 项冒充完整，或改旧响应 |
| ACC-STS-002 | CTR-STS-002 | 删除一整条已登记 worker 流，旧任期并发提交，伪造请求头 | 两副本和隔离写者 | 独立部署清册、任期切换、被拒写序列 | 缺流不得签发，旧代写入为零 | 缺失项被计成空流或伪造来源生效 |
| ACC-STS-003 | CTR-STS-003、CTR-STS-004 | 首次创建提交后断网，同键重发、换正文冲突、解析拒绝、wake 无变化，注入提交超时 | HTTP、事务故障 | 每次入口、原始来源、响应阶段、原生回执及事件差分 | 原始创建仅一次，重放不增事件，未确认保持未知 | 后来响应覆盖第一次，拒绝或无操作消失 |
| ACC-STS-004 | CTR-STS-004 | RETURN 重访、管理员移动、人员身份接替、Legacy、人类项、关闭的 Intent 和终点 | 真实迁移链 | 原生所有 Visit、激活、资格、关闭逐键对账 | 区分历史与当前负责人，零计划须对端举证 | 用 due 队列代替全集或把新旧 Visit 合并 |
| ACC-STS-005 | CTR-STS-005 | 绑定既有子、原子创建绑定、Owner intake/review、多父等待、子终态未验收。同端点同类型三条边，移除中间序号 | 治理事务 | 两端事件、绑定/提交摘要、双向边键与原始序号 | 复合一回执两事件，review 单事件，等待不递归。三边独立核验，缺号拒签 | 合并同端点边、读时补号、丢任一效果、把终态当验收或越权读兄弟 |
| ACC-STS-006 | CTR-STS-006 | 四通道重试、暂停、远端已收后本地回滚、预备调用失败、死信重排 | 配对发送端和接收端 | 每次物理发送前预留及对端收件、原生结算 | 每次独立可查，未知效果阻断 FINAL | 未提交的预留被当成有效、按计数伪造历史 |
| ACC-STS-007 | CTR-STS-007 | 并发追加无业务版本变化的操作，乱序页、等量换键、缺中段、空流和 3 MiB 正文 | 跨进程读、断线重启 | 冻结向量、双向差集、签名和逐片摘要 | 旧快照续读同字节，空集和单成员向量一致，缺段或异值拒签 | 仅比较计数、使用新快照续旧页或误信 EOF |
| ACC-STS-008 | CTR-STS-008 | 切换 Owner，读取途中撤销，混入错误 audience、过宽服务身份和 M5 专属字段 | 配对身份、发布并发 | 双方授权序列、可见字节、审计先后和阻断结果 | 失效后零交付，不可见与不存在同形，审计不可用即阻断 | 由计数、摘要或服务身份获知隐藏对象 |
| ACC-STS-009 | CTR-STS-009 | 关闭与入口竞争，父结算同时派生子项，迟到效果、处理失败、重开 | 配对屏障 | 每代预留、消费、关闭水位和失效回执 | 无漏项才签 FINAL，新修订不改旧包 | 业务终态直接签发、旧签封仍可作当前证明 |
| ACC-STS-010 | CTR-STS-010 | 过期、主动删除、合法保管、备份恢复、跨代归档、审计第 365 日边界 | 加密对象库和时钟 | 逐对象原始摘要、可读截止、恢复顺序和销毁证明 | 原生记录保持原期限，过期内容不复活 | 禁存内容进入 Trace，或用脱敏摘要替代原文 |
| ACC-STS-011 | CTR-STS-007、CTR-STS-009 | 只给实例号打开，按冻结结果取候选。枚举同源双分片，乱序去重。替换另一来源候选、删除一根、跨向量移用原签名、修订重开 | 四仓配对 | 候选原字节、规范向量、重算摘要、拒签结果与提交次序 | 首开无需上游封印，列表顺序无关。各自独立签封，旧签名在新向量无效，重开不得沿用旧屏障 | 签名循环等待、同屏障接受两个向量或仅凭本地前缀不变而跨向量通过 |
| ACC-STS-012 | CTR-STS-008 | Svc 已放行至 Core 缓存，最终读者收到下一片前撤权。分别注入屏障断线、失联副本、旧 releaseId 重放及正常重取 | 配对出口与两副本 | 两跳快照绑定和交付点、停发和排空次序、按片授权与可见范围 | 首跳无需全局快照，最终出口必须核对全局映射。撤权先发生则剩余片不释放，未证实隔离不可重开，正常重取须新授权 | 将缓存命中视为已发、断线即假定排空、旧回执复用或未授权签收 |

覆盖映射为本表第二列。CTR-STS-001 至 010 全部有对应验收。独立复核者须按原生清册逆向验证，整条分支从索引移除后仍可发现。另以完整授权、无禁存对象、一次重访和一次成功重放的实例作为正对照，要求全部源分区和对象逐项一致，来源封印有效，业务效果没有重复。只验证负例或只通过模拟器均不足以放行。

## 11. Alternatives and disposition

| ID | 放弃的选项 | 原因及重新评议条件 |
|---|---|---|
| ALT-STS-001 | 用事件数或最新 outbox 状态推演尝试 | CLM-STS-001 的反例成立。只有原生按次事实与独立分母成立后才可能等价。 |
| ALT-STS-002 | Core 直接读 Svc 库或沿用全局角色 | 违反产品权限和审计边界。除非上位产品、架构和资源权威整份改变，不重新开放。 |
| ALT-STS-003 | 各页按最新快照查询，或用墙钟截断 | 多源迟到及同版本新尝试可漏读。仅在证明与固定前缀等价时重评。 |

## 12. Migration, compatibility, and rollback

1. **现行边界**　仅允许既有授权的原生读法。先完成 §3 上位决定、跨仓协议与负例语料冻结、独立语义评审、Owner 对确切版本接受、整份继任及反链、最终复核和各自主线合入。其后单独做 implementation preflight。提案期不更改入口、不复制数据。
2. **隔离验证**　后续实现先做增量存储、写者和事务配对，再接内域验证器、屏障及配对读端。原事实零改写。历史导入只保留可证范围，老索引独立核验。同一请求不得经新旧路径重复执行。各阶段须有对应 ACC 的实测凭据。
3. **启用**　完成权限、撤销、故障注入、备份恢复和跨仓实测后，仍须另有受控执行授权、范围、版本、回滚及停止条件。发现任一旁路、旧写者复活、来源差集、权限竞态或泄露，停止受影响域新受保护准入和披露。
4. **回退**　先阻断发布，撤销失效代并保全未结义务。禁止降级绕开保护、删除事实、旧版覆盖新表或把历史实例切回未经证明的写者。恢复必须重验无缺段、当前权限、任期和未结责任，已发生业务效果不得由 Trace 补发。

## 13. Open questions

```text
OPEN_OWNER_DECISIONS = §3 上位继任、受保护入口阻断、单域验证及授权矩阵、对象期限
NORMATIVE_TBD = 本仓接受前固定上位继任和跨仓互审候选版本，联调前固定各仓已接受的配对版本
UNRESOLVED_AUTHORITY_CONFLICT = 现行产品及架构未授权新增受保护读出与写前阻断
PARTIAL_SUPERSESSION = NONE
READY_TO_MARK_ACCEPTED = NO
IMPLEMENTATION_ALLOWED = NO
PRODUCTION_APPLY_AUTHORITY = NONE
```

若不接受上述权限或可靠性取舍，保留 CTR-STS-001 所描述的有限能力，不能把它标成已支持受保护的完整历史。
