# 从两项产品需求到证明、代码改造和验收

这次审查覆盖一条已发布的 A → B 流程，以及执行中确需本人决定时回到个人助理的路径。目标是让业务发起人只配置一次流程，让执行责任和例外决定都能沿原任务追踪到底。以下方案、模型和本地重构均未上线。

## 一、怎样知道系统做到了

| 用户可以观察到的结果 | 明确失败的反例 |
|---|---|
| A 的合法提交生成 B 的唯一一次访问，已配置的执行者接单并开始。关闭 HR 作业和周期全局扫描仍可完成。 | 日志只有「已通知」；激活的是另一个 B；必须等下一次扫全库；同一首次派发启动两个尝试。 |
| 系统可以自行修复、按原键对账、复用现有决定或等待第三方时，原责任人持有可发现的下一步。 | 将故障工单从个人首页隐藏，但仍转成 HUMAN_REQUIRED，向群里求人，或者原任务从此没人负责。 |
| 真有新决定时，只有指定本人在已有工作台看到一张可办卡。答复被接收、原案合法处理、原 Visit 恢复与业务验收分别可见。 | 只凭一条聊天或本地「已答复」就标原任务恢复；一个已过期或已撤权的答复仍然推进任务。 |

## 二、数学对象与证明边界

**后继派发。** 令 k = (实例 ID，访问 ID，派发意图 ID)，B 的责任人来自该次访问的权威快照。返工后再次来到同名节点会得到新 k。令 O(k) 表示 Svc 持有已提交、尚未交清的派发责任，F(k) 表示 Core 已持久接纳的首次尝试。A 的合法流转与 O(k) 同事务产生。源事务回滚时两者均不产生。

- **安全性**对每个 k 要求首次接纳次数 ≤ 1，实际消耗的消息必须匹配该 k 和目标执行者。Core 接单后即使 ACK 丢失，O(k) 和 F(k) 可以短暂同时存在；重复投递读回同一首次尝试。不可逆退出也需双方核实与原键一致的事实，避免旧的 READY 读在退休之后又启动 B。
- **条件活性**要求「A 已提交且 B 持续合格」最终导向 F(k)。前提是服务反复可用、积压键会被公平处理、瞬时丢包后仍有按原键交付的机会。模型的正常步骤里没有 HR 与全局 READY 扫描。任意断网期间或 B 永远缺少授权时，都不能承诺启动时限。

**人工求助。** 分流应发生在产生人工升级 Event 之前。用 C = (原域、实例、Visit、Case、分流修订) 表示原义务。只有当前义务、已有决定范围、可执行技术步骤、外部结果与本人的指定关系都有足够证据时，才能决定去向。多个结论矛盾、证据过时或缺失，交回原 Owner 继续核证。只有确需指定本人且由合法 Owner 提交，才生成原升级事件及问题 Q。Q = (域、实例、Visit、Case、升级事件)，v 是问题修订。其他处理路径要留下责任接手或可重发现的等待依据。

- **安全性**要求技术处置、未知效果、第三方等待、仍有效的旧决定均不会由这次分流生成新人工单、通知或本人卡。每个 (Q,v) 至多有一个生效的答复语义。不同渠道重放一项答复指向原凭证，相反选项显式冲突。已经合法升级的旧案仍由原机制负责。
- **条件活性**要求真正的问题在渠道和责任人可用时可供指定本人办理。收到有效且允许继续的答复后，须有当前 Domain Owner 的合法解案，managed 案须有真实 STARTED REVIEW 及 effect，原 Visit 与前代结清等守卫满足，才接纳一次恢复。证明没有假设人一定答应。拒绝、撤回和过期不会使该版旧答复自动走成功路径。原升级满 24 小时的持久提醒仍由 Svc 负责。

