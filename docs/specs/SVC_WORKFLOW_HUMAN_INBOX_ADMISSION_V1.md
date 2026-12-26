---
spec_id: SVC_WORKFLOW_HUMAN_INBOX_ADMISSION_V1
title: 本人收件箱准入、原案责任与完整读取
status: accepted
accepted_by: "Codex Root under explicit owner delegation for inbox P0"
accepted_date: "2026-12-26"
accepted_at: "2026-12-26T10:14:15+00:00"
accepted_proposal_head: 4d8d47233b11935544c21e50d6557a9fda94c317
accepted_proposal_spec_sha256: 3cccea95bdddb0aa166ecab8369fdc9c06a06aec6706b7474d69c1062325e57a
independent_proposal_review: "ACCEPT by independent-personal-history after revision"
integration_base: aee0f428deba44e58dbd50f390b0ca944f3ff16a
acceptance_scope: "Effective only on main after independent final-head review. No deployment."
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: aee0f428deba44e58dbd50f390b0ca944f3ff16a
revision: proposal-2
scope:
  - human-inbox-actionable-items-v2
  - current-visit-admission-and-owner-continuity
  - prevention-of-synthetic-human-questions
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V18
  - SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1
  - SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1
  - SVC_WORKFLOW_OWNER_FOLLOWUP_V1
  - SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_12
external_authorities: []
supersedes: []
superseded_by: null
owners:
  - mayf3
---

# 本人收件箱准入、原案责任与完整读取

## 1. 目标

在同一已授权读取快照上，可见项恰好覆盖需要该读者办理的原义务。未通过的求助必须仍能由当前责任人发现和继续办理。动作资格由原写点重新核验。任何读操作都不得创造问题、签字、收件、解案、接续、催办或业务完成事实。

## 2. 范围与非目标

本规范只决定 Svc 对既有统一收件箱的投影、它与求助原案及发布定义的关联、以及绕开原案必要性校验的计时器合成问题如何退出。既有定向问题、答复、审批、节点迁移、原键回执、审计、Owner 责任、治理子单及执行恢复各自保持原权威。不改认证签发，不新增全局角色、业务状态、定时器类别、通知通道或对外写入口。不授权其他仓库、历史数据回填或生产变更。

## 3. 权威和依赖

`NEW / EXEC_PLAN / CONTROLLED / AUTHORITY_AUTHORING`，须先审查、明确接受并合入主线，实施另作 REUSE。父权威均固定于页首基线。继承 Product V18 的 CTR-P14-003、CTR-P18-004 和 Architecture v0.4.12 的 CTR-A48-004。ADH-001..007、M5B-006..009、OF-001..007 约束对原案的一切动作。保留合法旧案出口、原始期限、Owner 工作流及授权栅栏。联验口径见 SVC_WORKFLOW_ASSISTANCE_CHAIN_CONFORMANCE_V1 的 CTR-SVC-001..008，该文无实施权。计时提案 SVC_WORKFLOW_TIMER_ESCALATION_V1 尚未接受，不引用为授权。本规范新增专用只读投影，既有 Agent 路由和 ADH 闭合外壳均不扩展。没有需要本仓代行接受的外部规范。

## 4. 当前状态

STATE-HIA-001。页首基线有专用决定与统一收件箱两条读取路径，校验不一致。公开到本人的条件、计时器造题和全量分页尚缺统一规范。依据 OBS-HIA-001、CLM-HIA-001，限该源码快照。

## 5. 观察

OBS-HIA-001。2026-12-26 在隔离工作树按页首 Git 对象静态核对。`src/store/postgres/human_inbox.rs` 的到期处理、兜底问题生成及列表查询分别涉及计时器、请求旗标和调用者角色。列表先截断再计数。`src/store/postgres/decision_handoff/actionable.rs` 另走当前指定和问答修订。`src/store/postgres/workflow_instance_repository/assistance_transaction/query.rs` 的 OwnerInbox 按当前域负责人查询两种开放状态。未检查任何运行数据。

