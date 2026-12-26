# 本人收件箱 P0 的入口盘点与验证计划

本文件记录 2026-12-26 对 `aee0f428deba44e58dbd50f390b0ca944f3ff16a` 的静态检查和拟执行步骤。它没有实施或生产变更授权。所有坐标相对于该基线。该检查不读取业务记录，不证明线上出现过误发或漏发。

## 隔离提案的预检

本轮目标是把现有多条读写路径连到同一个原义务和受众。产品 V18、架构 v0.4.12 及 ADH、M5B、OF、执行控制 V3、Owner 工作流 V3 已约束原案、职责和原命令。主线缺少统一读者范围、计时器造题退出和按义务无遗漏读取的实施契约。计时器提案没有被接受，联验规范没有实施权。

```text
ROUTE_STAGE = AUTHORITY_AUTHORING
BASE_HEAD = aee0f428deba44e58dbd50f390b0ca944f3ff16a
PRIMARY_AUTHORITY = SVC_WORKFLOW_HUMAN_INBOX_ADMISSION_V1 (proposal)
AUTHORITY_ACCEPTED_IN_BASE = NO
AUTHORITY_ACTION = NEW
PLAN_LEVEL = EXEC_PLAN
ASSURANCE_LEVEL = CONTROLLED
SPEC_GAP_DEPENDENCY = LOAD_BEARING
ISOLATED_WRITE_SURFACE = YES
ATOMIC_SPEC_IMPLEMENTATION_PERMITTED = NO
CONTROLLED_RUNBOOK_REQUIRED = YES
IMPLEMENTATION_ALLOWED = NO
MERGE_READY = NO
OPERATION_ALLOWED = NO
NEXT_ACTION = RE_PREFLIGHT
```

独立审查、授权接受和主线合入后，实施分支以纳入该契约的主线重新预检。需将新的基线、审查头、适用修订和执行回执独立记录。任何扩大写权限、重定义 ADH 既有语义、改变数据模型、签发权限或恢复流程的需求，均先重做权威检查。

## 实施预检与边界

主线 #181 已接受同一 CTR-HIA-001..005。实施基线 `f03e2f5a5a0cf793c7cdc78c9c1dcdea90fdc836` 已含该修订，先证提交 `454bb115110cd0ae6cdc43314228a5c1b925f53a` 的 32 条定理已由 Lean 4.19.0 严格检查。对照实施基线和先证提交，没有新的权威差异。原预检只描述提案阶段。

```text
ROUTE_STAGE = IMPLEMENTATION
AUTHORITY_ACTION = REUSE
AUTHORITY_ACCEPTED_IN_BASE = YES
PRIMARY_AUTHORITY = SVC_WORKFLOW_HUMAN_INBOX_ADMISSION_V1@f03e2f5
IMPLEMENTATION_AUTHORITY = contracts
PLAN_LEVEL = EXEC_PLAN
ASSURANCE_LEVEL = CONTROLLED
EXECUTION_MANDATE = VALID
MUTATION_AUTHORIZATION = VALID
ISOLATED_WRITE_SURFACE = YES
CONTROLLED_RUNBOOK_REQUIRED = YES
SPEC_GAP_DEPENDENCY = NONE
LIVE_AUTHORITY_GAP = NONE
IMPLEMENTATION_ALLOWED = YES
OPERATION_ALLOWED = NO
MERGE_READY = NO
NEXT_ACTION = CONTINUE
```

仅在独立分支实现与隔离验收。保留原受理、原键读取、Owner 专用办理、计时结算和 HR 发现。统一入口停止按旗标、宽角色和伪问题投影，定向读取不接纳计时器代写。上线之前仍要核对旧版义务的实际可达性。下述验收步骤为本次单独测试环境的范围和中止条件，不授权真实业务或部署。

## 按产生与消费路径核对

以 `src/http/mod.rs:84–199,264` 的路由为起点，在 `src` 和 `migrations` 中查找 `workflow_assistance_cases` 的新增、状态迁移、`workflow_decision_questions` 的写入与读取、当前访问产生的门以及所有发现和通知出口。下表路径以 `src/` 为根，`pg/` 代指 `store/postgres/`，`repo/` 代指 `store/postgres/workflow_instance_repository/`。

