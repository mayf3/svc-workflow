# 无人值守与人类求助边界 • 2026-12-12

## Preflight （本地开发与隔离验收）

- TARGET=mayf3/svc-workflow，分支 codex/m5-unattended-actions-20261212。BASE_HEAD=CURRENT_BASE_HEAD=REV_TARGET=`906e4e99a471b1241ba7c21e1b3cb41cf2c4551b`（已缓存 main #156，开发起点）。仅使用本地对象，远端现在的 HEAD 未核对。原检出的分支没有新授权，不在其上实现。
- GOAL_OR_TARGET=在已选择加入的业务求助中，系统自己保管技术问题，只把仍需本人作答的真问题展示为可办。把弱 Agent 的错误建议和实际业务动作分开评估。
- CURRENT_GAP=精确问题与列表的退出条件不同；责任回执的重试、交错与换版可能破坏接单事实。技术分流、等待或完成了本人的答题，不等于已完成业务。先在原实现验证假说。
- STAGE=IMPLEMENTATION，AUTHORITY_ACTION=REUSE。治理采纳在基线上已生效。PRIMARY_AUTHORITY=`docs/specs/SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1.md`，基线已有 accepted 版（408e1a8，blob 3961aae3673d5f2cd7110e0216ea5ad5ac0e31ed）。实现只覆盖 CTR-ADH-002/004/005/006/007 既有读取、保留、技术责任约束，不改变升级主体、创建新的任务或扩大操作权限。产品边界 V15、架构 0.4.9、Owner Obligation Workflows V3、Execution Control V3、Delegation and Escalation Authority V1 与 ADH 的既有组合围栏保持不变。
- RELATED_IMPLEMENTATION=`src/store/postgres/decision_handoff.rs`、对应 HTTP 和事件事务、现有迁移、`tests/49_assistance_decision_handoff_v1.rs` 和 `formal/handoff`。收合可办查询，不合并收件、解案和原任务状态。原键回读、24h 责任与已有写入序列化保留。
- EXPANSION_TRIGGER=新域/新身份/新授权事实、自动执行器、模型或人工作业调度策略、新的外部写入、变更业务口径等走 NEW → docs-first → RE_PREFLIGHT。研究性策略仅作实验，不接入运行时。发现无法由现有权威证明的条件另列缺口。
- EVIDENCE_NEEDED=同一测试在固定基线与修改后的对照，原服务 PG 和 HTTP 行为、原凭证及事务结果、Lean 无占位证明、失效样例、单次启动记录、边界及失败项。
- DONE_WHEN=新增回归的实际结果与合同相符，证据能复算，原始失败和无法证明的业务结论保留。独立审查、合并、真实交付不在本轮内。MERGE_READY=NO，PRODUCTION=NO。

## ExecPlan • CONTROLLED

1. 只读核对这份基线和 lean 底座。为既有 HTTP 夹具补充正反例。用相同输入先观测后修复，逐个缩小触发条件。
2. 用已缓存锁定依赖编译。只运行合成本地身份、进程内 Axum、回环夹具和一次性的私有 PG UDS。禁用宿主数据库默认回退及外网访问。隔离实例随测试结束停止，回滚不触碰真实服务、用户文件和其他仓库。
3. 将底座定理、反例、条件性进展命题与实际实现分层。测试弱提议、重复、停顿、重启、等待和需本人操作。用有界、预先固定的实验完成一次启动到结果的自动核对。故障留底，修复后属于新一轮。
4. 记录代码、开销代理量、观测范围、版本和判定。人工开发、启动和事后复核不计入被测系统的自主工作。任何修节点、追问、提醒、替换结果或手动推进均判当轮无人值守失败。

## Re-preflight • persistence and migration

The paired, unchanged-source PG16 run reproduced 4 stale detail reads, 3 lost/overwritten receipt writes, and 2 unproved custody transitions. No request key is persisted. A comparison with migration files also reproduced the pre-existing 39 vs 43 readiness failure. Same base and target, REUSE accepted ADH §12 (incremental sidecars and key readback), CTR-ADH-002/004/007 and CTR-M5B-009. Implement an additive sidecar for local commits on (R, decisionRevision, requestId), owner provenance on new question revisions, one live-question relation and projection guards. No historical backfill, no new wire identity, no generalized grant. Use the existing publication gate and case lock. Set the expected migration ceiling for this build to the actual last migration without relaxing the existing exact-set readiness rule. Test old rows, mixed writes, replay, rollback and concurrent requests on disposable PG. A source receipt proves local custody only. External operation and permission evidence remain separate. No real migration, cutover or production readiness claim.

## Re-preflight • a second request to the same person

The identical-evidence test recorded HTTP 200, a third revision, two retained answers and a new actionable card. A JSON equality guard rejects that particular counterexample but cannot establish that changed JSON has an independent basis. The previous positive fixture used a literal `{"updated":true}`. It proves the mechanics of a revision only. Per CTR-ADH-002, publication must verify the evidence type/status and an answered revision needs a new substantive basis. REUSE the existing scoped verifier records, four facts and terminal clock guard of CTR-M5B-007, without changing the original decision authority, publication gate or escalation event. The accepted evidenceRefs form and the existing summary field can both carry source locators. A summary by itself cannot create facts. Do not re-issue an earlier used proof as a new decision. Keep the original unsupported JSON as a regression, issue a fresh independent test record for the positive case, and check original receipt and deadline. Existing proof rows and legacy entries are not backfilled. This does not authorize a new provisioning API.

