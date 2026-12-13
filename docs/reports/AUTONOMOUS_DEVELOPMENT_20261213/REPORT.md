# 自主开发与原单交付的隔离验收

## 本轮究竟完成了什么

[实施合同](../../specs/SVC_WORKFLOW_AUTONOMOUS_DEVELOPMENT_V1.md) 的验收对象是一件交接任务。服务需要把不兼容的输入恢复成指定访问的交付，保留等待、撤回和修订语义，再让原服务接收。各轮只设一个非空原目标。生成协议预先固定，具体字段名、分组和原生实例在启动进程退出后才产生。没有挑选能通过的种子。两次计入验收的运行各自包含全部故障和同一原单的交付。

必须区分三项工作。

- **演练前和轮次间**，整合者设计、编写、修正测试宿主、故障、判据和证明，独立审查者检查。这些工作有会话参与。实验没有证明系统能自己开发自己的全部恢复底座。
- **封存运行内**，发起进程退出，分离观察者发现父进程为 1、独立会话、标准输入已关闭。只有本机受限宿主、原生服务、原控制器、离线模型和固定检查程序参与。没有临场提示、改代码、改时间、手动重新派发或续写失败目录。外部会话仅只读查看状态。此处的缺席指执行链不需要发起会话，未声称任何外部进程都不存在。
- **真实业务**，本组件没有生产入口，无法替代外部开发写方、真实发布者、本人或平台。合入后仍为离线检验设施。隔离原生签收不代表任何生产原单已获签收。

[委托及步骤](PLAN.md) · [脱敏证据](EVIDENCE.json) · [实现](../../../formal/development) · [Lean 与差分](../../../formal/development/proofs)

## 证据坐标与评估

