# 原求助单的责任复核与授权来源导入 · 提案阶段 ExecPlan

本记录只约束 `docs` 提案。产品决定见 [SVC_WORKFLOW_OWNER_FOLLOWUP_V1](../../specs/SVC_WORKFLOW_OWNER_FOLLOWUP_V1.md)，其状态以目标树为准。作者无权验收自己的提案。

## 起点与路由

```text
TASK_ID = OF-20261214-DOC
SPEC_GOVERNANCE_MODE = PREFLIGHT
TARGET_REPOSITORY = mayf3/svc-workflow
REVIEW_TARGET_HEAD = NOT_APPLICABLE
BASE_HEAD = c1f41cab4cdf6ddaf69a4e19cffa4cdc602a03d8
CURRENT_BASE_HEAD = c1f41cab4cdf6ddaf69a4e19cffa4cdc602a03d8
ROUTE_STAGE = AUTHORITY_AUTHORING
AUTHORITY_ACCEPTED_IN_BASE = NO
GOAL_OR_TARGET = 恢复原案责任复查，接通合法的独立来源，交付可独立复核的文档
CURRENT_GAP = 首次投递后缺持久复核与截止接管，Owner 详情缺原命令坐标，独立来源缺导入契约
OBSERVATIONS = OBS-OF-001..003
WORKING_GUESS = 首发受理后原案仍可能开放，见 CLM-OF-001
AUTHORITY_ACTION = NEW
PRIMARY_AUTHORITY = NONE
RELATED_AUTHORITIES = 见提案第 3 节，Svc 各固定于 BASE_HEAD，Core 固定于外部引用版本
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
LIVE_AUTHORITY_GAP = NONE
OWNER_DECISION_REQUIRED = NO
EMERGENCY_STATE = NONE
EMERGENCY_ACTION = NONE
INCIDENT_REFERENCE = NOT_APPLICABLE
BASE_IMPACT = NONE
IMPLEMENTATION_ALLOWED = NO
MERGE_READY = NO
OPERATION_ALLOWED = NO
EVIDENCE_NEEDED = 先完成独立审查与接受，后续固定双仓提交及隔离运行回执
DONE_WHEN = 仅两份文档在隔离分支形成可定位的单一提交并交独立审查
EXPANSION_TRIGGER = 出现新身份、权限、信任根、上层含义变化、生产动作或基线关联漂移
NEXT_REAL_ACTION = 仅起草本仓新增责任复核和来源导入契约
NEXT_ACTION = RE_PREFLIGHT
```

`CURRENT_BASE_HEAD` 钉住本工作树的 `origin/main` 快照，不使用旧的本地 `main` 别名。已核本仓 `AGENTS.md`、共享语法、本地权威索引、Product 入口及 V17、Architecture v0.4.11、提案所列重叠权威与治理路由。首次触发、分类、证据消费、执行围栏与治理子单继续服从原决定。独立的复核轮次与受信导入需要新增决定，故先 AUTHOR，接受合入后再对实现执行新的 REUSE 预检。

## 执行委托和受控作业

