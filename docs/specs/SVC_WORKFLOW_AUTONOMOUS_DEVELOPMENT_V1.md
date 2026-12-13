---
spec_id: SVC_WORKFLOW_AUTONOMOUS_DEVELOPMENT_V1
title: 无现成解时的自主开发、开发链恢复与原单验收
status: accepted
accepted_by: Root
accepted_date: "2026-12-13"
accepted_at: "2026-12-13T13:11:29+08:00"
accepted_proposal_head: 002a58cced9ddc393f76974540f4fa08f8546abf
accepted_proposal_spec_sha256: 07dc300ad82e6448c124a9b8694348dd8dd695a60ca7455b9e35c0d882fd67a2
acceptance_record: https://github.com/mayf3/svc-workflow/pull/164
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: 27dc5a33819e93a1906887eb725262ced741f2bc
revision: proposal-1
scope:
  - local-independent-development-evidence
  - isolated-development-recovery-and-upgrade
  - original-return-verification
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
  - SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3
  - SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1
  - WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_11
external_authorities:
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_DEVELOPMENT_EXECUTION_AUTHORITY_CONVERGENCE_V1
    revision: 7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87
    relation: constrained_by
  - repository: mayf3/agent-control
    authority_id: CLAIM_RECOVERY_LOOP_V1
    revision: a823eca5ac55bf51752a94a760f284d4a83b5f77
    relation: constrained_by
  - repository: mayf3/agent-control
    authority_id: ADC_MECHANISM_IMPLEMENTATION_V1
    revision: a823eca5ac55bf51752a94a760f284d4a83b5f77
    relation: constrained_by
supersedes: []
superseded_by: null
owners:
  - mayf3
---

# 无现成解时的自主开发、开发链恢复与原单验收

## 1. Goal

```text
GOAL = 发起会话永久退出后，有权的执行者仍能发现目录缺口，接单开发，修复，核验并交还同一原任务
SUCCESS_OUTCOME = 在一次连续隔离运行内观察到此前没有的解、开发链独立恢复、失败升级后恢复及原消费端签收
```

## 2. Scope and non-goals

本仓新增默认停用的独立本地协调与验收组件，以及只在私有测试环境运行的宿主。处理同一安装、同一域中明确登记的有限原单。开发对象可包含工作台、基建、工作流和选择或改进工作流的程序。宿主可用固定版本的真实控制器、离线模型、可抛弃开发区、真实服务测试入口和私有数据库。开发者产出限定纯程序，验收者和恢复底座在开发边界外。源码必须有一处对原交付不可缺少的新行为，允许复用其余旧算法。

不改现有 OC 数据候选集合、不把新代码装入 OC、不增加 Svc API、命令、守护进程、数据库迁移或生产宿主。不触及普通派发、旧案纳管、Owner 权限、跨域同步、他仓工作区、平台操作、发布或本人问询。没有对外任意代码执行能力。外仓实现、本机服务、登录态、生产部署和生产业务写入都不由本规授权。

## 3. Authority and dependencies

```text
PRIMARY_PARENT_AUTHORITY = SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
IMPLEMENTATION_AUTHORITY = contracts
DOCS_FIRST_REQUIRED = YES
ATOMIC_SPEC_IMPLEMENTATION_PERMITTED = NO
AUTHORITY_CONFLICT = NONE
```

[Product V17](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V17.md) CTR-P17-001..003 与 [Architecture v0.4.11](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_11.md) CTR-A411-001..004 整份后继，连同本规格独立审查、明确接受并合入主干，后续实施基线才可引用。其余本仓引用按 `candidate_base`，外仓按头部固定版本及其 `docs/specs` 读取，仅约束相应边界。没有外部接受或联动生效声明。