OBS-HIA-002。同期核对 `migrations/0035_assistance_decision_handoff_v1.sql` 第 14–22 行，指定主键含域和人，不能从域反推唯一收件人。`src/store/postgres/workflow_instance_repository/assistance_transaction/write.rs` 第 189–200 行和 `execution_escalation.rs` 第 343–354 行按案登记 HR，`src/store/postgres/timers.rs` 第 283–286 行仅取消 ARMED。旧案已结算的计时记录可能与新案共用一次访问。旧访问计时路径可取当前受派人代写求助回执，缺少该主体发出的原命令。这些静态反例分别支撑 CTR-HIA-003、004、002。

## 6. 主张与前提

CLM-HIA-001（SUPPORTED，EVD-HIA-001）。现有独立路径可能把未核实的求助展示为本人决定，也可能截掉后续义务。假定同一主库、可信认证、已生效发布权限和真实原始凭据。不能从源码推断已发生过错发、漏发或已部署。

## 7. 证据关系

EVD-HIA-001。OBS-HIA-001 SUPPORTS CLM-HIA-001。坐标、时间、方法和来源同观察，足以确定两条读取及触发路径的差异。未运行的验收不能证明产品符合本规范。

## 8. 决定

DEC-HIA-001。由仓库 Owner 或明确受托维护者裁定。以原义务为不可合并的核算单位，以来源、受众和当前责任决定准入。按用户自报标签放行无法核实必要性。只在页面隐藏不能保证所有消费者一致，也不能保证责任有人接续。

## 9. 契约

### CTR-HIA-001　原案与普通决定

令 R 为域、实例、当前访问和求助案，Q 为 R 与真实升级事件，问题号等于该事件号。MUST 保留原案出生、分类修订、问题修订、指定代次的区别。普通请求与系统策略只开 OWNER_PENDING，不能凭请求或返回策略造题。受管新升级（含 REVIEW）及换版 MUST 在现有写点核对 ADH 与 M5 事实。DecisionPacket 是这些事实的合取，不增加请求字段。

- 同案验收目标及来源、已尝试措施和已核验卡点、无可委派替代、旧决定不覆盖、确需本人新决定。须有对应的独立有效证据及版本，复用 ACCEPTANCE、ATTEMPT_RESULT、NON_COVERAGE、NECESSITY 及当前修订的绑定。
- 明确的命题、可区分的合法选项与后果、可拒绝路径、当前获指定本人和当前 Owner，绑定同一 R、原命令、修订与摘要。空白字段、重复选项、未核得来源或仅有自由文本均不成立。
- 仅有效 PERSONAL_DECISION 可创建受管 Q，条件写、见证、升级事件、问题和通知责任保持原事务与幂等。不满足时不生效，遵循原拒绝和重试规则，不静默改走旧路径。LEGACY 保留 T7 和原显式办理，UNKNOWN 保留原 503 和接管，均不得借此新建受管 Q。

定向列表、单题、答复与统一投影 MUST 共用当前有效的同一问题资格。只认原 Owner 合法升级的事件与命令、同案已核发布依据、当前未答且可用的修订和有效指定。首次发布与合法后继分别核对原生产者与修订发布者。历史缺证不能撤销既有合法责任、期限、原键读取和合法出口，也不得补造见证。发布时短期见证不要求在读取时仍处签发窗口。撤权、换人、已答或失效版本不得以旧缓存、旧签字或其他卡种复活。出现应可办而无法验证的矛盾，拒绝宣称完整，保留原案核对。

### CTR-HIA-002　计时和接办

计时到期、未领取、模型失败、分类不明、技术修复、第三方等待、旧决定覆盖或效果未知均 MUST NOT 单独生成 HUMAN_REQUIRED、Q、兜底选项或本人通知。停用计时器的代写求助、原地转人和补题。保留已有计时结算、HR 发现和原案责任。失效访问不得打开新案。

