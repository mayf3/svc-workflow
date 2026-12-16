---
spec_id: SVC_WORKFLOW_OWNER_FOLLOWUP_V1
title: 原求助单的责任复核与受信证据导入
status: accepted
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: c1f41cab4cdf6ddaf69a4e19cffa4cdc602a03d8
revision: proposal-1
scope:
  - current-owner-assistance-detail
  - scoped-escalation-source-import
  - pending-owner-followup
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3
  - SVC_WORKFLOW_GOVERNANCE_CHILD_RETURN_V2
  - SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1
  - SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_11
external_authorities:
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_EXECUTION_CONTROL_V5
    revision: 7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87
    relation: interoperates_with
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_HUMAN_GATE_PROTOCOL_V1
    revision: 7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87
    relation: interoperates_with
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2
    revision: 7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87
    relation: interoperates_with
supersedes: []
superseded_by: null
owners:
  - mayf3
---

# 原求助单的责任复核与受信证据导入

## 1. 目标

原求助单仍然开放时，有权处理的当前 Domain Owner 能找到原请求、判断适用规则并继续处置。首次对话结束、Owner 变化、回包丢失或执行记录消失后，责任和截止仍然可见。确需本人决定时，已有独立核验方能把原始核验结果交给 Svc，沿原升级事务办理。

## 2. 范围与非目标

仅覆盖 Svc 授权详情、既有 M5 来源的一条离线导入路径、普通原案的复核与截止处置。保留原执行、首次唤醒、受管 INTAKE/REVIEW、STOP、治理子单回流、真人决定和所有已有权限。禁止新身份、授权根、跨域披露、历史补出生、模型代签、旁路解案、自开发、自升级、生产迁移和发布。本仓不替 Core、身份服务、个人工作台或外部平台作决定。

## 3. 权威与依赖

本仓权威均固定于头部 `candidate_base`，Product V17、Architecture v0.4.11 及其保留的 CTR-P14-003、CTR-A48-004 优先。执行控制 V3、Owner 责任 V3、治理子单 V2、决定交接 V1（ADH）及授权 V1（M5B）继续支配原事务、旧案规则、可见性、凭据和时限。`NEW` 只增加独立的责任复核和来源导入决定，不取代上述任何条款。配套 Core 新提案 `AGENT_CORE_WORKFLOW_OWNER_FOLLOWUP_V1` 是待验证的对端依赖，本仓不签发其权限。双方各自接受、合入主干并固定兼容实现后方可按第 12 节启用。本规格已由仓库所有者 `mayf3` 于 2026-12-16 接受；双方合入主干并完成 Stage 2 兼容实现与隔离验收后方可按第 12 节启用。

## 4. 当前状态

`STATE-OF-001`。2026-12-14 在上述 Git 基线只读查验，首发记录、核验结果消费及 Owner 详情彼此分离。依据为 OBS-OF-001..003。观测仅适用于这棵源树。

## 5. 观察

下列路径均相对 `mayf3/svc-workflow@candidate_base`，同日用 `git show` 与 `git grep` 检查。

- `OBS-OF-001`。`src/store/postgres/outbox.rs` 以 `owner-assistance:<caseId>` 去重首次 BUSINESS 唤醒。`src/forum_sync.rs` 对带 phase 的原 outbox 先执行治理子单检查。把新轮次写进原通道会混用语义。
- `OBS-OF-002`。`src/store/postgres/workflow_instance_repository/assistance_transaction/query.rs` 只给当前 Owner 补充 `ownerObligation`，无原命令 ID。`src/store/postgres/decision_handoff/{custody,escalation}.rs` 分别按原命令 ID 与出生事实校验。
- `OBS-OF-003`。在 `src migrations tests` 查找对 `workflow_m5_escalation_{authorities,facts,sources}` 的直接 INSERT，匹配在 `tests/m5_assistance/source.rs`。`migrations/0039_m5_assistance.sql` 定义三表及失效规则，`escalation.rs` 消费四种证据。

