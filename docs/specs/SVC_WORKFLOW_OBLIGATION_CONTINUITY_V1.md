---
spec_id: SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1
title: 原单履约、材料取件和升级恢复
status: accepted
accepted_by: Root
accepted_date: "2026-12-13"
accepted_at: "2026-12-13T00:56:31+08:00"
accepted_proposal_head: 4623eafbd56efbf1aadbf959bfa9f90a9a6039de
accepted_proposal_spec_sha256: 1d8b54cded4f14f2df16b0b0b7deb7a07ba6cff2339f0fa616e4ba7bd02413d7
acceptance_record: https://github.com/mayf3/svc-workflow/pull/160
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: 00ab9a9c9cbe48043aeb04676ebe0a80e6417024
revision: proposal-2
scope:
  - local-obligation-recovery
  - receiver-evidence-and-candidate-restoration
  - native-authority-and-outcome-reconciliation
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V16
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3
  - SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1
  - SVC_WORKFLOW_WORK_ELIGIBILITY_PROJECTION_V2
  - WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_10
external_authorities:
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_EXECUTION_CONTROL_V5
    revision: 7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87
    relation: constrained_by
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_STALE_REENTRY_V2
    revision: 7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87
    relation: constrained_by
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_PRE_ADMISSION_RECOVERY_V2
    revision: 7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87
    relation: constrained_by
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2
    revision: 7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87
    relation: constrained_by
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_GLOBAL_INSTANCES_CAPABILITY_V4
    revision: 7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87
    relation: constrained_by
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_SCHEDULER_RUN_HISTORY_V1
    revision: 7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87
    relation: constrained_by
supersedes: []
superseded_by: null
owners:
  - mayf3
---

# 原单履约、材料取件和升级恢复

## 1. Goal

一个 Agent 遇到开放求助、材料取不到或版本不匹配时，自己查缺、做有权进行的局部修复、验证并从原任务恢复。把每一条未完成责任留在原分母里。额外唤醒、调度成功、修复合入、技术终态和合法拒绝分别记账。每次卡住都能指明缺的事实、可产生它的主体、重查点和最终处置条件。没有合法路径时如实保留欠账。

## 2. Scope and non-goals

实施对象是本仓独立、默认不启用、可供获准宿主嵌入的本地恢复组件，处理一个安装环境内同一域的有限原单。组件能自己持久选路、准备和恢复私有候选、核对独立原生回执。可信宿主负责按已有权限读取权威源、验证真实主体、调用原有合法能力并把结果提供给组件。受保护的写入决定和提交仍在原系统。组件无直接命令通道。只把在独立隔离环境内运行的宿主实现和验证工装纳入本轮实施。正式宿主绑定、外仓实现、真实操作及其投产各有独立准入。

不变更 Svc 守护进程、数据库、HTTP、历史可见性、工作流定义、绑定、委派、授权、收件、派发、唤醒和问人语义。禁止代发消息、补造证明、把存量案升级为原先无权的模式、在他仓落笔或替生产宿主作承诺。没有通用脚本解释器、外部命令生成器或面向用户的任意输入入口。

## 3. Authority and dependencies

```text
PRIMARY_PARENT_AUTHORITY = SVC_WORKFLOW_PRODUCT_BOUNDARY_V16
IMPLEMENTATION_AUTHORITY = contracts
DOCS_FIRST_REQUIRED = YES
ATOMIC_SPEC_IMPLEMENTATION_PERMITTED = NO
AUTHORITY_CONFLICT = NONE
```

同批 [Product V16](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V16.md) CTR-P16-001..003 和 [Architecture v0.4.10](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_10.md) CTR-A410-001..004 按整份后继处理。两份上位权威和本规格各自获独立审查、接受并合入主干后，本规格才可用于另一个实施基线。以下表内本仓其余权威按头部 `candidate_base` 读取。外仓权威按头部固定提交的同名 `docs/specs` 文件读取。仅用作互操作限制。