- 无案时，只有真实获权命令可让求助出生。包括实际当前受派人的显式求助、符合 CTR-SWEC-004 的真实 direct 调度者（workflow.execute 与 GLOBAL_SCHEDULER_READ、实际 ATTEMPTS_EXHAUSTED 或 STALE_LOOP_EXHAUSTED 及原尝试事实），以及已授权的 RETURN 达限事务。不得用计时到期替代耗尽，冒用受派人、Owner 或调度者，伪造原命令、回执、事件或 CTR-SWEC-010 执行证据。沿用原写点的当前访问检查、请求主体、事务、幂等与未结案唯一性。
- 缺合法写者或有效 Owner 时，禁止用孤立新案填补。保留同域、实例、访问、计时原键和代次的持久未接管事实。无案到期仍能从原获权执行视图定位实例、经原 `GET /internal/v1/workflow-execution/timers` 核对状态，并保留原 HR 发现与追踪路径。不得把通知成功当作接手或把计时历史当作原案。重启或恢复授权后，合法主体须可复核同一现行访问并沿原入口接办。已有案时先重发现原案，不重开。已移交、已解除或已失效的缺口不得因旧钟重放复活。

对所有未结 R，原持有人在取得合法接手回执前不卸责。当前启用的 DOMAIN_OWNER MUST 能在原 `GET /internal/v1/assistance-cases/owner-inbox` 和原案详情找到同一 R、状态、责任与下一步。沿原分类、补证、按原键查回、治理绑定或合法解案继续，保留受管专用路径、原轮次、时限和 ownerFollowupGap。禁止以新建孤立记录、只读展示、消息 ACK、超时或移出本人列表代替接手。无有效 Owner 时须保留同域未接管缺口，恢复绑定后新 Owner 能重发现，旧人失权。不得推给本人兜底。已合法升级未解的案件保持原 24 小时责任和旧出口。

### CTR-HIA-003　受众与角色

`GET /internal/v1/human-inbox/actionable-items` 的 v2 是两种只读视图的共同入口。MUST 按已验证 token 类型分流，逐页核对实际主体、域、启用、当前访问及权限。拒绝用查询参数代选读者、跨域授权或身份降级。

- 真人视图使用原 `workflow_decision_human`、`workflow.decision.read` 和必填 `domainId`。只向该域当前启用且获指定的实际 HUMAN 返回属于其指定范围的 decision、signoff、emergency。每一个人项均须将原义务上的域、收件人、指定代次与实际主体及同域 active 的当前指定逐项精确比对。Q 使用原问题指定。无 Q 的两种导航按 CTR-HIA-004 取发布原件。域内可以同时有多名 HUMAN，禁止按成员资格、唯一活跃者、创建者、最近者或查询顺序猜测，禁止广播。撤权后即使同人再授也不能继承旧代次。该入口只增加下述最小投影的读取，不能访问其他 Agent 接口或转移答复权。
- 机器视图使用原 direct 或 OBO 的实际 Agent 主体和 `workflow.read`，仅可读该主体的 creator。允许指定一个域或省略域以遍历该主体获权的原生创建者门。全局协调、调度、普通域成员、Owner 或代办凭据本身都不给看真人项的权限。
- 未认证 401，已认证但缺必要权限或真人指定 403。授权不可核实或读库失败返回非成功，绝不返回伪空列表。一个读者的空集不证明另一读者的空集。原 ADH 列表、答复和精确键授权保持不变。

### CTR-HIA-004　投影分类

仅考虑启用域、未取消未归档、当前非终态访问。MUST 逐项核对同域定义版本、访问、实例及相关开放 R。仅已发布且绑定该实例的不可变节点定义可提供下列声明。请求、实例自报元数据、正文关键字、故障标签和提醒本身均无权指定接收者、故障域或强制签字。

|admission|必要且充分的附加条件|唯一键及呈现|
|---|---|---|
|decision|CTR-HIA-001 的当前可办 Q，且读者与原指定及代次一致|`question:<Q号>`，HUMAN_REQUIRED，保留原修订、提示、选项、后果及获准的最小证据摘要|
|creator|定义为 WORKFLOW_CREATOR、布尔 human_gate=true、surface=personal_workbench，读者同时是创建者和当前受派人|`human-gate:<访问号>`，HUMAN_GATE。列出原节点已发布的真实出边及后果，实际可执行性仍由原写点裁定|
|signoff|当前节点定义的 `metadata.human_inbox` 为 `{admission:"signoff",human_principal_id,designation_epoch,title,prompt}`，标题和明确的本人确认事项均非空，存在同访问未结 R，且该事项由原人工流程办理|`signoff:<案号>`，逐案给出定义中的任务名和待确认事项，不提供猜测的答复选项|
|emergency|节点定义的 `metadata.human_inbox` 为 `{admission:"emergency",human_principal_id,designation_epoch,fault_domain}`，同一未结 OWNER_PENDING 原案自身的 HR 到期未解除，且满足下述计时条件|`emergency:<案号>`，使用固定安全提示，仅给故障分类和定位，不返回原文|