The wider native test plan also exercises the project-pinned ledger and Owner suites. Use one private DB instance per ledger test. The Owner fixture still requires its dedicated namespace and may additionally use the runner's explicit private Unix socket, user and port. Record older-schema failures separately rather than changing the product's accepted rollout rules to make history appear current.

## Re-preflight • 原键重投与接替

在同一 906e4e9 基线上，各 PUT 的 CAS 只知道版本，不能区分重投和同键换语义。HTTP 已有的 Idempotency-Key 解析只在解案使用。按 CTR-ADH-002/007 已接受的原请求绑定与第 12 节增量持久化，先用完全相同的请求做配对，复现后在原事务内以发起人、原案/题和请求键绑定规范请求摘要。重试重验角色、有效性和当前版本。原键重试不得复制业务事实、重置答案、回写早先 PENDING 或续期。保留兼容字段承载的已核实证据引用；仅适用本人问题的后继。不把旧版缺失请求键倒推为有效请求。严格绑定 HTTP 契约意味着使用受管 PUT 的调用者必须提供键，现有域的非受管升级路径不变。

基线另有三项回归漂移。Owner V3 已接受的 `REVIEW` 保留未 opt-in 原语义，将真实 STARTED 请求的合法正例与冲突 intent 的拒绝拆开。升级前使用实际版本 30 的合成数据和原约束，不使用新版写入器向旧表写入。版本 43 的原接单快照要能耐受 44 迁移回滚。旧数据保留未知键；重新分类不允许覆盖旧承担事实。

## Re-preflight • 源承担的证据范围

CTR-ADH-007 与原 TechnicalCustody 对原业务权限有明确前提。已存在的本地证据是受管 Case 出生记录、有效的原请求命令/事件、请求摘要、当下启用的 Owner 或同 Visit 获指派且仍有该域成员权的接手人。本地自承办只接受可定位该案的 sourceAuthorityRef，技术原工单用同一原请求命令 UUID；等待条件应能在原工单支持材料读回，外部任意字符串不提供核验。补非空错案、错命令、错误待查条件、成员被撤销的反例。不引入凭据、外部授权登记、操作执行或外部承担/解除结论。无法重读的引用继续由原方保管。这是本地可核验子集，未定义跨服务通用 locator。

## Re-preflight • 已有案件的分类与技术读取优化

在 CTR-M5B-006 / CTR-ADH-007 下，分类责任取决于出生记录，当前域开关不能把既存的 legacy 案变成 managed。基线的分类 PUT 只核了当前域角色与版本，没有核出生记录。复用已有 escalation::birth 事务查询。隔离测试保持核实原状态、事件与拒绝，旧案升级兼容逻辑不变。

研究控制器另测重复的错误候选。仅在同一层、同一纯验收函数、同一套隔离输入内复用否定判定。现实证据、授权和可见性禁止采用这种缓存；此处不改产品调度器。

## Re-preflight • 同仓前置与运行时验收补查

上一轮 46da7fb 的 Svc 报告列出 22 项遗留失败。这些失败直接改变无人值守的放行、重试和人员提醒。BASE 仍为 #156。按已接受的 PREREQUISITE_ORCHESTRATION_V4（CTR-SWPO-003/006/007/008）、OWNER_OBLIGATION_WORKFLOWS_V3、WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1（CTR-AA-002/004/005/008/009/010）、M5B 新案围栏和现有 V15 / A0.4.9 复核。先复现，不把当前入口、当前转移、当前租户或运行态倒推为历史真值。范围仅限本仓隔离测试、迁移兼容、现有合同的一致性。不得以修测试为由改已接受的合同、跨仓消费者、生产配置、外部权限或操作标准。

当同一活动引用被用于不同的测试原单，分开原单标识，同时保留真正重复的负例。并发观测以持锁会话和 PG 阻塞链为准，仍需两笔真实请求及其业务结果。旧版写入器用同仓 v29/v30 固定对象。测试私库仍要求专用身份和封闭环境。任何受限读面与合约的差异都先记录为 conformance drift，独立复核和真实消费方兼容性未判定前不作上线结论。

## Re-preflight • 受限响应与轮次

实测 `coverage_cleanup` 在恢复准入后先报历史摘要 11 键对 9 键。`2b9eba0` 的 T10 解决了已取消实例被当作在途的问题，同时把两列传播到了受限读面。按照已接受的 `WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1` CTR-AA-002/007/008/009/010、MAP-AA-04、ACC-AA-004、OpenAPI `HistoricalParticipantSummary` 闭集，限定 endpoint 的 historical_participant 序列化，保持原九项和当前节点四项。完整读面、共享内部摘要、原表两列和权限不变。真实取消要另证完整授权视图、拒绝继续推进、受限读面未误加权限。受限摘要无法判定是否在途，跨仓依赖 T10 的兼容性未经审查，不得放行。代码意图和现有合同的冲突需提交复核，不能直接向合同追加两列。

