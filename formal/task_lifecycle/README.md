# 原业务任务的五态底线

2026-12-03 的产品需求以**原业务任务**为核算对象。Workflow 实例、Visit、Assistance Case、执行尝试、通知和归档记录提供证据。一项原任务可能有多个执行实例。本文与 Lean 文件保存需求、数学模型和可重跑的模型验收，供权威修订使用。

## 五个互斥状态

| 状态 | 判定及负责的下一步 |
|---|---|
| 进行中 `inProgress` | 原执行责任继续有效。重试、等待技术依赖、对账、没有执行资源都可以发生在这里。系统保留负责角色和下一步。 |
| 等人决定 `waitingHuman` | 已为原任务登记一个真实、当前的问题。记录指向指定的有权人和问题修订。无人回复时继续等待，可发提醒。 |
| 已完成 `completed` | 记录与原任务、其验收依据匹配的有效业务验收凭证。节点结束、子单完成、回复送达各自只证明相应事件。 |
| 本人批准暂缓 `deferred` | 本人明确授权该任务暂缓到一个具体的将来时刻，保存此前的责任状态。在办任务到点回在办，尚待回答的问题到点回待人。24 小时是可选时长。 |
| 已取消 `cancelled` | 原任务先进入待人决定，再持有该任务当前问题的明确取消答复，由有权本人签发并验证。理由可以是“过期”。批准暂缓或仅认可“时间已过”均不构成取消授权。 |

设 \(U\) 为固定快照中由原始登记册确定的任务 ID 集，\(s:U\to\{I,H,F,D,C\}\)。定义 \(U_x=\{u\in U\mid s(u)=x\}\)。五个集合两两不交，且

\[
 U=U_I\uplus U_H\uplus U_F\uplus U_D\uplus U_C,\qquad
 |U|=|U_I|+|U_H|+|U_F|+|U_D|+|U_C|.
\]

对历史的 60 个原 ID，等式左边是 60。右边须按原任务逐项读证。计数核验还要求 ID 集完全一致、每个 ID 只出现一次、每行状态与原账本相符。两张列表长度相同也可能漏掉一个原任务并混入另一个任务。旧记录缺依据时报告核证缺口，保留原 ID 和原始事实。建立一项真实的核实求助后，才可记为待人。此前的 `9/2/4/45` 是旧实例在办、终态、取消、归档数据，不能直接填入这个五态公式。

## 决定、时间与归档

取消需要两份有先后关系的证据。第一份是登记的升级问题，第二份是本人对该问题明确选择取消的凭证。凭证须绑定原任务（编号、代际、原验收依据）、指定人、当前问题版本与动作。签发时及受理时须在同一连续有效的授权区间内。服务按可信来源提供的先后关系核对签发次序。消息抵达次序和 UUID 排序均不足以确定人何时决定。一个决策页面可一次传递多项决定，但服务要能为**每个原 ID**证明真实升级、指定主体及该项授权。历史冻结名单、全局 Coordinator 的 API 权限、消息的角色标签和取消原因字符串本身均不能替代该绑定。

暂缓到期是“该再关注”的信号。真实服务需持久保存到期时刻与原责任，在重启后读回，并在时钟与执行器可用时处理到期项。如果此前已有待答问题，到期继续呈现同一个问题。超时、清理作业、达到重试次数、观察到旧工单和无人回复均不能据此写成完成或取消。归档仅能整理已经完成或合法取消的记录，业务状态和原 ID 仍可查、仍计入原登记册。业务终态吸收后续命令，重放不得产生第二个终态。

## 复验证明

从仓库根目录执行以下命令。若使用 elan，工具目录的 `lean-toolchain` 选取 Lean 4.19.0。也可传 `--lean` 指定该版本的本地可执行文件。

```sh
python3 formal/task_lifecycle/verify.py --out /tmp/workflow-five-state-verification.json
```

验证器在一个新的临时目录编译三个模块，复用仓库既有的 Lean 编译环境公理审计，并核对关键定理清单。在证明缺失、出现占位证明、编译失败、公理越界或输入在运行中改变时返回非零。完整的五态计数成立于已核实的原任务登记册。身份来源、来源时序、真实验收凭证、数据库串行化和计时器交付分别需要真实实现验证。

| 文件 | 可独立复查的内容 |
|---|---|
| [FiveState.lean](FiveState.lean) | 五个状态、按证据处理的转移、任意有限历史的取消顺序、暂缓和完成来源、终态吸收、归档来源。 |
| [Census.lean](Census.lean) | 对固定登记册的五态守恒，原任务与全量清单的唯一对应，同号换原任务、漏项和错状态被拒绝。 |
| [FloorChecks.lean](FloorChecks.lean) | 独立给出可执行的合法和错误轨迹。例如从第 3 小时获准延后 24 小时，在第 26 小时仍暂缓，第 27 小时回到原问题，重放不能续期。 |

## 已有权威与实施边界

仓库基底为 `ad24b568503c03266abdca9383be2a81b4661281`。治理路由为 SUPERSEDE / EXEC_PLAN / CONTROLLED，当前交付属于权威起草阶段的模型证据。现行 `CTR-CP-001` 允许 Domain Owner 或全局 Coordinator 直接取消。悬空实例取消合同也允许特定条件下直接取消旧实例。新底线改变的是原业务任务的合法退出条件。实施要由对应权威的完整后继承接，分别核验执行者的 API 角色与原业务本人的授权。[协调员权限](../../docs/specs/SVC_WORKFLOW_COORDINATOR_CONTROL_PLANE_V1.md) · [悬空实例取消](../../docs/specs/SVC_WORKFLOW_DANGLING_INSTANCE_CANCEL_V1.md)