| 依据 | 不能跨越的边界 |
|---|---|
| [OC](SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1.md) CTR-OC-001..008，Architecture CTR-A410-001..004 | OC 只使用已登记数据，保留独立账本和旧禁令。新组件只接收独立授权的宿主观察，不能绕过 OC 触发原生动作 |
| Execution Control V3 CTR-SWEC-006、009、010，Owner Obligation Workflows V3 第 2、5、8、10 节，Assistance Decision Handoff V1 CTR-ADH-001..007，Workflow Instance Authorized Actions V1 CTR-AA-005、008 | 保留开放协助、原生权限、原访问处置、旧效果结束、历史读权及受保护审计门槛 |
| Core CTR-DEC-001，Agent Control 的 CLAIM_RECOVERY_LOOP_V1 六项约束和 ADC_MECHANISM_IMPLEMENTATION_V1 | Core 的开发写权已退役。开发接单及写者仍归 agent-control。测试可用本地传输替身，不能另立正式派发器或把替身当作线上握手 |

## 4. Current State

### STATE-AD-001 — 既有可执行范围

2026-12-13 上海，按上节 Git 对象只读核对。本仓隔离搜索可从旧目录组合程序，不能由该搜索推得目录外开发。开发权威属于另一执行链。依据 OBS-AD-001 和 CLM-AD-001。这一断面不说明任何线上实例已经接单。

## 5. Observations

### OBS-AD-001 — 两条不同路径

同日同一环境，[原搜索](../../formal/unattended/exercise.py) 中 `PROGRAMS` 分别为 16、6、6、6 项，`transform` 仅按别名直接取四个字段。[原生消费](../../tests/decision_handoff/mission.rs) 检查具体案例、访问、责任、修订与提交。固定 agent-control 的 `controller.py` 中 `handle_issue`、`start_execution` 处理命令和启动。Core 规范明确拒绝旧开发入口。方法为按版本逐文件核读。仅记录这些定义，运行情况另验。

## 6. Claims and assumptions

### CLM-AD-001 — 必要的新增能力

INFERRED。若输入不再含任一顶层案例别名，且目标含非空案例，则仅选原目录的规则不能成功。由 EVD-AD-001 支持，未见同一目录内反例。 OPEN_ASSUMPTION 为独立开发者可能在给定预算内产出合法新程序。资源、模型质量、监督者存活、原生服务可用性和业务效果都须另证。

## 7. Evidence relations

### EVD-AD-001 — 缺失字段不可由选择产生

OBS-AD-001 支持 CLM-AD-001。限定在该版本的原始输入接口，取值后只做选择、分组和排序，输出案例只能来自所取值。结论不排除别的实现、先改输入或新增程序。执行时仍要对实际非空样本穷举，区分目录中无解、搜索未完成与系统根本不可解。

## 8. Decisions

### DEC-AD-001 — 将发起人从策略中删去

由本仓受委托维护者经独立审查后裁决。拒绝 ALT-AD-001。把执行能力、核验能力和恢复能力分别记入状态。业务签收只归原消费者。采用下式检查有界保证，允许执行另有明确标志的有界探索。

```text
W(0,s) = D(s)
W(n+1,s) = D(s) ∨ ∃ a ∈ A(s), T(s,a) ≠ ∅ ∧ ∀ t ∈ T(s,a), W(n,t)
```

`s` 为重启后可重建的观察及剩余资源。`A` 只含发起人退出后在全部相容情形下均合法且可执行的动作。`T` 覆盖成功、失败、超时、无响应和无法判明的效果。`D` 要求同一原单的独立验收。弱模型可以一直答错，有界穷尽时记为待处理。正例运行不能反推所有分支都可赢。声称时限还须给出每个未完成状态被实际服务的上界、故障上界和计算依据。

## 9. Contracts

### CTR-AD-001 — 准入与边界

宿主 MUST 在启动前锁定安装、域、主体及权限期限、目标集合及判据、版本、输入来源、角色、模型和命令摘要、目录及遍历规则、故障和资源上限、盲测与独立读回方法。允许事先承诺的随机生成协议，具体挑战须在启动后产生、使用前绑定并可重放。原单必须非空、不重复并按完整键关联实例、访问、派发（适用时）、协助、原版本及其受证演进。每个受保护读取、变更或结果交付前由宿主核对有效原生权限、审计、来源、对象、时效和边界。缺失、错域、冲突、替换、过期、降权或无法查验时拒绝该动作并保留原单。不得从令牌存在、角色名、任务内容、模型意见或历史批准推授权。

### CTR-AD-002 — 发现缺口与进度

