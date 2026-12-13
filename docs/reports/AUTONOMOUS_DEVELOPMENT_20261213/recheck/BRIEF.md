# 隔离验收复验补记

## 触发与范围

2026-12-13 上海，合入 [#165](https://github.com/mayf3/svc-workflow/pull/165) 后，用同树程序和原始命令在新目录复算。macOS 的默认临时路径中有一个符号链接目录分量。Lean 编译和表格生成结束后，日志试验的首次登记被拒，检查程序以 `enrollment` 非零退出。复制到项目物理路径下新建的 0700 私有目录后同一程序通过。该反例使 CTR-AD-008 的复现条件需要补正。原演练、既有收据、历史委托和准入边界均保持原样。

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TARGET_REPOSITORY = mayf3/svc-workflow
REVIEW_TARGET_HEAD = 3fa7cd8d5d273fcf0ec3d564448cef740ff6498e
BASE_HEAD = 3fa7cd8d5d273fcf0ec3d564448cef740ff6498e
CURRENT_BASE_HEAD = 3fa7cd8d5d273fcf0ec3d564448cef740ff6498e
ROUTE_STAGE = IMPLEMENTATION
AUTHORITY_ACCEPTED_IN_BASE = YES
GOAL_OR_TARGET = 补齐复验环境与新问题的离线形式化证据
CURRENT_GAP = 默认临时根可能被原隔离检查拒绝，复验说明漏掉必要前提
OBSERVATIONS = 见上文，固定合入树复算中的环境反例
WORKING_GUESS = NOT_APPLICABLE
AUTHORITY_ACTION = REUSE
PRIMARY_AUTHORITY = SVC_WORKFLOW_AUTONOMOUS_DEVELOPMENT_V1@3fa7cd8d5d273fcf0ec3d564448cef740ff6498e
RELATED_AUTHORITIES = Product V17, Architecture v0.4.11, SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1 at BASE_HEAD
IMPLEMENTATION_AUTHORITY = contracts
ATOMIC_SPEC_IMPLEMENTATION_PERMITTED = NO
PLAN_LEVEL = BRIEF
ASSURANCE_LEVEL = DURABLE
EXECUTION_MANDATE = VALID
MUTATION_AUTHORIZATION = VALID
ISOLATED_WRITE_SURFACE = YES
CONTROLLED_RUNBOOK_REQUIRED = NO
SPEC_GAP_DEPENDENCY = NONE
EVIDENCE_REVIEWABILITY = PASS
LIVE_AUTHORITY_GAP = NONE
OWNER_DECISION_REQUIRED = NO
EMERGENCY_STATE = NONE
EMERGENCY_ACTION = NONE
INCIDENT_REFERENCE = NOT_APPLICABLE
IMPLEMENTATION_ALLOWED = YES
MERGE_READY = NO
OPERATION_ALLOWED = NO
NEXT_ACTION = CONTINUE
```

本次工作限定为用户委托的验收复算、发现新问题的 Lean 4 证明、独立审查与本仓受审合并，保留原委托的实施验收结论。[合同](../../../specs/SVC_WORKFLOW_AUTONOMOUS_DEVELOPMENT_V1.md) 的 CTR-AD-001、002、007、008 涉及环境依赖、有效进度、原目标和独立证据。仅在 `codex/verify-autonomy-20261213` 上改本报告及同目录复核材料，全部样本为合成或脱敏决策表。不操作真实任务、身份、权限、网络服务、生产写方、跨仓工作区或运行中的实验，不修改任何组件、旧记录、产品合同、CI 或准入标准。

1. 固定基线及旧实现目录树。修正复现命令，确认经符号链接访问仍被拒。禁止放宽账本目录检查。
2. 用有限向量和明确环境假设检查调度、前次结束、通道、资源与登记。补充证明和合成对照单列。保留独立实验和真实输入的边界。
3. 仅在同树的原证明、回归、补充验证和独立受影响合同审查通过后，按精确头合并一次，复查合入树。出现改变验收定义、实施组件或新产品行为需求时停下补记并重新判断。不得借补记覆盖原始运行。

`DONE_WHEN` 为新检出中上述复验和受审集成可查回。`EXPANSION_TRIGGER` 仅限以上范围出现新的可复现错误。其余生产与业务问题独立记录，不能通过本补记宣告解决。
