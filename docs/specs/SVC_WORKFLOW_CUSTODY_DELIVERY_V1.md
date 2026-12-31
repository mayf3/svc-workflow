---
spec_id: SVC_WORKFLOW_CUSTODY_DELIVERY_V1
title: 在途实例的唯一托管坐标与独立复核交付凭据
status: accepted
accepted_by: "Codex Root under owner delegation restricted to recovery custody and independent delivery evidence"
accepted_date: "2026-12-31"
accepted_at: "2026-12-31T04:31:00+00:00"
accepted_proposal_head: 14591b68f648d003e711ec86a093ca72f9dff4b3
accepted_proposal_spec_sha256: e3e153a472278e4d9c6602a82a21615304100e6a3a2179f89d7cd78c6546e16b
integration_base: 81549fe637686cf83416f9938ce02fcbd31b6ff9
acceptance_scope: "Only effective on main after independent review of all corrections and this final head and passing checks. No production switch, migration, external action or backfill."
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: 81549fe637686cf83416f9938ce02fcbd31b6ff9
scope: [current-custody, bounded-recovery, sealed-delivery]
governed_by: [SVC_WORKFLOW_PRODUCT_BOUNDARY_V18, SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3, SVC_WORKFLOW_FAILURE_RESPONSIBILITY_CHAIN_V1, SVC_WORKFLOW_OWNER_FOLLOWUP_V1, SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V2, SVC_WORKFLOW_MODEL3_DELIVERY_BINDING_V1, SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1]
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_12
external_authorities: []
supersedes: []
superseded_by: null
owners: [mayf3]
---

# 在途实例的唯一托管坐标与独立复核交付凭据

## 1. 目标

给每个在途实例一个有责、可到期核对的坐标。仅在有独立复核人对确定产物的有效封存时，认定本服务有交付证据。

## 2. 范围与非目标

限本仓恢复约束与结构验收。禁止新增执行主体、业务步骤、等待语法、定时进程、调度入口、外部发送、权限、跨流启动、在途版本替换和代签。验收的实质判断属于独立复核人。无部署或历史处置授权。

## 3. 权威和依赖

NEW / EXEC_PLAN / CONTROLLED。沿用 CTR-ARCH-008..011、020..027、033、039、040 和存储 V0.4。托管是恢复投影，绝不改变当前 Visit、受派人和激活身份。CTR-FRC-001..006 仍独占失败记录、claim、核销和恢复证据。保留 CTR-OF-005..007、CTR-SWEC-004、CTR-HWI-001..005 的受权入口、截止与原键。ACB V2 的原子上下文检查不写第二份验收账，以下封存只投影复核人另行明确声明的原生提交关系。不得另立业务验收权威。既有前置关系、审批和终态含义均不变。

## 4. 当前状态

STATE-CD-001。原生激活、求助、失败责任和命令回执各有作用域。没有普通产物提交也可能合法转换。

## 5. 观察

OBS-CD-001。页首基线的 `responsibility_worker.rs` 先筛选过期失败记录。`transition_transaction.rs` 按边上的提交契约决定是否写提交行。对这两处源码的观察不证明任何实盘数量。

## 6. 主张和前提

CLM-CD-001（SUPPORTED）。在未登记失败的活跃实例也必须核账、完成流转也可能缺产物的前提下，单独读取失败表或终态均不足以回答两个目标。

## 7. 证据关系

EVD-CD-001。OBS-CD-001 支持 CLM-CD-001。上线验证必须分别回读责任、命令和交付关系。

## 8. 决定

DEC-CD-001。复用现有事务和恢复循环。共享有界恢复预算，失败留在原责任链。用原生末轮 ADVANCE 原子封存，拒绝事后补票。

## 9. 契约

### CTR-CD-001　一个当前坐标