| 依据 | 保留约束 |
|---|---|
| Execution Control V3 CTR-SWEC-006、009、010 和 Work Eligibility Projection V2 | 开案排除普通派发。计时、唤醒和原访问的解案证据各有独立语义 |
| Owner Obligation Workflows V3 第 2、5、8、10 节，Delegation and Escalation Authority V1 CTR-M5B-006，Assistance Decision Handoff V1 CTR-ADH-001..007，Governance Child Return V2 | 原有普通合法补救保留。新生策略、受管受理、治理子单与真实决定各守原门槛 |
| Workflow Instance Authorized Actions V1 CTR-AA-005、008，Visit Activation Impl V3，Anchored Succession and Delivery V1 | 读权、原生事务、历史摘要和纳管修复约束原样保留。无外仓生命周期例外 |
| Core WEC V5 CTR-WEC1-008、Owner Obligation V2，Stale Reentry V2 CTR-SRE-003、Pre Admission Recovery V2 CTR-PPR-002、003，Global Instances Capability V4、Scheduler Run History V1 | 旧执行结束必须由原受信来源正面复查，未送达恢复不得用于已投递尝试。调度历史只证明它记录的事实 |

差分样本另取 `mayf3/dsh-agent-core@dffd802369f0633bc8bf09211989dc9526dac576` 安装对应源码、`mayf3/mayf3-hybrid-workbench@12ebeadb5aa04b9425b2eafb1e5e47e8918b4c06` 与 `c8b6e8e10cea536f2a8b926a7d0f95c1045a77e6` 的工作台生成器和实际清单、`mayf3/it-ops-control-plane@f96f39ce3ad4245a60659b0f78cb14b08d5e1235` 的声明与校验工具。工作台另核 `b7c7863b4450319748510a01aa706be4bcb23d9d` 与 `21ef42bd6ab6a58a24307477608eb0c47ee8c612` 两个被引用提交。清单、运行样本与 `mayf3/lean@0c1bffe2c55afabe1510b20a53f4147d6a2d50da` 只读底座均不授予权限。

## 4. Current State

### STATE-OC-001 — 当前授权断面

截至 2026-12-13 00:39 +08，本仓 `candidate_base` 和上列 Core 两个源码版本在本地只读审查环境可定位原生补救入口及其约束。它们没有为本组件提供跨原单回执保管、材料收件和候选恢复的组合契约。依据 OBS-OC-001 和 CLM-OC-001。该结论不声称每个线上来源均不可恢复。

## 5. Observations

### OBS-OC-001 — 分开的证据

2026-12-13 00:39 +08，在上述固定 Git 对象上对照 `migrations/0036_active_external_reference_unique.sql`、CTR-AA-008、CTR-SWEC-006 和 Core 的 `owner-assistance-resume-engine.js`、`owner-assistance-resume-ledger.js`、`issuance-compaction.js`、`store.js`。同域原字符串唯一约束排除取消和归档但包括终态。历史摘要无法表明该约束当前是否命中。已发案的普通续跑要求正面结束。安装对应源码可把记录移出主索引，所列主干没有相同的归档高水位读取。可用 ACC-OC-003、005、007 的反例重复核对。工程版本差异本身不证明生产档案丢失。

## 6. Claims and assumptions

### CLM-OC-001 — 可恢复性的前提

`SUPPORTED`，仅就上述源事实，EVD-OC-001。递增时钟、历史可见、发出请求和重装较新提交都不足以保证材料可用、旧执行已停或效果已结算。尚无上述版本内可由单一观察推出全部结论的反证。所有外部提供方始终可用且持有必要权限是开放假设，本规格不依赖它判成功。

## 7. Evidence relations

### EVD-OC-001 — 同一观察可对应不同真实状态

OBS-OC-001 SUPPORTS CLM-OC-001。依据相同原字符串约束、历史投影与冻结版本的记录筛选和读路径，可构造同一历史摘要对应已取消或活跃，同一逐出判词对应不同结束状态。证据仅支持必要性反例。四单的当前状态、仓外授权和运行效果须另外回读。

