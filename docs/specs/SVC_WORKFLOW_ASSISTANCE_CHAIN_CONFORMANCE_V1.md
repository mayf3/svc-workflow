---
spec_id: SVC_WORKFLOW_ASSISTANCE_CHAIN_CONFORMANCE_V1
title: Svc 原案责任连续性与联合验收
status: accepted
accepted_by: "Codex as expressly delegated maintainer"
accepted_at: "2026-12-26T01:21:18.514937+00:00"
accepted_proposal_head: 07f988b388ff6f2bac4e700549546241b1f362e4
independent_review_sha256: ce8032c5a99b674f2ea8995514b45ac3468e8cbe1947861c67c9cd0bd42b2132
acceptance_scope: "Owner-delegated acceptance after independent review. Effective on main only. No deployment or operational authority."
spec_kind: program
authority_level: governing_spec
implementation_authority: none
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: ecac11c2a986d4e16546edcc19a4d5a278398523
revision: proposal-1
scope:
  - assistance-chain-conformance
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_11
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3
  - SVC_WORKFLOW_GOVERNANCE_CHILD_RETURN_V2
  - SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1
  - SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1
  - SVC_WORKFLOW_OWNER_FOLLOWUP_V1
  - SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1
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
    authority_id: AGENT_CORE_WORKFLOW_OWNER_FOLLOWUP_V1
    revision: ec4ff1733d8c40b735d0b17f7e49eaa1c6386dce
    relation: interoperates_with
supersedes: []
superseded_by: null
owners:
  - mayf3
---

# Svc 原案责任连续性与联合验收

**本规范仅约束验收判定，合入主线生效。**任何产品变更均须单独匹配实施授权。本稿没有创建新接口、运行权限、工作流状态或生产写入计划。

## 1. 目标

从一张求助单出发，能逐项回答谁仍负责、缺什么证据、何时复查、谁有权接受下一步，以及恢复后原交付是否完成。无证据时保留未决，不能靠增加真人待办改善统计。

## 2. 范围与非目标

Svc 持有实例、访问、求助、决定、业务命令和事件。Core 持有执行尝试及其恢复消费。个人工作台持有展示、交互及本地交付记录。验收只比较各自有权出示的脱敏证据。排除把端口、模型输出、UI 按钮、HTTP 成功当作授权，排除修改身份边界、替人签字、按时长终止业务和给旧案补出生。

## 3. 权威与依赖

下表路径固定于头部 Svc 基线。简称所指文件均在 `docs/specs/SVC_WORKFLOW_<名称>.md`，产品和架构另列。HG、WEC 沿用已接受的继承依赖，配对复核另钉 Core OF-004 至 008。每次联验另钉实际 Core、工作台和身份验证方版本，缺一项便不能对该段作通过结论。

|依据|承接的判断|
|---|---|
|`docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V17.md` 第 109 行、`docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_11.md` 第 121 行|CTR-P14-003、CTR-A48-004 保留既有升级权和最终写点见证|
|`EXECUTION_CONTROL_V3` 第 376–431、603–700 行|CTR-SWEC-004/005/006/010 约束策略建案、RETURN、开放案阻塞及解案后证据|
|`OWNER_OBLIGATION_WORKFLOWS_V3` 第 388–402 行、`GOVERNANCE_CHILD_RETURN_V2` 第 34 行|受管 INTAKE、REVIEW、STOP 与真实 effect 只走既有路径|
|`OWNER_FOLLOWUP_V1` 第 86–92、119–147、165–169 行|CTR-OF-001/002/005/006/007 定义出生、复核、责任交接、双端启停条件|
|`DELEGATION_AND_ESCALATION_AUTHORITY_V1` 第 156–184 行、`ASSISTANCE_DECISION_HANDOFF_V1` 第 78–99、118–148、188 行|CTR-M5B-006/007/008 及 CTR-ADH-001..007 定义适用人群、显式升级、收答与解案|
|`OBLIGATION_CONTINUITY_V1` 第 127–147、173–181 行|CTR-OC-001..003/008 仅在纳管本地恢复范围内约束原单、原生回执及验收|