独立运行者 MUST 先在原接口上执行现存候选。记录原始输入绑定、目标非空见证、完整候选身份集合及每项结果，不得先转换为可解输入。搜索截断、漏枚举、执行器故障或未知不构成无解。目录外开发须绑定具体失败类和授权修复范围。可直接完成时不得谎报需要开发。

仅以未完成的真实债务、在途状态和剩余预算决定下一步。保存可证递减的余量，或对同一完整状态选择最短保证深度。探索需保留失败、消耗、原因、责任来源和下次可重查条件，禁止刷新预算、重复相同无效动作或以日志活动抵销债务。不能保证时不得报告必达。无永久基础服务保证时不得承诺清零时间。

### CTR-AD-003 — 接单与新代码来源

只有独立获准的唯一开发写方能接单。隔离宿主 MUST 经固定 agent-control 原控制器完成针对该任务的合法绑定、实际启动和持久接单读回。绑定原任务、开发意图、命令、认领标识、执行代、工作区和启动结果，核查进程确已执行。传输与模型接口可使用明示的隔离适配层。仅排队、口头承诺、启动失败、过时代或其他单的成功均不可计入。不得让 Core 或本组件取得第二写权。

开发方用冻结的离线模型在接单后产出新的可复核源文件。留存模型输入输出、来源、基线、源差异、任务绑定、消耗与版本回执。不得提供修补正文、从预制答案挑选、由宿主代写、预存题目输出、直接交付验收器计算的答案或在运行中补充提示。允许事前定义的接口、公开样例和由实际拒绝产生的有界诊断。至少一项新行为对实际交付不可缺，去掉它必须使交付失败。

### CTR-AD-004 — 独立验收与最小权限

只允许隔离宿主将受限纯程序在单独边界内验证与使用。执行前结构白名单及复杂度检查，限时、限输出、限资源，禁止任意求值、命令、网络、文件访问和改变验收条件。模型只见必要的非敏测试输入，模型及生成程序不得访问真实凭证、原生数据库、盲测答案、写者权限或日志外发路径。验收者独立于生成者，固定实现及盲测协议，绑定精确源、派生物和输出。涵盖错配、重复、乱序、合法撤回或等待、旧代和伪造结果。成本只在正确且已验收的候选中比较。失败不发布，复试仍受原额度及故障界约束。改变评判规则须另行审查。

### CTR-AD-005 — 开发链自身故障和原子接替

同一私有宿主内使用唯一持久串行化位置。每次受控尝试 MUST 在最新代下原子检查并预留意图、额度和前态后才能行动。按原键确认执行、结果和可见副作用。恢复监督者须在故障发生前可独立运行，有权且有能力在原路径停止后查账、查终止和恢复同一义务。先证明旧写者及其可能迟到的作用已终止或被实际写入点排除，再做单一接替。新旧写者并发、重启、丢失回复和回滚均不可重置累计消耗、重复已承诺效果或使旧代再次有效。仅对可证未发生或有原生幂等保证且已核实的原操作继续。不能判明时保留原意图待查，禁止另发。恢复底座也不可用时明确保留债务，不用依赖环证明自救。

### CTR-AD-006 — 组合升级与回退

升级 MUST 完整绑定基建、工作台、工作流、优化程序及其所依赖的新源，逐一核验消费者版本、实际内容、前态、兼容性和恢复点。暂存时不可见，验证失败不得部分启用。持久决定只选择完整版本。试用失败须先阻止交付，再恢复可证兼容的前态或隔离，保持高水位、原义务、旧收件、已花额度及未决效果。失败后再次尝试须有新依据。旧进程不得写回，不得重造缺失收据或以降低账本或库版本恢复。重启后独立核实每一消费者实际读取的字节，再允许交付。

### CTR-AD-007 — 原单验收与本人边界

必须由宿主通过原生权限执行必要操作。开放协助禁止普通派发，严格核对原案、适用处置及必要前置条件、旧尝试终止、合法后继、提交及下游效果。演练必须用实际激活的程序处理原输入，输出摘要与原生消费端精确一致。按原键从独立读面核对唯一提交、必要后继和完整业务回执。隔离目标可将原生服务定为最终接收者，不能推及真实平台。