`workflow_custody` 是按实例唯一的当前关系。取消、归档或进入终态即退出。其他实例包括治理、测试、存量、无激活、无有效域主、无当前访问的异常记录均须一行。当前事实与时钟同事务可见。不得用最近一次任意提交或旧访问补齐缺口。固定可核的起算时间、访问、责任类型、责任引用、触发类别、下一触发时间及缺口。层级、根事项或定义版本与窗口只预留可空来源锚点，不从文本猜测或用于发单。

按当前访问的有效事实依次判定。开放原案优先于被阻塞的激活及失败记录。HUMAN_REQUIRED 为 HU，引用原案，无机器触发。OWNER_PENDING 有唯一有效域主为 OW，引用原案和当前域主，挂 WAKE，缺主时归 SY，保留原案与缺口。无案时，正式本人激活为 HU，引用原人且无机器触发。缺失或矛盾、投递失败待核为 SY，引用本服务的原实例，挂 LEASE。其余有效机器办理为 AG，引用受派主体，挂 SLA。机器时间必须有限，租约仅指失败责任期限。AG 以当前访问开始与最近一次有效恢复的较晚者起算 30 分钟，有未到的合法资格时至少保留至该资格后 30 分钟。OW 沿用原案下一轮与硬期限的较早者，缺计划时按原请求一小时截止。SY 取原失败责任租约或缺口发生后 300 秒。不得据此提前唤醒。进入访问、原案解案、本人有效答复和合法恢复均重新计算期限，观察、心跳、重复读取与重启不续期。

### CTR-CD-002　共享预算与单一恢复路径

在现有恢复循环内按期限有界处理，筛选异常，锁原实例后重验当前访问、激活、原责任、claim 代次、证据、期限和预算。仅有效当前 DISPATCH_INTENT、无开放求助、无未核或竞争效果且有原生 trusted_not_executed 才可恢复原执行资格。无激活不可补造。开放原案只允许沿既有入口核对或唤醒有权者。缺权、关闸、结果不明、代次竞争或已生效均不得再次执行。保留租约、原键、拒绝和回执丢失时的查回规则。不可把超期解释为未执行。

按实例共享自动恢复预算 b，初值 2。只对失败责任路径中一次新的恢复性重唤或重获资格扣一次，原键重放、无效竞争、回滚不扣，原投递的运输重试不扩出新操作。CTR-OF-005 的原案跟催、第三轮和截止交接独立按 f 与原期限执行，绝不扣 b 或受 b 拦截。推进和退回不补 b。当前访问协助计数 h 随新访问清零，跟催 f 和退回 r 只沿用既有上界。仅有正规本人签收记录的同实例继续办理，或核实由本人成功作答的原案恢复重置 b=1、h=0，不改变 r、f 或续期旧案。原节点累积限制仍独立有效。保留 CTR-ADH-005/006 本人原决定、解案关联、原期限和撤回约束，答复或超时本身不得解除阻塞。存量无法核清历史消耗时保守置零，禁止迁移使其重获资格。

既有对账器须能发现超期无正常进展的在途项。到期按原生有权路径恢复或给出明确缺口、保留有责拦截，禁止进一步自动重派。GOV_REQUIRED 和有未决效果的到期记录必须仍可定位，不能静默清零。除原有权入口外不得发起求助或转人。耗尽仅触发恢复拦截，不能充当真人许可。该边界只保证托管可见、有界和可核账，外部无权者不能据此主张活性或交付。

### CTR-CD-003　原子封存

新定义可在 model 3 的 TASK 到 TERMINAL 主 ADVANCE 提交 Schema 根显式声明 `x-workflow-delivery: 1`。其余位置、值或嵌套声明在发布与执行时均拒绝。发布和执行均拒绝同一定义版本同时出现此标记与 CTR-ODB-001 的 x-workflow-delivery-binding-v1 或 x-workflow-delivery-stage-v1。禁止把 RECEIVE 的收件凭据封为生产提交。无本标记的行为不变，禁止按节点名推断。保留原 Schema、ACB、身份、写闸及先占命令再锁实例的顺序。复核人原生提交必须含闭合对象 `deliveryAttestation`，仅包含 `producerSubmissionId`（规范 UUID）、`inputDigest`、`artifactSha256`（小写 64 位十六进制）和 `verdict`（字面 PASS）。

