# svc-workflow 阶段审查 · 2026-12-02

**首先处理工作分支上可产生假交付的 NOTIFY 回调，再整合已经复现的两个主线缺陷。** 前者只出现在下列本地实验线，打开开关才进入该路径。后两项已有相对主线的隔离修复、反例和回归。下表中的“主线”均指本次核对的远端权威分支快照。[四层追溯矩阵](STAGE_TRACEABILITY_20261202.md) · [执行与评审记录](../reports/STAGE_REFACTOR_VERIFICATION_20261202.md)

## 审查对象与方法

两个产品目标的最新实现、形式证明和验收差距见[自动后继与个人助理工作台的阶段报告](../reports/SUCCESSOR_AND_DECISION_REFINEMENT_20261202.md)。[最初需求与现场核对](SUCCESSOR_DISPATCH_AND_PERSONAL_WORKBENCH_20261202.md)和[曾升级人工的 60 个业务原任务](HUMAN_ESCALATION_COHORT_60_20261202.md)保留原调查记录。

| 对象 | 固定坐标 | 用途 |
|---|---|---|
| 权威分支 main | `ad24b568503c03266abdca9383be2a81b4661281` | 本地 origin/main 与 git ls-remote origin refs/heads/main 一致。1,049 个跟踪文件，含 221 个 src 文件、32 个迁移、212 个 tests 文件、18 个 SDK 文件、13 个合同包文件、8 个 formal 文件。 |
| 用户工作目录 feat/zero-ops-2b-overnight | 起始 `69717483de0a6b8b933298ca07a7207a5aadce2b`，复核 `dd25d2f478e3a5ca5186881ba3748a270fd3b3ba` | 505 个跟踪文件，179 个 src 文件、29 个迁移、135 个 tests 文件。审查期间仅新增或更新两份 3A 文档；两个 HEAD 的 src/migrations/tests 一致。与 origin/main 的 git merge-base 无结果。 |
| 本地 main 引用 | `88ff8145eb0842b4ce759117caf4b05f9012ebdc` | 指向旧快照，只有一份 proposed Spec。单用该名字会漏掉已合入远端 main 的治理与 Wake 证明。 |
| 历史与候选 | `fb0bfaf` 权威引用修复，`17c47b5` 可靠性与形式化集成，`801a5c6` G6 等实验线安全修复，`64f021a` B3 | 按 Git 对象检查。17c47b5 比 origin/main 多 10 个提交。B4 回执所列服务坐标是 64f021a。 |

全树以 `git ls-tree -r --name-only <sha>` 作为分母。内容检查覆盖治理索引、Spec frontmatter、证明目录、Rust 各层、SQL 迁移、HTTP/SDK、运维脚本与测试。沿“谁创建事实、谁能写、谁读、失败后怎么重放”追查重点路径；对其他 Spec 逐项登记可定位的入口、证明状态和未知。三个读查询及两个命令入口做了实现级核查。全树文件盘点、逐项 Spec 定位、逐路径测试的覆盖强度不同。完整发布演练、生产库状态、其他历史 worktree 的全部实现均超出此次执行证据。

工作区未跟踪项另查：R131 的本地说明和 Python 回归与主线同名材料要按 blob 比对；旧 Python 用内存布尔值模拟回执，购物场景测试有直接对手工 JSON 做断言的用例。通过这些用例只能说明 fixture 内部一致。两份 successor plan 含操作坐标，仅确认文件存在；.worktrees 内其他工作的生成物、缓存及本机凭据均未纳入候选。原工作副本保持在其原分支。

## 发现与重构处置

严重度按后果及触发条件排序。路径和行号均相对于行内标出的**修复前**坐标。下表的处置是下一步的范围，合并和运行态需要各自的证据。

