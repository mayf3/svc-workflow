# Workflow 向人求助的任务，2026-12-02

## 库里实际有哪些任务

北京时间 21:07–21:18，在本机 8989 服务配置所指的 PostgreSQL 库 `svc_workflow_dogfood_clean` 分次使用只读、可重复读快照。21:14:45 再核总量。以下按 case、原实例分别去重，业务与 NON_BUSINESS_TEST 分开。一次任务可以反复求助。

| 统计对象 | BUSINESS | 全部（含测试） |
|---|---:|---:|
| 建过 Assistance Case 的原任务 | 73 | 80 |
| Assistance Case 张数 | 125 | 132 |
| 真正升级过人工的原任务（escalated_at 有值） | 60 | 63 |
| 升级过人工的 Case 张数 | 93 | 96 |
| 当前仍为 HUMAN_REQUIRED | 0 | 0 |
| 当前仍为 OWNER_PENDING | 0 | 0 |

**积压和重复均有实数。** 93 张业务升级单从升级到解决或作废的中位时间为 14.3 天，55 张至少停留 7 天，最长 25.2 天。12 个业务任务反复升级，单一任务最多 10 次；博客文章流水线同一定义下的 5 个原任务累计升级 28 次。按库内所有留存案件的升级、解决和作废时间重建区间，2026-11-24 的同时开放人工案峰值为 55（含测试）。该峰值限于今天仍可回读的记录。

**退出人工状态有不同结果。** 96 张曾升级的 Case 中，38 张 RESOLVED、46 张随实例取消而 VOIDED、12 张由 ADMIN_EMERGENCY_OVERRIDE 作废。仅看 BUSINESS 是 38、44、11。单在 11 月 30 日就有 43 张曾升级 Case 随实例取消而作废（含测试）。Case 的结案、提醒送达和原任务的业务验收应各自计数。当前服务的全局人工清单取 `status='HUMAN_REQUIRED'`，与历史求助过的实例数口径不同。

### 仍在非终态的九个业务任务

对 60 个曾经升级的业务实例按当前父任务状态计数，49 个已取消（含同时归档），2 个仅归档，9 个仍未取消、未归档且有当前非终态节点。下表取每个实例**最近一次升级过人工的 Case**；随后可能另开普通求助。节点与结果来自库内结构化事实。没有据此判定全部九个都死锁或都在等用户。

| 实例前缀 | 工作流 | 当前节点 | 最近升级案的退出方式 |
|---|---|---|---|
| 38b715b4 | 后端研发 | dev_self_check | 11-26 管理覆盖作废 |
| 3cdff891 | 后端研发 | dev_self_check | 11-26 管理覆盖作废 |
| 59e59f65 | 后端研发 | dev_self_check | 11-05 解决；11-09 又有求助事件 |
| 7532c470 | 后端研发 | dev_self_check | 11-26 管理覆盖作废 |
| e086d50e | 后端研发 | dev_self_check | 11-26 管理覆盖作废 |
| e6b49415 | 后端研发 | qa_review | 11-26 管理覆盖作废 |
| 7cd02846 | 后端研发 | deploying | 11-26 管理覆盖作废 |
| 05fd0f3d | 播客 | external_intake | 11-26 管理覆盖作废 |
| 97cbc554 | 家庭教育活动 | conduct | 11-26 管理覆盖作废 |

这九项需要的后继并不一样。11-19 的历史核证记录为部署任务 7cd02846 找到了包含原修复的制品，原 canary、回滚条件和独立验收仍需对账；家庭活动 97cbc554 则涉及参与者事实确认。前者可先由 ITOps 与 QA 核对证据；后者在确实缺少现场事实时才需向参与者提出具体问题。这里只认回历史任务与现阶段，未代任何业务角色确认结果。

## 原需求和证明覆盖到哪里

11-26 的 Owner 需求记录将目标落在**原任务**上：原任务未按原标准验收，系统持续保存并执行下一责任，或持久等待一个真实外部条件。11-19 的库存审阅已区分可先行的技术取证与必须请人决定的事项。域 Owner 的既有裁定还要求复用此前有效决定；只有确实需要的新决定才递交真人，携上下文和已试事项。24 小时未 resolve 触发升级提醒；答复的权限、resolve 的效果和原 Visit 恢复仍各有门槛。

| 层 | 对“反复找人帮忙”能确认什么 | 尚欠的证据 |
|---|---|---|
| 需求 | 执行失败时由原责任链持有。已有授权可做的诊断、修复、取证应继续。需要真人时，呈送具体决定；合法答复后，接回原业务目标。 | 哪些在办原任务有真实消费者接手、哪一个具体决定需由谁回答，要逐案举证。“人工队列为零”不足以验收。 |
| 数学模型 | 令 q 是原业务义务，AC(q) 是原验收。责任守恒要求未合法结束的 q 仍有可追踪的执行、恢复或合法等待责任。活性要求在有限可下降的策略、可执行的授权、可用消费者、公平服务等前提成立时到达目标。未知外部效果须先对账。 | 生产初态可能只有旧 Case 和耗尽预算。必须从这个真实初态证明可进入下一步，且投递者与接手者交接无缺口。 |
| 形式证明 | 外部证据仓的 C1Stock.lean 给出旧人工案在旧命令集下不能自行绑定、单写 pending 不足、采纳幂等和有资格接收者下可接手等 6 个定理。本轮独立复跑 C1 的 Lean 文件通过。SelfHealingLoop.tla 另对“技术留责或真实人工门”建模，本轮 TLC 正向复跑在给定边界内遍历 131,804 个不同状态并验证 7 个不变量、3 条时序性质。本轮重跑本地 v2.6 有限模型，摘要逐字节与留存结果一致，8,213 个 checker 检查、34 项证书检查；完整 JSON 仅 Python 版本不同。 | 这些定理和有限模型以明确前提成立。没有一个结果证明今天这 73 个业务任务都被正确分流、真人实际收到一次具体请求、合法答复后原任务自动完成。 |
| 代码与运行 | Svc 的 open、显式升级、resolve 是三个动作。Core 消费原 Case 与恢复证据。64f021a 的 C1 允许经批准的 Owner 给合格旧案创建 INTAKE。 | 现场 21:18 查询到 owner policy approval 0、owner obligation intent 0、成功 ADOPT_STOCK_OWNER_INTAKE 回执 0；这条特定接手机制没有可计入的生产样本。其他路径须独立核证。 |