| 可检查的证据 | 已覆盖 | 还要在实物上证明 |
|---|---|---|
| [定向交接的 Lean 定理](../../formal/handoff/DirectedHandoff.lean) | 18 条。任意有限通知重放至多一次首次准入，错误 intent、未知效果、无合法解案时的恢复被拒绝。 | 不同进程真正共享何种持久围栏，数据库与 Router 如何崩溃恢复。 |
| [分流与答复的 Lean 模型](../../formal/handoff/DecisionEligibility.lean) | 14 条定理。从结构化证据推导处置，核对指定本人、范围和版本；用一格权威记录建模相反答复与重放。 | 本人身份绑定的真实来源，证据真实性和原合同是否确实要求新决定，多个渠道是否实际经过同一事务。 |
| [时序模型](../../formal/handoff/DurableHandoff.tla)与[默认配置](../../formal/handoff/DurableHandoff.cfg) | TLC 2.19。无公平约束的安全检查、带明示公平假设的时序检查各生成 26,226 个状态，分别覆盖 3,896 个不同状态。一个原 Visit、一次升级，可反复崩溃、重启、丢包。 | 多实例公平调度、实际交付、跨租户鉴权、真实人看到了什么、业务最终验收。模型将合法许可/有效回执视为受信输入。 |

五个故意写错的版本全部被检测出来。丢失派发责任使 B 一直没有接单；丢失首次回执会重复接单；消费错误 intent 即使写对回执上的键也被发现；接受别人的答复越过了身份边界；技术故障被分成人工会在问题过期后停摆。正向可达性探针实际走出「A 提交 → B 首次准入 → 原键回执 → 拒绝错人答复 → 本人有效答复 → 解案 → 恢复」。这同时检查了正例不会因永远拒绝所有输入而空真。

## 三、代码从哪里改

| 顺序与归属 | 改动和能够验收的标志 |
|---|---|
| **已做 · Svc 的可派发查询** | 独立产品代码提交 `cc872427935d6d973ee0c55035f2a1bf47dd17f9`，基底 `ad24b56`。在 `src/store/postgres/workflow_instance_repository/query_dispatch_intents.rs::due_rows` 将两份 SQL 和字符串替换改为一份七字段投影，一次 LATERAL 读最新资格事件，游标、过滤和排序共用同一时间值。事务和角色检查仍在原入口。它使将来的精确读取能复用相同的到期语义；点读另须核验目标三元组及全部 READY 守卫。 |
| **待接受 · Svc 产生并保留 k** | [Svc 执行控制 V4 草案](../specs/SVC_WORKFLOW_EXECUTION_CONTROL_V4.md)。在现有 create/transition 事务和 outbox 写入已选中的普通模型 3 Agent Visit 的定向义务；消费者在提交后按键投递。原键的精确 READY 点读绑定已被 Svc 投给的受权机器，只有未结义务做恢复。Human、终点、事务回滚不派 Agent。 |
| **待接受 · Core 接单** | `mayf3/dsh-agent-core` 的 `AGENT_CORE_WORKFLOW_EXECUTION_CONTROL_V6`。挂载 `POST /workflow-execution/directed-admissions`，在 capability-runtime 直达精确接单能力。复用 engine、ledger-admission、Router 写前记录和真实 Request ID。重放同一 k 只读第一代 attemptId，即使后来产生了合法重试；残缺账本继续待核，不从“查不到”推导“没执行”。工作台不参与派发。 |
| **待接受 · Svc 源头分流、收件** | [原案决定交接草案](../specs/SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1.md)。受管范围内，真实 Owner 升级事务前核 C 的处置、依据和修订。技术问题交给原角色并核实接单或等待；成立的本人问题才创建 Q。原案侧按 Q 与 v 串行受理所有渠道答复；收件、合法解案、恢复证明分别持久。 |
| **待接受 · 个人助理和恢复** | `mayf3/personal-agent` 的 `docs/workflow-decision-integration.md`。在个人助理网关、live 路由、现有「现在」卡片和 SQLite 接入受授权的本人问题读面。本人答复与待交付记录同事务，ACK 丢失只查原 requestId；普通批阅与记录意向各守其原语义。Core 复用现行 HUMAN_GATE 的合法解案与 WEC008 恢复证据。 |

在全局 READY 人工停止的隔离环境里，运行真实的 Svc、Core 和工作台，以同一业务实例、访问、派发键、问题修订贯穿所有日志。至少用三条原任务轨迹验收。普通任务从 A 到 B 的实际提交与产物；一个技术失败后原角色接单并修复、人工升级/群通知/本人卡均无新增；一个必须由本人新授权的任务经正确域、答复、解案和原 Visit 恢复。再分别注入重复投递、跨域及错误应答、撤权、前代效果未知、崩溃丢 ACK 和退回重访。旧模型 1 的在办实例须沿原责任单独验收或完成可审计承接。