`TIMER_ESCALATION_V1` 第 4、56、67–68 行仍为 proposed。其描述的保留变体与源码实际接线不同。它不能改写上述已接受规则。以下关于 HR 的新要求属于候选验收，后续落地须先确定对应产品契约。

## 4. 当前状态

`STATE-SVC-001` 本机 2026-12-26 08:51 +08 核对上述 main 基线。按源码可区分复核交接、HR 唤醒、业务升级与解案四种事实。当前生产每案归因、实际送达和外部履约均不由本次源码核对证明。依据为 OBS-SVC-001..003、CLM-SVC-001。

## 5. 观察

同一时间和基线，用 Git 读取已跟踪文件并按行检查，下面路径均相对仓库。`P` 表示 `src/store/postgres/`，`W` 表示 `P/workflow_instance_repository/`。

- `OBS-SVC-001`　`W/assistance_transaction/write.rs:9–20,182–204,561–569` 和 `W/execution_escalation.rs:325–358` 同事务挂案件级 HR SLA，默认 1800 秒，分别取案件创建时间和应用时钟。普通显式处置按案取消。节点 SLA 的独立判定见 `P/human_inbox.rs:66–124`。
- `OBS-SVC-002`　`src/timer_reconciler.rs:330–390` 先锁实例，忽略原位升级的布尔返回。关闭时仅观测。启用时 reason 决定是否尝试写 HR 唤醒，还须通过启用、BUSINESS 与唯一键判定。`P/human_inbox.rs:573–632,688–755,815–825` 以 Visit 搜开放案，无案时另开，受管出生为真则跳过新升级。其余路径可用 Owner 身份合成升级回执。`P/outbox.rs:35–42,234–249` 唤醒键没有 case。
- `OBS-SVC-003`　`src/forum_sync.rs:372–386,1924,2172–2178` 使用首发 wakes 路径及 phase，CTR-OF-007 指定 followups 路径。`P/human_inbox.rs:367–379,1150–1181,1271–1279` 可回退创建者与代次 1，也可由同 Visit 的已触发或耗尽计时器投影待办。实际答复入口要求 `workflow_live_decision_questions`，见 `migrations/0044_decision_handoff_continuity.sql:62–92` 和 `P/decision_handoff.rs:1143–1158`。

## 6. 主张与假设

- `CLM-SVC-001`　SUPPORTED。缺少 StepSla 不能推出没有案件 SLA。一个 HR ACK 也无法唯一证明某案已产生合法问题。未观察到的部署和存量行不在结论内。
- `CLM-SVC-002`　INFERRED。旧案 C1 与同一 Visit 的新案 C2 可能共享 HR 去重键和读投影条件。缺指定时，通用待办出现而定向提交不可用。两者都需真实事务重现。
- `CLM-SVC-003`　OPEN_ASSUMPTION。活性依赖持续有效的责任方、可独立查证的效果、数据库和消费者最终可用、已到期任务最终获调度。任一条件缺失只可判定缺口可见性。

## 7. 证据关系

`EVD-SVC-001`　OBS-SVC-001、OBS-SVC-002 SUPPORTS CLM-SVC-001。源码足以反驳“所有无节点 SLA 的新案都无时钟”。`EVD-SVC-002`　OBS-SVC-002、OBS-SVC-003 SUPPORTS CLM-SVC-002 的构造条件。证据坐标、方法和出处同第 4–5 节。缺少运行时事务轨迹，后者保留为待复现风险。两项均不验证 CLM-SVC-003。

## 8. 决定

`DEC-SVC-001`　采用以下联合验收规则。按原责任和每个合法后继出具分段结论，每步都保留独立正证与反证。拒绝用超时建卡、待办消失或定时器终态代替原始承诺。这样能定位第一个缺失或越权的动作，又不改变既有业务决策。

## 9. 契约

以下 MUST 约束验收结论。标为“候选”的要求在相应实现契约接受前仅供隔离设计评审。

