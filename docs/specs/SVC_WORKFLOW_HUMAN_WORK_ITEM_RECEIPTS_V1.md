---
spec_id: SVC_WORKFLOW_HUMAN_WORK_ITEM_RECEIPTS_V1
title: 真人任务的本人读取、一次提交与原键查回
status: accepted
accepted_by: "mayf3"
accepted_date: "2026-12-30"
accepted_at: "2026-12-30T05:41:06+00:00"
accepted_proposal_head: 0496f8e540883ffc4e7761da81ae6d825aa172a3
accepted_proposal_spec_sha256: db658b77f7255fd7eb08ab65e10af19668b9406bc125c5ba741910a57056dc5c
integration_base: 4dd2ff8d896aa82cb431f1c851c8f0d7c81401fa
acceptance_scope: "Effective only on main after independent final-head review and passing CI. No deployment or external dispatch."
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: 4dd2ff8d896aa82cb431f1c851c8f0d7c81401fa
revision: proposal-3
scope:
  - current-human-work-item-self-read
  - human-assignee-transition-and-receipt
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V18
  - SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_HUMAN_INBOX_ADMISSION_V1
  - SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_12
external_authorities: []
supersedes: []
superseded_by: null
owners: [mayf3]
---

# 真人任务的本人读取、一次提交与原键查回

## 1. 目标

本人读取已分配给自己的真人任务，确认一条已发布的出边。签收即正式提交，丢失响应时凭原键查回。只记录谁选择了什么、流程走到了哪里。实际交付须由业务工作台独立验收。

## 2. 范围与非目标

只补新模型 `HUMAN_WORK_ITEM` 的专用本人入口。沿用 Visit、Activation、Transition 和命令回执。无抢单、代点、批量转换、自动接收、身份开通、额外调度、外部执行或新审批状态机。保留原创建者门、求助问答与治理职责，不改变其路由、受众或权限。

## 3. 权威和依赖

NEW / EXEC_PLAN / CONTROLLED。继承页首基线的 Product V18 §§5.5–6、Architecture v0.4.12 的受派人和访问激活约束、CTR-VAI-003、CTR-ARCH-020/021、POSTGRES_STORAGE_CONTRACT_V0_4 的命令主键、原执行控制（含 CTR-SWEC-005）和 CTR-HIA-004..005。生效须先独立审查、明确接受、合入主线。此处仅定义本仓可接受的输入。签发方及调用方各自负责配套契约，尚无受本稿授权的外部实现。未配对前拒绝接入，不向旧令牌增权。

## 4. 当前状态

STATE-HWI-001。基线可生成真人激活，但原普通执行和本人求助凭据均不能作为专用签收协议。见 OBS-HWI-001、CLM-HWI-001。

## 5. 观察

OBS-HWI-001。2026-12-30 静态核对页首 Git 对象。`src/http/handlers/transitions.rs` 使用普通执行鉴权，`src/auth/claims.rs` 与 `src/auth/jwks_verifier.rs` 为真人决定单设声明和校验，`src/store/postgres/workflow_instance_repository/transition_transaction.rs` 承担既有迁移。未由此推断任何线上个案。

## 6. 主张与前提

CLM-HWI-001（SUPPORTED）。任务分配、本人身份和本人对特定选择的确认是三件事。仅凭卡片可见、通用执行权或对另一个问题的答复不能证明本次签收。前提是有效的信任配置、当前主体投影和同一主库的事务事实。

## 7. 证据关系

EVD-HWI-001。OBS-HWI-001 SUPPORTS CLM-HWI-001。基线可复读，静态差异只支持接口缺口判断，不证明实现、签发或部署。

## 8. 决定

DEC-HWI-001。由仓主裁定。以已有激活为唯一办理入口，以同一次原生迁移为唯一签收写入。授权与审计按本人和精确选择绑定。失败保留原责任及可查事实。

## 9. 契约

### CTR-HWI-001　本人身份与授权

仅在专用路径 `/internal/v1/human-work-items` 下识别独立 `token_use=workflow_work_item_human`。必须由配置的可信签发方签名，严格核对签名策略、唯一受众、本服务时效、客户绑定、`principal_type=human`、本人主体、域、授权代次和精确 scope。读用 `workflow.work_item.read`，提交另需 `workflow.work_item.submit`。每次按当前有效授权与主体复核，撤权、换人、代次不明、失效或无法核验时拒绝。禁止由请求体、服务或代理身份、域主、旧决定令牌、展示字段或广域权限推导本人。此令牌不得通往普通执行、求助答复或治理入口。

### CTR-HWI-002　按激活读取

