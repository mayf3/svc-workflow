# 发起会话退出后的自主开发演练

## 授权与复核基线

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TARGET_REPOSITORY = mayf3/svc-workflow
BASE_HEAD = cc8d6366745070a9398649b0596835223076c37f
CURRENT_BASE_HEAD = cc8d6366745070a9398649b0596835223076c37f
REVIEW_TARGET_HEAD = cc8d6366745070a9398649b0596835223076c37f
ROUTE_STAGE = IMPLEMENTATION
AUTHORITY_ACCEPTED_IN_BASE = YES
GOAL_OR_TARGET = 缺席条件下的独立开发、恢复和原生验收
CURRENT_GAP = 主干仅包含约束及既有闭集搜索
AUTHORITY_ACTION = REUSE
PRIMARY_AUTHORITY = SVC_WORKFLOW_AUTONOMOUS_DEVELOPMENT_V1
AUTHORITY_REVISION = sha256:e09e0c6261a51df5dbcdd253a0d50f9097da56e0282780f6acb08c3e9a89d596
RELATED_AUTHORITIES = Product V17, Architecture v0.4.11 and Spec section 3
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

仅对隔离实施判定。已核 #164 精确主干树和本仓采用状态。[实施权威](../../specs/SVC_WORKFLOW_AUTONOMOUS_DEVELOPMENT_V1.md) 的八项均适用。保留 OC、旧工作流和原生写者的全部行为，保留前版测试二进制作为升级起点和迟到写负对照，无生产桥、迁移或退役。执行端的原始模型任务和本仓实现测试基础设施的工作分开记账。

## 受控委托 AD-20261213-IMPL

```text
ISSUER = 本仓任务发起人，本次直接委托
ISSUER_AUTHORITY = 限定本仓及本事项
ISSUED_AT = 2026-12-13 本轮用户原请求
VALID_FROM = 直接委托且上述权威合入主干后
EXPIRES_AT = 2026-12-14T12:55:31+08:00 或更早撤销或任务结束
MAX_ATTEMPTS = 每一封存轮发起一次，单轮最多四次模型生成，最多十二轮完整隔离验收，至多一次本批确认合并
ACTOR_OR_ALLOWED_ROLE = Root 负责本仓工装和核查，独立审查者只读，隔离开发者独占新程序生成
TARGET_REPOSITORY_OR_SYSTEM = mayf3/svc-workflow
ISOLATED_WRITE_SURFACE = codex/autonomous-development-20261213 @ BASE_HEAD 与其私有隔离区
ENVIRONMENT = 本地无外部网络的测试负载、私有数据库、同仓 PR
PURPOSE = 让系统在没有发起会话的情况下完成原目标，验证失败恢复
ALLOWED_EFFECTS = 实施和回归、私有演练、脱敏报告、独立审查后同仓合并
FORBIDDEN_EFFECTS = 真实身份与外部业务操作、他仓写入、部署、运行中人工推进和更换验收目标
EXACT_OPERATION_OR_CLASS = 八项合同内的独立实施、受限本地运行和受审集成
DONE_WHEN = 八项可独立核对，同轮原单完成，独立审查后核对合入树
ABORT_CONDITIONS = 越权、隔离失败、身份或基线变化、验收失败、未解反例、失去必要证据
SECRET_HANDLING = 测试不继承凭据，只用本地合成身份
LOGGING_AND_REDACTION = 私有区保存运行证据，公开仅摘要与可复核命令
RECEIPT_REQUIRED = YES
INDEPENDENT_POST_STATE_VERIFICATION = YES
UNKNOWN_OUTCOME_HANDLING = 暂停该动作，查回同键和原生产者，禁止盲重发
PRODUCT_AUTHORITY_REFERENCES = 见上表
MAY_CHANGE_PRODUCT_CONTRACTS = NO
MAY_EXPAND_SCOPE = NO
SELF_ISSUED_BY_ACTING_AGENT = NO
```

## AD-20261213-IMPL-RUN

继承上述角色、允许面、期限、尝试上限和停止条件。检查干净基线、版本和工具。编译 Lean 4.19.0，逐一审计依赖。固定原仓库输入并核对每个摘要。对接单、授权、预算、效果未知、旧写者和验收证据做正反对照。每次实施或合并前核对状态，保持原工作树不动。发生阻断保留原始轮次，新增反例、证明及回归后重新封存，禁止续写原运行。证据不明不得投产。

1. 启动前固定任务生成和验收协议、所有可执行输入及版本。发起器退出，独立观察者只负责环境生命周期、预登记的中断及见证，不能生成补丁或替代开发链。通过唯一的原生初始化产生一件随机原单，立即锁定。目标是按变更后的交接数据恢复绑定并完成这件原任务，业务边界为同一原生测试服务。
2. 保留授权输入和库版本。穷举完整原目录并见证缺口。由原控制器处理精确命令。开发者在隔离区内以本地模型独立生成程序。新程序必须影响原交付。不得在提示中放答案。封存后的模型可见输入仅限公开接口、示例及事先约定的失败类别。
3. 停止正在工作的开发链进程。由独立路径核实终止和原状态，持久恢复。注入真实升级中断、回执丢失、四项组合试用失败，保留高水位并重新验证。只有事先封存的自主恢复属被测行为。人、发起会话或计划外的补救均判失败。
4. 独立核对进程退出、精确源与实际读取、盲测及消融、原访问提交关联和下游状态。保留失败记录与最小复核材料。核对 PR 头、主干、独立审查及检查，合并后验证同一树。真实环境的在役权威、外部效果、发布门槛及原单结果另列，不由本记录授权。