无 Q 时，原案须经其真实请求命令、完成回执与同一 ASSISTANCE_REQUESTED 事件定位到同域实例、其冻结定义版本及实际当前访问节点。节点发布原件将此流程该节点上的上述义务指定给 `human_principal_id`（规范小写 UUID）和 `designation_epoch`（正整数），两者缺一不可。该定义授权不得跨实例定义版本、节点、域或访问借用。不得以仅有自报请求、计时器代写回执或未发布草稿充当原件。受众字段仅用于核验，不随列表下发。原件缺失或指定变化不发给替代人，原责任保留待核。

计时器必须来自同实例、同访问、同执行类别原生登记的当前有效代次。两种时钟分别判定。

- HR_ESCALATION_SLA 的 `target_key` 必须精确等于 `owner-assistance-sla:<当前案号>`。须核对同案出生、原期限确已到达、计时器状态为 FIRED 或 EXHAUSTED，且本案仍在等待 Owner。未到期、单纯内部失败、已取消、已处理、已换案或别案旧钟均不构成该案的紧急条件。即使同访问、同责任人、同故障类，也不得复用 C1 的钟给 C2。
- STEP_SLA 的 `visit-step-sla:<访问号>` 只证明原访问的时限，不能证明哪一个案件到期。它保留 CTR-HIA-002 的发现和接办，不单独准入本人。访问已有 R 时仍只核其自身 HR。不得以历史 FIRED 或 EXHAUSTED 补立新案、转人或补题。

signoff 与 emergency 是已有明确人工责任或受信异常的导航提示，不得产生新的决定、签字或写权限。两者 `kind` 按原案状态为 HUMAN_REQUIRED 或 OWNER_PENDING_ESCALATED，后者不改变 OWNER_PENDING。禁止将有原题的案件降级为提示以绕过撤权、换版或已答。独立创建者门不得因同访问存在求助而误删。故障域仅允许 `auth|identity|delivery|scheduler|storage|network|workflow` 中一个精确小写值；只允许读者在同域同故障类内折叠应急展示，服务端逐案保留全部项、键和到达路径，普通决定、签字和创建者门不参与折叠。已知义务材料损坏时须返回不完整的失败，不能用自拟选项填补。

### CTR-HIA-005　完整读取和兼容性

GET 保留 `domainId`、`limit`（1..200，默认 100），新增非负 `offset`（默认 0）、`snapshotId`。成功页使用 `schema_version="svc-workflow-actionable-items.v2"`、`total_items`（本轮授权后、分页前的全部项数）、`items`、`next_offset`（下一起点或末页 null）、`snapshot_id`（64 位小写十六进制）。按 `item_key` 的 ASCII 升序取连续切片。同一快照每键恰一次，重复键或有义务但不可完整投影时失败。禁止按类别先截断。超范围或非法参数 400。首屏允许无快照，后续页须带首屏快照。以同一读事务建立读者、视图、域范围、有效授权代次和完整有序内容的稳定摘要，每页重核，代次或内容改变、非首缺摘要返回 409 并使整轮作废。权限已失效先拒绝。不得把摘要作为权限或跨次写依据。

每项保留 `item_key,kind,domain_id,workflow_instance_id,workflow_state_version,node_visit_id,title,prompt,options` 并强制 `admission`。定位 ID 为规范小写 UUID。求助项附 `assistance_case_id`。decision 另附 `question_id,source_revision,evidence_summary`，摘要为 ADH 的非空 `sourceType,id` 引用数组。选项使用 `option_id,label,consequence`，creator 另有 `transition_definition_id,transition_effect`。两种导航提示 `options=[]`，均无问题号和修订。仅 emergency 有 `fault_domain`。不得透传原始载荷、任意元数据、身份凭据或跨案证据。存量无效项按原责任读取，禁止未核实的 v1 旁路。

## 10. 验收

