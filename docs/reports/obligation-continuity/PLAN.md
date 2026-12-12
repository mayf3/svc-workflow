# 同域原单恢复实施与受控演练计划

## 前置判定

按仓内治理入口和 `spec-governance` 的 PREFLIGHT，对 [文档 PR 160](https://github.com/mayf3/svc-workflow/pull/160) 合并后主干重新判定。2026-12-13 00:58 +08，主干树 `9ab148357917d2bf41f1903ee3c763d09e1b4659` 与接受头一致，三份权威状态和治理分发校验均通过。复用[实施规格及其中所列权威](../../specs/SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1.md)，第 10 节为双向验收表。线上原生条件仍需分别查证。

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TASK_ID = OC-20261213-IMPL
TARGET_REPOSITORY = mayf3/svc-workflow
BASE_HEAD = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
CURRENT_BASE_HEAD = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
REVIEW_TARGET_HEAD = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
ROUTE_STAGE = IMPLEMENTATION
AUTHORITY_ACCEPTED_IN_BASE = YES
GOAL_OR_TARGET = 落实原单履约、收件、升级恢复与效果核账
CURRENT_GAP = 尚无 CTR-OC-001..008 对应的本地恢复组件
AUTHORITY_ACTION = REUSE
PRIMARY_AUTHORITY = SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1 @ BASE_HEAD
RELATED_AUTHORITIES = Product V16, Architecture v0.4.10, Spec 第三节 的固定权威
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
IMPLEMENTATION_ALLOWED = YES
MERGE_READY = NO
OPERATION_ALLOWED = NO
EVIDENCE_NEEDED = 固定提交差分、独立读回、故障与负例、Lean 4、精确头审查
DONE_WHEN = 合同逐项通过且在相关基线独立审核、合入并核对
EXPANSION_TRIGGER = 触及宿主投产、原生写权、他仓或新语义
NEXT_REAL_ACTION = 在私有工作区实现并演练
NEXT_ACTION = CONTINUE
```

## 一次性委托与运行边界

与文档阶段相同的本轮用户直接指令要求按规格让 Agent 自行修复、真实差分、隔离演练、失败恢复与合并。此处记录派生的实施范围和更紧执行上限。不得以此改变产品权威或签发业务许可。

```text
MANDATE_ID = OC-20261213-IMPL
ISSUER = 当前仓库任务委托人
ISSUER_AUTHORITY = 本仓本轮直接任务
ISSUED_AT = 2026-12-13 本轮原请求
VALID_FROM = 文档合入并在实施基线验证后
EXPIRES_AT = 2026-12-14T00:33:50+08:00 或本任务完成、撤销
ACTOR_OR_ALLOWED_ROLE = 受托的本仓开发 Agent，Root 负责整合和差分，独立审查 Agent 只读
TARGET_REPOSITORY_OR_SYSTEM = mayf3/svc-workflow
ISOLATED_WRITE_SURFACE = codex/obligation-recovery-20261213 @ BASE_HEAD 的独立检出与可丢弃的隔离测试目录
ENVIRONMENT = 本地隔离源码、私有数据库与模拟提供者，同仓 PR
PURPOSE = CTR-OC-001..008
ALLOWED_EFFECTS = 本地组件、仅隔离的宿主、证明与测试、同仓集成、受控结果记录
FORBIDDEN_EFFECTS = 守护进程或正式宿主写入、生产改动、代办原单、外仓写入或对外业务操作
EXACT_OPERATION_OR_CLASS = 实施、独立验收和本仓源码合并
MAX_ATTEMPTS = 最多 20 次候选审查与完整演练轮，至多一次确认合并
ABORT_CONDITIONS = 原单或外部写入风险、非授权范围、权威变化、不可核证或阻断
SECRET_HANDLING = 禁止凭据流入测试、日志与源码
LOGGING_AND_REDACTION = 测试只用替身或已许可的隔离对象，正式只读结果仅留最小摘要
RECEIPT_REQUIRED = YES
INDEPENDENT_POST_STATE_VERIFICATION = YES
UNKNOWN_OUTCOME_HANDLING = 查原键，不盲重试
PRODUCT_AUTHORITY_REFERENCES = 同上
MAY_CHANGE_PRODUCT_CONTRACTS = NO
MAY_EXPAND_SCOPE = NO
SELF_ISSUED_BY_ACTING_AGENT = NO
```

## OC-20261213-IMPL-RUN

角色、准入、范围、有效期、尝试和停止条件继承上表。只用全新私有目录和临时数据库，不接入真实写端。源仓事实保留在原权威，工作台清单、存量案、Core 两个读取器和同一调度链有现存消费者，全部保留原合同。无永久跨库映射或旧系统迁移。仅把证明、读回和修复候选置于有界本地面。供差分的历史夹具在相应版本退出后须重新判定适用性。

1. 验证隔离检出、依赖和写面。并行实现账本、候选恢复、独立证据判断。合并后按冻结清单从新目录启动。候选不能改动外部验收器。
2. 区分只读源事实、合成控制、隔离原生结果。用真实原生实现逐处核验，预置故障后不在运行中指导、重放或代操作。有解批次与缺证批次分开。中断和结果不明先查原账。同一演练从同一账本恢复。问题先固化反例与证明，再改源码，从全新独立目录验收。
3. 汇录各合同命令、绑定、负例和结果。精确头独立复审，通过后按远端头合并与回读。故障隔离候选并保留证据。未批准的新语义重新判定，任何上线、真实效果和跨仓变动单独核准。不得据本表开展。

## 两轮退回后的实施复判

此处沿用上表未变字段和同一受控运行方案。首轮 `4930410324a003908488bd3df27dbc9d6dcd3f55` 在提交、进度和核账上存在不符合项。第二轮在两域承诺相同测试内容时可用另一域的检查代替本域的基础设施验收。2026-12-13 02:05 +08 对第二轮固定头和 PR 基线复判。独立报告的本域 POST 反例、七种单字段变更及整份报告交换均在私有副本复现。没有据此认定运行中的角色确实曾产生冲突凭据。两轮未改三类权威或治理，原语义已经要求原键、域、效果及时间一致。

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TASK_ID = OC-20261213-IMPL
REVIEW_TARGET_HEAD = e6a56b1d4a4ab5600c1fec2c78bf8691e5ef8b81
BASE_HEAD = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
CURRENT_BASE_HEAD = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
CURRENT_GAP = 修复本地检查器对原键凭据的误归属
WORKING_GUESS = NOT_APPLICABLE
AUTHORITY_ACTION = REUSE
PRIMARY_AUTHORITY = SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1 @ BASE_HEAD
BASE_IMPACT = NONE
SPEC_GAP_DEPENDENCY = NONE
ASSURANCE_LEVEL = CONTROLLED
IMPLEMENTATION_ALLOWED = YES
MERGE_READY = NO
OPERATION_ALLOWED = NO
NEXT_REAL_ACTION = 弃用跨域推断，按原始读取、同域 POST、独立复算和负对照重新联跑
NEXT_ACTION = CONTINUE
```

本地实测只保留固定实验夹具。原始材料、接收授权和声明由既有权威分别拥有。原生引用的兼容性探针不能充当带有工作台和域承诺的真实收据。各域分开记账，验证器只能依据该域本次恢复的原始观察确证本次结果。不同域需要核对同一发布版本时，独立的特定读权缺失只阻断依赖该读权的单据。

## 原任务送达条件的差分

2026-12-13 02:19 +08，在 `f643dbbfa146c10cb6f76531a274bce4db5695f2` 重新对照原任务的三个验收项。已发布、通过预检、调度交回成功与通知有其独立事实。此前选择不要求通知的受控例只能证明绑定和执行，不能用来评价要求验证通知或实际消费升级图的原任务。扩充隔离探针，不变更组件、真实作业或角色。沿用前述同一基线、执行计划与委托。已有 CTR-OC-001、004、005、007、008 覆盖此处的承诺、真实版本、收件与原键约束，无新增业务语义。

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TASK_ID = OC-20261213-IMPL
REVIEW_TARGET_HEAD = f643dbbfa146c10cb6f76531a274bce4db5695f2
BASE_HEAD = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
CURRENT_BASE_HEAD = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
AUTHORITY_ACTION = REUSE
PRIMARY_AUTHORITY = SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1 @ BASE_HEAD
SPEC_GAP_DEPENDENCY = NONE
BASE_IMPACT = NONE
IMPLEMENTATION_ALLOWED = YES
MERGE_READY = NO
OPERATION_ALLOWED = NO
NEXT_REAL_ACTION = 加入隔离新图试点、原生调度投递记录与回执丢失对照
NEXT_ACTION = CONTINUE
```

在独立私库中运行升级图的唯一试点，不能把试点本身计为原单或原稿交付。调度器的投递函数只接入本地记录器。受控接收端独立持有落盘结果。对照落盘前失败和落盘后丢失应答。仍需从原单所在私库复核其实际结果。任何场景均禁止真实消息或外部写入。

## 发布证据与进程边界再判

对 7f1afa6 的审查发现，已封存的全批次换内容会改变摘要，但单独核对发布投影时，异批版本也可能满足旧检查。独立复核应能在执行者退出后，根据原库可重复读快照重算发布。私库只保留虚构的定义与命令用于重验，跨域消费检查仍只获得获准的最小投影。另将隔离编辑时钟固定在运行前，复现跨槽失效，检验执行进程死亡时独立私库的清理边界。限 CTR-OC-001、002、005、008 的隔离证据，不新增宿主权限及原生动作。

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TASK_ID = OC-20261213-IMPL
REVIEW_TARGET_HEAD = 7f1afa6eec097ad95fff21a3ad0e00b884ef02da
BASE_HEAD = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
CURRENT_BASE_HEAD = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
AUTHORITY_ACTION = REUSE
PRIMARY_AUTHORITY = SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1 @ BASE_HEAD
SPEC_GAP_DEPENDENCY = NONE
BASE_IMPACT = NONE
IMPLEMENTATION_ALLOWED = YES
MERGE_READY = NO
OPERATION_ALLOWED = NO
NEXT_REAL_ACTION = 封存隔离 SQL 证据、试验越槽与失联，重新执行独立复核
NEXT_ACTION = CONTINUE
```

## 调度时间证据再判

在 29eebfa 的独立复核中，调度事件与预约的截止时间一同移动，仍可通过单独的语义重读。整批字节核对能检出此改动。按 CTR-OC-001、005、008 增加单项验证。在无超时覆盖、时钟冻结的隔离任务中，从已核实的调度槽和两版原生准入规则推导期限、原生格式和历史。该固定时钟结论不外推到实时时钟。用证据副本运行正反例并用 Lean 4 交叉核对。既有隔离边界不变。

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TASK_ID = OC-20261213-IMPL
REVIEW_TARGET_HEAD = 29eebfad4587b2909d40511fcaa3b0b538a609e1
BASE_HEAD = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
CURRENT_BASE_HEAD = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
AUTHORITY_ACTION = REUSE
PRIMARY_AUTHORITY = SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1 @ BASE_HEAD
SPEC_GAP_DEPENDENCY = NONE
BASE_IMPACT = NONE
IMPLEMENTATION_ALLOWED = YES
MERGE_READY = NO
OPERATION_ALLOWED = NO
NEXT_REAL_ACTION = 重验隔离调度与完整演练并复核最终差异
NEXT_ACTION = CONTINUE
```