GET 集合按单域返回本人未关闭的真人激活，GET `/{activationId}` 返回单项。仅限未终止、未归档的当前 TASK，须同域、同实例、同 Visit 且激活归属、当前受派人、有效主体三者一致。读无写效应。沿用 CTR-HIA-005 的完整快照分页规则，专用项键为 `work-item:<activationId>`。只返回定位、状态版本、定义版本、节点说明、受准入的出边标识、效果、后果与必要的原件指针。与既有创建者门指向同一访问同一办理动作时只允许一个操作入口。求助问答保持原键和独立职责。禁止返回原始上下文、凭据及跨域存在性。缺证、材料失配、未解阻塞或无合法出边保留原任务，可见为待核且无可提交选项，不造题、不派工。

### CTR-HWI-003　一次确认的精确对象

对每个可签选项返回服务端计算的 `action_digest`。取固定顺序 JSON 数组 `["hwi/1",domainId,principalId,grantEpoch,instanceId,definitionVersionId,visitId,activationId,stateVersion,transitionId,effect,entityId,revision,sha256,submissionDigest]` 的 RFC 8785 规范 UTF-8 字节计算 SHA-256。UUID 和摘要用小写规范串，版本数和代次用无前导零十进制串。最后四项必须来自本次核验的冻结输入。原件三元组整体存在或在明确无原件要求时全部为 null，提交摘要为约定提交 JSON 的同法摘要或明确无提交时为 null。不得以目录、任意 URL 或可变别名替代。首版只接可从可信输入重建的固定选项，任何必需原件、版本、独立检查或提交值不可重建均待核。正文保留在其工作台。

**换版与签收必须有唯一先后。** 工作台是实体当前有效版本和摘要的唯一权威，Svc 冻结输入只确定要核对的对象。展示时查当前有效版。提交前由原台按同一实体、版本、摘要、激活、选择及原键有条件地锁定当前版，Svc 只接受可独立复核且覆盖整个提交事务的排他依据。换版、撤稿、作废与锁定在原台同一写点串行。先换版则旧选择不成立，先锁定则换版须等原键提交或明确回滚后释放。结果未知须按原键核账，不得按超时自行释放。若无此原生保障或只能事先读一次，拒绝签收并保留待核。无原件要求的节点不申请材料锁。本契约不授权本服务代写工作台。

POST `/{activationId}/submissions` 必须带 `Idempotency-Key`，闭合请求体仅含 `expectedStateVersion,transitionId,action_digest`。另须一次本人交互产生的可信签名确认，绑定该凭据的主体、客户、域、代次、原键、摘要、唯一确认号、签发及过期时间，寿命至多 60 秒。核对当前凭据与确认，事务内按受锁事实重算摘要，过期、旧稿、换参、重入、替换边、重放到异键一律拒绝。不可直接透传确认到下一次执行。

### CTR-HWI-004　单一写点

只允许受派人在既有写闸、定义边、提交 Schema、职责分离、退回预算、原件与效果安全、目标准入及执行资格全部满足时走原生 Transition。以原命令序列化机制和当前实例锁重验本节全部前提，撤权与换代须能和写入确定先后，无法确定即拒绝。若有阻塞求助须先按原权威解除，要求解案关联时验证同案原关联。普通审批无须求助或解案凭证。不得为签收另造求助、代解案、写业务结果或直接启动执行。保留原生退回达限时的强制升级。

唯一确认号按可信签发方隔离，在签收命令的持久唯一约束上消费。原命令事实与激活的成功对应也要以数据库唯一约束保护，禁止只靠进程互斥。

同一事务提交确认号唯一消费、原键结果、原 Visit 激活关闭、本人提交、迁移事件、审计和后继。迁移本身将状态版本从 v 增至 v+1。只允许原图的 ADVANCE、RETURN 或 TERMINATE。后继 TASK 依原规则原子创建一次激活，只有 Agent 才按既有规则唤醒。RETURN 创建新 Visit。终态不建激活。任一失败不得部分推进，遵守原有失败回执语义。签收不授予外效许可，执行方原有逻辑动作去重和核账继续有效。

退回计数沿用 CTR-SWEC-005，按实例和退回边从权威事件重建。达限前执行普通迁移。恰达 `maxReturnsPerEdge` 时，在同一事务对新目标 Visit 另开一件 `OWNER_PENDING`，沿用 `return_policy` 来源、独立求助命令和回执、求助事件与 `return_policy_reached` 发件箱记录。最终版本和事件序号均为 v+2。原签收键返回该最终位置与升级引用，重读不再提交或升级。求助解除前禁止推进。该边已耗尽时，即使解案也不得再次退回，按原策略返回 409 `return_policy_exhausted`，无迁移副作用。

