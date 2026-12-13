# 旧案跨真实数据库版本的隔离补测

## 病例与边界

在 #162 合入后复查历史前提。现有 `native/driver.rs` 和 `native/read.sql` 连接 `workflow_m5_case_births`，`bindings.py` 固定已证明的 `LEGACY`。新建未托管与未证出生是不同的事实。已有四单投影没有证明两类情况的动作等价。

本地私库反例先在 `bec3aebe5f11aa6545ab957b554791a8adabc291` 以真实 35 次迁移建立四个受控求助。用新读者遇到第 42 次迁移的未提交同名关系冲突。41 次成功，42 未生效。旧迁移集合被 SQLx 拒绝，解除实验锁后自动升至 44。原键和访问不变。当前作用域下仍能合法解案，升级给人消失且请求返回 503。事后配置不能替代出生行。未观察到生产迁移故障，不能用本实验推断历史失败原因。

## 前置判定

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TASK_ID = OC-PAST-20261213
TARGET_REPOSITORY = mayf3/svc-workflow
BASE_HEAD = 1596b0d531cc0be195e8c93e20372707e3e30c30
CURRENT_BASE_HEAD = 1596b0d531cc0be195e8c93e20372707e3e30c30
REVIEW_TARGET_HEAD = 1596b0d531cc0be195e8c93e20372707e3e30c30
ROUTE_STAGE = IMPLEMENTATION
AUTHORITY_ACCEPTED_IN_BASE = YES
GOAL_OR_TARGET = 在旧版本实际建案，同一私库自动处理升级失败，按生时证据区分补救路径和原任务验收
CURRENT_GAP = 既有新案对照必有出生行，不能覆盖升级后原案没有出生事实的路径
OBSERVATIONS = 上方定点反例，由受控原生差分复核
WORKING_GUESS = 同一节点和持有人在不同出生事实下可选动作不同，补救和续跑仍需分别验明
AUTHORITY_ACTION = REUSE
PRIMARY_AUTHORITY = SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1 @ 1d4ccbe2229ec6d118b482d7d5866a7f65430902
RELATED_AUTHORITIES = Product V16 @ a84520bf8b300849ec4da194c6cfea7e815fd38d, Architecture v0.4.10 @ 65ff4ae53f12b393a1de78f1d2d821d64b3c0212, 上述规格第三节固定权威
IMPLEMENTATION_AUTHORITY = contracts
ATOMIC_SPEC_IMPLEMENTATION_PERMITTED = NO
PLAN_LEVEL = EXEC_PLAN
ASSURANCE_LEVEL = CONTROLLED
EXECUTION_MANDATE = VALID
MUTATION_AUTHORIZATION = VALID
ISOLATED_WRITE_SURFACE = YES
CONTROLLED_RUNBOOK_REQUIRED = YES
SPEC_GAP_DEPENDENCY = NONE
EVIDENCE_REVIEWABILITY = PASS
LIVE_AUTHORITY_GAP = DETECTED
OWNER_DECISION_REQUIRED = NO
EMERGENCY_STATE = NONE
EMERGENCY_ACTION = NONE
INCIDENT_REFERENCE = NOT_APPLICABLE
BASE_IMPACT = BOUNDED
IMPLEMENTATION_ALLOWED = YES
MERGE_READY = NO
OPERATION_ALLOWED = NO
EVIDENCE_NEEDED = 旧版本原始建案、失败与恢复读回、受理和升级拒绝、合法补救、原单全链路结果、差分和 Lean
DONE_WHEN = 分清两类原案，失败后同库独立核对，正反组整批与模型复验，精确头独立终审和合并读回
EXPANSION_TRIGGER = 改动跨仓、原系统数据、线上宿主、执行许可、权威含义或新增原生能力
NEXT_REAL_ACTION = 在独立检出内修复并执行受控差分
NEXT_ACTION = CONTINUE
```

前置依据沿用[实施规格](../../../specs/SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1.md)第 3 节和[上一轮计划](../PLAN.md)的权威表。主干相对 #160 接受基线的治理和权威没有增量，重新核验治理锁与合并祖先。CTR-OC-001、003、005、006、008 的正面验证义务覆盖本次改动。继续验证其余三项关联回归。没有另立可覆盖原权威的恢复接口。

## 本轮交付与边界

```text
MANDATE_ID = OC-PAST-20261213
ISSUER = 本次仓库任务委托人
ISSUER_AUTHORITY = 当前会话针对四个问题的直接委托
ISSUED_AT = 2026-12-13 本次用户指令
VALID_FROM = #162 合入后新增反例已重现并复核基线
EXPIRES_AT = 2026-12-14T00:33:50+08:00 或本项完成、撤销
ACTOR_OR_ALLOWED_ROLE = 本仓受托开发 Agent、Root 集成、独立只读审查 Agent
TARGET_REPOSITORY_OR_SYSTEM = mayf3/svc-workflow
ISOLATED_WRITE_SURFACE = codex/oc-upgrade-history-20261213 @ BASE_HEAD 与一次性隔离目录
ENVIRONMENT = 本地隔离私库、模拟提供方与本仓同一源分支 PR
PURPOSE = 完成用户要求的旧案补救、跨版失败恢复验收与新反例证明
ALLOWED_EFFECTS = 测试证明、隔离宿主、本仓证据和集成
FORBIDDEN_EFFECTS = 对真实原单干预、改写外仓或生产、用户代答、发外部业务消息
EXACT_OPERATION_OR_CLASS = 补充修复、差分、隔离复验、独立审查与本仓集成
MAX_ATTEMPTS = 本补充项最多 16 轮完整复验，单次固定头确认合并
ABORT_CONDITIONS = 扩权、证据冲突、外部效果风险、基线改变或阻断未解决
SECRET_HANDLING = 仅合成键和可公开结构，禁止真实凭据和任务数据
LOGGING_AND_REDACTION = 源输入哈希、聚合和隔离受控读回
RECEIPT_REQUIRED = YES
INDEPENDENT_POST_STATE_VERIFICATION = YES
UNKNOWN_OUTCOME_HANDLING = 查原键与同一意图，冲突或不可知不得复写
PRODUCT_AUTHORITY_REFERENCES = 同上
MAY_CHANGE_PRODUCT_CONTRACTS = NO
MAY_EXPAND_SCOPE = NO
SELF_ISSUED_BY_ACTING_AGENT = NO
```


## 相邻权威与收敛

- 复查 [委派与升级规格](../../../specs/SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1.md) `CTR-M5B-006`，对象 `eba869e1f0a83ef1688b4f4e8f1b335213ed019b`，以及 [决策交接规格](../../../specs/SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1.md) `CTR-ADH-007`，对象 `3961aae3673d5f2cd7110e0216ea5ad5ac0e31ed`。权限仍由 Svc 核验。日期、迁移序号、当前开关及指定主体都不产生托管授权。未证明出生不剥夺已有合法解案路径。
- RETAIN 三类原案观测，生时已证未托管、生时已托管、缺证。原案、访问、动作和提交权威均归 Svc。Core 保留执行和续跑权威。旧库只作隔离版本输入，目的在复现早期消费者。新增测试不建立新权威。不存在生产兼容桥、历史补写或永久模型副本。
- 复用主线私库看守、图定义、原始发起、跨域核验、独立 SQL 和封存机制。旧代码需使用私库套接字和测试目录适配，仅改测试端。旧二进制只能在新建私库运行，前身样本持续作为反例。旧版接替不得越过较高的迁移水位。

## OC-PAST-20261213-RUN

1. 固定生效基线及前身，逐份核验离线构建输入。每次用新建私有 PostgreSQL、专用角色、仅 Unix 套接字和已有测试桩，禁止生产连接与任意外部地址。控制器负责退出清理。保留原测试作为独立基准。
2. 先实际提交原求助，固定原生请求、工作流、案、访问、派发和持有人。试验事务暂占私库关系名，在未改动的迁移上复现锁超时，核对已提交前缀和失败事务原子性。考察旧读者、正确续升和幂等复查。保持同一库、同一批原单，不能靠重建绕过失败。
3. 独立核对当前职责、两种时间下的动作集合、被拒操作、旧案补救及未自动发问。两域分别跑历史缺证和隔离条件齐备的全链路，复验已有正反组，比较原单目标、升级行为和欠账。运行输入、权限和失败位置事前封存，不中途补条件。证明和差分须包含错误归属、错原键、失败后错误续行等负对照。
4. 本项是同一直接委托下的新发现。只改本仓试验、证明、交付记录和计划。禁止改服务和生效权威，禁止投产和生产业务干预。完成后按固定头独立复审及合并，再从远端复核。目标签收和正式准入另计。

### 复查后增加的反例

同一基线、代码权限和运行预算内，CTR-OC-001、002、003、008 已要求原键、跨案预算和完整验收。以下补测只改变隔离检查器与证明。原生求助、解案、重读和迁移均使用已有能力。

1. 独立审查复现跨根替换派发与授权视图、删除成功命令或在挂起组插入命令仍误报通过。须按原图和独立 SQL 还原每个作用域，按预定授权与观测顺序重建进程记录。用 Lean 和实际检查器比较正反例。丢应答控制的允许例外不能进入整批。
2. 只读复查出现旧案已解、原访问未动、原执行者新求助，四个开放案的出生事实已不同。先在原版本和同一隔离库复现旧案到新案，再核单独的案出生、实例托管、实际受理和交付。拒绝把新案当新原单、旧案授权当现案授权、版本递增当交付。保留全旧与全新对照。不得从缺字段推定授权、原因、本人参与或未发生效果。
3. 现场只读投影按原始四个完整根键另行核账。先冻结差分预期再运行，全旧对照不能充当当前混合组。任何跨读变化按观察时点分开记录，不拼接为原子事实。验收条件及禁止效果沿用上文。
4. 实施头 `5bdd759425630263c17eae5d7337eb613091b406` 复审发现替换新案事件号为原有提交事件号并重算摘要仍获通过。按已有数据库主键分命令与事件核验所有已见独立事实，重复读取同一事实只计一次。重算后也要拒收。按 CTR-OC-001、003、008 对照内核模型、原生读回与变异。
5. 委托人明确要求启动者消失后仍能推进。补一项隔离宿主控制。受控入口只登记固定批次并退出。新会话在确认启动者退出后才能开始，无交互输入、控制管道、平台连接或系统任务注册。保留分批、失败注入和上限。固定批次自行取件、调用既有宿主、核验并落盘，外层只读。切断启动态与执行业务，独立读回退出、亲缘、顺序、输入、原单和逐项结果。未验证或中断即不准算通过，不据此推定无人常驻、整机重启、无许可业务或线上投产。新增项限验证 CTR-OC-002、005、008 的宿主假设，未增加服务能力、外部操作或重试预算。