| 顺序、坐标 | 可复核的反例与影响 | 最小处置与完成条件 |
|---|---|---|
| 高 · dd25d2f · 开关开启时可能虚假交付 | `src/main.rs:70–82` 把总是返回 Ok 的回调交给 NOTIFY loop；`src/store/postgres/outbox_notify.rs:54–57` 收到成功便标记 delivered。该组合允许在真实消费者完成前清除待投递状态。默认开关关闭；本次没有观察线上触发。 | **RETIRE** 空成功的结算路径。检查已有 `801a5c6` 候选与部署线的消费者归属，仅真实交付者可结算；在目标代码线上验证按通道成功、失败、崩溃后仍可恢复。 |
| 高 · dd25d2f · 相同命令重试受根预算影响 | `src/store/postgres/workflow_instance_repository/transition_transaction.rs:77–101` 在读取既有回执前预留全局预算。容量耗尽时，同键请求可能直接返回容量错误，无法重放已提交结果。 | **MIGRATE** 预算操作到需要产生新效果的命令分支；复核独立候选；覆盖满载时重放、两事务竞争和回滚。根预算属于这条实验线。 |
| 高 · B3/B4 所引 64f021a · 满页归档责任饿死后项 | `responsibility_worker.rs:27–36,64–68` 对 open/expired 按 UUID 取 256 个，再在循环中跳过归档或取消实例。257 条中前 256 条被围栏跳过且不改变状态，第 257 条可领取。PG 16.14 直接执行源码选页 SQL，两轮都选出 256 条，均无一可处理。 | 将资格与分页协调到同一选择逻辑，显式保留已决定的缺行语义；加入 256+1 和取消并发回归。17c47b5 的 OwnerKeyset 处理另一张表与另一生产器。 |
| 高 · B3/B4 所引 64f021a · 围栏查询失败仍可改写领取状态 | `responsibility_worker.rs:49–70` 把数据库读取 Err 和真实缺行都折成 None 后继续；`responsibility_chain.rs:231–255` 的 takeover 只复查责任的 open/expiry。一次围栏读取失败后若更新成功，已归档实例也可能更改 epoch。即使读取成功，读取与更新之间也存在归档竞争窗口。 | 明确区分存在、缺行、读取失败，在同一事务或受保护写入条件下完成接管；测试并发归档和读取失败。后续 rewind 有自己的一次围栏检查，不能撤销之前的 epoch 变化；实际重发情况未观测。 |
| 高 · ad24b56 · 两个确定性拒绝重放成存储失败 | `CTR-VAI-012`。模型 3 的 revise、revise-and-transition 第一次都写入 422；应用解码缺少原标签，第二次均返回 500。位于 `src/application/workflow_instance/revise.rs:87` 与 `revise_and_transition.rs:94`。调用方据此可能对确定拒绝反复重试。 | **已修复候选**。两个入口直接还原原错误；PG 实测同一命令两次均为 422、每键一张完成回执且业务事实不增。 |
| 中 · ad24b56 与 dd25d2f · 初值在读侧丢失 | WEP §2。开放 DISPATCH、零个后续事件、读取时钟早于初始时刻时，三个 SQL 只取事件时间，Rust 接到 NULL 报 ACTIONABLE_NOW。域/全局列表见 `query_domain_instances.rs:164`、`query_global_instances.rs:176`，详情及工作清单共用 `query_visibility.rs:250`。旧的“公共片段”无调用方。正常创建用 PG 的 NOW() 做初值，通常立即到期。 | **已修复主线基底候选**。三个查询共用同一片段；最近事件优先，缺事件回退初值。真实 PG 片段红绿、三个入口相关集成回归及 7 条列明前提的 Lean 定理见执行记录。 |
| 高 · ad24b56 · 重试溢出、单项阻塞后续工作 | `src/store/postgres/outbox.rs:248–252,278` 在结果截断前计算指数，32 位计数可溢出。Owner `owner_obligation/reconcile.rs:80` 起的批处理取前 64 项；同一失败前缀可能反复占满批次。 | **复用已有候选 17c47b5**。有界指数与轮间游标已有选定源码绑定和负控。另行复核 CTR-SWEC-002 的精确计数与 INT_MAX 饱和语义；任意频繁重启下的公平性仍开放。 |
| 高 · ad24b56 · 权威引用缺失或生命周期不一致 | `.agents/local/README.md` 登记的 Product V13 和 Architecture V0.4.7 路径均缺失；两份权限 Spec 的 spec_id 为空。`EXECUTION_CONTROL_V1` frontmatter 仍 accepted，V3 明列 supersedes V1、V2。直接按状态选“全部有效要求”会把历史义务重新激活。 | **复用 fb0bfaf 的逐 blob 恢复**，保留原外部接受材料哈希与 paired-merge 条件；V1/V3 元数据另走权威回链核对。文件可读、接受有效、实现符合分别验证。 |
| 中 · ad24b56 · 验证脚本误报/跳过 | `sdk/typescript/integration/run.sh:47–48,117` 注入服务启动会拒绝的旧认证配置；`real-process.test.ts:14–16` 缺 fixture 时跳过。HTTP conformance `run.sh:268` 钉死 schemaVersion=0014，实际 /version 常量为 0023；另一个迁移水位常量为 32。 | **MIGRATE** 实进程 harness 到现有已支持的测试身份与隔离库；记录“执行了多少场景”；版本断言回到相应发布合同。对外认证约定应另查冻结版本。 |
| 中 · ad24b56 · 测试运行之间共享状态 | `contracts/workflow-http/v1/conformance/run.sh:59,97,112,206` 使用固定临时路径，61/70 与 78 的 PG 连接选择方式不同。并发任务可能互清产物、指向不同数据库。 | 每次运行建私有目录，创建/连接/清理共用经验证的数据库坐标；以两次独立并发运行验证。此次只做静态检查。 |
| 中 · ad24b56 · SDK 缺少跨字段约束 | `WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1` 的 CTR-AA-008 要求 AVAILABLE 当且仅当动作非空。`sdk/typescript/src/schemas.ts` 分别验证状态和数组，允许不一致组合；服务器生产器有相应关系。本次未观察服务发出矛盾响应。 | 先复核 Spec 身份修复与旧读者的兼容约定，再用 SDK 负例决定是否收紧解码。 |