## 6. 主张和前提

`CLM-OF-001`（SUPPORTED）。只看首次运输结果，不能判断原案已处理。`CLM-OF-002`（OPEN_ASSUMPTION）。实际环境可能另有独立的合法证据写入方。若不能确定其来源、独占权限与可达性，依赖它的导入及真人升级验收保持未通过。

## 7. 证据关系

`EVD-OF-001`。OBS-OF-001、002 SUPPORTS CLM-OF-001，仅能区分协议中的事实。`EVD-OF-002`。OBS-OF-003 SUPPORTS STATE-OF-001 的仓内写入缺口，不能确认或排除 CLM-OF-002。以上均不能推出生产运行结果。

## 8. 决定

`DEC-OF-001`。本仓维护方在独立审查后裁决本提案。选择在现有主库和 Owner worker 内复核原责任，复用独立核验方的原件与既有 M5 消费检查。拒绝 ALT-OF-001..003，避免重执、越权与无期限等待。无需另定产品分支。

## 9. 契约

### CTR-OF-001 — 同一快照上的真实坐标

令 `R=(domainId,workflowInstanceId,nodeVisitId,assistanceCaseId)`。仅在 `GET /internal/v1/assistance-cases/{assistanceCaseId}` 既有鉴权通过且读者为当前启用域的启用 Owner 时，随原详情新增顶层 `requestCommandId`（原 Case 的 `request_command_id`，规范小写 UUID）与 `decisionCohort`。在同一只读快照以 R、该命令和 `rule_version=1` 严格匹配 `workflow_m5_case_births`。真、假、缺失或不匹配三类结果依次为 `MANAGED`、`LEGACY`、`UNKNOWN`，存储错误按原错误处理。列表、非 Owner 提请者、全局协调者专用投影、外部通知和唤醒均不含这两个字段。禁止从时间线、当前开关、同 Visit 的另一案或 `ownerObligation` 推断。

### CTR-OF-002 — 合法处置与原键恢复

- `MANAGED` 沿 ADH 六分类，按原请求、最新修订、真实受理人和原命令核 `decision-routing` 与 `custody`。技术或效果未知的 `originalOperationRef` 必须匹配原命令，等待须有原始释放条件。缺证、替人接单、换修订或失权不得新增事实。技术修复、效果对账、先例复用和等待各走原路。本人决定仍须 M5B-007 的最新个人决定、有效来源和显式有权操作。
- `LEGACY` 保留既有 T7 规则。`UNKNOWN` 保留新升级 503，两者均不启用受管分类，原分类写仍为 409 `managed_routing_not_applicable`。保留原有合法解案、撤回、取消、治理、既有问题和原键查回，禁止补造出生、用新单绕开或因截止向人升级。
- 继续使用原 HTTP 状态、错误外壳和业务码，包括 `decision_routing_guard_failed`、`t3_escalation_locked` 和 `assistance_open`。当前投影不能证明任意历史请求。无查回入口时仅在原契约允许、原调用者仍有资格、原键、完整请求与修订均确定的条件下原样重放。受管 effect 未决只查回，禁止更换身份、键或槽位。`resolve` 仍须原命令权限与版本围栏。对接验收须另查最初阻塞、真实解案、原 Visit 恢复派发和业务后继。

### CTR-OF-003 — 限定的离线核验输入

`m5-import-escalation-source` 只供已获独立授权的 M5 证据写入作业执行。前置条件是已受保护的作业身份、隔离的写入凭据、固定的目标主库和独立审批来源。作业策略在调用前固定数据库角色、实例、域、核验者及用途，限制原件和批准通道的生产者。必须用原有登录与受保护作业配置核对 `session_user=current_user`、目标库及批准范围。提请者、路由作者、Owner、Core 和在线 Svc 均不能配置或调用该入口、提供批准、挑选信任根或持有该作业凭据。无既有授权、无法区分作业和业务调用方、未能验证实际通道或目标时禁止运行。不提供 HTTP、工具、任意文件路径、SQL 输入、自动授予权限或无条件默认配置。文件描述符编号、普通成员身份、散列和自述角色均不证明授权。

