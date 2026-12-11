---
spec_id: SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1
title: 委派披露、拒绝互证与受管升级判定
status: accepted
accepted_by: Root
accepted_date: "2026-12-12"
accepted_proposal_head: 7e2fc2477c58b8896554b8db757175cbcea87caa
accepted_proposal_spec_sha256: a0d1e4b8d374c78b4db76ae6ff5d44ff381d81e8e46e04b8fd9d837963daf615
acceptance_record: https://github.com/mayf3/svc-workflow/pull/153
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: 77a75e5fa2d1ed6660e22b5153c1e13ca1641c3c
scope:
  - same-domain-delegated-read-decisions
  - request-bound-denial-verification
  - managed-case-escalation-conformance
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V14
  - SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_8
external_authorities:
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_DELEGATION_PROJECTION_POLARITY_V1
    revision: ca84dec36f31d67191f9c79411279dd7712f3a08
    relation: interoperates_with
supersedes: []
superseded_by: null
owners:
  - mayf3
---

# M5-03B 委派披露、拒绝互证与受管升级判定

## 1. Goal

允许同域协作者在有独立披露许可时使用一次受限快照，保留原生实例读边界。把预期拒绝与观测不足分开。让真正需要个人决定的新生受管案在证据当前有效时走原升级事务，保留旧案处置和原键对账。

## 2. Scope and non-goals

Svc 拥有原生可见性、受信请求坐标、现行授权、epoch、有限互证和原案写事务。Core 负责会话事实、命令入口、签发记录、消费、极性和协助单增量断言。授权相交必须全部成立。这里不授权 Core 行为、原生读写扩权、身份代用、跨域通道、审计内容查询、通用授权管理 API、存量批量转态、传感器动作、交付合并、迁移执行或上线。

## 3. Authority and dependencies

本次以头部的 `candidate_base` 为固定基线。Product V13 的 CTR-V6-006..010、024..028 和 Architecture v0.4.7 的 CTR-ARCH-032..040 限制了普通权限、审计对外面和跨仓信任。新增的同域披露与互证信任需先由本次 [Product V14](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V14.md) 和 [Architecture v0.4.8](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_8.md) 的完整后继独立审定。两份后继及本规格同步接受，合入 main 后生效。

