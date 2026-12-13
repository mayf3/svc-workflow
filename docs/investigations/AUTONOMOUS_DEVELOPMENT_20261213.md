# 自主开发闭环的文档决策与验收计划

## 路由

2026-12-13 上海。主干采用已生效。本仓任务委托人本轮直接要求“补齐自主开发闭环的实施 Spec，走完独立审查和合并流程”，要求在发起人缺席时由 Agent 自行处理目录外任务，包含开发链自身故障、升级失败恢复、原任务交付和新增问题的 Lean 4 验证。只有无问题才考虑生产。Root 按该委托仅承接本仓本事项所需的维护者审查组织、限定接受和合并，不代表 mayf3、其他仓库、平台或生产角色签字。语义审查、明确接受和独立终审分离。此处记录原委托的限制，不授予新权利。

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TARGET_REPOSITORY = mayf3/svc-workflow
REVIEW_TARGET_HEAD = 27dc5a33819e93a1906887eb725262ced741f2bc
BASE_HEAD = 27dc5a33819e93a1906887eb725262ced741f2bc
CURRENT_BASE_HEAD = 27dc5a33819e93a1906887eb725262ced741f2bc
ROUTE_STAGE = AUTHORITY_AUTHORING
AUTHORITY_ACCEPTED_IN_BASE = NO
GOAL_OR_TARGET = 发起人退出后由独立开发链解决目录外缺口并交还原单
CURRENT_GAP = 缺少新源产出、开发链自救和同一原单独立验收的组合约束
AUTHORITY_ACTION = NEW
PRIMARY_AUTHORITY = NONE
TARGET_PROPOSAL = SVC_WORKFLOW_AUTONOMOUS_DEVELOPMENT_V1
RELATED_AUTHORITIES = SVC_WORKFLOW_PRODUCT_BOUNDARY_V16, SVC_WORKFLOW_ARCHITECTURE_V0_4_10 and Spec section 3 @ BASE_HEAD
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

初始结论仅指基线。外部事实缺失不得用规格声明补足。CTR-ARCH-040 使两项父权威均须先走 SUPERSEDE。与上表同一基线、计划、保障和门槛，分别以 Product V16、Architecture v0.4.10 为唯一 PRIMARY_AUTHORITY，后继为 V17、v0.4.11。完整保留原正文。新组件没有既有实施权威，以 NEW 单独评审。三者合并前不得开发。新发现的行为要求回到 PREFLIGHT，既有独立调查不授予运行权限。

## 受控任务与运行步骤

```text
MANDATE_ID = AD-20261213-DOC
ISSUER = 本仓用户本轮上述直接指令
ISSUER_AUTHORITY = 仓库任务委托人，仅本仓本事项
ISSUED_AT = 2026-12-13 本轮用户请求，时间以上下文原消息为准
VALID_FROM = 本轮直接委托后
EXPIRES_AT = 2026-12-14T12:55:31+08:00 或本任务提前撤销、完成
MAX_ATTEMPTS = 12 次文档审查轮，至多一次确认合并
ACTOR_OR_ALLOWED_ROLE = Root 限定本仓维护，独立审查 Agent 只读
TARGET_REPOSITORY_OR_SYSTEM = mayf3/svc-workflow
ISOLATED_WRITE_SURFACE = codex/autonomous-development-spec-20261213 @ BASE_HEAD，独立检出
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

**AD-20261213-DOC-RUN** 继承以上角色、环境、权威、有效期、尝试上限、允许与禁止面、停止与查回条件。唯一事前状态为上表主干，检查干净隔离树和治理摘要。候选冻结后两路独立核对语义及消费者限制。存在阻断只改相应文档并请求新头复审。接受时只做生命周期和索引更改，核验正文、摘要、反向链接、主干影响及最终头。仅在远端精确头和检查满足后合并。保留前态树，不强推、重置或覆盖其他提交。按 PR 持久记录起止、尝试、结果、独立核查与后态。结果不明只查原坐标。未合入以保留候选隔离，已合入有新问题须另审后继，不改已接受条文。

## 分阶段执行计划

1. 按上表完成产品、架构和实施权威。判定是否改变既有 OC 语义，检查外部开发写方独占及本仓可证范围。记录审查原头、发现、补正、最终哈希和合并读回。
2. 合并后以实际主干重新做 PREFLIGHT。仅当八项合同在独立实施基线有效时实施。新增合同缺口重新走治理。将有界策略、重启后进度、依赖可达、服务时限和不可判明效果的 Lean 研究命题与本次新增反例一并核验。逐条记录模型与实际差异。
3. 隔离原目标是修复交接处理链，把变更格式后的真实测试交接事件正确投影、处理等待与修订、选择正确且代价较低的工作流，再由原服务接受原访问的唯一提交。旧程序仅有平铺别名。新格式的实际字段分布在启动后按承诺协议产生，开发者不知道盲测答案。须比较所有旧程序及可选引擎，保留失败与去掉新行为后的反例。开发方实际写出的内容和复用的内容分列。
4. 事先绑定开发链中断、跨版本迁移故障、组合恢复、回执丢失及只读见证程序。任何运行中补救按该轮失败记录。原生控制器、传输替身、模型、私有库和平台界限逐项标注。实施候选在合并前另做独立审查。
5. 最后核对生产。未有真实宿主、持有权、版本与在役配置、原案准入、旧效果终止、恢复点、发布及业务验收时不动生产。四项原访问单独查读，缺失不得推为零，也不以本规格代替其他仓库或本人授权。