独立采集作业从原验收材料、各选项的实际尝试或委托判定、既有决定查询及本人必要性核验中取得四项**原始核验回执**。每项引用必须在原来源有唯一、可复查的记录。独立批准方经已有受控路径核查这些记录的真实性、有效性和范围，核对提请材料后才交付批准，可以由已有规则自动核准。导入器不从分类、证据名称或题目生成肯定回执。缺任一原始记录、记录不明或拒绝时不得签发。仅支持一次一个定位符的当前原案首次个人决定来源。

- 每次进程只读一份继承的受保护批准（fd 3）和一份独立原件（stdin），各至多 64 KiB。UTF-8 单个闭集 JSON，拒绝缺项、重复键、额外字段、空值、空白标识或非法类型。所有 UUID 均须规范小写且非零。时间为 UTC RFC3339 `Z`，精度至微秒，摘要为 64 位小写十六进制，版本、修订和 epoch 为数据库范围内的正安全整数。`database,role,sourceType,sourceId` 为非空原样精确字符串。
- 发布批准必填 `{v:1,action:"PUBLISH",database,role,authorityRef,domainId,workflowInstanceId,nodeVisitId,assistanceCaseId,requestCommandId,requestEventId,contextRevisionId,workflowStateVersion,decisionRevision,ownerId,humanPrincipalId,designationEpoch,verifierId,eligibilityEpoch,sourceType,sourceId,sourceVersion,validFrom,expiresAt,questionDraftDigest,rawDigest}`。`rawDigest` 为 stdin 完整字节 SHA-256。原件为 `{authorityRef,observations:[{proofRef,kind,subjectDigest,operation,outcome}]}`，恰四项，不依赖顺序，`proofRef` 与批准 ID 均不同且不可复用。四项均受批准的共同有效窗约束，批准窗不得超出任何原件有效期。
- 撤销只接受同一受控作业的 `{v:1,action:"REVOKE",database,role,authorityRef,domainId,sourceVersion}` 和空 stdin。须命中唯一既有导入版本，即使原角色失效、原案已结或批准过期仍能撤销。不得借此触及未由本入口导入的记录。

| kind | subjectDigest 必须独立匹配 | operation | 唯一可用结果 |
|---|---|---|---|
| ACCEPTANCE | 原请求载荷重算摘要 | VERIFY_ORIGINAL_GOAL | GOAL_CONFIRMED |
| ATTEMPT_RESULT | 最新问题草稿重算摘要 | EVALUATE_OPTIONS | NO_DELEGABLE_OPTION |
| NON_COVERAGE | 实例当前 Context 原摘要 | CHECK_PRIOR_DECISIONS | NO_APPLICABLE_DECISION |
| NECESSITY | 同一问题草稿重算摘要 | CHECK_HUMAN_REQUIREMENT | NEW_PERMISSION、NEW_CHOICE、PERSONAL_FACT 之一，原样写入 need |

### CTR-OF-004 — 一次发布、撤销与消费

在现有域发布屏障和原锁序内，以主库事务校验批准与真实 R。必须命中当前可处理、未取消未归档的 `OWNER_PENDING`、当前 Visit、受管出生、原提请者的成功 `REQUEST_WORKFLOW_ASSISTANCE` 回执及同命令同人同 Visit 同案 `ASSISTANCE_REQUESTED` Event 和载荷摘要。核对当前实例版本、Context 修订、Owner、有效指定本人及其 epoch、启用的独立同域 DOMAIN_MEMBER 核验者和 eligibility epoch。核验者与提请者、Owner、本人分离，Owner 异于本人。仅接受当前 Owner 最新 `PERSONAL_DECISION` 修订中精确列出的 `(sourceType,sourceId)`，同一指定、实际提示、选项、后果和接收者按原 `compute_question_draft_digest` 重算。校验四项原件及数据库时钟 `validFrom ≤ now < expiresAt`，禁止预批、拼接、降级和跨修订复用。