封存要求以下条件同时成立。

- 在关闭前核对复核人的唯一当前激活、当前访问和受派主体，必须是本次有权提交人。复核人不得为生产者，同一规范主体也不容许。
- 仅接受直接进入本次复核访问的 ADVANCE 事件所引的本实例同修订生产提交。严格比对来源访问、提交作者、事件、输入及提交。无提交、其他轮次、有冲突或无原生命令成功回执则拒绝。
- 输入等于当前修订的服务端摘要，产物等于该生产提交的服务端 payload_digest，二者不同。引用和客户端自报不可替代服务端证据。
- 本次成功终态事件、复核提交、原激活关闭和原命令完成与 `workflow_acceptances` 封存同事务。服务端赋不可变编号和时间，钉住实例、终态事件、激活、两提交及双方主体和摘要。终态事件与激活均不可重用。数据库拒绝改写、删除、截断与不匹配引用。

无效声明走原生提交校验失败，底层异常整体回滚。重放只读原结果，异值冲突。取消、TERMINATE、归档动作、单独认可、旧单和只有终态均不产生验收。之后归档不撤销已有封存。

### CTR-CD-004　受权读回

`GET /internal/v1/workflow-instances/{workflowInstanceId}/delivery` 只读。沿用 workflow.read 和实例可见性，在同一一致视图核权并求值。无新增角色或跨域能力。按 CTR-ARCH-039 在发布屏障内复核授权及撤销，成功或已认证拒绝均先持久化不含敏感内容的审计并保留 365 天，授权或审计不可用时零披露。只返回 terminal、delivered、acceptanceId、businessMatterId。terminal 指取消或终态，delivered 当且仅当有本实例成功终态的有效封存。无封存编号或没有可信事项来源用 null，禁止拿实例号充当事项号。禁止暴露正文或将此接口作为调度源。

## 10. 验收

|ID|Contracts|Method|Environment|Required evidence|Expected result|Failure condition|
|---|---|---|---|---|---|---|
|ACC-CD-001|CTR-CD-001|建单、进退、求助、解案、失主、缺激活、终止和迁移|隔离主库|逐实例行数、角色、引用、时限|每活跃一行且角色对应，结束退出|漏单、双主、假人或无限期限|
|ACC-CD-002|CTR-CD-002|穷举有界转移及并发抢占、拒绝、回滚、本人重置和耗尽|Rust 与隔离主库|原键、预算、审计、实际恢复数|一次一扣，未明零重派，耗尽有责|超扣、续期、重复或无主|
|ACC-CD-003|CTR-CD-003|真实命令正例、双标、嵌套、自审、换稿、空提交、错摘要、重放、并发和封存篡改|隔离主库|命令、事件、激活、双提交和封存|仅同轮独立通过一次，失败零封存|代签、错绑、半提交或可修改|
|ACC-CD-004|CTR-CD-004|跨域、无权、撤权竞争、审计失败、未验收终态、归档后读回|真实 HTTP 路由与隔离主库|审计时序、状态码及最小投影|授权成功且审计落盘后披露，终态可未交付|越权、无审计泄漏或终态冒充交付|

## 11. 替代方案

独立轮询器会与现有恢复循环竞争。仅凭通过字样无法证实复核对象。两者均排除。

## 12. 迁移与回退

仅加法迁移，先验证现网无保留标记碰撞、基线和存量对账。切换须独审、备份和单独批准。标记定义发布前先升级所有写方。回退须停新标记准入、核清在途命令，保留预算防重、标记拦截、封存、原授权及兼容迁移账本。禁止旧写方把新标记当普通字段放行。

## 13. 开放问题

本仓无待定语义。运行配额、外部授权、正式迁移、试点、真实交付与后续跨流消费须独立核验。