**一个具体的模型到代码缺口。** 在 64f021a，`assistance_transaction/write.rs` 的 C1 采纳可把 INTAKE 写成 PENDING、保留 Case 为 HUMAN_REQUIRED；`owner_obligation/reconcile.rs:213` 在尝试创建接收工作前调用 cleanup_retired，后者在约 413–431 行把 HUMAN_REQUIRED 列为过期条件，仅豁免特定成功 REVIEW。对满足该条件的 INTAKE，`intents::retire` 可先把它改成 RETIRED；绑定又要求仍有效的 INTAKE。另有一条路径在插入冲突时只检查同案 INTAKE 是否存在，可能对已 STOPPED 的历史行返回采纳成功。现有 C1 的去重用例检查回执与条数。待补的实现验收是从原旧案进入，跨过真实的一轮 reconcile，由唯一有资格的消费者接收并接回原任务，同时保留本应停止的反例。这是条件源码反例；现场 0 条采用记录不能把九个任务的历史原因归到这段代码上。

### 实际功能怎样验收

选定原业务实例、原 Visit 和原验收条款后，沿四个方向计数：有权的技术步骤有多少获持久接单并产生实物；确需真人的有多少收到带证据的具体问题；合法回答后有多少在同一责任链恢复且没有重复外部效果；多少原任务通过原 AC。取消、覆盖作废、仍待外部条件、效果未知各自报告。保留两类反例：旧审批仍有效时不该重复求同一个决定；确实缺少人的许可时不得代签。

## 可复核坐标

- Svc 运行版本来源见 12-02 切换回执及工作树 64f021a；全局 OPEN 列表在 `src/store/postgres/workflow_instance_repository/assistance_transaction/query.rs`。本轮只读数据库，未发起派单、resolve、采纳、取消或生产配置变更。
- Core 的已接受消费合同见 `dsh-agent-core@713b4d396:docs/specs/AGENT_CORE_WORKFLOW_HUMAN_GATE_PROTOCOL_V1.md`，尤其 §8–9 和 Svc 依赖。它引用 Owner 在 #1352 的裁定。
- 本机 dsh-agent-core 调查文件 `docs/investigations/ZERO_OPS_HUMAN_GATE_COHORT_REVIEW_20261119.md` SHA-256 为 `3165bc4259524d1afff076d40af0d7311b2c966c40f068e566dd4ef81585b7fd`；`ZERO_OPS_FORMAL_ALIGNMENT_ROADMAP_V1.md` 为 `8d21e4e5fbfc1c1427c931678feb53074f13668b710f51cabb582a70e662f7e3`。两份在所查工作副本为未跟踪调查材料，供核对需求沿革。v2.6 模型文件 SHA-256 为 `bd1c7bce9b7499995a2bd1f118e2b84d338f53f5bdcbe5e0a85777406ad442c1`。
- C1 的六个 Lean 定理位于 `goal-svc-workflow-zero-ops-001@b13a13d:m0-node/c1-stock-proof-20261120/C1Stock.lean`。该证明的 receive 是模型里的接手转移。独立自修复证据仓 self-healing-v1@f9c0346091e4c69578297549b0c81ed537ca8928 的 formal/SelfHealingLoop.tla 第 294、309–310 行区分真实人工门、具名技术等待和有前提的最终进展；formal/ObligationTransfer.lean:663,691 的 Lean 定理本轮复编通过，分别约束技术对账计数与真人求助的必要条件。humanNeed 仍是来自原合同或授权者的模型输入，生产入口是否正确识别它需另验。2026-12-02 21:23:57 TLC 正向重跑结束，模型生成 274,534 个状态、131,804 个不同状态，队列为空、exit 0，日志 SHA-256 为 303f5a20f283524392f26999128854097b0690c222bf932b15512dcf0ee452ae。预算耗尽误转人工的负控来自既有 formal/tlc-report.txt。参考 [上一轮四层矩阵](STAGE_TRACEABILITY_20261202.md) 时，Wake 和时间投影的证明只适用于各自切片。

核心计数可由下式复核。数据会随原仓运行变化。

```sql
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SELECT w.execution_class, count(*) AS requests,
       count(DISTINCT c.workflow_instance_id) AS requesting_instances,
       count(*) FILTER (WHERE c.escalated_at IS NOT NULL) AS escalations,
       count(DISTINCT c.workflow_instance_id)
         FILTER (WHERE c.escalated_at IS NOT NULL) AS escalated_instances,
       count(*) FILTER (WHERE c.status = 'HUMAN_REQUIRED') AS awaiting_human
FROM workflow_assistance_cases c
JOIN workflow_instances w USING (workflow_instance_id)
GROUP BY ROLLUP(w.execution_class);
COMMIT;
```
