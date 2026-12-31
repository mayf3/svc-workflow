---
spec_id: SVC_WORKFLOW_SEALED_WAKE_V1
title: 已封存交付的同域订阅与下游建单
status: accepted
accepted_by: mayf3
accepted_date: "2026-12-31"
accepted_at: "2026-12-31T06:47:57+00:00"
accepted_proposal_head: d2f21c8cacafaeb4d2211b9eb2ce64e1f314a143
accepted_proposal_spec_sha256: 7a0b1cee2cd54606304017e999a0ba58d138a7585f38bae4a5407e057d004f03
integration_base: 27c87489ab5afdd0cc40dbf67828e9874494f0e8
acceptance_scope: "Effective on main after independent final review and passing checks. No production switch, enrollment, database migration, historical repair or release."
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: 27c87489ab5afdd0cc40dbf67828e9874494f0e8
scope: [sealed-wake, local-admission, wake-reconciliation]
governed_by: [SVC_WORKFLOW_PRODUCT_BOUNDARY_V19, SVC_WORKFLOW_CUSTODY_DELIVERY_V1, SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3, SVC_WORKFLOW_FAILURE_RESPONSIBILITY_CHAIN_V1, SVC_WORKFLOW_OWNER_FOLLOWUP_V1, SVC_WORKFLOW_MODEL3_DELIVERY_BINDING_V1]
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_13
external_authorities: []
supersedes: []
superseded_by: null
owners: [mayf3]
---

# 已封存交付的同域订阅

## 1. 目标

每个已封存的终态事件对当时启用的每条订阅产生一笔可核账义务。获准且可执行时建一个下游实例，失败有明确责任、截止和停止条件。

## 2. 范围与非目标

只限同一主库、同域、显式分类的模型三业务版本。禁止远端发送、任意表达式、附带正文、自动修改定义、历史补录、效果不明重做、追认外部建单或新增守护进程。不授权启用、部署、数据库操作或业务决定。CTR-V6-050、CTR-ARCH-022 的原访问提前唤醒规则仍保持原义。本契约发起独立新实例，不调整任何既有 Visit 的领取期限。

## 3. 权威与依赖

NEW / EXEC_PLAN / CONTROLLED。依 CTR-P19-001 和 CTR-A413-001。保留存储 V0.4 的普通创建单命令单事件约束，CTR-ARCH-020..027、039 的收据、保密、投递和对账，CTR-CD-001..004 的存量、独立验收及恢复限制。已知的外部轮询只能分范围移交，不能成为授权或成功依据。

## 4. 当前状态

STATE-CW-001。验收是上游主事务内的不可变事实。原生创建可在传入事务内执行。未创建的下游没有实例、访问和执行人。

## 5. 观察

OBS-CW-001。基线的迁移 0053 只按现有实例投影托管，终态实例不在投影内。原 outbox 按种类及事件键防重。基线没有订阅身份。

## 6. 主张和前提

CLM-CW-001（SUPPORTED）。单库原子提交与固定业务边下，唯一义务可限制创建次数。最终创建另需公平取件、有限崩溃、有效授权及准入在预算内成功。永久失败只承诺进入可见托管。

## 7. 证据关系

EVD-CW-001。OBS-CW-001 与原有单事务创建支持 CLM-CW-001 的建模前提。需以下真实隔离数据库反例和独立验收验证实现。正式交付只认 CTR-CD-003/004，原件内容正确性仍归独立复核。

## 8. 决定

DEC-CW-001。按固定版本、固定订阅、独立下游创建命令分离两个实例。内核只传不可变引用。无建单事实时托管义务，建单后托管原实例。所有写入默认关闭，复用既有服务写闸、发布屏障、准入预算、outbox 轮询和责任对账器。

## 9. 契约

### CTR-CW-001　谁可订阅

在 /internal/v1 下新增 POST /workflow-subscriptions、PATCH /workflow-subscriptions/{id}、GET /workflow-wakes/{wakeId} 和 POST /workflow-wakes/{wakeId}/rearm。仅接受在本域有效的直接 DOMAIN_OWNER，启用的本人主体才能人工重置。读需 workflow.read，写需 workflow.execute。拒绝委托、全局身份替代、跨域、无主或多主。写入原生回执先于权威读锁，按主体、原键和 JCS 全请求摘要防重。重放仍重验可见权限，参数变更冲突。禁止接管处理中命令。成功和已认证拒绝均须先持久审计，写入同事务，保留 365 日，闸门关闭、权限或审计失联不得泄露。读取仅限本域义务标识、来源坐标、订阅、状态、代次、尝试数、下游编号、下次处理时间和封闭原因，禁止暴露载荷、凭据和他域存在性。

所有写入必须提供 Idempotency-Key，拒绝未知字段。创建传 domainId、sourceDefinitionVersionId、targetDefinitionVersionId、payloadTemplate、enabled、mode。enabled 可省略，默认 false。mode 可省略，默认 SHADOW，取值仅 SHADOW 或 ACTIVE。修改只传 enabled、expectedGeneration 和可选的 mode，重置仅传 expectedGeneration，代次为正整数。创建和修改成功回 subscriptionId、generation、enabled、mode，重置返回 wakeId、generation、state。只改变关系的三命令不写实例事件，保留正式回执与审计。受权请求格式错误 400，未知或不可见 404，原键冲突、错误代次或状态冲突 409，语义无效 422，依赖不可用 503。保留现有认证和 scope 拒绝。