**单次性证明。** 固定激活 a，令 x 为其未关闭指示量，y 为本人成功提交数，z 为其他合法关闭数。创建后 (x,y,z)=(1,0,0)。唯一关闭记录与事务锁规定仅 x=1 可执行一次 (−1,+1,0) 或 (−1,0,+1)。失败、并发败者和原键回读增量皆为零。归纳得 x+y+z=1 且各项非负，所以 y≤1。新 Visit 使用新激活。此证明不覆盖跨访问业务效果，也不保证有人作答。

### CTR-HWI-005　原键查回与回退

GET `/{activationId}/submissions/receipt` 带相同原键，复核当前本人读权、原域、原提交人和原激活关联，允许已关闭的本人回执。不得由旧受派关系推导当前权限。按 CTR-ARCH-021，全仓唯一占位身份仅为 `(authenticated_principal_id, idempotency_key)`。域和命令类型是授权与比对条件，不可另分命名空间。

新写以该唯一身份占位。完整规范请求包含命令名及版本、域、路径、原键、全部闭合字段、本人及授权代次、客户、定义版本、访问、原件坐标、选择、确认签发方与确认号、全部签名确认语义及所用的原台锁定身份（如有），按 JCS 计算 SHA-256。不得将换发的传输用访问令牌本身计入。已占位先复核访问权，禁止跨域或跨命令借键读取、重占或泄露原结果。同域有权但改变确认号、选择、版本或任一语义字段即冲突。相同请求已完成且本人仍有读权时只回放原结果，不再核销确认或要求当前激活仍开放。原键 GET 无须出示旧写凭据。PROCESSING 不得接管，丢响应或 outcome_unknown 只能按同一身份查回原请求。异键同激活并发至多一次成功。新写必须重新通过全部授权。只返回原键、激活、选择摘要、原命令结果、已提交时的事件、版本和后继定位或明确的无后继。未知或暂未查到均不证明从未执行，禁止换键重做或推定业务完成。

认证失败 401，无权 403，域外及非本人目标与不存在均 404，输入错误 400，已授权的旧版、冲突或过期快照 409，语义拒绝 422，无法验证或事务结果不明 503 待核。审计最少保留主体、代次、激活、摘要、原键、确认号、命令和结果，禁止记录令牌、原文或签名。记录随原命令留存，不因撤权、关闭、回退而删除。

## 10. 验收

|ID|Contracts|Method|Environment|Required evidence|Expected result|Failure condition|
|---|---|---|---|---|---|---|
|ACC-HWI-001|CTR-HWI-001,002|核对双域、旧令牌、撤权、漏页、创建者门重叠及未解案|实服务与隔离主库|本人和非本人响应、前后行集|精确一项或待核，无读副作用|泄露、少项、重卡、扩大权限|
|ACC-HWI-002|CTR-HWI-003,004|本人选择通过与退回，逐项替换原件、代次、摘要、签名、键和 Visit，竞争撤权，分别让换版、锁定先发生及模拟提交结果未知|实签发方、工作台、服务与隔离主库|工作台版次和锁定顺序、授权序列、事务和后继|仅当前有效选择成功，普通审批不另造案|旧批复用、绕过求助、自己验收或丢原单|
|ACC-HWI-003|CTR-HWI-004,005|双连接同键、异键、异域、异命令、换确认号及 PROCESSING 竞争，目标拒绝、提交前中断、提交后丢响应、回退再查|实服务与隔离主库|命令、激活、版本、事件、审计、后继计数及原回执|失败零部分推进，成功恰一次，本人查回一致|重复提交、越域回读、接管在途、关闭且漏建应有后继、未知当成功或触发外效|
|ACC-HWI-004|CTR-HWI-004,005|本人分别在退回达限前、恰达限、解案后再次退回，并在达限时丢响应查原键和注入升级失败|实服务与隔离主库|原键回执、目标访问、激活、命令、事件、求助与发件箱|普通迁移 v+1，达限 v+2 且仅一项升级，原键回读一致，超限 409，升级失败整笔回滚|强行前进、错误版本、部分提交或重复升级|

## 11. 替代方案与处置

借用 Agent 执行会丢失本人身份。把普通任务伪装成求助会新增虚假阻塞。另设领取队列会产生双重归属。三案均不采用。

## 12. 迁移、兼容与回退

仅允许增量约束和命令关联，无旧单改写、全量补票或旁路。先验证签发与调用方配对，再按另行批准范围开放。回退先停新签收和上游新分配，保留本人查回、已有任务、未决效果和已提交事实。旧服务不能识别新命令时先核账留存兼容读取，不得直接删表或清空未决项。

## 13. 开放问题

本仓无待决语义。未取得外部配对、独立验收和生产批准前禁止实际启用。