各项均需固定候选、输入、命令、版本和脱敏结果。目标环境为隔离真实 Svc、独立 PostgreSQL 新库和临时 JWKS 身份测试服务，绝不访问生产。先离线证明分类、来源绑定、责任保留和逐案覆盖，再实测。测试替身不可证明真实签发链。

|验收|Contracts|Method / Environment|Required evidence|Expected result|Failure condition|
|---|---|---|---|---|---|
|ACC-HIA-001|CTR-HIA-001|隔离库走真实分类、升级、换版与既有问答入口，互换案号、证据、修订及指定，含旧案|逐案请求、原命令及事件、见证、定向读与统一读对照|完整指定问题一次，缺证明拒绝，旧案出口保留|无依据新题、漏题、复活或替人答复|
|ACC-HIA-002|CTR-HIA-002|隔离库无案到期、无 Owner、重启换人、合法受派人请求与调度耗尽、并发重放，检查缺口和原案接办|原计时键、主体、命令、出生、接手者、期限、核对回执和问题数|无权时缺口可发现，授权恢复后同一访问一次出生，原 R 可办|代签、冒充耗尽、造题、无人接办、串案或重复执行|
|ACC-HIA-003|CTR-HIA-003|隔离 HTTP 以同域双指定人分别读取三类真人项，含错配人、旧代次、撤权再授，另测同域和跨域机器、调度者|发布绑定、指定代次、主体类别和脱敏响应|只见原件精确授权集合，撤权和同人再授均不复活旧授权|广播、跨界、身份降级或失败报零|
|ACC-HIA-004|CTR-HIA-004|隔离库四种正例、同域同故障双案、同访问多责任、伪造标记、旧定义、已答题。C1 的 HR 触发后解案，同访问开 C2，先仅有旧 HR 和访问 STEP，再让 C2 本案 HR 到期|定义、原案请求、计时种类与目标、原问题及逐键对照|仅 C2 自身到期才准入其应急项，独立签字和创建者保留，旧案责任可发现|错配、伪题、泄露、误抑制或丢案|
|ACC-HIA-005|CTR-HIA-005|隔离 HTTP 超过页长读至末页，再测同数换案、换版、错误快照与失败|完整独立分母、逐页键、摘要、重启和拒绝记录|一次读轮精确覆盖，不一致须整轮重取|截断、拼页、重复、静默漏项|

## 11. 备选与处置

拒绝以 SLA、请求自报或正文关键词替代事实，拒绝强制所有案件共用一个故障键。原定向办理和 Owner 收件箱保留各自职责。旧统一查询和计时器合成题路径退出执行，继续保留旧凭据与原案责任。

## 12. 迁移、兼容与回退

旧发布版本不要求补造新字段。原合法 Q 仍依 ADH 定向办理，独立原生创建者门仍按 creator 条件发现，两者均不要求新增 `human_inbox` 元数据。无新指定原件时，不得把旧签字或异常猜作授权给某个本人。未结案须经原 OwnerInbox、原案详情、既有协调员和合法人工流程继续办理，受信到期仍保留原 HR 和计时发现。正式切换前 MUST 对每笔存量合法签字和真实紧急义务逐一核对原办理人、可达路径、原键和期限，区分本人可办与待核责任。凡仍需本人但无法证明定向可达、缺接手路径或存量未盘清，阻止切换，不能以过滤后的空集、已退回或测试数据替代查验。此条件不授权访问存量数据或部署。

只允许在消费端识别 v2 且能分别表达缺权限、未取全和空集后协同启用。旧响应不得作为完整 v2 结果。验证失败停止启用新投影，保留原定向与 Owner 路径；禁止回退到按旗标直推、越权读取或合成问题。无清库、回填、权限授予、生产开关或部署授权。

## 13. 待决问题与准备度

```text
OPEN_OWNER_DECISIONS = NONE
NORMATIVE_TBD = NONE
UNRESOLVED_AUTHORITY_CONFLICT = NONE
PARTIAL_SUPERSESSION = NONE
DOCS_FIRST_REQUIRED = YES
ATOMIC_SPEC_IMPLEMENTATION_PERMITTED = NO
```

独立复审已通过提案，受托接受仅限本规范。最终头独立复核并合入主线后生效。业务实现另行验证，未授予部署权限。