运行实现需要把用户身份、授权和撤销来源、问题版本、原验收条款与验收凭证固定到同一原任务。写入时在同一原子事务复核当前状态及版本，持久化唯一决定、状态和来源证据。普通取消、管理恢复、清理批处理、到达终点、个人工作台和列表统计都须经过各自适用的同一业务规则。受管子流程可以收尾，原业务是否已完成或取消仍取决于原任务自身凭证。缺少可追溯业务身份的历史实例只能先核证。旧数据的重建和逐项授权另有实际操作，本文没有改写旧事实。

### 从规则到实际入口

| 用户要求 | 对应 Lean 性质 | 仓库基底的实测或验收缺口 |
|---|---|---|
| 每个原任务只出现一次，追踪到终态 | `sixty_verified_rows`、`all_traces_preserve_register` | 业务工作台应以原 ID 全集核对逐行状态，覆盖已归档实例及被替换的执行实例。 |
| 先升级，再由有权本人明确取消 | `cancelled_requires_prior_escalation_and_authorized_consent` | [普通取消写入](../../src/store/postgres/workflow_instance_repository/cancel_transaction.rs) 在隔离实测中允许机器协调员无求助、无本人凭证直接取消。 |
| 本人批准暂缓，到期回到应关注的位置 | `deferral_requires_trusted_personal_approval`、`due_tick_restores_and_marks_recheck` | 尚须验证持久计时器、重启补发、个人工作台收到到期项，以及无人决定时继续保留该项。 |
| 原业务验收后才能完成，归档仍保留原 ID 与结果 | `completed_requires_trusted_original_acceptance`、`reachable_archive_requires_terminal_source_observation` | [归档写入](../../src/store/postgres/workflow_instance_repository/archive_transaction.rs) 会拒绝直接归档活跃实例；隔离实测中，机器协调员先取消后归档成功。原业务凭证仍需在所有终结入口验收。 |

隔离测试使用基底 `ad24b568`、真实 PostgreSQL 和 HTTP 处理器。一张 BUSINESS / DRAFT 实例直接归档返回 409，机器协调员随后取消和归档分别返回 200。核库结果为 0 张求助单、0 条人工升级事件、0 笔业务提交。测试退出码 0 表示该反例成功复现。[隔离执行记录](evidence/baseline-http.txt)

## 历史记录

最早核实的选项裁决定在 **2026-11-29 17:20:00.976 +08**。17:06 时重派或归档仍是待选项。ZCode 会话 `sess_548c6cad-bcc6-4ef6-a3df-c5600d115d6b` 的消息 `msg_mx1mos0e_1c9aae9b-c99d-46f2-a5e9-f8ae02606272` 由客户端记作 real_user、desktop、sendText，并有 promoted 收件记录。消息对 43 张 HUMAN_REQUIRED 使用“历史单归档关闭”，对 15 条 NEEDS_REVIEW 使用“过期历史单归档关闭清场”。17:22:26 的提交 `48a2e3da` 将决定登记给 Owner（mayf3）。这些证据可归属到用户会话及登记账户，不能独立鉴定实际执笔人。[Gate F2 第 15–18 行](</Users/yanfenma/workspace/artifacts/goal-svc-workflow-zero-ops-001/systemic-formal-v1/07-OWNER-RULINGS-F2.md:15>)

**2026-11-30 13:58:08.538 +08**，同一会话的移动端用户消息 `msg_mx2ux0nr_29fb7e56-7cee-4b47-848d-ab052d64f75d` 批准由 HR 助手以协调员权限先取消、再归档。43 项开放求助随原实例取消而作废，实际执行名单共 58 个实例。这是旧操作的批量决定。查到的证据没有为每项给出新底线要求的、同一原任务先升级再由本人明确取消的完整授权链。[11 月 30 日执行修订](/Users/yanfenma/workspace/artifacts/goal-svc-workflow-zero-ops-001/systemic-formal-v1/specs/SPEC-SAFE-CLEANUP-EPOCH-EXEC-V1.md:129) · [清理回执](/Users/yanfenma/workspace/artifacts/goal-svc-workflow-zero-ops-001/systemic-formal-v1/f11/live/epoch-step-b-receipt.json)

在 **12 月 2 日 21:43:29 +08** 的可重复读快照中，60 个原实例的互斥分组为 **9 在办 + 2 进入 done 后归档 + 4 仅取消 + 45 取消且归档 = 60**。把两份名单按完整原 ID 相交，批量处置命中其中 44 个：41 个来自 43 张冻结求助所涉原实例，3 个来自 15 张被称为过期的旧单。其余 16 个不在这批操作里。9 个在办实例于 12 月 3 日 07:58 回查，前七天业务提交数为 0。逐行清单与处置理由保存在阶段审查提交 `c318404e8fccd66b6b3ba1e608f7b5135e2f645a`，文件 SHA-256 为 `bd4f4f98805acab6732c4001eb906a3c498c89f19c6a34bc1d0d20d8b40504d6`。[60 个原 ID 及其历史处置](/Users/yanfenma/workspace/worktrees/svc-workflow-stage-review-20261202/docs/investigations/HUMAN_ESCALATION_COHORT_60_20261202.md)

模型源码提交 `f39ce24c3c20e11d2e67ea9369434086a69de14d` 的三个 Lean 模块和工具链锁文件与独立复核快照逐字节一致。仓库验证器在该提交编译通过 45 项公开定理，审计 729 项编译声明。独立复核分别检验了错误签字人、暂缓到期自动归档和原清单等量换号三种破坏方式。[仓库验证回执](evidence/verification.json) · [独立复核回执](/Users/yanfenma/Documents/Codex/reports/svc-workflow-five-state-independent-20261203/snapshot-95b37231b581803/verification.json)