同事务写 `workflow_m5_escalation_authorities` 一条、`workflow_m5_escalation_facts` 四条、`workflow_m5_escalation_sources` 一条及最小导入凭据（authorityRef、域、版本、批准 JCS SHA-256、原件摘要、处置与时间）。原定位符已占用或非新版本不得覆盖。失败回滚全部变化。相同批准和原件重放只读原凭据并返回当前撤销或过期事实，不恢复失效权利。相同 ID 异输入拒绝。撤销在相同屏障内只将对应三表记录单向标记已撤销并记录撤销回执，重放不重复失效、不改原升级。沿用既有 epoch 触发器。结果不明仅用同一受控作业按原批准核回执，禁止换键补发。审计只保留定位符、摘要、时间、类别和结果，不记录凭据、原文或个人资料。

导入不产生业务命令、变更状态、建立 Q、签发最终见证或投递通知。新升级仍按 CTR-M5B-007..008 在**实际末写**重新验证全部来源、时限、指定和授权。失效或缺证按现有 422 拒绝，首次合法成功只产生原一次效果、唯一问题和原 24 小时责任。撤销在末写前生效则禁止新升级，末写成功提交后不能借撤销抹去原事实。

### CTR-OF-005 — 原案重发现和有界责任

启用后由现有 Owner 唤醒 worker 在主库按原案重发现，独立于首发投递状态、Core 在线与否或执行人报错。仅限 BUSINESS 原案 `OWNER_PENDING`、当前有效 Visit、未取消未归档。受管 Owner 责任、STOP、治理绑定、待 REVIEW、受限前提或需走专门 effect 的情形沿原入口，不得通过普通复核降级。ADH 受管出生本身不构成这些排除条件。原案解案、离开 Visit、转人或进入专用路径后停止普通复核并保留历史。

按 R 保留唯一附属责任行及最多三条不可复用轮次。主库时间、Case 创建时刻 `t`、`deadlineAt=t+60min` 固定，原有更早期限或处置要求仍有效。启用前已开放的原案沿用原 t。每次按到期时刻和 Case ID 稳定分批扫描，跳过争用行且有界回扫，初始化、到期和重投均有独立份额。租约或失败须释放供下批处理，不让首批坏行、连续新单、单一 Owner 或 Forum/KICK 积压阻塞余案。

1. 待首查时 `round=0,state=WAITING,reason=RECHECK,nextCheckAt=t+15min`。正常轮自 1 起递增，以持久 `PENDING` 领取发送，`nextCheckAt` 取本轮复查时刻与硬截止的较早者，获 ACK 后 `WAITING` 保留同 Owner、轮次及原因，下一轮最早在 ACK 后 15 分钟，至多等到硬截止。首发仍在正常重试时保留原通道，不并发催办同人。旧案无首发凭据仍应被发现，不能把凭据缺失当成功或授权重复原执行。
2. Owner 改变时原轮立即失去资格，不删历史。可提前给新 Owner 分配下一轮 `OWNER_CHANGED`。使用主库当前 Owner 及原授权代次围栏，防止 A→B→A 复活旧轮。无关变更不得重置时钟或促成重复催办。旧 Owner 迟到 ACK 只可对账旧轮。保留未决旧请求并要求新责任人先核实，不能确认原效果时禁止重做。原案验证当前 Owner 及 `eligibility_epoch`，代次变动先冻结旧轮，下一轮仍受原预算和时限约束。
3. 安排第 3 轮或到达硬截止取先者，立即在原案持久置 `GOV_REQUIRED`、`reason=DEADLINE`、`nextCheckAt=null`。对外投影的责任状态仅取 `WAITING | PENDING | GOV_REQUIRED`；内部持久化的单轮投递状态独立为 `UNSENT | IN_FLIGHT | ACKED | EXHAUSTED`。`DEADLINE` 轮固化 `state=GOV_REQUIRED` 后，其最多 3 次退避重试（15s / 60s）与防重完全由独立投递状态驱动，不得将已固化的 `state=GOV_REQUIRED` 反向切回 `PENDING`。首次发现已超期可直接第 1 轮截止。存在未决投递时原轮仅能原键查验，禁止新键追投同人。离线、无 ACK、无此刻有权者也须交接，不能等运输成功才计时。已交接的同一责任不再周期唤醒，换人仍须在当前 Owner 收件箱可见且总预算不增加。到期以主库时间判定，worker 故障时原案和已存轮次足以在授权读取时推导到期，恢复后首个可用批次固化。期限不因改配置、上线、重启、心跳、拒绝、分类、接单或对话结束延长。