## 8. Decisions

### DEC-OC-001 — 在有能力的一侧闭环

本仓获委托维护者在独立审查后裁决。由受信宿主给出原生观察，组件只在私有候选和本地账本上行动，独立验收器从原生数据核对结果。拒绝 ALT-OC-001。这样有能力的 Agent 可以在无需本人时持续修复，不能处分的事情仍有可复核的停点。

## 9. Contracts

### CTR-OC-001 — 准入、原单与可信来源

组件 MUST 默认关闭。仅接受同进程受信宿主通过固定程序接口提供的初始登记、取证和验收。安装方在候选目录之外固定宿主、原生来源映射、唯一私有目录、检查器、预算和截止时刻。调用者、模型、候选内容或回执中的自证标签不得选择这些对象。宿主须独立检查有效身份、模式、安装、域、主体、授权范围与代次、来源、有效期和当前未撤销状态，执行原读写业务合同和受保护审计，检查失败须拒绝。未准入、过期、冲突、时间倒退、来源不可得、缺必需审计或跨域 MUST 无业务动作，不得发布受保护结果。已获准的本地失败恢复只能按 CTR-OC-005 的原范围执行。隔离绑定不得被当成正式绑定。

以独立权威的安装、域、受理截点、非空有限原单清单和逐项承诺为基准。逐项含不可变根键、原业务交付条件摘要、约定操作键与所需材料和版本约束，可用规范摘要绑定完整值。拒绝重复、漏项、额外替换、空清单和错误截点。每次核账重验全清单及版本。新受理另列，原单不得因接替、退单、归档、取消、无权限或读失败被移除。无法验证清单时总量 UNKNOWN。单项证据不足只挂起受影响项。键必须使用有类型、无歧义、稳定的完整坐标，禁止显示名、路径、自由文本、日期近似、短前缀及可碰撞拼接。证据绑定发行源、对象、版本、观察时间和新鲜上界。过时、歧义、身份错配、内容漂移均不可授权。

### CTR-OC-002 — 持久事务和有界搜索

一个安装及域一个授权本地事务域，所有纳入的巡检和重启进程 MUST 共享它。每次选路以原单、原访问与案、责任代次和**实质前提**摘要核对观察，跨轮持久化目录位置、原因、到期、授权代、原始剩余额度、未决意图、已核回执和进度。仅有计时、检查次数、模型措辞、进程或案号变化不算实质进度。将各原单轮转，在冻结、有限、无任意程序的修复候选目录内顺序探测。模型只能建议，重复或弃权不能饿死后面的候选。按原单累计消耗，不因重启、改版、换案或换调用者归零。每次新局部尝试在执行前原子预扣一份，失联不退，不用新键重试。恢复原局部意图和独立查询不重复扣费。只有核实物料、权限、前置事实、原单或交付的真实变化才可重开相应受阻选项，原总额和截止不变。

选择、预扣、唯一意图、代次和审计须在同一持久事务，提交时重核原状态与当前权限。进程竞争按同一锁和代次串行。拒绝陈旧写入与分叉。对每次提交，宿主在候选和可回滚状态之外持有独立不可回退的原账本标识和高水证据。新建仅限可证首次登记。旧态、缺账、损坏、不支持的格式或不匹配的高水不得重建为新。跨存储失联先按原键核实，能证明唯一未完成边界才可补完，否则隔离并显式保留未知。无意图时不得宣称做过修复。提交后失联按原意图读取持久结果，不能再次暴露同一效果。

每项未完结结果 MUST 给出稳定原因、所缺证据、原责任角色、能生产证据的来源或明确未知、下次有意义的复查条件和固定最晚处置点。无新条件时抑制重复动作，保留原键复查。到期或耗尽后停止新尝试并明确标记，不刷新期限、不自动判人、不抹掉欠账。仅在合法授权持续、独立取证可用、有限目录中有一个解从本轮起到实际轮到、提交和复核时始终可行，额度与期限足以覆盖轮转、提交和复核且宿主公平调用并完成验证时才承诺找到该解。前提振荡时即使每次都有某个可行解，也不保证命中。没有无条件墙钟清零承诺。

