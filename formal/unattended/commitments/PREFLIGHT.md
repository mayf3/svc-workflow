# 自动核账和原任务履约的变更边界

本目录只交付调查记录、证明与隔离实验。调查复用本仓既有验收语义，按 REUSE / BRIEF / ROUTINE 定位，目标为复算已发布版本、给出可推翻的反例和上线前尚缺的证据。只写本研究目录、私有证据与临时测试产物，不修改服务、治理、原验收测试或 CI。

以下判定仅针对给在役服务增加持续履约行为。验证程序不注册生产入口，不触发生产命令。证据归属到同一基线，生产操作需要另列执行范围。

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TARGET_REPOSITORY = mayf3/svc-workflow
REVIEW_TARGET_HEAD = 00ab9a9c9cbe48043aeb04676ebe0a80e6417024
BASE_HEAD = 00ab9a9c9cbe48043aeb04676ebe0a80e6417024
CURRENT_BASE_HEAD = 00ab9a9c9cbe48043aeb04676ebe0a80e6417024
ROUTE_STAGE = AUTHORITY_AUTHORING
AUTHORITY_ACCEPTED_IN_BASE = NO
GOAL_OR_TARGET = 每个原任务最终有可复核交付，保留需要本人决定或无法判断的真实欠账
CURRENT_GAP = 开放求助未必被正式受理，历史责任可只续租，技术终态与业务验收分离
OBSERVATIONS = 已冻结图的单步和整图测试，真实 Svc 的独立库读回，Core 的隔离任务库读回，生产只读截面
WORKING_GUESS = 承接方缺乏跨边界材料和有效权限是本批部分原单的决定性原因，尚未排除其他合法渠道
AUTHORITY_ACTION = NEW
PRIMARY_AUTHORITY = NONE
RELATED_AUTHORITIES = SVC_WORKFLOW_PRODUCT_BOUNDARY_V15, SVC_WORKFLOW_ARCHITECTURE_V0_4_9, SVC_WORKFLOW_EXECUTION_CONTROL_V3, WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1, SVC_WORKFLOW_WORK_ELIGIBILITY_PROJECTION_V2, SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3, SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1, SVC_WORKFLOW_GOVERNANCE_CHILD_RETURN_V2, SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1, SVC_WORKFLOW_ANCHORED_SUCCESSION_AND_DELIVERY_V1 @ BASE_HEAD
IMPLEMENTATION_AUTHORITY = none
ATOMIC_SPEC_IMPLEMENTATION_PERMITTED = NO
PLAN_LEVEL = EXEC_PLAN
ASSURANCE_LEVEL = CONTROLLED
EXECUTION_MANDATE = INVALID
MUTATION_AUTHORIZATION = INVALID
ISOLATED_WRITE_SURFACE = YES
CONTROLLED_RUNBOOK_REQUIRED = YES
SPEC_GAP_DEPENDENCY = LOAD_BEARING
EVIDENCE_REVIEWABILITY = PASS
LIVE_AUTHORITY_GAP = DETECTED
OWNER_DECISION_REQUIRED = YES
EMERGENCY_STATE = NONE
EMERGENCY_ACTION = NONE
INCIDENT_REFERENCE = NOT_APPLICABLE
BASE_IMPACT = RELEVANT
IMPLEMENTATION_ALLOWED = NO
MERGE_READY = NO
OPERATION_ALLOWED = NO
EVIDENCE_NEEDED = 新的履约责任归属、配对的 Core 处理权、旧案逐项合法入口、真实权限和收件回执、受控上线与回滚见证
DONE_WHEN = 候选研究有独立复算、负例和边界。产品验收要求原任务清单守恒、业务证据匹配和影响核清
EXPANSION_TRIGGER = 任何在役服务新行为、旧案改写、跨仓变更、发布或调度操作
NEXT_REAL_ACTION = 以本地验收表起草跨边界的承接和核账契约，独立审阅并接受后在包含该契约的基线上重新判定
NEXT_ACTION = RE_PREFLIGHT
```

2026-12-12 23:15（上海）核对 `origin/main`，仅比原基线 `6ba73344cb572ccdff78e2bf5221cba350fb7002` 增加 `formal/evidence_obligations/` 三个研究文件，生产源码、测试和治理文件无差异。下游二进制验证仍对准原部署的源提交，补入主干责任验收定理。引用底座从 `3a3d073` 前进到 `0c1bffe2c55afabe1510b20a53f4147d6a2d50da`，包含新的 `Agent.Readback`。未改写底座。

治理锁 `.agents/governance.lock.json` 的 SHA-256 为 `5f5e04118f24c617afa832a4c24d357c5aa7a95692290ec6946c320cddb40511`。接受新行为是一次产品决策，不能据此给四个具体任务都发人工问答。

- [授权动作 V1 CTR-AA-008 与 MAP-AA-04](../../../docs/specs/WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1.md#L329) 保持历史参与者的受限字段集。查重试验分离到真实域负责人视图，不更改受限授权，不将历史摘要当成活动状态证明。调用者对受限字段的错误推断属于使用偏差。
- [执行控制 V3 §7](../../../docs/specs/SVC_WORKFLOW_EXECUTION_CONTROL_V3.md#L423) 中的 CTR-SWEC-006 要求正式队列排除开放求助。V4 仍是提案。修正既往诊断中引用 V4 的版本号，保留原证据原文。列表计时结果、原执行资格、协助处理资格是三种事实。
- [Owner V3](../../../docs/specs/SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3.md#L245) 在请求时按精确版本选择受理。[§10](../../../docs/specs/SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3.md#L419) 把自动换人、任意发布和递归治理列为延后项。[CTR-M5B-006](../../../docs/specs/SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1.md#L156) 在旧案出生未知时保留原有合法处置，不得补造升级。新机制若改变既有决定，必须对受影响的完整权威做 SUPERSEDE 并再次 PREFLIGHT。这里 NEW 仅指尚无统一负责方的原任务证据和跨系统履约保证。
- [产品 V15](../../../docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V15.md#L35) 的接替和交付限于明确纳入的修复及指定交付范围。旧求助、实际平台发布和修改其他服务的任务库均无通用自动纳入规则。独立核账应复用现有责任记录、原操作键和接收凭证，不新建一个与它们竞争的可写状态源。原任务和残余效果需分开计量。
- 变更计划先冻结旧案原始绑定与受理分母，按条件选唯一责任人，证明接替不丢账、失败不重放、权限不扩大，再由受控试点验证原任务交付和延迟。旧消费者切换后移除把计时状态直接用于派发的规则。只读兼容视图保留，不能把临时映射变成第二个授权入口。