```text
MANDATE_ID = OF-20261214-AUTHOR
ISSUER = Root 集成维护者
ISSUER_AUTHORITY = 用户 2026-12-14 第一阶段成对隔离变更指示及 Root 的独立作者分工
ISSUED_AT = 2026-12-14T22:42:50+08:00
VALID_FROM = 2026-12-14T22:42:50+08:00
EXPIRES_AT = 本轮交稿或委托撤回时立即截止，最迟 2026-12-15T22:37:27+08:00
ACTOR_OR_ALLOWED_ROLE = svc_author 文档作者
TARGET_REPOSITORY_OR_SYSTEM = mayf3/svc-workflow
ISOLATED_WRITE_SURFACE = codex/owner-recovery-stage1-20261214 @ BASE_HEAD 单独工作树
ENVIRONMENT = 本机隔离分支，仅本仓文档，无生产连接
PURPOSE = OF-20261214-DOC
ALLOWED_EFFECTS = 仅新增 docs/specs/SVC_WORKFLOW_OWNER_FOLLOWUP_V1.md 及本 PLAN.md，一次本地提交
FORBIDDEN_EFFECTS = 他仓写、产品代码、数据库、发布、外部发送、推送、接受、改写既有权威
EXACT_OPERATION_OR_CLASS = 只读核基线、起草、静态检查、按路径暂存和本地提交、回读
MAX_ATTEMPTS = 1 个提交，提交前允许原稿修订
ABORT_CONDITIONS = 基线或目标漂移、范围外差异、敏感输入、权限不足、提交结果不明
SECRET_HANDLING = 不读不写密钥，不使用业务载荷
LOGGING_AND_REDACTION = 只列权威、命令类别、路径和版本，不带本机私有坐标
RECEIPT_REQUIRED = YES
INDEPENDENT_POST_STATE_VERIFICATION = YES
UNKNOWN_OUTCOME_HANDLING = 只读回查 HEAD 和路径，保留现场，禁止换键重试
DURABLE_NEW_BEHAVIOR = NO
POST_INCIDENT_AUTHORITY_RECONCILIATION_REQUIRED = NOT_APPLICABLE
PRODUCT_AUTHORITY_REFERENCES = 同提案第 3 节
MAY_CHANGE_PRODUCT_CONTRACTS = NO
MAY_EXPAND_SCOPE = NO
SELF_ISSUED_BY_ACTING_AGENT = NO
RUNBOOK_ID = OF-20261214-DOC-RB
EXECUTION_MANDATE = OF-20261214-AUTHOR
EXPECTED_PRE_STATE = HEAD 等于 BASE_HEAD，未暂存其它路径，目标文件不存在
UNKNOWN_OUTCOME_PROBE = git status 与 git show --stat HEAD 对照委托
RETRY_RULE = 提交结果未知不再提交
COMPENSATION_OR_CONTAINMENT = 保留独立分支交 Root，禁止清理他人文件或重置分支
NEGATIVE_POSTCONDITIONS = 代码、原权威、远端、产品与生产环境无变更
```

作业与上表共享角色、目标、环境、效果、上限与终止规则。交稿回执在本次委托会话中给出任务、时间、基线、结果 SHA、路径差分与检查结果，Root 另行读回复核。提交前不预填完成或审查结论。

## 阶段、验证和停止条件

1. 对齐权威和真实入口。先比较 Svc 请求、旧案门禁、消费查询、原始发件箱与 Owner 投影，再与 Core 作者锁定补充字段、同轮幂等及截止策略。跨仓实现与开关保持关闭。
2. 起草下列契约和正反向验收，检查父链、稳定 ID、逆向覆盖、生命周期、敏感内容和仅两份文档的差分。执行 `python3.11 -IB .agents/tools/verify_governance.py --target . --require-accepted` 及 `git diff --cached --check`，前者验证仓库治理采纳。核准单一本地文档提交后交审，不自行接受。
3. 后续阶段取决于独立审查、准确版本接受、合入主干、新的实施授权与受控预检。本计划不授予后续操作权。实施验收须重跑提案 `10 的真实 PG、双端 HTTP、旧版本兼容及故障分支，在途业务由原始回执验收。缺资料保留缺口，触及扩围条件交 Root 重新路由。

## 提案交审

```text
SPEC_GOVERNANCE_MODE = AUTHOR
AUTHORITY_ACTION = NEW
SPEC_ID = SVC_WORKFLOW_OWNER_FOLLOWUP_V1
STATUS = proposed
IMPLEMENTATION_AUTHORITY = contracts
PRIMARY_PARENT_AUTHORITY = SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
EXTERNAL_AUTHORITIES = 见 Spec 头部固定坐标
PLAN_LEVEL = EXEC_PLAN
ASSURANCE_LEVEL = CONTROLLED
DOCS_FIRST_REQUIRED = YES
OPEN_OWNER_DECISIONS = NONE
NORMATIVE_TBD = NONE
PARTIAL_SUPERSESSION = NONE
CONTRACT_COUNT = 7
CONTRACTS_WITH_ACCEPTANCE = 7
AUTHORING_READY_FOR_REVIEW = YES
NEXT_ACTION = REVIEW
```