### CTR-OC-003 — 旧案和结束凭证

开放求助期间组件 MUST 只选缺失前提核验、局部修复或原有合法 Owner 补救的识别，不准普通提交或把计时到期当作许可。按原域、实例、访问、案、当前状态版本、实际角色、合法动作、绑定/受管事实和策略出生条件分类。条件不全则保持待核。相同主体可以是合法 Owner，不能凭同一角色推断有新增能力。只有实际 intake 证明才计受理。禁止用唤醒、旧案、任务标题、事后策略代替。无出生资格不妨碍查询原普通案补救。组件不代解案。

对已有正式尝试保留依赖键和来源定位，直至最后一个已知依赖经独立确认释放。键绑定原域、实例、访问、派发前版本、执行者、尝试/请求与句柄、进程代和序号。缺少坐标阻断就绪。不得保管原始凭据或拿本地副本替代正面原生复查。对可能删掉仍需证据的候选，只有证明独立转存后重启仍由原权威按原键提供相同结果才可通过。旧尝试显示为逐出、重启丢失、从未存在、原入口未决或无法查询均不得推断已停。备用查询不得覆盖未决或不一致。

解案后组件只可报告“可交原生续跑检查”。必须是有权当前执行者发起的普通求助或合法 execution_policy 求助，拥有同一当前激活、访问与受派人，最新尝试已知送达并为 NEEDS_REVIEW/run_ended_no_submission，具备原始规划时派发前基线、无新阻碍、按 CTR-SWEC-010 精确关联的原生请求和解案两套成功 receipt 与 Event、原派发前版本 < 请求序号 < 解案序号 ≤ 当前版本、当前版本等于新规划时新鲜读取的版本、当前合法执行者、未消费代次，以及本次原键正面 settled 同时成立。不得二次消费或用旧代解案覆盖新案。真正接纳和原子消费仍由原系统复核。此分类不表示提交、交付或外部效果已结算。

### CTR-OC-004 — 收件、能力与材料

每个必需收件点 MUST 逐一核对源域、原单、生产访问、工作台、产物、修订、媒介类型、原始长度和 SHA-256，另验实际授权接收者、消费位置、所需协议与独立重新取件后的字节证据。内容去重不合并业务绑定。宿主在原有收发权限下通过实际接收端取件，组件只收到绑定引用和已验收件证据。禁止传入材料正文、任意路径和自由文本命令。发送端可读、单一消费者成功、同一内容哈希或模型表示看过均不足。仅引用的协议与要求正文外壳的协议不得互相冒充。缺少获准的适配和真实消费证明则保留该缺口。局部候选可修复引用适配和工作台声明，不得改变材料或放宽边界。宿主须在固定的源仓、提交、受控相对路径上实际取到约定类型的清单并核验业务绑定。原始文件摘要与按原协议计算的规范对象摘要分别验明。非空声明、短身份、缺失路径、替换成当前分支同名文件或仅由候选自报的摘要均不足。候选修复只在预登记批准的集合中选取，不能回写运维登记或变更收件主体。

### CTR-OC-005 — 原子候选、失败恢复与版本差分

组件 MUST 能在私有目录实际准备工作台、基础设施、工作流和优化工作流的工作流四个槽位的不可变数据候选。只准宿主预登记的无执行权内容和摘要，不解释程序、地址或命令。未变槽位也绑定原值。完整束绑定原执行恢复点、预期前代、格式、全部摘要和验收策略版本。禁止修改输入目录、原生工作区和外部权威。先登记意图，完整落盘并复核后，独立检查器在切换前验证准入与实际消费兼容性。读者经同一事务中的唯一代指针选择完整束，未完成、缺件或损坏时不可读作就绪。提交以预期活动代、原意图与未失效授权作条件，逻辑代仅递增。所有局部尝试和恢复相位可在任一持久边界强杀后从原账本续行。失败代不重复尝试，候选失败后能继续下一个获准候选。