另增加按原根保留轮次的隔离模型与实验，验证有限准入时的进展界和队首阻塞。不在 Svc 引入跨仓调度、登录或抢占服务。

## Re-preflight • 回执和中断过程的一致性

`0ab1418` 的第一轮未改原始记录检查全部通过。其后只改内存副本发现，旧的重放校验仍可接受换交付摘要、改恢复计数、在工作进程内替换原单后重算哈希链、改留出输入种子四种记录。保留第一轮结果及上述审查发现。只加强实验验收，现行产品写入行为和所有权限不变。

要求原始运行可在进程全部退出后，独立从同一测试库以只读连接按原请求找回实例、原 Visit、接单、解案命令、提交事件、提交内容和终态。把外层生成的种子与执行记录、文件、请求、版本和进度逐点核对。加入不一致的负例及可观察性的证明。不得将本地进程链或散列当成主机管理员之外的独立签名。

## Re-preflight • 隔离裁决夹具

`3b69b13` 原生回归到 450/451。`m5_assistance.rs` 首个向量就在独立启动的临时 T7 脚本处超时，验收中止，未进入任务。早先同一症状不应因单独重试消失。对照 CTR-M5B-006..008 与 CTR-ADH-007，旧案 T7 语义仍须原样保留。本次只改本仓测试工具。固定相同字节的脚本，防止每次给原生判定新造可执行文件。保留实际适配器、500 毫秒、所有原向量和错误路径。比较同字节新文件首次调用、再次调用和已固定路径，另用故意超时的进程核对超时不会证明操作已终止。既有退出码 3 的受管和旧案对照仍须通过。无真实远端裁判或权限变化。

## 发布前重审 • 2026-12-12

用户随后单独授权将本次 Svc 改动合入 main 并发布到现有服务。本节限定后续实施与受控操作，前文所记实验仍是非生产运行。PREFLIGHT 继续 REUSE。当前 main 与原 BASE_HEAD 同为 906e4e99a471b1241ba7c21e1b3cb41cf2c4551b。公开分支以此为父，保留原有实验索引及历史失败，脱离仅存在于本机的 Git 对象和工作目录。计划分离复核、修正、重测、受控运行和查回。生产授权不扩至新身份、Grant、域选择、其他仓变更或业务代办。

独立审查对本地候选 a8283146a92bacbef0d731ef66f3506f8c59dd26 的结论为 REVISE。CTR-ADH-002、004、005、007 与 CTR-M5B-009 覆盖以下修正。先用新的三项隔离测试核对原实现，三项均按预期失败（退出 101），修正后同组 3/3 通过（退出 0）。

| 反例 | 首次实测 | 修正及后续门禁 |
| --- | --- | --- |
| v43 初始 Owner A、B 在任时第二版、A 回任再升 v44 | 列表和详情返回第二版，新答复 200 | 首版方可归因原升级，缺发布记录的后继不展示，收件 409。新证据第三版恢复可办，期限和两个旧版本保留。 |
| 第一版由甲答复，第二版改派乙，Owner 处理第一版答复 | 乙拿原键可读 VERIFIED 和 RESOLVED | 在同一数据库快照内把当前人、原请求和答复人对齐。乙对甲的原键仅看到 UNKNOWN 和无关联，真实关联保留。 |
| 只有原案和自述的已有决定 | 无决定凭证仍获 ACCEPTED | 既有本地依据不能证明决定覆盖、有效期和撤销状态。缺失、过期、已撤销或错范围的说法均不能使待接单变为已接单或等待。 |

只处理证据能支持的路径。此版本不引入外部决定权威，不新增跨服务计划或编排。只支持本人类问题后继，非本人空字段撤回问题仍属既有覆盖缺口。历史参与者的摘要必须依 CTR-AA-008 保持闭集。消费者仍须从有权的完整读面判定取消与归档。旧写入器不得作为可继续接单的降级方案。

新增 [Lean 4 命题](model/Readback.lean) 只在所列假设下成立。[真实 PG 测试](../../tests/decision_handoff/rollout.rs) 作为单独分区进入验收。此前 451 项及原新旧对照独立计数。运行、合并和业务完成均须各自查回。

### 复核原请求重放

7043082 的独立复核确认前三项已修正，并在 CTR-ADH-003/004 的同键重放发现来源证明和域资格缺口。对同一修订、答复人、决定、原消息、渠道和请求键改用另一份有效证明，旧判词 200。停用该域后原 GET 已拒绝，原 POST 重放仍为 200。隔离服务反例退出 101。锁内重验域启用，并对比该条原请求的验证方 jti。两次独立确认可共用首份回执，各自须按原凭证重放。同一验证方以 jti 唯一标识一次证明是外部前提，不在 Svc 证明签发方永不重号。修正后四项同跑通过。第四项覆盖凭证变化 409、停用后 404/404、两条验证记录和唯一胜出回执。新增两条 Lean 4 命题与第四项回归纳入最终放行。