### CTR-OF-006 — 交接可发现与可处置

只有在原 Owner 授权通过的现有 `/internal/v1/assistance-cases/owner-inbox` 和同人原案详情补充可选顶层 `ownerFollowup={ownerPrincipalId,round,reason,state,deadlineAt,nextCheckAt}`。时间为 UTC RFC3339，轮次为 0..3，状态与原因仅取CTR-OF-005枚举。只投影当前有效责任，旧人失权即不可见。未能分配新轮时只按现责任人投影接管缺口，不得把旧人的轮次归给新人或据此发送。无 Owner 时内部记域与缺口，恢复绑定后可见。既有 `ownerObligation`、权限、排序及翻页不变。

原案继续阻断派发。到期后有权方可从收件箱定位原案，依缺口核对原始请求与原执行、重查原回执、按既有权限修复或建立治理子单、依法提交有据本人决定。存在子单即沿原治理回流和 REVIEW 路径。原执行 `evicted`、无法外部对账或证据不足时禁止重复触发、冒充已终止、代答、伪解案或默认转人。只有新的可信结果、授权恢复、合法接管或有效原命令才改变责任处置。仅记标签、无后继或无权处理均不能报闭环。

在待核或到期交接时，上述两个 Owner 入口还须显示同级 `ownerFollowupGap={kind,nextAction}`，同一快照与 R 关联。确定顺序为缺当前权能 `AUTHORITY_MISSING/RESTORE_AUTHORITY`、投递结果不明 `DELIVERY_UNKNOWN/RECONCILE`、旧案归属或独立来源待核 `SOURCE_UNVERIFIED/RECONCILE`、仍无有效处置 `NO_DISPOSITION/REVIEW_OR_BIND`。只据 Svc 可证事实显示类别。Core 独有的旧执行业务证据和缺口由其按同一 R 与原操作引用保留。不得向无权者披露，亦不得将建议解释为授权或已经接管。

### CTR-OF-007 — 独立复核投递、重试与停用

配对复核默认关闭。沿用 CTR-SWEC 原专用 Owner 认证、受众、`workflow.execute`、缓存、安全边界和超时，只把已验证的 loopback 首发地址路径替换为 `POST /workflow-execution/owner-assistance-followups`，禁止跳转、任意目标和凭据回退。保留原 `OWNER_ASSISTANCE_WAKE` 发件箱、首次路径、`wfassist-<caseId>` 及治理回流原义。复核不占用或改写原 outbox。请求为以下闭集，四个 ID 为规范 UUID，`round` 为 1..3 的整数，`reason` 只取CTR-OF-005的三个值。

```json
{"phase":"OWNER_FOLLOWUP","workflowInstanceId":"<uuid>","nodeVisitId":"<uuid>","assistanceCaseId":"<uuid>","ownerPrincipalId":"<uuid>","round":1,"reason":"RECHECK"}
```