|入口或出口|基线坐标与事实|需覆盖的反例或保留条件|
|---|---|---|
|主动求助|HTTP assistance-cases → `repo/assistance_transaction/write.rs:46–156` 写 OWNER_PENDING|请求正文、supportingPayload 即使给出紧急标记或选项，也不构成收件资格|
|执行耗尽、达到 RETURN 限额|`http/handlers/escalations.rs:49–65` → `repo/execution_escalation.rs:57,224,615`，`repo/transition_transaction.rs:1014` 复用同一出生路径|二者均只请求 Owner 关注。重放应指向原 R，不能新增本人题|
|访问计时器|`repo/create_transaction/facts.rs:398`、`repo/transition_transaction.rs:848` 设定，`timer_reconciler.rs:359–376` 调 `pg/human_inbox.rs:494–687`|旧逻辑可能用受派人代写。STEP 只证访问缺口，HR 只认 owner-assistance-sla 对应的当前案。无写者时保留发现，恢复后由真实命令接办，C1 终结同访问 C2 不借旧钟|
|自动转人和补题|`pg/human_inbox.rs:310–444,688–865` 含兜底指定、非受管升级、既有案补题，受管分支已有保护|禁止新合成，既有历史记录不回填、不当作合法指定问题，原期限与合规旧出口保留|
|明确的 Owner 升级与 REVIEW|`http/handlers/assistance.rs:181–223` → `repo/assistance_transaction/write.rs:391–446,470–476,547–575` → `pg/decision_handoff/escalation.rs:26–47,95–108,158–172,220–237,310–336`|区分受管、旧案和未知出生。受管路径延续同事务当前指定、独立四项证据和分类核验，不能靠文本自证。旧案依 T7|
|问答、修订和原键|`pg/decision_handoff.rs:666,741,913,1131–1157`、`pg/decision_handoff/actionable.rs:7–24,96,159`、`migrations/0044_decision_handoff_continuity.sql:62–90`|定向列表、单题、提交与统一读核对原发布与后继。已答、过期指定和伪造发布不可重现。保留原键答复和合法接续。既有合法单选项无 DECLINE 仍可 CHOOSE，无权补出 DECLINE|
|创建者节点门|`pg/human_inbox.rs:922–1090` 与定义、实例、实际访问和当前受派人|旧查询可按角色扩大或因同访问有求助而忽略创建者。需验证同访问双义务、同人创建和受派、真实出边|
|统一列表及导航提示|`http/handlers/human_inbox.rs:18–51`、`pg/human_inbox.rs:126–245,1090–1315`|旧逻辑按载荷或到期推卡并先截断后计数。只允许受信定义、当前匹配原案计时器和精确指定人及代次，故障逐案保留，不暴露原文|
|身份与受众|`auth/jwks_verifier.rs:253–282,375,515–564`、`auth/principal.rs:41,105`、`http/handlers/decision_handoff.rs:162,181`|定向真人和机器分读，撤权、异域及无凭据失败应分辨，禁止将一路合法空集当作两路完整|
|Owner 接手、求助方、协调员|`repo/assistance_transaction/query.rs:254–328,360,450–492,498`、`repo/owner_obligation/reconcile.rs:312–314,457–473`|OwnerInbox/详情能找回两种未结原案、治理绑定和接续缺口。requested-by-me 与 human-required 是原有工作视图，无权替本人签字|
|无案发现与即时故障|`http/handlers/workflow_timers.rs`、`pg/timer_projection.rs:204`、`pg/workflow_instance_repository/execution_unrunnable.rs:215` → `pg/outbox.rs:201`|原执行视图和按实例计时读取保留追踪，快速不可运行报告也可生成 HR 唤醒，不授权本人卡或替人签收|
|观察与状态护栏|`forum_sync.rs:1282–1309` 留有历史事件措辞，`pg/responsibility_worker.rs:101`、`repo/query_dispatch_intents.rs:131,183` 和 `pg/admin_recovery_repository/event_replay.rs:488,595` 读取状态|事件镜像、后台调度约束、历史重放均不创建新的个人决定或签收回执。核验不得通过论坛或外部通知实发|

## 离线证明的适用范围

在仓库根用 Lean 4.19.0 执行 `lean -DwarningAsError=true formal/human_inbox/Admission.lean`。模型中身份、发布、命令与证据的真实性是一致读的输入。它不证明 SQL 已取得这些事实，也不把历史覆盖、真实授权、摘要实现或后续办理的活性当成推论。

