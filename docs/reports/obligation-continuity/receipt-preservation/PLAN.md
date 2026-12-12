# 升级时保护仍有依赖的原执行凭据

## 复查缘由

合并 #161 后，换用真实读者和新的代次分布复查旧执行记录。既有受控演练覆盖代次回退。相同最高代下，仍可能保留归档但两个原查询入口同时失去已结束的肯定回答。现有 `Reader` 省略 `would_discard` 时等同显式否定。在基线上用一个未释放依赖、无转存回执、其余条件满足构造 `VersionTests` 缺省读者，`compatible` 返回真，附加独立的删除风险事实才转为假。此项涉及本仓第二个问题和升级验收。没有证据指明已投产或已有真实误放行。

## 前置判定

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TASK_ID = OC-PIN-20261213
TARGET_REPOSITORY = mayf3/svc-workflow
BASE_HEAD = bac87deb34f6a3c2ba800cdf750134c46d5fa3d0
CURRENT_BASE_HEAD = bac87deb34f6a3c2ba800cdf750134c46d5fa3d0
REVIEW_TARGET_HEAD = bac87deb34f6a3c2ba800cdf750134c46d5fa3d0
ROUTE_STAGE = IMPLEMENTATION
AUTHORITY_ACCEPTED_IN_BASE = YES
GOAL_OR_TARGET = 对未释放原键，在候选可能损害读取能力时拒绝无依据的兼容性结论
CURRENT_GAP = 省略损失分类与已证明无损失共用同一个缺省值
OBSERVATIONS = 上方定点反例，由受控原生差分复核
WORKING_GUESS = 同一高水与留存归档可能掩盖重启后的原键读回失败，需实测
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
EVIDENCE_NEEDED = 先失败后通过的兼容性测试、精确查询对、存档压力和跨版本重启、Lean、原单复验和固定头复审
DONE_WHEN = 证据风险显式区分，命中保守分支，完整回归、独立复审合并与主干校验
EXPANSION_TRIGGER = 改动跨仓、原系统数据、线上宿主、执行许可、权威含义或新增原生能力
NEXT_REAL_ACTION = 在独立检出内修复并执行受控差分
NEXT_ACTION = CONTINUE
```

前置依据沿用[实施规格](../../../specs/SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1.md)第 3 节和[上一轮计划](../PLAN.md)的权威表。主干相对 #160 接受基线的治理和权威没有增量，重新核验治理锁与合并祖先。CTR-OC-001、003、005 的正面验证义务覆盖本次改动。继续验证其余五项关联回归。没有另立可覆盖原权威的恢复接口。

## 本轮交付与边界

```text
MANDATE_ID = OC-PIN-20261213
ISSUER = 本次仓库任务委托人
ISSUER_AUTHORITY = 当前会话针对四个问题的直接委托
ISSUED_AT = 2026-12-13 本次用户指令
VALID_FROM = #161 合入后新增反例已重现并复核基线
EXPIRES_AT = 2026-12-14T00:33:50+08:00 或本项完成、撤销
ACTOR_OR_ALLOWED_ROLE = 本仓受托开发 Agent、Root 集成、独立只读审查 Agent
TARGET_REPOSITORY_OR_SYSTEM = mayf3/svc-workflow
ISOLATED_WRITE_SURFACE = codex/oc-preserve-receipt-20261213 @ BASE_HEAD 与一次性隔离目录
ENVIRONMENT = 本地隔离私库、模拟提供方与本仓同一源分支 PR
PURPOSE = 完成用户要求的旧执行保留、失败恢复验收与新反例证明
ALLOWED_EFFECTS = 受影响组件、测试证明、隔离宿主、本仓证据和集成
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

用户本轮要求对四项问题做实际修复、独立审查合并、跨仓差分、升级失败恢复和新增形式化验证。前一执行记录已于 #161 合入时结清。本记录只对应在随后同一轮验证发现的缺口，所列尝试上限为执行约束。业务动作需要原权威，条件尚未成立。

## OC-PIN-20261213-RUN

1. 分别保留两个受测 Core 版本。它们分别代表已安装的存储语义与对照源码。执行结论仍属原服务，版本高水仍属发行方。测试调用两套原生查询和重启路径。原始关联索引是同源消费者，不把备用索引迁移为独立执行证明。没有持久兼容桥。旧版退役时按实际生产者和消费者重新判定。
2. 开发 Agent 在单独工作树定位默认值风险并增加回归，检查已释放、无风险、未知、正反转存和异键。只在隔离端创建合成尝试和不含业务材料的代次直方图。校验源码与安装字节，禁用网络与原服务目录写入。按高水、原键读回、前后版本及原单可重入逐项比较。不得把测试的肯定答复交回生产。
3. Lean 4 复查压力前提、反例和必要条件。独立读回核查测试分布、每次观测、反例和验收结论。用已接受的同一权威重跑原九组隔离验收和升级恢复，检查作业、回执、故障、欠账和无干预证据。错误须在新隔离运行中复核，不能修改封存结果。
4. 变更仅覆盖本仓本地组件和验证面。执行完成后清退私有试验进程，保留可审查记录。以精确头独立审查、固定主干、重读合并结果收尾。遇到未决条件保持关闭。此处不授予第三方写权、线上启用或人工接管。

## 补充前置复核

两位独立审查者在实施头 `0342e87d52b9e6860b5a51b7d7bef9822081e669` 均给出 REVISE。显式无损可能盖过同键反证，旧读回可以复用于另一次重启。对照只有状态时还可能把终态内部不同结果投影到同一值。这些反例都落在原有正面验证与冲突拒绝义务内。重新核实受控范围、前述权威对象与委托不变。该头的通过结果只用作负对照。

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TASK_ID = OC-PIN-20261213
TARGET_REPOSITORY = mayf3/svc-workflow
BASE_HEAD = bac87deb34f6a3c2ba800cdf750134c46d5fa3d0
CURRENT_BASE_HEAD = bac87deb34f6a3c2ba800cdf750134c46d5fa3d0
REVIEW_TARGET_HEAD = 0342e87d52b9e6860b5a51b7d7bef9822081e669
AUTHORITY_ACTION = REUSE
PRIMARY_AUTHORITY = SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1 @ 1d4ccbe2229ec6d118b482d7d5866a7f65430902
AUTHORITY_ACCEPTED_IN_BASE = YES
IMPLEMENTATION_AUTHORITY = contracts
PLAN_LEVEL = EXEC_PLAN
ASSURANCE_LEVEL = CONTROLLED
EXECUTION_MANDATE = VALID
MUTATION_AUTHORIZATION = VALID
SPEC_GAP_DEPENDENCY = NONE
BASE_IMPACT = BOUNDED
IMPLEMENTATION_ALLOWED = YES
MERGE_READY = NO
OPERATION_ALLOWED = NO
NEXT_ACTION = CONTINUE
```

前述未变字段和 OC-PIN-20261213-RUN 继续适用。核验未释放尝试的冲突，绑定候选、本次重启和其后原生读回。增加重启前、同刻、错候选、错重启、整组重用和同状态异结果对照。在私有演练内把本地修复发起者的原生执行记录带过实际版本读回，核对原键和原判词。不得更换真实存储或创建新权威。