基线为 [#164](https://github.com/mayf3/svc-workflow/pull/164) 合并结果，已存在接受的 Product V17、Architecture v0.4.11 和实施合同。私有 macOS 26.6.2 arm64，Python 3.11.15，PostgreSQL 16.16，Rust 1.98.1，Lean 4.19.0。实验每次最长 900 秒，单轮最多四次生成。受信假设包括固定宿主、隔离执行边界、同机有序时钟、足够的磁盘、可信 Git 与构建环境、私库和独立恢复进程可用、所用摘要在核验对象中无冲突。断电、主机同时丢失、恶意改写整个可信环境、跨机共识不在实验内。

```text
SPEC_GOVERNANCE_MODE = COMPLIANCE
REPOSITORY = mayf3/svc-workflow
PRIMARY_AUTHORITY = SVC_WORKFLOW_AUTONOMOUS_DEVELOPMENT_V1
AUTHORITY_REVISION = sha256:e09e0c6261a51df5dbcdd253a0d50f9097da56e0282780f6acb08c3e9a89d596
IMPLEMENTATION_BASE_COMMIT = cc8d6366745070a9398649b0596835223076c37f
IMPLEMENTATION_COMMIT = 32389572837b1e6e44931ca752d252c42a8bca70
COMPONENT_TREE = a80f8e0687940bfef5f7c793fa660e97e13e5f7f
ENVIRONMENT = macOS-arm64-private-AD
EVALUATED_AT = 2026-12-13T14:20:16+08:00
ASSURANCE_LEVEL = CONTROLLED
EVALUATOR_ID = Root
REVIEW_SCOPE = FULL
EXECUTION_MANDATE = VALID
MANDATE = AD-20261213-IMPL
RUNBOOK = AD-20261213-IMPL-RUN
RECEIPT = EVIDENCE.json
IMPLEMENTATION_STATE = COMPLETE
VERIFICATION_STATE = SUFFICIENT
CONFORMANCE_RESULT = VERIFIED
CONTRACTS_TOTAL = 8
CONTRACTS_VERIFIED = 8
CONTRACTS_DRIFTED = 0
CONTRACTS_UNKNOWN = 0
CONTRACTS_NOT_APPLICABLE = 0
DONE_WHEN_MET = NO
EXPANSION_TRIGGERED = NO
IMPLEMENTATION_READY_TO_MERGE = NO
OPERATION_COMPLETE = YES
NEXT_ACTION = CONTINUE
```

这是隔离操作完成后、独立终审前的作者合规评估。`DONE_WHEN_MET` 还包括独立审查和合并后查回，终审、精确 PR 头及主干后态另由 PR 保存。未更改其他仓库或执行发布。

## 每轮结果与误判

原件在隔离树的私有 `target`，由原实验保管者按启动回执 `target/admin/launch-NN.json` 查唯一目录。表内时间均为 2026-12-13 上海。`EVIDENCE.json` 给出每轮起止、完整实现提交、计划、退出状态和原件摘要。`failure` 是失败，`unqualified` 是原任务有实际结果但证据检查有缺口，两者均不计入正式隔离验收。各次都没有改写原目录或沿用原单补跑。

| 轮 | 固定实现 | 结论与修正 |
|---|---|---|
| 01 | `a6cfb26` | 缺少第二个本机身份或准入服务端口，原生进程退出 101。`Resources` 和 49 对端口验证要求两项依赖可区分且有效 |
| 02 | `7c5f149` | 模型已给出程序，接替后提示字节核对失败。字典等值无法推出显示顺序一致，元组经过 JSON 也会改变类型。`Prompt`、32 种布局 × 4 次生成上限，统一渲染输入后再逐字节核对 |
| 03 | `94cdcf5` | 原生签收存在。两位独立复核均要求修正。消费、故障和缺席等 37 项单字段内存替换中 24 项误放。`Binding` 覆盖不完整投影，`Inquiry` 验证故障后按实际观察决定继续或保留债务。修复时回读原件，37 项全部拒绝 |
| 04、05 | `e258600` | 原生签收存在，37 项均拒绝。第 04 轮再测 18 项，13 项无效记录未被拒绝。`Transcript` 处理整数与布尔或浮点混淆、松散时序和未复核的诊断摘要。第 06 轮以新记录逐项拒绝这些反例 |
| 06、07 | `9c98a8f` | 原生签收存在，55 项均拒绝。一位独立复核要求修正。两轮均复现三个漏检，首模型早于基线、基线晚于模型、首条启动日志为零。`Causality` 证明局部有序缺少跨段约束、不同时间精度的区间重叠不能判先后。新增完整校验和启动前后证据 |
| 08 | `4f981b6` | 验收器把完成时间重用为开始时间，误拒正确开发结果，发布前停止。按原件核实提示、命令、输出和诊断，修正后仅离线复核该段。`Causality.overwritten` 证明该写法拒绝每个严格区间，`roundTrip`、`subsequent` 与 4,096 组差分覆盖两个时刻和下一尝试 |
| 09 | `3238957` | 14:17:01 启动，76.104593 秒。一轮生成 283 字节新源 `71dbf4a776…`。原生交付摘要 `84386dc0f5…`，提交摘要 `55b5cc2b73…`，64 项拒绝。计入验收 |
| 10 | `3238957` | 14:18:48 启动，70.044427 秒。一轮生成 284 字节新源 `29311ef095…`。原生交付摘要 `343f2289d5…`，提交摘要 `71aeda8a89…`，64 项拒绝。计入验收 |

完整验收轮次在 `plan.created` 到 `complete.at` 内测时，包含私库启动、故障、恢复和事后检查，排除了封存前准备与构建。该数值不能外推到线上时延。`negative` 有 37 项首批替换、18 项扩展、6 项发现及推理时序和 3 项启动事件变异。第 06、07 轮的三个问题也使用独立检查重测。验收范围限于列举路径及可信环境，未证明任意恶意伪造都能识别。

## 八项合同的直接验证

下面的 OBS 与 EVD 只指上述实现、环境和权威。每一行的 `SATISFIES` 结论限定于上述实验。关联验收编号与合同编号一致。在役环境的证据不足不能成为这些结论的输入。

| 合同及结论 | 观察 | 支持关系与拒绝路径 |
|---|---|---|
| CTR-AD-001 · VERIFIED | OBS-AD-I01 · `flight` 固定源、命令实现、模型、角色、版本与故障上限。`mission`、`ledger` 和原生测试路由绑定域、原案、访问、认领和原生处置 | EVD-AD-I01 · SATISFIES。`plan`、`fixture`、`binding`、`database`。撤权、过期、旧头、错主体、错域、提交前撤权、目标缺失或重复均拒绝 |
| CTR-AD-002 · VERIFIED | OBS-AD-I02 · `challenge.prove_gap` 用同一原输入枚举旧目录全部 3,456 种程序及 3 种引擎。每轮留存 10,368 个执行结果，命中 0。`discovery` 先于接单 | EVD-AD-I02 · SATISFIES。`gap` 逐项核对身份、次序、结果与非空原目标。另测旧格式可解、截断、漏项与重复。失败或服务停顿不算完成 |
| CTR-AD-003 · VERIFIED | OBS-AD-I03 · `claim.py` 经固定的原 `controller.handle_issue`、持久状态、`monitor` 与产品生命周期，实际创建一个开发会话。`developer.py` 只提供签名、接口约束和两条公开示例，CPU 离线推理产生函数体 | EVD-AD-I03 · SATISFIES。认领、进程、会话、提示原文、模型命令和输出、源码、退出回执与原交付相连。去掉函数实际交付失败，错认领、过时代、重复或假启动不能成立 |
| CTR-AD-004 · VERIFIED | OBS-AD-I04 · `pure.py` 只解释受限 Python 字典投影，拒绝任意调用及常量答案。`probe.py` 独立读固定包，每轮检查哨兵、64 组未公开负载、2,681 行和原输入 | EVD-AD-I04 · SATISFIES。`exam`、`optimization`、`consumer/ack`。错误低成本实现被淘汰。错读、混代和错误消融都拒绝 |
| CTR-AD-005 · VERIFIED | OBS-AD-I05 · 文件锁下按前态摘要和权限预留，原控制器在模型子进程运行时被终止。新控制器重读认领并接管同一存活写者。13 个账本事件，4 次不同的授权预留 | EVD-AD-I05 · SATISFIES。`controller-start`、`succession`、`controller-attach`、`ac/released` 和 `ledger/journal`。双进程竞争仅一次成功，拒绝迟到写与未查明效果。失去恢复者时不宣告已恢复 |
| CTR-AD-006 · VERIFIED | OBS-AD-I06 · v43 → v44 的真实 DDL 事务中断，原迁移恢复后，组合试用在读取优化器前中断，旧读者复验后重试 | EVD-AD-I06 · SATISFIES。原生轨迹、`interrupted/incomplete`、`rollback/ack`、`fresh/ack`、`current/ack`、`consumer/ack`。高水位 8 → 9 → 10 → 11，旧收据不补造，旧发布失败 |
| CTR-AD-007 · VERIFIED | OBS-AD-I07 · 激活程序实际输出进入 Rust 接收端。宿主退出后由只读 SQL 从原生记录反查唯一实例、访问、请求、签收及事件。每轮 1 次提交、3 张完成回执、版本 4、RESOLVED、TERMINAL | EVD-AD-I07 · SATISFIES。`database` 与 `audit.json`、交付字节、提交封装及事件一致。0 张本人卡，0 次升级给人。错单、缺收据、不完整批次和不明旧效果不算完成 |
| CTR-AD-008 · VERIFIED | OBS-AD-I08 · 发起器退出后独立会话推进。验收在监督程序退出后重算，核对完整时间顺序、冻结输入、子进程和原生后态。原始失败保留 | EVD-AD-I08 · SATISFIES。`absent`、`worker.exit`、`negative`、`complete`。每轮拒绝 64 项变异，离线复验再次比对原结果。异常文件、路径替换、缺项、时间逆序与交互输入拒绝 |

## 推导、实测与适用边界

1. `Strategy` 在显式给定的合法动作、非空后继和终点上证明有界策略存在与递推计算等价。没有可执行动作的未完成状态无法靠轮询取得进展。4,096 张有限图的独立求解中，2,776 个起点无法保证获胜。重启时总回到固定预算的策略在 1,102 个起点保证获胜，选择最小可保证深度的策略覆盖全部 1,320 个可赢起点。真实开发用有上限的探索，未把现实问题映射成必胜游戏。
2. `Development.allPrograms` 要求选择、分组和排序不能凭空引入缺失字段。其前提在本次旧目录通过源代码、非空目标和全枚举核对。新增行为是从两层对象到原事件的六字段纯解码程序。模型看到接口及两条公开输入输出，没有正确源码、盲测行、原数据库或最终提交。`Development.restores` 需要往返相等。对允许的固定字段投影，用六个不同哨兵、盲测与真实交付核验，未推及任意程序。`Development.weak` 保留任意有限预算中一直生成无效结果的反例。
3. `Succession` 和 `Identity` 分离控制器与开发写者。受信宿主在控制器中断前后检查真实进程组、启动时刻和程序身份摘要，接替者再用新随机量绑定存活写者的回复。原 AC 进程在私有边界内看不见完整进程时钟。孤儿进程退出码仍是 `unavailable`，不可补为 0。接替控制器实际退出 0，写者持久状态为 completed，结果经日志和消费另验。没有另起一个开发写者或模拟 Core 持有开发权。
4. `Binding`、`Transcript` 与 `Causality` 分别约束完整字段、类型与精确证据、有序事件。毫秒、微秒和纳秒按半开区间比较。先核实缺口绑定和初始握手，后核实每个模型进程的开始与结束，再核实原控制器的接替终态、组合验证和消费。后继控制器更新的握手时间单独检查。证明只约束所建模型。通过逐条 `#print axioms` 审计，依赖上限为 `propext`、`Classical.choice`、`Quot.sound`。没有把 Python、Rust、外部控制器或业务实现称为已由 Lean 全量验证。
5. `ServiceTime`、`Bootstrap`、`Readback` 与 `Uncertainty` 分别要求服务上界、独立恢复路径、终止或已提交效果的可知性。无法判明的状态必须保留。`Batch` 研究相互独立时的联合进展以及共享条件使逐项成功失效的反例。实现另用 `ledger.batch` 检查非空、无重复、逐单覆盖。真实生产所需这些前提没有由本次实验确立。

## 真实实现、真实权威输入与替身

| 输入和固定版本 | 实测与缺失 |
|---|---|
| Svc `906e4e99a471b1241ba7c21e1b3cb41cf2c4551b` 与 `cc8d6366745070a9398649b0596835223076c37f` | 从本仓 Git 离线构建两份测试程序。前版导入既有测试与私库适配，不改原实现和迁移。v44 单独运行 16 过、0 失败、1 项默认忽略，忽略的 `custody::mission::worker` 在主实验分步实跑 |
| agent-control `a823eca5ac55bf51752a94a760f284d4a83b5f77` | 由 Git 原始对象读取 Python 及对应规范。原认领恢复 26、预备公平 22、确定性续行 10、产品关联 33，共 91 过。前两次独立套件运行中，确定性续行分别遇到测试环境的 Git 工具和内建配置访问问题。固定命令行工具，只向套件开放安装包的内建配置只读路径后重测。主实验使用合成命令及本地传输，实际控制器、文件锁、进程与模型。无真实工单网关、远端接单或开发 PR |
| Core 安装对应 `dffd802369f0633bc8bf09211989dc9526dac576` 与主干 `7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87` | 核到安装面所用的 6 个开发模块及两版本各 6 项 `DEC-` 原测试。开发写权退役。另做 3 组归档读取，第一组旧版和主干的可读高水位为 2 和 1。未核整个安装等价 |
| 工作台 `c8b6e8e10cea536f2a8b926a7d0f95c1045a77e6` 与 IT `f96f39ce3ad4245a60659b0f78cb14b08d5e1235` | 固定真实注册表、生成器、验证器和源文件。原输入、替换引用、置空引用报错分别为 0、0、2。两个历史声明对象在本地固定输入中缺失，不能从校验 0 错推出可取或已授权。32 个选择器输入，初始可选 3、收紧后可选 1、再去掉第三个可选 0。差分与演练分开，未改这些仓库 |
| 只读 Lean 底座 `0c1bffe2c55afabe1510b20a53f4147d6a2d50da` | 将 `Agent.Progress`、`Joint.Intervention`、`Agent.Evidence` 及依赖共 11 个模块按 Git 原文复制到本项目私有区编译。新增命题只在本项目内 |
| 本机离线模型及引擎 | GGUF 权重 `59350650cf93203c9ffb9182edbd79becfd7648c47ea45664351d7fd56bd6cba`。`llama-completion` 二进制、两个测试程序、PG 工具、桥接文件、控制器和源清单摘要见 `EVIDENCE.json`。调用无工具检索、无外部网络，标准输入关闭 |

**代价和收益**。旧目录在新格式下无法交付。模型只新增一段解码程序。原搜索器重配基建适配、工作台、工作流和优化器四个已有槽位，和新源一起封装成完整版本，由新的消费者进程逐项读取。固定校准集上 `scan` 和 `index` 均正确，行访问量从 480 降到 80，选择后者。仅访问 4 行的 `firstOnly` 因错误被拒。该数是校准样本访问量，不是运行耗时、费用或生产收益。模型预算、重验和故障恢复都有额外开销。

**实测故障**。原生序列为 `start 0 → upgrade 79/0 → take 73/0 → legacy 0 → observe 0 → continue 78/74/0`。79 为执行迁移后、事务提交前进程退出，重开时先验证 v43 和无部分对象。73、78、74 为原生提交后中断，通过原键查回。`legacy 0` 表示旧写入被拒的测试通过。组合试用另在不完整读取时退出 76，原读者校验后才再次试用。故障均预先约定。这里测试了恢复分支，没有测试未知根因的任意自维修。

## 复核与后续决策

在含上述基线和实现的干净检出中，先看 [步骤](PLAN.md)。以下验证使用绝对路径 `LEAN_BIN` 指定 Lean 4.19.0，私有 `target` 目录模式为 0700。验收结果为 25 个 Lean 模块 188 条定理、18 项本地测试及两个 Python 版本分别 105 项原连续性测试。命令退出均为 0。GitHub 原有 `formal-proofs` 工作流另测原有模型，不能用其绿灯代替以下检查。

[合入后补记](recheck/README.md)记录重查时发现的临时目录问题和新增的独立诊断。以下命令在 macOS 的干净检出根目录执行。须使用本账户拥有的私有目标目录及不经过符号链接的临时路径。系统默认临时目录即使最终指向同一目录，也可能因中间分量为符号链接而被账本拒绝。

```sh
(
set -eu
umask 077
mkdir -p target
test ! -L target
test "$(stat -f '%u:%Lp' target)" = "$(id -u):700"
export TMPDIR="$(pwd -P)/target"
git diff --check cc8d6366745070a9398649b0596835223076c37f..HEAD
git rev-parse HEAD:formal/development
ruff check --isolated --no-cache --select F,B formal/development
python3.11 -ISB formal/development/test_contracts.py -v
python3.11 -IB formal/development/proofs/verify.py "$LEAN_BIN"
python3.11 -B -Werror -m unittest discover -s continuity -t .
python3 -B -Werror -m unittest discover -s continuity -t .
python3.11 -IB docs/reports/AUTONOMOUS_DEVELOPMENT_20261213/recheck/verify.py "$LEAN_BIN"
)
```

完整新演练的额外要求为上述 macOS 环境，`/usr/bin/sandbox-exec`、Homebrew PostgreSQL 16、`/opt/homebrew/bin/llama-completion`、Rust 离线依赖与私有 `target/cargo/registry`、前述两次 Svc Git 提交、绝对路径 `AGENT_CONTROL_CHECKOUT` 指向包含固定提交的本地对象库、`WEIGHT` 指向上述权重。Unix 套接字路径须容纳于 103 字节。每次在新的私有检出构建一次，保留磁盘和时间余量，禁止使用真实数据库、用户配置或业务凭据。命令不推送或部署。

```sh
umask 077
python3.11 -ISB formal/development/prepare.py "$AGENT_CONTROL_CHECKOUT"
python3.11 -ISB formal/development/flight.py launch "$WEIGHT"
```

`launch` 的输出仅为定位信息。每轮用新目录，不能以启动回执判通过。待 `complete` 或 `failed` 出现且私库已退出后，只对已完成同版本记录执行下列检查，`FOLDER` 使用启动时返回的目录名。缺少可信原件、程序版本或未终止时不能据此验收。`archived` 依照当时观察时间复核，重新计算结果和反例集，替换为原始见证者 PID 后精确比对完成记录。原件摘要还须对照独立留存的计划与 `EVIDENCE.json`。该工具不恢复任务，不重作 SQL 查询或重新获取权限。

```sh
LAB_WEIGHT=$(realpath "$WEIGHT") \
LAB_MODEL_BINARY=$(realpath /opt/homebrew/bin/llama-completion) \
python3.11 -ISB formal/development/controls.py "$PWD/target/$FOLDER"
```

工作台与 Core 的验证使用[原有离线输入说明](../obligation-continuity/REPORT.md)的六个只读变量，在 `formal/continuity` 下用 `python3.11 -BS registry.py` 和 `python3.11 -BS archive.py` 运行真实校验器及归档差分。agent-control 的四组测试按 `test_claim_recovery_loop.py`、`test_prepared_fairness.py`、`test_deterministic_continue.py`、`test_product_linkage.py` 分别在隔离的原始 `controller` 副本中跑 `python3.11 -ISB -m unittest discover -v -s tests -p <文件名>`。Core 退役测试分别取上述版本 `packages/development-execution/test/retirement.test.js`，以原安装对应模块或主干模块在私有环境运行 `node --test --test-name-pattern=^DEC-`。禁止接入正式传输或写入源对象库。

**生产判定单列**。本轮不产生在役权限、服务注册、旧案纳管、不可代理证明、执行终止证据或发布回执。真实的开放协助仍须走原生权限和原访问处置。未知效果不重放，禁止借变更版本、换单、假造本人决定或伪造服务身份绕过。没有验证生产宿主、业务写者、全部真实授权输入和每项原单的端到端效果。本组件对生产能力和生产业务验收的结论均为 UNKNOWN，未执行生产操作。