|契约|主要定理及集成必须再核的部分|
|---|---|
|001|managed_write、reject_other_case、prior_single_choice、no_stale_question。真实事务须再核原命令、四项证据、选项和修订|
|002|clock_cannot_impersonate、no_owner_no_birth、recovery、no_parallel_case、rejected_stays_actionable。持久状态、发现和实际接续另验|
|003|same_domain_other_person、regrant_does_not_restore、original_and_gate_survive。双读和代次由鉴权和发布数据绑定|
|004|no_clock_reuse、step_never_admits、exact_admission、no_loss_no_spurious、unique_group、alerts_keep_both。逐案投影和故障文案另验|
|005|incomplete_never_zero、repeated_key_fails、no_mixed_cut、equal_count_is_not_a_generation、round_covers_every_row。假设排序固定、摘要精确绑定读者和整份结果|

## 执行计划与停止条件

1. 离线模型分别表达写点事实、读者、原案接续、同域分组和单轮分页。先验算错误案例和正例。证明只涵盖给定的权威事实，实际取证和鉴权由集成验收检验。
2. 确认新基线含已接受的全部契约，检查凭据分流、已有测试和触发器。保留条件写、原回执、旧案出口及恢复职责，移除计时合成与旗标准入，覆盖缺人和换人。
3. 从受信原件建立读视图，在同一读事务核对受众、原案、版本和所有项目。核对两种读取及详情、修订和答复的一致性，拒绝拼接不同代次。单测和真实 HTTP 均需有正反例。
4. 分别执行 ACC-HIA-001 至 005 及原 ADH、Owner、M5、执行控制回归。独立按合成原件逐键点算期望，另测跨案、同数换案、撤权、错误参数、盲重放和重启。不得根据被测列表自身推导期望分母。
5. 只接受同一固定候选、同一运行内完整证据，分别标注离线证明、数据库事务、HTTP、跨仓联验及尚未验证部分。复核或验收未通过，保留原路径，不合并、不发布。

## 隔离 PostgreSQL 和临时 Auth 的验收做法

- 后续获准验收时，运行脚本只服务于一次本地候选。新建权限受限的临时目录和 PostgreSQL 16 数据簇，使用本机独立空闲回环端口、私有套接字目录与临时凭证。调用 initdb、pg_ctl 后检查连接的 data_directory 和端口匹配本次新簇，任一不符立即中止。禁止继承真实连接串、默认 5432、已有集群、环境配置文件或业务数据。
- 显式给本次子进程注入 TEST_DATABASE_URL，避免 `tests/common/mod.rs:301–309` 的默认回退。沿用 `tests/49_ssot_phase0_sla_and_human_inbox.rs:46–98` 的 UUID 新数据库与迁移方式。单独核对迁移全部成功后才造合成域、用户、受派人、定义、事件与证据。绝不在共享库上执行测试清理。
- 复用 `tests/common/mod.rs:32–159` 的 MockJwksServer 和 direct、OBO，配 `tests/49_assistance_decision_handoff_v1.rs:45–80` 的测试签发方式，私钥和 token 仅驻测试进程。让真实 Svc 路由和鉴权栈监听临时回环端口，生成独立客户端，走实际 HTTP；单进程 oneshot 单列为集成测试。外部投递、Forum、真实执行者和真实 Auth 均不调用。模拟签发不能证明线上签发链。
- 每项有一个初始尝试，网络结果未知先按原键核对，另一个已标识的重放只用于幂等验收。启动失败、端口占用、库身份不符、迁移出错、越界连接或断言不符均停止该轮。仅记录候选、命令、版本、合成键、状态码、逐键断言和退出结果。不得打印认证材料、原始日志或完整 DSN。清理仅终止本次持有的临时进程、停止本次独立簇、删除本次验证创建的临时目录。失败不得转用已有实例重试。

### 可复跑的合成验收

在独立归档根目录执行 `python3 -IB formal/human_inbox/accept.py`。PATH 需要直接包含 PostgreSQL 16 与已安装 Rust 工具链的 bin 目录，CARGO_HOME 指向已备好锁文件依赖的离线缓存。脚本不继承连接串和常用服务配置，仅启用 68 号套件的七项测试。普通 cargo test 默认跳过这些依赖独立簇的用例。每个用例启动临时签发替身、隔离数据库和真实回环 HTTP 处理器，所有结束后停簇。旧版本生成的定时器记录还需单独以旧写者和新读者复验。

追加的历史兼容证明检查旧版时钟产生的重复字段、独立凭据、原责任及混合列表。读兼容仅作用于有来源见证的旧案，不能为旧模板补出一个可答问题，也不改原始数据。