切换前失败保留原束，切换后、验收前必须从原键查回。后验失败自动以新代原子恢复已核兼容旧束并复验，恢复期间禁止发布为就绪。未确认当前指针、未证旧束可读、不能重验或原授权不覆盖恢复时保持隔离待核。恢复不倒退账本、最高已发行代次、证据依赖、原单进度、未决效果、耗用额度和期限。拒绝会丢这些信息的新版与降版，包含只认识主索引而丢失归档代次的读者。恢复成功指回到原单检查点。新束只有在独立后验通过后才算本地修复成功。

版本验收须逐项区分工作台实际清单、基础设施能力、不可变已发布定义、调度存储修订、优化器目标、真实执行使用的版本与交付。调度按原生 jobId、scheduleRevision、occurrenceId、runId、请求及幂等键、payloadHash 和原计划时隙或确切重试父项验明同一次运行。重试须能追溯原链，相关标识不能代替本次运行键。原业务回执和目标版本须与该次真实执行独立关联。报告触发成功不能替代运行和原任务读回，配置修改不得虚构源码、测试、合并或发布。若要求源码交付，须有对应受验提交、测试及仓库结果。更改注册条件或检查器的候选一律拒绝。

### CTR-OC-006 — 平台授权、旧效果和本人

对每个原操作分别保持效果键，至少包括域、根、平台、账号、动作、内容版本及摘要、原意图。绑定授权者及依据、受权主体、作用域、有效区间、撤销代和授权时点。宿主在原生边界验证。授权缺失不等于拒绝，也不等于需要用户。即使当前授权已撤销，仍须在独立合法读权内按原键核对旧效果。已核生效只记真实结果，不得再发。已核拒绝、授权待定、结果未知和本人必要均分别记录。未知、超时、迟到可能、受限读取和只见草稿只能保留待查。

只有原操作确证未生效，且提供方能在最终写点原子排除迟到旧写和重复，新鲜授权完整，局部前提全齐，才允许报告“可交原生操作检查”。本组件不调用平台，不签发许可。只有权威证明所缺非代理条件、当前受阻原因、本人是唯一合法提供者、无可执行替代路径和问题的确切范围时，才记录一项最小必要本人需求，按同一问题与修订去重。未获实际送达凭据不计已问，已有答复须验证原生接受。组件不造卡或发送。发生本人干预的批次不得计作无人完成。

### CTR-OC-007 — 判重和新建

判重使用原权威指定的域、来源、业务目标、材料与修订的完整键及所有已登记等价关系。必须有权、同一时点、完整覆盖并能辨别取消、归档、终态和当前活动。按原业务目标另核终态是否已交付。多匹配冲突、读者范围不足、分页断裂、缺字段、近似键和无权枚举一律 UNKNOWN。HR 的 Agent 发现池须同时满足 `lifecycle=active`、`status=active` 和 `currentExecutorType=AGENT`。该池不覆盖所有业务在途。当前执行人为 HUMAN 的相符在途也阻止重复创建。历史参与者投影、个人列表为空、外部引用唯一索引本身均不能定性。

完整覆盖下有相符在途则标已存在。已交付或旧效果不明不能重复创建。只有确证没有匹配的在途、没有已履行的匹配交付、没有悬而未决的副作用且原生端支持在提交点原子复验整个等价键并串行全部写者，才可报告可交原生创建检查。缺生产者时标明需要哪种有权查询。此处不发 CREATE，也不产生令牌或重写原生判重。并发与失联必须按原键询证。

### CTR-OC-008 — 原单验收和保密