以 `wfassist-followup-<assistanceCaseId>-<ownerPrincipalId>-<round>` 为唯一补充键。先提交含目标、轮次、原因、状态、下次检查和发送意图的记录，确保对端可回读。发送前以短事务锁定并重验原 Case、实例、当前 Visit、Owner 资格及代次、有效轮次和期限，仅一个有效领取者。过时行立即作废并继续重发现。I/O 不持数据库锁或连接，迟到与并发在 ACK 落库前重验，接收端另须持久防重、重验当前 Owner 与原责任后方可办理。禁止从唤醒正文授予权限。

对外只投影责任状态 `WAITING | PENDING | GOV_REQUIRED`；内部持久化的单轮投递状态独立为 `UNSENT | IN_FLIGHT | ACKED | EXHAUSTED`。`DEADLINE` 轮一旦固化 `state=GOV_REQUIRED`，其最多 3 次退避重试（15s / 60s）与防重完全由独立投递状态驱动，不得将已固化的 `state=GOV_REQUIRED` 反向切回 `PENDING`。每次排程最多一次取令牌、一次 POST，各限 5 秒。仅 HTTP 200 闭集 `{"ok":true,"requestId":"<精确补充键>"}` 表示对端已持久受理。超时、发送中崩溃、错键、旧 ACK 和其他响应不得视为成功。401 使缓存失效。每轮至多三次尝试，后两次分别至少间隔 15 秒、60 秒，同一补充键及原字节重入仅允许一次持久受理。租约有限，最长 30 秒，重启保留次数。确定协议或配置不匹配即停发。普通轮到期失效，无法确认的旧轮不得给同一人再造新键，保留缺口经CTR-OF-006处置。禁止用 ACK、日志、`settled` 或业务拒单反复唤醒执行人，禁止伪造原执行收件、效果、解案或恢复证据。

## 10. 验收

每项保存 Svc、Core 实际 commit、数据库迁移版本、隔离配置摘要、脱敏请求及读回、前后计数和运行退出状态。使用真实 Rust、PostgreSQL、Core 端口及其原授权链，隔离域和独立测试身份。禁止改生产、用测试 SQL 填三张证据表或靠模型自述通过。旧基线与候选运行相同反例。原业务成功还须独立交付证据。

| ID | Contracts | Method | Environment | Required evidence | Expected result | Failure condition |
|---|---|---|---|---|---|---|
| ACC-OF-001 | CTR-OF-001 | 同一 Visit 多案，切换 Owner、开关、缺出生与错坐标 | 隔离 PG 及真实详情/列表 HTTP | 原命令、出生、读者与逐字段差异 | 仅有效 Owner 详情准确返回两字段，缺出生为 UNKNOWN | 泄漏、错案、扫时间线、受理后重判出生 |
| ACC-OF-002 | CTR-OF-002 | 一受管与三旧案脱敏形态，另测明确 LEGACY、错误主体、原键冲突、断联与未知 effect | 隔离双端及原业务命令 | 分类、接单、原键、409/422/503、原阻塞复测与解案后原 Visit 读回 | 受管技术单真实接单，旧案沿普通合法路径，效果待核保留，解案后才可恢复 | 强塞路由、补出生、错误压平、未知重写或无修复解案 |
| ACC-OF-003 | CTR-OF-003 | 独立作业提交原件及批准，逐项替换四种主体、否定或缺失原证，换作业、库、域、角色、凭据隔离或交换输入 | 独立进程、真实受限角色和 PG | 既有授权来源、受保护启动证据、独立原始核验编号和摘要、拒绝差量 | 仅逐项可核的真实原件可用，未授权者无入口 | 只验散列或 fd、普通成员/Agent 可自证、从分类拼四个结论 |
| ACC-OF-004 | CTR-OF-003、CTR-OF-004 | 一条独立的真实本人决定经导入、升级、指定身份确认及原案解案，另测重复、夹断、换人、撤销竞态、恰到期和旧版重放 | 隔离 PG 并发事务、真实 Svc 鉴权及通知接收端 | 1/4/1 行、凭据、时序、末写见证、Q、通知、答复与原解案分别读回 | 一次成功，一问一项 24h 责任，撤销后无新放行，失败无部分写 | 只测导入、绕过末写、复活旧授权、代答或伪报真实外部送达 |
| ACC-OF-005 | CTR-OF-005 | 首次已送达后仍开放、遗留积压、A→B→A、角色停用、并发 worker、重启、锁住首批、Core 全离线 | 真实 worker、PG 主库及跨截止时钟 | 全部原案的创建、轮次、到期、发送和历史读回 | 最多三轮，15 分钟节奏和 60 分钟硬截止，旧案首查即交接，后批不饥饿 | 重置、误复活、无 ACK 不到期、绕过 STOP/REVIEW、触发非 BUSINESS |
| ACC-OF-006 | CTR-OF-006 | 旧执行已丢且无外部对账，恢复 Owner 权限，从收件箱翻页到详情再走一个真实治理处置 | 隔离双端、PG 和现有治理命令 | 当前责任人、原案、缺口、截止、治理接管及原履约后继 | 未核不得重做，交接可操作，原问题保留直至合法处置 | 只打标、无人可找、泄漏旧权限、盲升真人或虚报完成 |
| ACC-OF-007 | CTR-OF-007 | 并发重复、错主体、丢 ACK、重启、换 Owner、迟到、错误回包、单连接池、混版停发和回退恢复 | 真实双端 HTTP 与 PG、旧版对照 | 受理键、落库顺序、重试数、首发原样、停用前后差量 | 同轮一次受理，失配零新投递，原首发和治理不受影响 | 复发原执行、伪成功、新键绕过未知、错误首发、丢回执或泄露凭据 |