逐项区分已验收、未知、待重查、已停止、确需本人及曾获协助。只有正向证明确有本人专属且当前必需的动作、无获准替代时，才可标记确需本人。本组件不发送问项。不得把 Agent 负责、能力不足、拒绝、超时、历史信息缺失或待查效果归为本人决定。全体清零要求全量且非空、无残余，每单获同一目标的业务验收。不得通过隐藏、取消、换单、终态或开发完成替代。

### CTR-AD-008 — 缺席与可复核性

演练必须一次封存、一次启动，发起器退出后独立推进。固定的故障与只读取证不算干预。任何临场续指令、人工或本会话写代码、代接单、换输入、重启、补验收、改时限或代恢复均使该轮无人验收失败。独立观察者须在运行者退出后核查启动来源、进程结局、输入边界、故障、任务与产物关联及原生后态。证据不足保留未知。改进后用新版本和新轮次重试，保留旧失败。

本地账本只留受限必要元数据和证据定位。原始非敏测试材料在私有隔离区按依赖保留，拒绝路径越界、链接替换、异常文件及不受信来源。不记录真实令牌、消息、个人材料或业务正文。外部报告仅含审过的脱敏摘要。停用或撤权停止发布，禁止自动销账、回滚删除凭证及以空目录掩盖丢失。独立验收不能只信执行者的总结。

## 10. Acceptance

逐项绑定实施头、版本、环境、原始证据来源、复现命令和退出状态。下列正例必须有一次同一原单贯通，故障不得拆成互不相干的成功片段。独立验证每个负例确会拒绝。已知及新发现的阻断反例须有 Lean 4 反例或定理、明确前提、对应可执行回归和差分证据，禁止占位证明和新增公理。分别报告形式证明、实现差分、隔离无人运行和生产业务验收。外部权威按完整版本和真实输入核读。模拟面、缺少的输入和不适用处单列，禁止扩推。

### ACC-AD-001 — 身份

- Contracts: `CTR-AD-001`
- Method: 封存、重启、逐项替换输入与权限
- Environment: 私有安装，独立宿主和两种身份或域
- Inputs/configuration: 合法原单、空集、重复、错代、撤权和伪造来源
- Required evidence: 许可和拒绝记录、清单及摘要
- Expected result: 仅准入原有、合法、明确的任务
- Failure condition: 未知默许、越权披露、漏单或变更目标

### ACC-AD-002 — 目录与界限

- Contracts: `CTR-AD-002`
- Method: 在冻结输入上遍历实际目录和全部可选引擎，和字段来源定理对照
- Environment: 原搜索版本、可解及目录外任务
- Inputs/configuration: 非空真实消费目标，截断、服务停顿、反复答错和重启对照
- Required evidence: 枚举身份、各项结果、差分、剩余资源与服务假设
- Expected result: 仅完整有效的全失败证明目录缺口，停顿或耗尽明确记账
- Failure condition: 偷换原接口、漏项、预算重生或以可能成功宣称必成

### ACC-AD-003 — 开发

- Contracts: `CTR-AD-003`
- Method: 通过原控制器接单、启动离线开发者，独立查回接单及源码生成链，做消融
- Environment: 只读固定外仓输入，隔离传输和独立开发区
- Inputs/configuration: 本次真实缺口、排队而未启动、错认领、旧答案
- Required evidence: 原绑定、控制器状态、真实执行、新源版本和去除新源后的结果
- Expected result: 控制器实际启动，产生目录外必需的新程序
- Failure condition: 假接单、源码预置、去除后仍成功、模型之外另有人补解

### ACC-AD-004 — 复核

- Contracts: `CTR-AD-004`
- Method: 单独验证生成程序，独立盲测并执行违规和低成本错误对照
- Environment: 离线受限执行边界
- Inputs/configuration: 未公开材料、乱序重复、等待及撤回、常量输出、越界程序
- Required evidence: 源与执行物摘要、隔离核查、各例结果和成本
- Expected result: 只采用通过独立判据的确切产物
- Failure condition: 自证、泄漏、低价错误胜出或未经验收即交付

### ACC-AD-005 — 恢复接单