三个仓库草案所在的本地坐标是 Svc 独立纯文档提交 `ac38a662`、Core `b6b94156d` 和 Personal `06b9659`（Svc 一次提交含两份草案）。后续合并前须明确两个权限边界：按 k 点读 WAIT/RETIRED 是否符合父权威绑定的接收方可见性，以及对已选新案升级的前置条件能否在既有普通 Owner 和 managed REVIEW 合同下成立。若现有合同赋予冲突的无条件升级权，须由其拥有方修订。Svc 来源记录的历史生命周期已有五项诊断，新增草案未修订前任状态。上述检查与已获授权的等价 SQL 重构可以独立评审。

## 四、代码基线和复跑

Svc 代码前后分别用私有 Unix socket 临时 PG 执行 `29_dispatch_intent_keyset` 和 `45_workflow_prerequisites` 两个完整套件。基线和候选都实际通过 6 + 28 项、零忽略。首次临时数据库名不满足 suite 指定的名称，修正为隔离库 `svc_prereq_20261029_impl` 后重跑；先前失败不计入通过数。最终基线/候选日志 SHA-256 分别为 `2b488f737e40d997eaece0b22e8e12189f659d37848e6eb4ab0c79f274863de6`、`8f68f9ed6e586d5df47c88e61c1d8b3bb0180fac2352af37ffb870bbf3b53296`。本轮没有性能基准。

Svc 的人工升级还做了一项正常入口实验。在独立导出的 `ad24b56` 上，Agent 通过 HTTP 报「凭据配置过期，原角色可修复，本人没有待决定项」。有权 Owner 调用旧升级入口得到 200，生成一条匹配原 Visit、Case 和命令回执的人工升级事件，Coordinator 列表能读到，原 Agent 后续 ADVANCE 被 AssistanceOpen 拦住。Forum 事件和原 Owner 唤醒各一条待投递，未启动渠道消费者。这验证了必须在源端分流。该诊断用例只应用于临时导出的老基线，命令为 `git apply --unidiff-zero <补丁>`，随后在隔离 PG 运行 `cargo test --locked --offline --test 26_workflow_assistance_http legacy_owner_can_escalate_role_owned_technical_repair -- --exact --test-threads=1`。实跑 1/1，日志 SHA-256 为 `8234972df970e01b487484e5abff84bbd88e1d1c5bd88d06ec9985090338acf6`。[基线实验补丁](../investigations/20261202-technical-escalation-baseline.patch)

Core 基线 `372d5896d130812ec265e7097b62c63f55d4c536`。调用真实授权 handler 和 engine、使用测试 verifier 和隔离状态。两次旧 kick 回 200，分别为 kicked 和 coalesced，产生一次只有 limit=100 的全局 due 读取，零执行尝试。拟议定向端点实得 404。Personal 基线 `35844925442e27a86df20a8966b607e943b1f81b` 的本人决定、批阅证据和工作台测试共 58 项通过；独立重开 SQLite 后，同一事实和选项仅有一条决定及一条事件，派发次数为零。用户主动在稍后区记下本地意向是受支持的，凭该意向不能生成源端升级、解案或恢复事实。

复跑 Lean 4.19.0 的两个模型与 TLC 2.19 的时序实验时，用工作树外的状态目录，每个 TLC 配置单独运行。Safety 和默认配置预期 exit 0；LostDuty/TechnicalGate 预期时序违例，LostReceipt/WrongIntent/WrongAnswer 预期不变量违例，Witness 预期命中刻意取反的可达性探针。核对实际违例名与轨迹，不能把工具报错当成反例。

```sh
lean +leanprover/lean4:v4.19.0 -DwarningAsError=true formal/handoff/DirectedHandoff.lean
lean +leanprover/lean4:v4.19.0 -DwarningAsError=true formal/handoff/DecisionEligibility.lean
cd formal/handoff
java -cp "$TLA2TOOLS_JAR" tlc2.TLC -workers 1 -seed 20261202 -fp 0 -metadir "$(mktemp -d)" -config DurableHandoff.cfg DurableHandoff.tla
```