有三类看似可合并的实现应当 **RETAIN**。WorkEligibility 的时间判断和 prerequisite READY 的准入判断分别回答两个问题。Wake 的 UNKNOWN 表示调用方不知道提交是否成功，后续查询才能建立新的 Observation。V0 命名的人类执行者工具在当前源码中显式绑定 HEN V2 的有限数据集；重命名或下线前需要盘点脚本、历史计划与操作回执。

## 下一轮收敛顺序

1. 两项主线候选可按执行记录复查；移植到活动发布线时重新固定 Base，核对 WEP/VAI 版本并复跑该线。两个独立历史的迁移号、开关和回执不得互相代填。
2. 工作线的 NOTIFY 与根预算风险优先核对已有修复。将“领取 → 发送 → 收到确认 → 可结算”的写者与回执画在同一条链上。完成条件是丢响应、重连和容量耗尽时各保留真实结果。
3. 沿用现有权威恢复与可靠性候选。跨仓接受材料和语义改变归权威所有者；文档恢复、CI 执行、业务验收各有独立的完成条件。
4. 再修实进程工具与版本断言，并审计旧确定性失败回放的 status/body/digest 矩阵。当前的修复只覆盖两种已验证的旧命令拒绝。已发现 `revise_transaction.rs` 对部分拒绝按标签计算摘要、应用层对部分标签缺映射；需根据该回执格式的持久兼容合同单独裁定。

切片授权说明：在 dd25d2f / 64f021a 的 governing Specs 中，以新责任表、claim_epoch、预算表和 NOTIFY 模块名检索，没有定位到覆盖对应实验线修复的精确实施合同。后续应核对治理采纳基线、历史合同及既有候选，再决定哪些可直接 REUSE。按 Spec 入口要求，此轮将这些风险与反例持久化。

B4 回执（dd25d2f 的 `docs/WPBC-STAGE3-CUTOVER-RECEIPT-FINAL.md`）记录服务为 64f021a、迁移 34，S4 点火被拒并回退，B5 待真实样本。dd25d2f 的迁移期望为 29，ad24b56 为 32。三者属于不同制品。本次检查访问的是 Git 与本任务的临时数据库。