- Contracts: `CTR-AD-005`
- Method: 预留前后中断、实际开发链进程失效、独立进程恢复、并发竞争与迟到写
- Environment: 至少两进程，发起人及损坏路径不能提供帮助
- Inputs/configuration: 同一原键，已承诺而未收到回执、永久未知、恢复者缺失
- Required evidence: 进程终止和接替证据、原生查回、单一写者、账本代及消耗
- Expected result: 有确证时自行恢复，未知效果无重发
- Failure condition: 重复扣费或作用、过期写入、没有独立出路却宣告完成

### ACC-AD-006 — 故障升级

- Contracts: `CTR-AD-006`
- Method: 在同轮注入真实库升级失败及私有组合升级失败，查旧态、恢复、再验证和原单续行
- Environment: 真实前后版本、私有数据库和四项消费者
- Inputs/configuration: 旧收据、旧进程迟写、错误暂存、回退后再启、丢失代次
- Required evidence: 迁移前后态、每项实读摘要、兼容性与单调记录
- Expected result: 一次只见完整组合，原账持续，旧态可恢复，有证据才能再次切换
- Failure condition: 混代、代次回退、丢账、旧写成功或仅更新指针

### ACC-AD-007 — 原单

- Contracts: `CTR-AD-007`
- Method: 原访问真实提交并独立查库，对比缺收据、错单、未知旧效果和本人专属前提
- Environment: 私有原生路由和独立业务读面
- Inputs/configuration: 原任务、同前缀替身、不完整批次、技术错误和不可代理登录
- Required evidence: 原案、访问、激活、交付摘要、唯一提交、必要后继和剩余项
- Expected result: 同一原单可核实交付，只有确需本人时才归人
- Failure condition: 技术成功冒充业务清零、错误问人或盲重放

### ACC-AD-008 — 缺席

- Contracts: `CTR-AD-008`
- Method: 发起进程先退出，独立见证者等待并查后态，篡改证据复验
- Environment: 无交互输入、无外部网络、受限读写的独立宿主
- Inputs/configuration: 一次封存计划，临时帮助、越界路径、丢证与失败轮次
- Required evidence: 退出状态、时间顺序、运行环境、原始记录摘要和脱敏报告
- Expected result: 无助力的完整路径可复查，失败如实保留
- Failure condition: 协助或未知被计为无人、凭证能自造、泄露材料或遗漏失败

### Contract coverage

| Contract | Acceptance | Evidence class | Covered |
|---|---|---|---|
| CTR-AD-001 | ACC-AD-001 | 绑定与拒绝测试 | YES |
| CTR-AD-002 | ACC-AD-002 | Lean、穷举与真实差分 | YES |
| CTR-AD-003 | ACC-AD-003 | 实际控制器、模型和消融 | YES |
| CTR-AD-004 | ACC-AD-004 | 盲测、隔离及反例 | YES |
| CTR-AD-005 | ACC-AD-005 | 进程、事务和 Lean | YES |
| CTR-AD-006 | ACC-AD-006 | 跨版本故障、读回和 Lean | YES |
| CTR-AD-007 | ACC-AD-007 | 原生消费和独立验收 | YES |
| CTR-AD-008 | ACC-AD-008 | 脱离发起人后的外部观察 | YES |

## 11. Alternatives and disposition

### ALT-AD-001 — 扩充写死的答案或让发起会话临场开发

拒绝。OBS-AD-001、CLM-AD-001 指出当前能力边界。补答案只能覆盖已知题，依赖会话不能满足缺席条件。若业务目标仅为有限目录内选择，适用 OC 及原有机制。

## 12. Migration, compatibility, and rollback

新组件独立建账，旧组件和业务行不迁移。不读取旧目录作为新账，不复用生产权限。未知版本或证据链中断则拒绝激活，按 CTR-AD-005..006 保留恢复点并隔离，停用不影响既有业务路径。真实宿主、生产准入、独立发布审查、各仓在役写权、旧案合法处置及业务凭证均需另验。未具备前不得激活或投产。

## 13. Open questions

```text
OPEN_OWNER_DECISIONS = NONE
NORMATIVE_TBD = NONE
UNRESOLVED_AUTHORITY_CONFLICT = NONE
PARTIAL_SUPERSESSION = NONE
```