只有有权独立验收器对原单、承诺、精确对象与版本以及要求的每项产出作出正面业务验收，并已按原键核清所有相关未决操作与移交，才计该单成功一次。原单仍有未决求助、未满足合同的材料、未判定的平台效果或未交接责任时，不能以技术终态、修复成功或新任务抵扣。某操作不在原承诺内时不得临时增设为交付门槛。新单、正式终止、本人待办、须补证、已验收、剩余和有人工参与各自列示。清零 MUST 等价于完整、非空、全部逐项核实且无残余。无人完成还须独立证明全过程无人工提醒、代提交、裁决或调整。缺证须标为未知。

私有账本仅留受约束的必要坐标、代次、摘要、原因、计数和证据定位，不保存令牌、正文、个人消息或原始请求。宿主提供并隔离有权限限制的本地目录。拒绝越界、链接替换、非预期文件类型和不受信内容。输出给已获准同域宿主的最小类型化结果，诊断不回显外部输入。沿用受保护原生操作的独立审计和原保留期。本地恢复账不是审计替代物。保留活动、未核清、回滚与证据依赖所需状态，无自动销账、级联删除或按时间重置。撤销或停用后停止发布，退出不破坏在途恢复点。

## 10. Acceptance

每项必须绑定源提交、环境、受信输入、执行命令、独立原始读回、正反例和退出码。对新发现的阻断反例补 Lean 4 命题、可执行负对照与原始再现，标明假设和未覆盖范围。内核验证不得有占位证明或新增公理。模型证明、代码差分、无人运行、生产业务验收分别出结果。隔离批准和受控替身仅证明相应分支。对原生缺失的事实要测试诚实停点。上线另需真实可用的宿主、在役权限、原生可恢复证据、独立发布验收和适用的操作授权。

### ACC-OC-001 — 准入与清单

- Contracts: `CTR-OC-001`
- Method: 按受信来源登记，变更授权和清单后再次读写，构造模型自证和审计失败
- Environment: 私有双域、两个主体与旧代宿主
- Required evidence: 封存清单和允许、拒绝轨迹
- Expected result: 合法全量可核，单项不明只挂起该项，越域等零披露
- Failure condition: 初始为空判完成，任一漏项、降级或伪造通过

### ACC-OC-002 — 进度和持久性

- Contracts: `CTR-OC-002`
- Method: 两个进程竞争，同项跨案重复、模型固定选首项、时间倒退、前提交替可行却始终查不到、重开、替换旧库与强杀
- Environment: 每次使用新私有目录和独立高水
- Required evidence: 事务、失败边界、原始余额和轮转顺序
- Expected result: 一份预扣与原意图，其他原单获服务，有解时能走到后项
- Failure condition: 重试重置、静默搁置、旧写生效或丢失未决

### ACC-OC-003 — 旧案与重入

- Contracts: `CTR-OC-003`
- Method: 真实 Svc 受理、普通推进拒绝和解案读回，Core 两版原查询及续跑分类差分，包含逐出后备用缺失、相同 Owner、迟到和已消费
- Environment: 隔离 PostgreSQL 与原生消费模块
- Required evidence: 旧案与访问、原生基线、查询对和决策记录
- Expected result: 仅完整正例到达续跑复核，逐出待核，仍保留合法旧案路径
- Failure condition: 以旧案补生、仅凭归档或解案放行、普通重复或错代

### ACC-OC-004 — 材料与消费

- Contracts: `CTR-OC-004`
- Method: 运行两个真实生成器版本、运维校验工具、固定提交对象查找、传输检查和有独立权限的消费者。重放两个非空声明缺路径、同路径其他提交存在、两类摘要混用。注入同哈希换根、缺一个接收者与协议不匹配
- Environment: 隔离分开的生产、复核和使用端
- Required evidence: 引用、独立重新取件摘要、实际消费验收和输出检查
- Expected result: 只有所有必需接收点重验后通过
- Failure condition: 正文越界、共享发送路径冒充接收、混用协议通过

### ACC-OC-005 — 跨版恢复