### CTR-CW-002　边的身份、权限与秩

workflow_subscriptions 锁定域、源定义及版本、目标定义及版本、两端发布摘要、创建者及当前资格代次、封闭的指针模板和启用状态。源定义和目标版本唯一，禁止改目标或重写身份。两端必须已发布、未归档、同域、模型三，在不可变上下文 Schema 根上显式声明整数 x-workflow-wake-level=0。缺失、其他层级、受管治理、受限前提及自订阅均拒绝，禁止通过客户端等级或名称推断。指针模板是下游顶层字段名到来源名的一一映射，来源限 upstreamInstanceId、upstreamTerminalEventId、sourceDefinitionVersionId、acceptanceId、producerSubmissionId、inputDigest、artifactSha256。至少含 upstreamInstanceId、sourceDefinitionVersionId、acceptanceId 和 artifactSha256，禁止任意值、嵌套解释和外部地址。启用前以普通创建所需的目标上下文契约核验。发布及切换对同域图串行，按定义身份对全部订阅（含停用）做 Kahn 无环校验。任何并发成环或丢失图锁均不得提交。停用保留既有行，不补发。启用代次单调，停用再启用不得复活旧义务。主动收窄始终允许有权现域主停用。重新启用只可由原授权者在原资格仍有效时发起。

每笔入队冻结订阅模式和代次。SHADOW 仅可观察，无论以后是否切换模式、全局排空或人工重置，影子义务永不得建单。启用状态下禁止修改模式。切换只可按订阅单独停用、核清旧入口与切点、按新代启用。ACTIVE 必须显式选择。每次停用将该边尚未建单的旧代待办和 outbox 在同一事务结清为 RETIRED，保留结果和责任依据。不得将已建单退役或将旧代改属新代。

### CTR-CW-003　唯一来源和入队

仅新的业务验收与该时点已启用且精确匹配的边可入队。以同域事务锁与改图串行，查验原版本及身份。以同域事务开始获得的有序快照为线性化切点，串行化冲突回滚，按原键处理。按 (upstream_instance_id,upstream_terminal_event_id,subscription_id) 唯一登记 workflow_wake_ledger，绑定同一 acceptance_id 及启用代次。该事务同时写一条 CROSS_WORKFLOW_WAKE，事件键 wake:{wake_id}，仅携带义务标识。零订阅不改变原结果。与上游封存同生，冲突须核对全坐标，不得掩盖缺行或错配。无效验收、未封存终态、取消、终止、非业务、原命令重放、晚订阅均产生零新增。禁用不撤回已创建实例。任何外部业务效果不在交接范围内。

### CTR-CW-004　单库原子分派

对 SVC_WORKFLOW_EXECUTION_CONTROL_V3 Delta 4/5 只增加一个明确分开的本库批次。保留原三种批次的选择范围、顺序、退避和降级行为，保留升级通知专用路径。旧 worker 和未知类型分支不得领取、重排或标记新行。新类型只由同一 outbox worker 的独立批次核账，须同时满足 WORKFLOW_CROSS_WAKE_ENABLED、原写闸、冻结和当前模式均为 ACTIVE、启用和代次一致。使用 FOR UPDATE SKIP LOCKED 且按尚未结算条件结账，禁止走原发送通道、通用失败重试或死信重排。按稳定时间和标识有界领取并跳过竞争行，不得饿死其他通道。独立创建命令的身份是创建订阅的原域主、保留前缀 wake:{wake_id}:g{generation} 和完整规范请求，外部不得使用保留键冒充。初代为 1。保留键限新义务的规范 UUID、十进制代次及完整前缀，禁用前记录不改。用非锁定候选确定身份后，在串行化事务内先取得原回执身份，再持有原生发布屏障、outbox、账本、同域边及所依赖的权威行，复核原验收、当前订阅代次及发布状态、主体原资格代次与目标上下文。禁用、代次变动或已撤销的范围只可有责退役。新订阅或权限恢复不重放。

复用正式创建校验、主体现权、准入、预算、普通初始访问及激活、事件、摘要、审计和投递。创建、命令成功、账本 CREATED 及 outbox 结算同一事务提交。账本、原生 outbox 与验收的固定坐标受数据库唯一约束、引用和提交时配对保护。CREATED 当且仅当唯一真实 child 存在，禁替换及删除，子单后续终止也不可再建。收据与已建关系不符、结果未知、处理中、争用、掉电只可核查原键及已提交事实。已结算重读不再执行。禁止以外部引用代替原键。不得用上游创建者、审核者或系统身份冒充授权者。

### CTR-CW-005　未建单的准入失败