### CTR-SVC-001　身份与分母

联验 MUST 固定非空原单集合、统计时刻与观察权限。使用 `R=(domain,instance,visit,case)`、原请求命令、版本和请求事件序号。每个问题使用 `Q=(R,escalationEventId)`，其中 `questionId=escalationEventId`。决定分类的 `decisionRevision` 与问题的 `sourceRevision` 分开记录。另存当前 Owner 及实际任命代次、eligibility/authority epoch、designation epoch、原 dispatchIntentId、attempt、派发前基线。缺字段视为该段 UNKNOWN。一个 Visit 同时最多一个开放案，历史允许多案，后继不可覆盖前案。实例、案件、问题修订和通知尝试分母分别列示。

### CTR-SVC-002　分流与权限

MUST 在同一授权快照按 R、原命令和规则版本核对出生。MANAGED 的六类中，仅 PERSONAL_DECISION 可进入必要性校验。TECHNICAL、EFFECT_UNKNOWN、EXISTING_DECISION、THIRD_PARTY_WAIT、UNCLASSIFIED 各保留原负责人、接手回执或待核条件，均零新增真人义务。LEGACY 保持 T7 和显式处置。UNKNOWN 对新升级保留 503，保留合法旧出口及既有期限。后两类调用受管分类保持 409。M5 出生、受管 Owner 工作流、治理绑定、职责分离与 BUSINESS 是独立谓词。M5 出生与 Owner 政策必须交叉分组。仅要求 REVIEW 的解案或升级核原 STARTED REVIEW、effect 槽位与 STOP。INTAKE 保留原 guard。区分 ACCEPTED、PENDING_HANDOFF 与 WAITING，不以等待代接管。明确双签走原治理流程，缺判定依据的路径不得按普通案降级。

### CTR-SVC-003　时间与责任

MUST 以主库时间判断复核，普通合格案件从原创建时刻 t 起算。首查 t+15 分钟，同一 Owner 同代次的普通 RECHECK 下一轮最早从上轮 ACK 后 15 分钟起算。换人可提前分配 OWNER_CHANGED，A→B→A 不能复活旧轮。到硬截止不等 ACK，硬截止 t+60 分钟。安排第三轮或到达硬截止取先者，责任固化 GOV_REQUIRED，交接轮运输独立，已逾期旧案可首轮直接交接。缺口按 AUTHORITY_MISSING、DELIVERY_UNKNOWN、SOURCE_UNVERIFIED、NO_DISPOSITION 顺序核对。首发仍在正常重试不得并发催同人。投递未明保持原键。已进入专用路径、解案、转人或离开 Visit 后停止普通复核。分类或普通技术接单本身不退出复核，不延长时钟。治理绑定、受管责任、STOP、专门前提路径保留原入口。

同时到期的判定顺序为先查当前有效性和既有处置，再逐项判断其余时钟。节点 SLA、案件 HR SLA、复核截止分别记账。候选 HR 时钟只可产生运维异常证据。任一时钟均不能自行发布决定、变更业务状态或丢弃其他仍有效的责任。真人时钟只由合法原升级启动，期限固定为升级时刻加 24 小时，答复、换版和重启都不改期。过期未解仍持有同一问题和可追溯的提醒责任。

### CTR-SVC-004　原子性与锁序

MUST 验证明示命令遵循原鉴权、回执获取和发布屏障顺序。成功重放不重复写入，同键异体保留冲突。受管 effect 保留原槽位与查回规则。业务行锁之前进入域发布屏障，按原作用域固定相关实例与修复代次，再验实例、当前 Visit、原案件、角色、修订和版本。候选定时器领取事务先提交，处理时按同一顺序取发布屏障和业务锁，重验目标、租约和代次，禁止先持实例再等域屏障。旧案定时器失配最多结算自身，不得按 Visit 另开或触碰后继案。

