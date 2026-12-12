# 四类原单恢复的治理路径及执行边界

## 路由

2026-12-13 上海。本仓采用规范已在基线生效。委托来自本次仓库任务的发起人，要求“针对这四个问题，把实施 Spec 补齐，走完独立审查和合并流程，让 Agent 自己去修复”，要求无人隔离演练包含升级失败恢复，并以没有问题为生产条件。Root 只承接本仓本事项所需的维护者审查组织、限定接受和合并职责。不得代签 mayf3、外仓、业务审批或发布角色。审查者不能撰写候选，接受须另行做出并经独立终审。该记录仅收紧本次任务，不扩权。

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TARGET_REPOSITORY = mayf3/svc-workflow
REVIEW_TARGET_HEAD = 00ab9a9c9cbe48043aeb04676ebe0a80e6417024
BASE_HEAD = 00ab9a9c9cbe48043aeb04676ebe0a80e6417024
CURRENT_BASE_HEAD = 00ab9a9c9cbe48043aeb04676ebe0a80e6417024
ROUTE_STAGE = AUTHORITY_AUTHORING
AUTHORITY_ACCEPTED_IN_BASE = NO
GOAL_OR_TARGET = 同域原单履约与本地恢复
CURRENT_GAP = 旧案、收件、四槽升级、效果及其原生证据未组成可恢复回路
AUTHORITY_ACTION = NEW
PRIMARY_AUTHORITY = NONE
TARGET_PROPOSAL = SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1
RELATED_AUTHORITIES = SVC_WORKFLOW_PRODUCT_BOUNDARY_V15, SVC_WORKFLOW_ARCHITECTURE_V0_4_9 and Spec section 3 @ BASE_HEAD
IMPLEMENTATION_AUTHORITY = none
ATOMIC_SPEC_IMPLEMENTATION_PERMITTED = NO
PLAN_LEVEL = EXEC_PLAN
ASSURANCE_LEVEL = CONTROLLED
EXECUTION_MANDATE = VALID
MUTATION_AUTHORIZATION = VALID
ISOLATED_WRITE_SURFACE = YES
CONTROLLED_RUNBOOK_REQUIRED = YES
SPEC_GAP_DEPENDENCY = LOAD_BEARING
EVIDENCE_REVIEWABILITY = PASS
LIVE_AUTHORITY_GAP = DETECTED
OWNER_DECISION_REQUIRED = YES
EMERGENCY_STATE = NONE
EMERGENCY_ACTION = NONE
INCIDENT_REFERENCE = NOT_APPLICABLE
IMPLEMENTATION_ALLOWED = NO
MERGE_READY = NO
OPERATION_ALLOWED = NO
NEXT_ACTION = RE_PREFLIGHT
```

初始结论仅指基线。外部事实缺失不得用规格声明补足。CTR-ARCH-040 使两项父权威均须先走 SUPERSEDE。与上表同一基线、计划、保障和门槛，分别以 Product V15、Architecture v0.4.9 为唯一 PRIMARY_AUTHORITY，后继为 V16、v0.4.10。完整保留原正文。新组件没有既有实施权威，以 NEW 单独评审。三者合并前不得开发。新发现的行为要求回到 PREFLIGHT，既有独立调查不授予运行权限。

## 受控任务与运行步骤

```text
MANDATE_ID = OC-20261213-DOC
ISSUER = 本仓用户本轮上述直接指令
ISSUER_AUTHORITY = 仓库任务委托人，仅本仓本事项
ISSUED_AT = 2026-12-13 本轮用户请求，时间以上下文原消息为准
VALID_FROM = 本轮直接委托后
EXPIRES_AT = 2026-12-14T00:33:50+08:00 或本任务提前撤销、完成
MAX_ATTEMPTS = 12 次文档审查轮，至多一次确认合并
ACTOR_OR_ALLOWED_ROLE = Root 限定本仓维护，独立审查 Agent 只读
TARGET_REPOSITORY_OR_SYSTEM = mayf3/svc-workflow
ISOLATED_WRITE_SURFACE = codex/continuity-authority-20261213 @ BASE_HEAD，独立检出
ENVIRONMENT = 本地隔离文档工作树与同仓 PR
PURPOSE = 补齐本次三份权威，保留独立审查与合并证据
ALLOWED_EFFECTS = 三份文档、此记录、生命周期及本仓索引、文档分支与 PR，经终审后合并
FORBIDDEN_EFFECTS = 混入实施、业务命令、他仓写入、生产及授权扩大
EXACT_OPERATION_OR_CLASS = 仅本批文档拟定、审查、接受与同仓集成
DONE_WHEN = 三份权威独立复审后在主干验证可用
ABORT_CONDITIONS = 非目标变动、权限缺失、审查失效、未决阻断或必要验证失败
SECRET_HANDLING = 不接触或输出凭据
LOGGING_AND_REDACTION = 仅记录公开规格坐标和无敏摘要
RECEIPT_REQUIRED = YES
INDEPENDENT_POST_STATE_VERIFICATION = YES
UNKNOWN_OUTCOME_HANDLING = 重查远端原分支、PR 头及主干，不盲推或重复合并
PRODUCT_AUTHORITY_REFERENCES = 见路由与 Spec 第三节
MAY_CHANGE_PRODUCT_CONTRACTS = NO
MAY_EXPAND_SCOPE = NO
SELF_ISSUED_BY_ACTING_AGENT = NO
```

执行委托本身不更改产品合同。只有按治理协议独立审过和明确接受的权威在合入主干后生效。

**OC-20261213-DOC-RUN** 继承以上角色、环境、权威、有效期、尝试上限、允许与禁止面、停止与查回条件。唯一事前状态为上表主干，检查干净隔离树和治理摘要。候选冻结后两路独立核对语义及消费者限制。存在阻断只改相应文档并请求新头复审。接受时只做生命周期和索引更改，核验正文、摘要、反向链接、主干影响及最终头。仅在远端精确头和检查满足后合并。保留前态树，不强推、重置或覆盖其他提交。按 PR 持久记录起止、尝试、结果、独立核查与后态。结果不明只查原坐标。未合入以保留候选隔离，已合入有新问题须另审后继，不改已接受条文。

## 后续计划

1. 本批文档通过后从真实主干重新判定 REUSE、独立实施授权、执行范围和回退点。实施 Agent 与审查 Agent 分离。
2. 独立实施树内逐项完成八个合同。以 Spec 第十节为双向验收表。Lean、真实版本差分、隔离宿主、故障注入和负对照各有独立证据。要求独立读回且无人工推进。
3. 再次核对生产门槛。缺原生凭证、真实宿主、真实授权、版本兼容或出现未解反例时不投产。线上只读原单证据另记，不能把未动原单算作新组件验证。生产动作需要另行受控运行记录。