ARMED 且无下游时，以 wake_id 持有待办。准入失败必须先确保无建单效果，才可回滚到同事务保存点、丢弃未成功的创建身份，登记受限原因、尝试数和 SY/LEASE。复用 outbox 的有限期复查，不另发执行命令。按内部有类型的错误而非外部 HTTP 文本判别。短暂错误或可证的临时 422/503 只沿原键、原参数退避，含首次在内最多三次，首两次之间分别 15、60 秒。确定性拒绝或用尽即 ESCALATED，停止排空并保留可见责任与原始依据，旧代不得再消费。重置只针对仍属同一 ACTIVE 代、下游尚未创建的义务。不得把数据库未知、超时未核、未授权或确定性失败回执变成重试许可。与实例托管同口径单独投影尚未建单的义务，不捏造实例、不再给终态上游挂活跃托管。

仅当前直接 HUMAN 域主、原资格与订阅仍有效、原子重验无已建或待核事实，才可在 ESCALATED 用精确预期代次人工重置。原键重放不重复扣费或重置，新代对同一账本和 outbox 重新武装，递增代次并重置尝试数。人工动作不能覆盖 CREATED、RETIRED 或未决效果。

### CTR-CW-006　已建原单的准入失败

仅对可追溯至 CREATED 的当前机器访问。原执行人的普通转换通过全部前置校验后，若内部后继责任准入明确失败，须确认转换无提交，按原实例、访问、激活、版本及请求摘要记录原生拒因和有限核查期限。422/503 公共错误不泄露内部原因。只允许保留核账所需的技术坐标，禁止持久化待重放正文。原回执规则不变。核账缺口不可静默，无证不重做。

当前准入停滞经 workflow_custody 原位投影为 SY/LEASE。最多 300 秒后由原对账器锁定复核，过时访问、开放案、终止、已推进、已确认或竞争效果不得重做。没有合法的恢复证据时必须转入可定位的受阻门禁，禁止冒充本人许可或擅自重派。已有原案按原案、原期限负责，禁止订阅所建下游的普通受派人向自己请求域主协助。独立求助与新访问恢复仍完全适用 CTR-CD-002 和 CTR-FRC-003。没有有效验收的下游，包括准入失败或取消，均不计作交付。

## 10. 验收

共同要求。Rust 性质测试、原生迁移的独占 PG16 与隔离进程。保留受审树、命令、断言、事务前后只读事实、竞争及失败证据。任一反例或证据缺失均不得声称通过。

- ACC-CW-001。覆盖 CTR-CW-001。有效、越域、委托、缺权、撤权、错代次、泄露探测、同键换参及审计不可用。逐项对照响应和审计，未经证明的影响或披露须为零。
- ACC-CW-002。覆盖 CTR-CW-002。Kahn 与独立 DFS 对照，多域、并发反向边、混合层、隐性自环、旧代启用和撤销。任何非 L0 端点、环或并发漏检均失败。
- ACC-CW-003。覆盖 CTR-CW-003。有效封存、末轮错源、重放、历史、关闭、版本错配和封存与停用竞争，逐项查验唯一配对及不可变性。终态无封存的新增行必须为零。另测两个范围同时处于影子期，外部入口已成功建单。只切其中之一，验证两个旧代均不补建、另一范围后续影子也不排空。
- ACC-CW-004。覆盖 CTR-CW-004。双工人，在领取、读账本、建单、记账、结算、提交前后逐点切断连接，重放真实原键。成功时同一义务恰一个下游、一份初始事件和完成回执，提交前中止的事务不得残存半笔。停用本批次、单独运行旧领取器及按旧二进制降级时，新类型账本、尝试数和结算列不得改变。
- ACC-CW-005。覆盖 CTR-CW-005。比较暂时与确定性准入失败、关闸、人工重置及竞态。重试仅用同键，必须在预算内创建、明确退役或进入有责门禁，未知不能换键。
- ACC-CW-006。覆盖 CTR-CW-006。让已建单在后继准入遇 422/503，含关闭升级、重复错误、自求助、访问变化和撤权。验证唯一托管可查，重复读取不续期，过期到门禁，原始错误不变，零竞争重发及虚假验收。

## 11. 备选与裁定

拒绝扫描终态推断交付、外部回调二次创建、依据名称推断等级及另设定时器。状态未知时保留原记录，不能用改键或改代次消除不确定性。

## 12. 迁移、兼容和回退

只加新表、约束、索引、只读投影和单一 outbox 种类，不重写历史。未启用无发送，旧消费者不得拾取新种类。先逐条核影子队列和原入口的已建、未发及未知。切换时冻结该范围的上游新交付和旧入口发送，排尽或核对在途及切点前全部义务。存在遗漏、重叠或未知就停止交接。只在核清后停用旧代，旧入口不得再接收新事实，单独启用该边的新 ACTIVE 代再恢复上游。无跨范围切换、历史补发或双路并发。停用先关排空，停止接入新订阅，保留原始义务、代次、已发命令与数据。升级回退须保留新库结构及既有门禁能力，不能将未知重放给旧入口。实际启用须另验准入、备份和可用回退。

## 13. 开放问题

无待定的本仓实施语义。正式业务选择、外部授权、保护域接线、范围启停和生产动作须单独核验。