受管新升级的线性化点为显式 Owner 事务最终有条件状态写，要求 `issued ≤ dbNow < min(issued+60s,各有效期)`、证据、身份和全部绑定有效。屏障持有至外层事务结束。写点恰到期拒绝，写点有效后才跨期提交仍有效，回滚无升级事实。结果不明查回原键。既有冲突或权限检查优先，进入见证 guard 后的确定性缺证保留 422。普通命令同键重放原 422，管理槽首次 422 后终态重入 409，结果未定的 503 只查回。

### CTR-SVC-005　投递与取消

MUST 分开记录首发、补充轮、HR 唤醒、真人通知。首发依 SWEC-009 沿用 wakes、原事务行锁及 2xx 投递规则。复核只认 OF-007 专用 `POST /workflow-execution/owner-assistance-followups`，保持原闭合封包，网络 I/O 不持 DB 连接或锁。补充键按案、Owner 和轮次固定，同轮最多三次尝试，退避至少 15 秒和 60 秒，最长租约 30 秒。仅精确同键 200 闭合响应符合发送端 ACK 条件。判定对端确已持久受理另核接收端原账，缺 ACK 不排除对方已受理。401 使相应缓存失效。未明不得换键重执。候选 HR 投递须将事务内意图、事务外发送和原键结算分开验证。候选 HR 发送期间不持库锁，重试有退避，永久拒绝保留原因和责任方。Visit 级唤醒允许合并的前提是所有关联原案仍可分别重发现，不能按唤醒数认定问题数。

取消、归档、终态和换 Visit 后必须禁止旧消息取得新办理权。网络在途允许晚到，接收、展示与实际办理分别重验原坐标和当前授权。合法先发生的历史事实保留。候选计时器按失效对象撤销，实例退出清理全部尚有效的关联计时器，单案退出保留仍有效的 Visit SLA。只按发送前读取取消状态不能证明这一性质。

### CTR-SVC-006　真人问题、答复与显式解案

MUST 对受管新升级核对唯一原命令、事件、版本增量、分类修订至 Q 的绑定、首版、有效指定、24h 责任和通知意图同事务成立。不得用创建者、固定代次、payload 提示或历史 SLA 补齐指定或补造 Q。定向办理只认当前有效指定及修订、可见的当前案、启用的实际 HUMAN 和可信本人证明。撤权、已答或换版后停止旧版办理。每个 `(Q,sourceRevision)` 有效答案语义至多一个。已答仍可未解，拒绝不触发默认动作。只有同案显式合法 Owner 或受管 REVIEW 事务的成功解案回执和事件才能认定解案。要归因于某次答复，还需同事务的唯一 resolution link。

### CTR-SVC-007　恢复与返工

MUST 在原激活仍有效、同一 Visit 与受派人、无开放案时，按 CTR-SWEC-010 读取原证据。核对两组成功命令与事件，要求 `baseline < requestSequence < resolutionSequence ≤ stateVersion`。普通求助核对执行人，reason 和 lastAttemptId 均为 null。策略求助另核系统回执、policy-req 关系、允许的原因、原 intent 和持久化 attempt。不能回显请求代替证明。多案按最早合格 marker，基线推进后旧案不可复用。合成 SLA 回执不补作系统回执。Svc 只提供证据。Core 的原尝试结束、未消费和一次准入，恢复执行后的原交付各自独立验收。

RETURN 按实例和边计，普通求助按其实际入口另核，受管尝试和补充轮单列。候选全局上界须先定义原根、何为一次新返工、扣费的唯一提交点和耗尽后的责任。若采用有限预算 B，所有重入环包括 Owner 直接解决后再失败，必须在同根预算内消耗至少一份且不得重置。重放同一操作不得重复扣费。预算耗尽只证明不再新增该类尝试，不能推导业务完成或自动终止。

### CTR-SVC-008　存量与活性

MUST 将存量按出生、建案来源、治理路径、有效时钟、处理结果、指定、答复、解案与恢复证据分别对账。每个未闭合项记录原负责人或权能缺口、下一合法动作、所缺来源与复查条件。禁止错峰修改既有截止。候选处理批次可错峰领取。全局限额应另取明确计量窗口和并发范围。若有 N 个持续合格旧项，每个服务窗口至少完成 min(b,剩余) 个不同旧项且 b>0，才有 `ceil(N/b)` 个窗口的该阶段排空界。上限、锁跳过和重试次数均不提供这个下界。没有公平性或可信后继时只报告未决，不提供无条件清零预测。