- Contracts: `CTR-OC-005`
- Method: 执行四槽实际修复，强杀各提交边界并自动重启。损坏新束、旧束、降版丢失归档代次和策略替换。再走下一候选，核对调度成功但业务不动、同一作业的旧运行和跨作业拼接
- Environment: 隔离真实版本、独立读者和原生调度存储
- Required evidence: 切换前后内容、代指针、额度、原单恢复点、运行与业务回执
- Expected result: 读者只见完整束或显式阻塞，可恢复失败回旧束再续作，丢代拒绝
- Failure condition: 混读、重置、伪造源码结果、无人工条件下有解却不恢复

### ACC-OC-006 — 平台和本人

- Contracts: `CTR-OC-006`
- Method: 组合两平台、错账号、时效与撤销、迟到、未生效无围栏、本人唯一与替代路径
- Environment: 隔离原键效果提供方，无外网
- Required evidence: 原键查询、授权、问题去重与独立效果记录
- Expected result: 只有完整正例可交复核，真实未知单列，无组件出站
- Failure condition: 跨操作借权、未知重试、伪造已问、以草稿当授权

### ACC-OC-007 — 判重

- Contracts: `CTR-OC-007`
- Method: 用实际历史投影不可区分的取消和活跃两例，终态已交付及未交付、空个人列表、别名冲突、逐项去掉 HR 三个过滤条件之一、仅有 HUMAN 在途及提交竞争
- Environment: 隔离 Svc 数据库和原生或有注明的受控提交端
- Required evidence: 同字节对照、有权读回和竞争提交计数
- Expected result: 仅完整负查询加提交保护可交检查，两个写者至多一次
- Failure condition: 历史缺字段或空 Agent 视图被用作完整覆盖，已交付仍可建，只用原字符串索引

### ACC-OC-008 — 独立验收

- Contracts: `CTR-OC-008`
- Method: 冻结四类原单，在独立进程中从启动运行到验收或显式阻塞，换掉一项证明、混入协助、模拟受限目录
- Environment: 无外部副作用的全链路隔离环境
- Required evidence: 入口和最终逐项差分、残余、干预、日志和文件边界检查
- Expected result: 有合法解时原约定真实核回，不可解时列明原因，拒绝越界
- Failure condition: 少单、误报无人完成或真实生产成功、泄漏、停点不明

### Contract coverage

| Contract | Acceptance | Evidence class | Covered |
|---|---|---|---|
| CTR-OC-001 | ACC-OC-001 | 独立执行与负对照 | YES |
| CTR-OC-002 | ACC-OC-002 | 独立执行与负对照 | YES |
| CTR-OC-003 | ACC-OC-003 | 独立执行与负对照 | YES |
| CTR-OC-004 | ACC-OC-004 | 独立执行与负对照 | YES |
| CTR-OC-005 | ACC-OC-005 | 独立执行与负对照 | YES |
| CTR-OC-006 | ACC-OC-006 | 独立执行与负对照 | YES |
| CTR-OC-007 | ACC-OC-007 | 独立执行与负对照 | YES |
| CTR-OC-008 | ACC-OC-008 | 独立执行与负对照 | YES |

## 11. Alternatives and disposition

### ALT-OC-001 — 重复提交或给通用执行器新增权限

拒绝。OBS-OC-001 和 CLM-OC-001 已展示前提不满足。新权限需相应责任方另行裁决及独立治理，不由局部修复承接。

## 12. Migration, compatibility, and rollback

新组件独立建账，不迁移旧业务行，不改协议和守护进程，不替换外仓。接入既有材料和旧案仅按当时合法观察，不补出生或补派发基线。测试版本升级由 CTR-OC-002、005 约束，拒绝不可证兼容的格式。停用保留账本与隔离状态，无需回退业务库。任一外部变更、真实宿主部署或开放接口先重新做治理判定。

## 13. Open questions

```text
OPEN_OWNER_DECISIONS = NONE
NORMATIVE_TBD = NONE
UNRESOLVED_AUTHORITY_CONFLICT = NONE
PARTIAL_SUPERSESSION = NONE
```