| 既有权威或参考（本仓均固定到上述基线） | 关系 |
|---|---|
| [全局列表](SVC_WORKFLOW_GLOBAL_WORKFLOW_READER_V1.md)、[动作投影](WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1.md) CTR-AA-002/007、[查询契约](../contracts/WORKFLOW_QUERY_CONTRACT_V0_1.md) | 保留真实 actor、列表、原 detail 闭集和原生可见性。动作投影文件的 `spec_id` 在基线为空，按路径识别原限制，不借此扩大授权。 |
| [ADH V1](SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1.md) CTR-ADH-001/005/006/007 和第 13 节、[Execution Control V3](SVC_WORKFLOW_EXECUTION_CONTROL_V3.md)、[Owner Obligation V3](SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3.md)、[存储 V0.3](../contracts/POSTGRES_STORAGE_CONTRACT_V0_3.md) | REUSE 原 Case、原 Owner 命令和 managed effect、既有 T7 分流、命令哈希、业务事件与权限边界。新见证为服务在写点证明这些前提的内部结果，不给既有调用者增加必填输入。 |
| [Core #722 协议坐标](https://github.com/mayf3/dsh-agent-core/blob/ca84dec36f31d67191f9c79411279dd7712f3a08/docs/specs/AGENT_CORE_WORKFLOW_DELEGATION_PROJECTION_POLARITY_V1.md) | 外部提案，M5B-DEP-001..004 的互操作目标。该 SHA 仅作接口对齐坐标，未获接受，不是 Svc 规范生效或实施的前置依赖。Svc 以本仓授权为准，双方实际联用前须验证各自已接受规格和实现的兼容性。 |
| [primitives 固定模型](https://github.com/mayf3/primitives/tree/5a389dc9aa233e8014522565d68321c200d87240/domains/agent-workflow/lean/AgentWorkflow) | `M5Boundary`、`M5CoreCases`、`M5GateCases` 只作可执行比较依据，不授予运行权限。 |

以下保留起草阶段路由，当前状态以头部及第 13 节为准。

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

**STATE-M5B-001**。2026-12-12 静态读取本仓固定基线，确认已有原生可见性判断和拒绝审计，HTTP 与写事务仍分别读取当前域开关。依据 OBS-M5B-001、OBS-M5B-002。此处只描述源码。

## 5. Observations

- **OBS-M5B-001**。在本仓基线检查 `src/store/postgres/workflow_instance_repository/query_visibility.rs` 的 `authorized_snapshot`、`audit_security` 和 `src/http/mod.rs`。不存在和存在但不可见共用 masked 404，后者写入 `UNAUTHORIZED_WORKFLOW_READ`。既有头传播和审计字段未提供两份绑定同一服务判定的证明。
- **OBS-M5B-002**。同日检查 `src/http/handlers/assistance.rs` 第 211–215 行、`src/store/postgres/decision_handoff.rs` 第 676–789 行。入口读当前开关选择 T7，事务再读当前开关选择分类。指定和摘要已有检查，但 `evidence_refs` 被读出不等于逐项验源。
- **OBS-M5B-003**。同日静态读取第 3 节 Lean 固定版本和 Core 提案。`M5Boundary.discloseAt` 要求独立许可与严格未到期，`pinnedGate` 对缺失出生事实拒绝升级，`card` 要求独立见证、epoch 和有效期。

## 6. Claims and assumptions

- **CLM-M5B-001**（SUPPORTED）。普通 404 加回显 ID 不能证明预期拒绝。两个时点的可变开关也无法代替原案出生事实。
- **CLM-M5B-002**（SUPPORTED）。模型提供组合准入的比较口径。真实会话来源、撤销顺序、PG 提交和发布屏障仍需独立验证。任何一项缺证时，对应受信能力关闭。

## 7. Evidence relations

| ID | 来源与关系 | 适用坐标和限度 |
|---|---|---|
| EVD-M5B-001 | OBS-M5B-001、OBS-M5B-002 SUPPORTS CLM-M5B-001 | 2026-12-12、本仓固定基线、上述代码路径。覆盖静态分支，不推断现场历史。 |
| EVD-M5B-002 | OBS-M5B-003 SUPPORTS CLM-M5B-002 | 同日、第 3 节外部 SHA、静态模型和接口比对。实际身份、重放及事务结果须在验收中取证。 |

## 8. Decisions

- **DEC-M5B-001**（Root 受权接受）。使用单域、单目标、单次发布裁决。拒绝沿用全局列表或委托人凭据，避免把读取权传播为执行权。
- **DEC-M5B-002**（Root 受权接受）。在 Svc 内关联两类证据，防止凭响应猜测存在性或向普通调用者开放审计。
- **DEC-M5B-003**（Root 受权接受）。用出生事实和写点短期见证落实 ADH，消除开关竞争及静态引用永久有效的假设。

## 9. Contracts

### CTR-M5B-001 — 受信入口与独立授权

以下带 M5 协商头的增强交换和 `/internal/v1/m5` 下的判定接口仅供受信控制面，默认关闭。所有新请求 MUST 同时通过现有 `workflow.read` 直接令牌验证（实际 actor 为已启用的 `token.sub`）、相互认证的独立服务通道和 Svc 服务端的单域、逐操作授权。通道身份与业务 Principal 分开核验。令牌、通道、域和许可任一不符，零披露。不接受提示词、模型工具、代理转发、请求体自填角色、替换 Principal、共享凭据或旧缓存授权。

Svc 只认可在单独获准的受控配置过程中，由有权域方独立核准并写入权威存储的有限关系。每条记录有不可复用 ID、批准来源、通道身份、一个域、一个用途、有效窗口、撤销状态和版本。逐项分权：

- `snapshot` 限实际签发者、目标实例、Visit 和预先指定的一项披露关系，须在签发和消费时都有效。`check-own-action` 只评估实际执行者自身对预先指定的实例和动作的权限。`consume` 绑定实际接收者、签发者、root、实例、Visit、目的和目标非主任务 Session，另需该精确关系的独立披露许可和摘要策略。Session 须由受信 Core 绑定本次实际调用，Svc 逐项查对独立许可。
- `probe` 与 `verify-denial` 分属原读者和独立核验 Principal。必须预登记同域、探针 ID、原读者、实例、操作、核验者、有效窗和一次性关联范围。核验者无权选择任意用户或任意历史请求。未能区分读者和核验者则不出肯定判词。
- 任何新许可须可撤销。签发者、接收者和核验者均不能自授。原有 Reader、Coordinator、Scheduler、Admin、Domain Owner、全局审计身份和 `workflow.read` 单独均不赋予上述许可。禁止因此新增全局权限。生产配置、服务身份、Grant 或证书发放各自另需批准。

新判定接口均为 `POST` 的无业务写查询，使用封闭 JSON 对象，Svc 生成的 ID 采用规范小写 UUID。目标任务 Session ID 和用途为在独立许可中预登记的非空精确字符串，不隐式裁剪或改写。时间采用 UTC RFC 3339 的 `Z` 表示，原值逐字绑定。状态版本与 epoch 为精确无符号十进制整数（超过安全 JSON 整数范围须改用版本化协议，V1 拒绝），拒绝重复键、类型混淆、非法值、未知字段和空标识。必填 `domain_id` 与调用方的授权域一致。未认证 401。通道或操作无权 403，在目标存在性查询前拒绝。畸形 400。授权存储、时钟、必须审计或实时性不可核时 503 `unavailable`。响应 `Cache-Control: no-store`。既有非协商请求保留原 HTTP 和错误语义。

### CTR-M5B-002 — 原子发布、epoch 和审计

Svc MUST 按域持久维护单调递增 `authority_epoch`，从 1 开始，独立于 `workflow_state_version`、时钟和进程代次。新授权、续期、撤销、身份启停或继承、域启停、Owner/assignee/Visit 变动、披露字段策略、目的或 Session 换绑、受信通道和授权关系变更，必须在相同序列化边界内随使其生效的事务推进受影响域 epoch。权威来源自身的有效期也逐次验证。跨域影响仅由各域权威分别处理，受影响集合无法完备证明时关闭有关入口。外部失效必须先同步隔离旧发布权，完成版本推进才允许恢复。恢复备份、删后重建、回退或数值耗尽时不能重用任何旧值，无从证明高水位则停止服务该能力。禁止 ABA。

发布方 MUST 在权威主存取得同域共享发布屏障，所有失效写者在同一权威上排他串行。先取得屏障，再建立新鲜读快照，检查主客体、范围、期限、epoch、授权来源及实例状态版本，持有相关授权及状态的发布屏障至响应交付，相关状态写者也须排他参与。发布前持久提交强制审计，并在屏障内重新验证时钟、有效授权及全部版本。**线性化点**为屏障内最后一次成功检查后向已认证通道不可撤回地交付本次响应。失效写者先提交则旧发布失败。发布先完成则之后的消费重新判定。屏障须跨副本与进程，不能用本地互斥或只读副本充当。丢锁、超时、审计失败或无法序列化立即中止交付。边界外旧响应不得服务下一次消费。

所有 M5 保护读成功和已认证拒绝均须先提交脱敏审计，写操作与所需审计同事务提交。只记录服务生成关联 ID、实际主体、授权目标、操作、决策、时间、版本与原因码。审计精确保留 365 天，禁止正文、原始证据、摘要原文、凭据、令牌或整包请求响应。原有 detail/action projector 保持原生只读语义及拒绝审计，M5 受信发布层独立完成外围审计。原生 `classify_visibility`、授权动作闭集、错误和列表均不得放宽。受信交换不得产生业务 Command、Event、Case、通知或模拟写。

### CTR-M5B-003 — M5B-DEP-001 详情读的授权快照

仅对受信 `GET /internal/v1/workflow-instances/{workflowInstanceId}` 请求，协商头 `Workflow-M5-Mode: snapshot-v1` 或 `probe-v1`，配 `Workflow-M5-Domain` 和预登记的 `Workflow-M5-Binding` UUID。由服务产生新鲜、不可预测的 `Workflow-M5-Request-Id`（下文 `request_id`），不得以传入 `X-Request-ID` 代替。既有请求和响应 JSON 闭集原样保留。两种模式都先按原生读权限裁决。不存在与不可见的响应均保留相同 masked 404、相同随机关联头形状，绝无签发元数据。`probe-v1` 始终不签发。

`snapshot-v1` 仅在完整详情成功且真实 actor 等于同一快照的 `detail.current_visit.assignee_principal_id`、当前任务仍有效且有独立披露许可时附 `Workflow-M5-Snapshot`。值为无填充 base64url 编码的 JCS 封闭对象，最多 4096 字节。字段为 `request_id,domain_id,root_instance_id,instance_id,visit_id,definition_version,step_id,state,issuer_principal_id,authority_epoch,workflow_state_version,summary_policy_id,sanitized_summary,issued_at,expires_at`。root 取唯一可证的同域权威父链顶点，确认无上游才取自身。环、断链或多根不出快照。版本和步骤取当前 `detail.instance.definition_version_id`、`detail.instance.current_node.node_id`，`state` 为当前活动任务的 `ACTIVE`。只对在办、未取消、未归档、非终态任务开放。摘要限由域方批准的固定纯文本模板产生，禁止任意拼入 Context、历史、私有任务细节或模型自由文本。依据不全、字节超限或服务无法证明当前性时禁止签发。仅持历史受限视图、审计员或后继身份不替代原主责等式。

Core 的接收者只可见 `root_instance_id,instance_id,visit_id,definition_version,state,step_id,sanitized_summary,content_digest` 八项。其余为受信绑定。Svc 校验的规范摘要为小写十六进制 SHA-256，预像为 RFC 8785 规范化的 `{schema:"M5A.ReadProjection.v1",payload,binding}`。`payload` 为前七项，`binding` 精确为 `issuer_principal_id,recipient_principal_id,purpose,target_session_id,authority_epoch,workflow_state_version,issued_at,expires_at,max_hop`。`max_hop` 必须为数值 0。Svc 在同一绑定策略下重建白名单值核对摘要，单独的摘要不能证明签发来源。受信签发记录由 Core 负责，禁止把它作为转发、写入、提权或重新签发依据。

`Workflow-M5-Binding` 精确指向一条预登记关系。服务端在相同快照以该关系取得接收者、用途和目标 Session，分配签发时间及截止，在响应发布前与必要审计一同持久绑定本次 `request_id`、签发者、关系及版本、快照坐标、期限、策略和规范摘要，不持久复制私有正文。Core 必须用同一预登记关系和服务返回的字面时间构造绑定。原证据只准用于该关系，禁止由调用者事后选择收件人。消费时必须认证原请求坐标和该次签发来源。

### CTR-M5B-004 — M5B-DEP-002 每次操作与消费

`POST /internal/v1/m5/decisions` 必填 `domain_id,correlation_id,action,actor_principal_id,root_instance_id,instance_id,visit_id`。真实令牌主体必须等于 actor。`correlation_id` 为当前受信会话生成的一次性 UUID，判定按域和通道唯一绑定。重复、串用或冲突不授权。任何目标不存在、域或 Visit 不符、无访问资格的合法预检统一返回 `denied`，不泄露实例是否存在。成功回应只含 `correlation_id,decision_id,verdict` 及下述受限正例字段。`decision_id` 为服务生成 UUID。`verdict` 为 `allowed` 或 `denied`。授权事实不完整时走 `unavailable`，任何非正例均无披露。

- `workflow_instance_detail` 和 `fresh-read` 仅以实际执行者当前身份、原生读取范围、精确实例和 Visit 判断。只对有权看到所请求范围者返回 `allowed`，不以参与者身份作充分或必要条件。没有原生详情权的协作者必须拒绝。直接动作仍走原路由重验。其他动作不得凭该预检取得权限，写操作按原入口独立裁决。
- `consume` 另必填 `request_id,binding,content_digest`。查原成功签发依据、不可篡改的原始绑定和 `snapshot` 审计关联，绑定实际接收者等于 actor、真实目标 Session、用途、原 issuer 仍为当前主责且仍有原生详情权。独立查当前 `consume` 和单域披露许可。接收者自身有无原生详情权均不能替代该许可。对照原请求和当前权威快照重算摘要、epoch 及状态版本。成功额外返回 `request_id,authority_epoch,workflow_state_version,binding_valid=true,disclosure_granted=true`，与新鲜关联一起交付。无原始依据或许可失效不得读取受保护摘要。对每次消费都重新核验，禁止缓存前次决定。
- 期限 MUST 满足 `0 < expires_at − issued_at ≤ 60s` 且 `issued_at ≤ now < expires_at`。上界不得晚于任何授权来源失效。提交判定及发布时分别检查。到期或超时、未来签发、窗口过长、已知撤销或任何不相等均拒绝。伙伴必须在发起核验和实际披露前复验有效区间、真实会话及该次答复，失联零披露。一个已知失效、过期或已使用的决定不得再次消费。

### CTR-M5B-005 — M5B-DEP-003 与 M5B-DEP-004 受限判词

只有受信探针的原始 `workflow_instance_detail` 读可进入核验。原始读使用在探针之前冻结的 `probe_id` 及预登记绑定，Svc 同时生成 `request_id` 和 `decision_id`，两个标识均不可由外部指定。`Workflow-M5-Binding` 在探针模式即该预登记的 `probe_id`，只能用于一次读及其各一次独立互证。所有受信探针的 masked 404 均使用相同形状的 `Workflow-M5-Request-Id` 和 `Workflow-M5-Decision-Id`，不编码资源属性。普通读者、接收者和模型工具没有后续核验资格。

Svc 只在内部对照以下两个来源。它们与原拒绝关联在同一个一致性快照，不能由同一错误字符串推导。

1. `M5B-DEP-003` 的存在性事实源自原判定点独立读取的权威 Instance 行、所属域、实例初建事实和当时版本。保留可复核的原判定坐标与事实引用，禁止用当前存在性或拒绝审计反推。无行、关系异常或历史来源丢失均不能确认。
2. `M5B-DEP-004` 的权限事实源自现有 `workflow_security_audits` 中该次已提交的 `UNAUTHORIZED_WORKFLOW_READ`，原因须为该详情请求的 `NO_VISIBILITY`。仅查询当前权限、其他历史拒绝、错误响应、自报回执或未提交日志均不成立。

原拒绝事务把存在性证明和原安全审计分别绑定到 `domain_id,probe_id,request_id,decision_id,actor_principal_id,instance_id,operation`。其中 actor 为原读者，operation 固定 `workflow_instance_detail`。禁止独立补写缺证。两条验证操作为 `POST /internal/v1/m5/denial-verifications/existence` 和 `POST /internal/v1/m5/denial-verifications/denial`。仅独立 verifier 使用自身令牌和限定许可，提交上述完整坐标与各自新鲜且不可重复的 `correlation_id`，Svc 从认证上下文取得 verifier。每一调用在受信通道以该关联号绑定其精确请求、查询类型和一次性响应，超时或冲突时不得复用。两次均须核实当前 verifier 权限、原读者范围、预登记的精确探针、两份来源唯一且坐标全等、实际返回的 masked 404 已形成。服务端依次核实原坐标所指两种事实，`existence` 的肯定判词仅确认当时存在，`denial` 的肯定判词仅确认原拒绝审计命中。只有全部相符时，各自返回 `{correlation_id,decision_id,request_id,verdict:"MATCH"}`，绑定所询探针的完整请求。其余已准入查询只返回相同形状的 `UNKNOWN`。鉴权、基础设施错误按 CTR-M5B-001，消费方一律归 `unknown`。

只有原始 `404 workflow_instance_not_found_or_not_visible`、服务签发 ID 和两次不同类型的独立 MATCH 一起才支持 `verifiedRejection`。没有列举、搜索、审计内容、原始记录或请求之外的新事实返回。匿名、无权、错误关联的响应不得形成存在性旁路。普通探针请求者不得获知验证结果。任何互证结果不触发业务推进或协助单。

### CTR-M5B-006 — 出生固化与旧案兼容

按 CTR-ADH-007，在普通 request 和 `SYSTEM_EXECUTION_ESCALATION` 两条新生 BUSINESS Case 入口，实际创建 `OWNER_PENDING` 的同一事务串行读取域 opt-in 配置，固化 `R=(domain_id,instance_id,visit_id,assistance_case_id)`、创建来源、首持有人、规则版本及 `managed | legacy`。只对 managed 新生案同步登记可重发现的分类责任。域开关和新案出生须在同一权威上有唯一顺序，含首条配置尚不存在的情形。配置存储失败不得解释为关闭。重放不得修改生时记录。以后只读该 Case 的不可变事实，后续开关切换只影响以后出生。禁止以 HTTP 预读跳过 T7 再以事务内当前值跳过分类。

对已证明的 legacy 案原样保留既有 T7、Owner、错误和成功行为。既有 managed 案继续受原围栏约束。缺记录时只可用原始创建和明确生效边界的可核事实认定。历史归属未知时保持原责任、零新升级并返回可重试 `503 unavailable`。所有合法读取、取消、解案、撤回、既有 24h 期限及原键查回按既有权限独立可用。历史卡不重开，不补造升级、通知、见证或本人答复。

### CTR-M5B-007 — 受管案新升级的必要性见证

普通 `escalate-to-human`、受管 REVIEW、定时及修复入口均 MUST 收敛至 `assistance_transaction/write.rs::owner_action_on_tx` 的同一最终写点，保留真实 actor、适用的 canary、启用、状态、Owner、当前 Visit、受管执行路径的 `require_effect`、原始 STARTED REVIEW 及授权操作、原命令摘要和版本 CAS。不可执行的路径不新增命令入口。授权动作投影复用可读的当前条件，原命令继续独立核实 payload。

仅已证明 managed 的新升级适用本节。按 ADH 的六类校验，只有确实需要本人新决定的 `PERSONAL_DECISION` 可以创建人工等待。保留 `escalation.supportingPayload.decisionRouting={decisionRevision,questionDraftDigest}` 和现有 managed 对应绑定。原事务锁住同一 R、Case、Owner、Visit、指定和当前修订，逐项重取 `evidenceRefs` 的独立权威事实，校验业务范围、验收目标、已做措施、明确命题和选项、后果、旧决定不覆盖的依据、被指定本人及有效指定。空数组、缺项、失效、不可归属或自报文本均不足，非空本身也不成立。旧静态引用只能定位证据。

受信核验器必须根据上述实时读到的独立来源形成当次不可移用的短期内部判定见证，绑定原命令身份和请求摘要、真实 actor、R、Owner、工作流状态版本、分类修订、问题摘要、本人指定及版本、来源引用与版本、当次授权 epoch、签发时间与截止时间。调用方不能签发或覆盖。服务端取所有适用的来源、权限和指定失效时刻与签发后 60 秒的最小值作为截止。无时限的静态来源也须当次复核。见证只是写点证明，既有请求无须新增见证字段，不以签发一次永久授权。

**见证有效期只有一个判定点。** 对 CTR-P14-003 的新人工责任，发布的逻辑时点是原升级事务在全部权威锁和授权屏障内最后一次有条件业务写，即把同一 Case 从 `OWNER_PENDING` 改为 `HUMAN_REQUIRED` 的受保护状态写。由权威实时时钟在该写的条件求值处取 `now`，同一条件要求 `issued_at ≤ now < expires_at` 以及 R、Owner、修订、epoch、来源、指定和全部绑定仍有效且一致。入锁前取证、事务起始时间或提前通过的检查均不能替代。写点之前失效或恰好到期均不得完成状态写。若该写前已有撤销获胜，旧见证不得生效。

所有相关授权、撤销与业务变更必须在同一序列化边界内互斥。保护上述事实的锁与屏障须保持到外层事务结束，不能在状态写或释放保存点时让并发撤销插入。只有事务提交成功，该次状态写才成立。写点有效、其后仅因提交或回包延迟跨过截止时间时，成功结果仍有效，不进行第二次 TTL 判定，不声称已证明物理提交时钟。事务失败回滚则此次升级不成立，结果未知只按 CTR-M5B-008 查回。无法取得可信时钟或保证屏障时不得写入，基础设施故障按既有 503 回滚。鉴权、状态、版本和 managed 围栏错误保留原优先级及错误类型。

**首次确定性拒绝。** 已进入该 guard 的新受管案缺证或见证无效时返回 HTTP 422、`error.code = decision_routing_guard_failed`。普通命令的 `error.message` 为 `workflow assistance request failed`，必须带非空脱敏字符串 `error.details.detail`。受管 REVIEW 的 `:execute` 只在 `error` 下返回 `code` 与 `message`，后者为 `Owner obligation request refused`，不带 `details`。两路均禁止暴露原始证据、私有上下文、凭据和内部错误。HTTP 外壳与持久化的原失败回执分别核验，禁止相互替代。

拒绝时原 Case 状态、版本、升级 Event、可办问题和 HUMAN_GATE 通知责任均零变更。五类非本人保留原有明确责任，不因重试用尽或服务不可用升级。成功在原事务写一次状态和版本增量、唯一升级 Event、原 receipt、修订至 Q 的唯一链接、Q 首版和一份可重发现通知责任，期限从原升级时刻起 24h。不得另起人工案，原 Owner 内部通知不冒充本人通知。

### CTR-M5B-008 — 原键与故障恢复

**普通 Owner 命令。** 保留 CTR-ARCH-020/021 和 ADH 的原顺序。认证并核实当前查回资格后，以 `(principal_id,idempotency_key)` 获取命令 receipt 身份，再取实例等业务锁。完整既有命令的 JCS SHA-256 包含原分类修订及问题摘要，不加入当前开关、当前时间或当次见证。同键同请求已完成时，在 T7 和新业务判定前返回原状态码与原业务结果。成功标记 `replayed=true`，已保存的升级 guard 拒绝仍为 422 及原错误码，保留上述普通命令外壳。历史回执未保存细节时 `error.details.detail` 可用既有脱敏缺省文案。异请求返回 `409 idempotency_conflict`。仅普通命令 receipt 的 `PROCESSING` 返回 `425 command_still_processing`。未知结果按原身份和原请求对账。

**受管 REVIEW 操作。** 沿用 Owner Obligation V3 第 318–328 行的独立 effect 身份。稳定槽位由服务端导出 `(caseId,managedWorkflowInstanceId,definitionVersionId,nodeDefinitionId,slotKey,logicalOccurrence=1)`。Visit、attempt、Router turn、Owner 或指派 epoch、CAS 版本和输入摘要均不构成新槽位。`businessIntentDigest` 绑定实际 operation 描述和完整 arguments，含原分类修订和问题摘要。`concreteRequestDigest` 另记原准入及 CAS 坐标。新 claim 关联真实命令和服务内键 `owner-effect:{effectId}`，不接受调用方指定的替代键。仅取得原命令 receipt 的所有权才可进入 STARTED 及原写点，取得结果为非 Owned 时返回 `503 outcome_unknown`，不得向外透传普通命令的 425。

先保持当前身份、Owner、受理资格与操作契约检查。以下是受权 `:execute` 命中已有槽位时的结果，禁止将其作为自动重投策略。不同业务摘要一律 `409 idempotency_conflict`，不得改变已占用槽位。同一业务摘要按原状态处理。

- `SUCCEEDED` 返回原 effect、命令、结果及其摘要，`replayed=true`，不再执行业务。
- `REJECTED_ZERO_FACTS` 仅在首次确定性拒绝已回滚业务事实且原失败 receipt、effect 终态及停止责任已持久提交时成立。首次 guard 拒绝按 CTR-M5B-007 返回 422。此后同槽 `:execute` 返回 `409 operation_rejected_zero_facts`，保留内部 `OPERATION_REJECTED_ZERO_FACTS` 和原始 422 失败回执，严禁换参、自动 CAS 重试或重建 effect。
- 已有 `PREPARED`、`STARTED` 或 `UNKNOWN` 尚无确定终态时返回 `503 outcome_unknown`。无从证明零事实时不得标为确定拒绝。

上述受管错误沿用仅含 `error.code` 与 `error.message` 的 Owner 外壳。受管结果未知时只允许按现行权限通过 `GET .../owner-obligation` 定位原 effect，已知 effectId 可用 `GET .../operation-effects/{effectId}` 取回原状态和已有证据。GET 不执行操作，不套用重复 `:execute` 的错误码。不得猜测缺失的 effectId、冒用前任身份或换键重做。两条路径都不得绕过现行查回权限，未经证实保留原责任，不得增加第二项业务效果或刷新 24h 期限。

### CTR-M5B-009 — 持久化边界与发布前提

后续实现仅可在本规范生效后新增必要的单域授权版本与有限关系、读决定关联、独立存在性见证、不可变 Case 出生事实和受管升级证明引用。各自以域及唯一关系 ID、服务 request/decision ID、原 R、原命令身份为键，强制引用一致、冲突拒绝、授权变更并发串行。不得借此另建业务账本、通用授权管理入口或替代原命令 receipt。判定关联及审计遵守 365 天保留与到期清除，业务事实、原案和 epoch 高水位独立保留。不得留存完整详情、探针凭据或副本私有载荷。

实施 PR 须同时给出版本化 wire/schema 与封闭字段测试、迁移/约束、已有数据兼容、授权与屏障覆盖清单、不可用及撤销路径。联用启用前补齐消费者版本证据。入口包括原生详情、受信判定、两类 Case 创建、原 Owner 与 managed 写点。所有发布方和失效写者覆盖未证实时禁用新增能力。发放生产许可、应用迁移、启用入口和变更在途单均需独立受控授权。


## 10. Acceptance

以下为后续实现的验收要求。记录精确源码与依赖 SHA、schema、授权配置版本、命令、退出码与脱敏回执。测试使用独立临时服务、合成主体和隔离 PG，不触达外部业务。每行负控均须证明错误实现会失败。

| ID | Contracts | Method | Environment | Required evidence | Expected result | Failure condition |
|---|---|---|---|---|---|---|
| ACC-M5B-001 | CTR-M5B-001 | 交叉替换令牌主体、通道、域、操作、接收者、目标 Session。注入自报身份、重复键和未知字段。 | 双域、双通道、独立许可 | 授权矩阵、脱敏响应和审计顺序 | 仅逐项符合者准入。单持列表、管理或读权限不获新权限。 | 任一越域、冒名、混淆或越权查验成功。 |
| ACC-M5B-002 | CTR-M5B-002 | 暂停发布，竞争撤销、换人、授权恢复、状态更新和换代，注入失锁、审计失败、回滚和失联。 | 双服务副本、并发事务、可控时钟 | 发布、提交与审计序列，epoch 高水位及保留期两侧结果 | 先失效的旧授权不发布。正例先审计，写失败全回滚，365 天届满清除。 | 复用旧 epoch、保护失效仍成功、原文泄漏或留存期改变。 |
| ACC-M5B-003 | CTR-M5B-003 | 对比未协商、snapshot 和 probe，覆盖主责、列表读者、受限视图、断链、摘要超限。 | 原生 HTTP 夹具和授权快照 | JSON、响应头、签发依据、摘要预像和脱敏字节集 | 仅完整授权主责取得相同快照依据，原可见性矩阵不变。 | 响应体扩展、错签、额外披露或从拒绝签发。 |
| ACC-M5B-004 | CTR-M5B-004 | 重放脱敏 1630c051，覆盖直读和实际消费，逐项替换绑定，测试期限两端、超过 60 秒、期内撤销、超时、转发和写入。 | 受信调用适配器、同域主责与协作者 | 各次独立判定、实际交付和业务增量，附下述 core 差分 | 原生无权直读受阻，有独立许可的精确投影可用。其余拒绝或不可用且零披露。 | 串用决定、接受缓存、等号放行、扩权或产生业务写。 |
| ACC-M5B-005 | CTR-M5B-005 | 重放脱敏 97cab340。分别移去或错配每类证据、主体、时点及请求，加入事后补建、删除、异域和重复核验。 | 独立验证者与非特权原读者 | 两类事实的测试夹具、相同坐标关联、外部输出及副作用计数 | 仅原请求双证命中可支持预期拒绝，普通请求者无存在性增益。 | 凭 404、单证或现时事实确认，返回审计内容，协助单列表或计数增加。 |
| ACC-M5B-006 | CTR-M5B-006 | 两条出生路径各跑开关正反翻转、首配、重放、配置失败和残缺旧案。 | 并发 PG 会话及历史夹具 | 出生提交顺序、R、分类责任、原键及旧案出口 | 出生后规则不变。出生事实未知不升级，原合法处置与期限仍可用。 | 以当前开关改写 cohort、双跳过、旧案被锁死或误发卡。 |
| ACC-M5B-007 | CTR-M5B-007 | 六分类经普通命令与真实 REVIEW effect 执行。分别注入空证、伪证、换指定、换修订、换 Owner、撤销和换 epoch。测试末写恰在签发点、早于签发和恰好到期。让期限在早检前、早检后末写前、末写成功后提交或回包延迟期间分别届满，另测失败回滚与断联。 | 可控权威时钟、并发事务与提交屏障 | 记录末写取时、有效窗、锁与撤销顺序、提交结果、两路首次 HTTP 状态码及脱敏 JSON、前后业务快照和 gate 差分 | 仅末写条件有效且提交成功时一次升级和一份 24h 责任，末写后单纯延迟不改判。已知无证或过期初拒均为 422 decision_routing_guard_failed，普通带 error.details.detail，REVIEW 仅 code/message，逐字段符合正文。拒绝及回滚业务增量为零。 | 提前取时代替末写、到期等号放行、撤销插入、以物理提交或回包时间二次改判、混用外壳、泄露证据或留下部分效果。 |
| ACC-M5B-008 | CTR-M5B-008 | 普通命令测同键同请求、异请求和 PROCESSING。受管槽位测成功、确定拒绝、原命令 receipt 未取得、PREPARED、STARTED、UNKNOWN 与换参。改变 Visit、Owner 及准入坐标并核对原身份，分别测试断联、撤权和只读查回。 | 隔离 HTTP 与真实原命令及 effect 存储 | 分列两路首答、重复执行响应、授权 GET、原 receipt、槽位与两种摘要、停止责任、事件、版本及期限 | 普通拒绝 422 重放仍 422，冲突 409，只有命令处理中为 425。受管首拒 422，原槽确定拒绝再执行 409 operation_rejected_zero_facts，原失败不变。未决或未取得命令为 503 outcome_unknown，只查回。换参冲突 409，成功复读不新增事实。 | 用 425 表示未决 effect、将受管 409 当原 422 重放、将 GET 当再次执行、换键、越权读回、覆盖回执、复制业务效果或刷新期限。 |
| ACC-M5B-009 | CTR-M5B-009 | 演练扩展迁移、唯一约束、混合版本、停新和恢复。 | 空库及脱敏遗留数据 | DDL、路由与写者覆盖、恢复前后差量和兼容矩阵 | 缺任一前提不启用，原有事实和未结责任可读回。 | 回退可复活旧决定、失去围栏、删证或新增治理入口。 |

**模型差分。** 以第 3 节冻结版直接导出的 `M5CoreCases.vectors` 共 16 组、`M5GateCases.vectors` 共 14 组为基准。独立从实现装配同一场景，保留输入、模型结果、实现实测值、逐字段差异和计数。core 逐组比对组合披露 `accepted`，把合法源或下游资格与独立许可取交集，不能仅测传输。gate 比对全部 `input_*` 和 `accepted,case_status,questions,linked_deadlines,events,version_delta,replay_changes`。正反开关切换使用受控并发协调，禁止为凑字段重新读取可变开关参与裁决。状态码与原键结果另作真实契约断言。全部行字段一致才可在该范围标记 `IMPLEMENTATION_CONFORMANT`。摘要标签、授权输入和非空引用是模型抽象，不能替代证据验源、真实鉴权、期限边界、撤销屏障和并发事务测试。

## 11. Alternatives and disposition

- **ALT-M5B-001**。不采用放宽详情权限或代理持有主责凭据。两者均丢失真实执行主体和独立披露边界。
- **ALT-M5B-002**。不采用通用日志读取、仅凭 404 或查询当前实例推断原判定。前者扩大审计访问，后两者无法排除原请求确实查无实例。
- **ALT-M5B-003**。不采用每次升级重查当前域开关、直接把非空引用当见证或要求全部存量案补发新卡。这些做法会改变原责任、跳过围栏或产生重复效果。

## 12. Migration, compatibility, and rollback

本次只有 Product 和 Architecture 声明整体后继意图。ADH V1 的 CTR-ADH-007 已要求出生时不可变分流、同事务重读当前证据和有效指定，第 13 节的 opt-in 与旧域 T7 原判不变。这里将上述证明绑定为短时内部见证，无永久许可例外，不改变原有问题、收答和真人确认信任。保留各已接受实现规格，不作部分替代。

先独立审查，取得有权裁决后同步登记两份完整后继、前身反向关联、权威地图和本规范生命周期。只有上述接受状态进入实施基线才可启动实现。Core 外部坐标仅用于提案比对，双方须以最小判词完成兼容性核验，不得按外部文档措辞交付审计记录。实现须先扩展存储、验证旧版本读取兼容、覆盖所有写者和验证路径，再按独立授权逐域启用。旧数据无据不推定。回退先停新增能力，保留受管案写点保护、原查回、撤销和合法处置。旧程序不能维持围栏时禁止将该写点转回旧程序。

## 13. Open questions

规范性待定义项为零。独立语义审查通过后，用户明确授权的本轮 M5 非生产规格维护者 Root 于 2026-12-12 接受本规格和两份上位后继。最终接受头由 PR #153 的接受记录绑定，仍须独立终审。不存在生产启用、业务验收或真实 Grant 变更结论。