## 10. 验收

以下均为**待执行**。每项按适用的生效父合同、仍在评审的新增判据和候选观察分别列结果。HR 定时和取消方案、全局预算和全局服务窗口仅为观察，不参与已生效规则合规打分。未启用候选预算不得截断原合法授权。各项另列不适用的理由。失权、漏页或未核覆盖均为 INCONCLUSIVE，不能当零。环境 E 为隔离真实 Rust 服务、使用版本化迁移的 PostgreSQL 主库、两个独立连接和受控数据库时钟边界。E+ 加入已固定版本的 Core、工作台、验证链和隔离接收端。每次记录基线与候选提交、迁移版本、最小配置摘要、注入顺序、测试命令、退出码、提交前后差量及独立原键读回。禁止把生产资料、明文凭据或直接插入的受信证据当作试验输入。

|ID / Contracts|Method / Environment|Required evidence|Expected result|Failure condition|
|---|---|---|---|---|
|ACC-SVC-001 / CTR-SVC-001|E，同 Visit 开 C1，触发后合法解决，开无 Q 的 C2，延迟 C1 的计时和 ACK。另测跨域同形案|两案完整坐标、版本、计时、读者及待办差量|C2 未受旧案影响，未授权读无内容|按 Visit 混案，漏掉历史或泄露跨域信息|
|ACC-SVC-002 / CTR-SVC-002|E+，普通及策略建案与 opt-in 切换交错。覆盖三类出生、六类处置、治理双签及 A→B→A|出生、真实接手或等待、可见性、状态和通知差量|非本人类零新增人工责任，未知新升级 503，旧出口可用，原代失权|用当前开关、域名或提示猜测出生，替代签字|
|ACC-SVC-003 / CTR-SVC-003|E+，t+15 前后、同代 ACK 后 15 分钟、第16分钟换人提前、硬截止早于下次 RECHECK、第三轮、t+60 等号、首查迟到、双 SLA 同时到期、首发未决、断网重启|时钟、次序、轮次键、GOV_REQUIRED 与 Owner inbox/detail 读回|时限不续，交接与投递分离，专用入口不被普通复核覆盖|交接依赖 ACK，时钟互相覆盖，凭时间升级|
|ACC-SVC-004 / CTR-SVC-004|E，两连接用屏障交换 Owner 解决、计时、撤权顺序。让见证在条件写前或写后过期，注入提交失败及丢回包|锁等待边、SQLSTATE、命令回执、见证时点、事件和事务差量|无反向锁环，合法顺序唯一，截止等号拒绝，失败零部分写，重放无增量|出现锁序环、过期放行、伪造原命令或重复效果|
|ACC-SVC-005 / CTR-SVC-005|E+，单连接池、分端点计数、混版拒发无回落、同键异体 409、双 worker 整批租约，前七次传输各延迟近 5 秒。注入 401、永久 4xx、错键 200、ACK 丢失、取消插在发送与受理之间|两端同键次数、租约、按首发、复核、候选 HR 分列的发送期间锁清单、重试计划、故障责任和取消后读回|初唤与复核的 2xx 和精确 200 不混判，同意图至多一次受理，旧权限零新动作，独立轮与 HR 各自结算|失效后仍可办理、换键重复、持锁跨 HR 网络或静默丢意图|
|ACC-SVC-006 / CTR-SVC-006|E+，有与无指定各一案，两个渠道相反答复，错确认凭证、404 或 UNKNOWN 时零重发、仅有据 NEVER_ACCEPTED 且重验资格才同键原内容交付，独立解案不补 link，换版和撤权，先答未解至 24h，再合法解案|定向读和实际收件、胜出验证回执、未解提醒、解案事件与 link|有证据的正例完整成立，无指定零新可办，先答后仍阻塞，原期限可查|只有 UI 有卡，代答，收件自动清阻塞，遗漏提醒|
|ACC-SVC-007 / CTR-SVC-007|E+，普通、合法策略和合成 SLA 三种来源，分别错配 intent、基线和 attempt。恢复后再次失败，同键重放和换 Visit|原证据接口、Core 准入账、真实交付及各预算前后值|仅合格证据进入原生复核，同代最多消费一次。预算仅对声明范围给界|伪策略续跑、两次准入、跨案重置或把恢复当交付|
|ACC-SVC-008 / CTR-SVC-008|E+，构造旧案、持续新案和锁住最早一批。依次释放锁、停用、重启、切换兼容版本，故意令一项无法查证|冻结分母、原到期时间、窗口内不同旧项数、未知项和责任读回|不改原截止，满足下界时按界处理，例外保留 UNKNOWN|漏算未决、声称严格 FIFO、未获服务下界却宣称排空|