## 11. 备选与裁定

`ALT-OF-001` 拒绝扫描历史推断原命令，依据 OBS-OF-002，只有原案不再能提供原坐标才重新评估。`ALT-OF-002` 拒绝将路由意见当批准或按超时转人，依据 OBS-OF-003 和 M5B，只有上级权威改变后重审。`ALT-OF-003` 拒绝改写首发键、反复催执行人或新增旁路巡检，依据 CLM-OF-001，只有原唤醒权威整体演进时重审。

## 12. 迁移、兼容和回退

只扩展本仓附属表、索引和可选读字段，保留原主键、旧事实、事件数量、迁移校验与写入围栏。旧读者可忽略新字段，新读者缺字段时禁止猜测。使用独立显式开关 `WORKFLOW_OWNER_FOLLOWUP_ENABLED`，默认关闭，且受原 Owner 唤醒总开关约束。启用须由受控安装方验证双端实际独占版本、路由、主库迁移、服务主体和密钥隔离，匹配失败不得发送。切换先停新发、排空并核对未决，再切换固定版本。来源导入另验CTR-OF-003前提。回退先关闭新增发送和导入，保留可用查回、原权威、未决意图、到期责任及撤销能力。禁止删表、重置轮次、回退到可绕过既有围栏的版本或恢复不可信旧快照。恢复前以主库和同键回执对账。本规格不授权实际迁移、配置、生产投递或外部操作。`ACC-OF-004` 阶段隔离验收使用受控离线作业夹具；生产/真实环境下的独立采集与审批作业归属及上线作为独立前置项追踪，不因本提案合入而宣称真实环境真人升级已自动闭环。

## 13. 开放问题

```text
OPEN_OWNER_DECISIONS = NONE
NORMATIVE_TBD = NONE
UNRESOLVED_AUTHORITY_CONFLICT = NONE
PARTIAL_SUPERSESSION = NONE
READY_TO_MARK_ACCEPTED = YES
```

本规格已由仓库所有者 `mayf3` 于 2026-12-16 完成独立审查并接受；配套合入与 Stage 2 隔离验收证据在实施阶段补齐，配套版本与实际受信来源仍须另附证据，缺失时保留相应验收缺口。