每条负例配套一个权限完整且真实消费者开启的正例。旧版和候选走相同轨迹，逐次记录故障前后第一个分歧。每段分别给出 SATISFIES、VIOLATES 或 INCONCLUSIVE，未执行不计通过。

## 11. 备选与处置

- `SVC-ALT-01`　拒绝先加 60 分钟自动升人分支。与 CTR-OF-006、CTR-SWEC-004/005、CTR-M5B-007 冲突。若坚持改变业务意义，应先逐份判断受影响父权威和 Spec，走完整 SUPERSEDE 与原子回链。
- `SVC-ALT-02`　拒绝以实际 wakes 路径覆盖已接受的 followups 路径。可恢复原约定，或由双方以各自权威正式变更。改变既有协议含义须 SUPERSEDE。
- `SVC-ALT-03`　拒绝“一到上限自动终止”。现有受管 STOP、未知效果、等待和合法取消的后继不同。跨路径预算仍待单独裁决。

## 12. 迁移、兼容与回退

本提案无数据迁移。现有 case、receipt、event、未决意图、已耗预算和原始期限全部保留。存量先只读分类。未查明来源的案件不得补造轮次、指定、升级或解案。跨版本联验要覆盖默认关闭、混版拒发、停止新发、保留在途、原键查回和重新启动。旧执行路径若仍可从重启或回退进入，应报告未收敛。运行操作需另行授权。

## 13. 待决问题与准备度

本稿新增联合判断方法。候选 HR 投递与取消语义须在 Timer 提案范围内重新评审。本期按现行专用复核路由执行验收，保留各入口现有预算和耗尽处置。改变这些约束需另议完整后继。当前观察的是源码与规范偏差，未发现必须以代码为准改写的已接受权威。

```text
SPEC_GOVERNANCE_MODE = AUTHOR
AUTHORITY_ACTION = NEW
SPEC_ID = SVC_WORKFLOW_ASSISTANCE_CHAIN_CONFORMANCE_V1
STATUS = accepted
PRIMARY_PARENT_AUTHORITY = SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
IMPLEMENTATION_AUTHORITY = none
EXTERNAL_AUTHORITIES = see frontmatter
PLAN_LEVEL = EXEC_PLAN
ASSURANCE_LEVEL = CONTROLLED
ROUTE_STAGE = AUTHORITY_AUTHORING
AUTHORITY_ACCEPTED_IN_BASE = NO
DOCS_FIRST_REQUIRED = YES
OPEN_OWNER_DECISIONS = NONE
NORMATIVE_TBD = NONE
UNRESOLVED_AUTHORITY_CONFLICT = NONE
PARTIAL_SUPERSESSION = NONE
CONTRACT_COUNT = 8
CONTRACTS_WITH_ACCEPTANCE = 8
AUTHORING_READY_FOR_REVIEW = YES
ACCEPTANCE_RECORDED = YES
IMPLEMENTATION_ALLOWED = NO
OPERATION_ALLOWED = NO
NEXT_ACTION = FINAL_HEAD_REVIEW
```
