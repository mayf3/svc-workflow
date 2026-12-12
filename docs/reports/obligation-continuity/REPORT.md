# 原单恢复组件的隔离验收

## 结论的范围

本记录核验 [实施规格](../../specs/SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1.md) 第 9、10 节的本地能力。[实施计划](PLAN.md) 绑定委托、私有目录、故障和停点。业务目标有四类，分别为旧案恢复、工作台与基建的材料交付、升级与优化器恢复、平台原操作核账。每批固定四条**隔离原单**，其中一条配置修复、一条文章、两个独立平台操作。每次按隔离身份与授权建案，禁止从结果里挑选分母。

- 开发 Agent 编写、审查并返工。整合者设计测试目录、故障、证明和复核逻辑。开发过程有多次改版。这里的无人运行只涵盖一次封存启动后到逐单验收或诚实停点的工作进程。
- 执行者是具备固定观察、候选和检查接口的测试宿主。它运行真实实现并自主选路。候选是冻结的四项配置。没有开放式模型改写源码、发布跨仓变更或在运行中变更验收定义。
- 在全新私库中使用合成身份、内容、授权、时间、投递目的地和效果提供方。原生图检查覆盖经过脱敏的结构、模式、角色等价关系和允许边。真实正文、线上身份、外部平台和个人决定均未进入仓内工装。
- 正式服务、正式宿主接入和生产操作不属于这份实施授权。任何一项原生前提未知，都不得从本报告派生业务许可。正式任务的完成、外部操作结果与自主交付均未获本记录验收。

## 固定坐标

| 用途 | 固定对象 |
|---|---|
| 已接受的治理与规格基线 | [#160](https://github.com/mayf3/svc-workflow/pull/160) 合入 `0f3ce273fc6e19f3d78058087e1f79652d1eb0be`。实施 Spec Git blob `1d4ccbe2229ec6d118b482d7d5866a7f65430902` |
| 可嵌入代码及单测 | [#161](https://github.com/mayf3/svc-workflow/pull/161) 的 `d7eb4f9aeb6470c00971a13ab73e79ebbad7b8e8`，`continuity` 树 `8b919cb1cd80b115bc5f70e6b5d30e2ff4f816ce`。`attest.py` 验证祖先关系、已提交文件、无额外文件及重测结果 |
| 本轮隔离宿主和证明 | `e1d9d5a2d9947a38da6ba373c18843547c9f244c`，`formal/continuity` 树 `426e9692417fdadf6b4597bff51a02a7d771fa3b` |
| 既有回归 | `formal/unattended` 树 `36dda5d182885dc2bbc990e5c2b996967bc355cd`，同树历史对照见下文 |
| Svc | 从上述主干基线离线构建 Rust 测试程序，44 个迁移的集合摘要 `01727304b1b87cd66f7914e2ef02c48a2a625789e524d8650c10538ef7ae4b64`。原生控制组二进制 SHA-256 `fe5deb8a6f3590742d603110b83c1f09fc62943a79a97b133fa08eaa7774c472` |
| Core | 安装对应源码 `dffd802369f0633bc8bf09211989dc9526dac576` 与比较版 `7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87`。被测安装模块逐字节复核。传输模块 SHA-256 `4251eb8c6c8af82c3c0ea37d524a8496df1778b957047062137739933508af50` 在该安装版不存在 |
| 工作台 | `12ebeadb5aa04b9425b2eafb1e5e47e8918b4c06`、`b7c7863b4450319748510a01aa706be4bcb23d9d` 两个被引用对象。`c8b6e8e10cea536f2a8b926a7d0f95c1045a77e6` 生成器与 `21ef42bd6ab6a58a24307477608eb0c47ee8c612` 候选清单 |
| 运维 | `f96f39ce3ad4245a60659b0f78cb14b08d5e1235` 的 service、route 声明及原生清单检查器 |
| 输入图 | `formal/unattended/commitments/definitions.json` SHA-256 `f3c630fc845226b77d064cf34af53985110064fbdb84197bc858fa5835678fef`。独立只读快照重建的四版本共 32 节点、38 边的规范投影与其等值。该投影不保留线上主体标识、实例、指令原文和授权 |
| 环境 | 本机 macOS arm64，Darwin 25.6.0，Python 3.15.2，组件兼测 Python 3.11.15，Rust 1.98.1，PostgreSQL 16.16，Node v25.6.1，Lean 4.19.0 |

## 复核步骤

在同一提交或只增补报告的直接后继中，按 [私库说明](../../../formal/continuity/native/README.md) 准备短路径、macOS Unix 套接字、离线 Cargo 缓存和本机工具。`target` 为当前用户独占的本地目录，模式 0700。下列变量均由受信测试方绑定本机已有的只读版本，不能指向线上数据目录。`CORE_SOURCE` 和 `CORE_MAIN` 为可解析上表提交的 Git 对象库，`CORE_INSTALL` 为对应只读应用文件，`CORE_NODE` 为 Node 可执行文件，`WORKBENCH_SOURCE`、`ITOPS_SOURCE` 为只读 Git 库，`LEAN_BIN` 为精确版本的编译器。根目录执行，使用全新文件名，私有原始记录不进入版本库。

```sh
set -eu
umask 077
export GIT_ALLOW_PROTOCOL='' GIT_NO_LAZY_FETCH=1 GIT_OPTIONAL_LOCKS=0
export GIT_TERMINAL_PROMPT=0 PYTHONDONTWRITEBYTECODE=1
python3 -B .agents/tools/verify_governance.py --target . --require-accepted
git diff --check 0f3ce273fc6e19f3d78058087e1f79652d1eb0be HEAD
ruff check --isolated --no-cache --select F,B continuity formal/continuity
python3 -B -Werror -m unittest discover -s continuity -t .
python3.11 -B -Werror -m unittest discover -s continuity -t .
out=$(mktemp -d "$PWD/target/oc-check.XXXXXX")
python3 -B -m formal.continuity.native.check </dev/null > "$out/native.json"
cd formal/continuity
python3 -B -IS native/check_guard.py > "$out/cleanup.json"
python3 -B -S boundaries.py > "$out/rewind.json"
python3 -B -S transport_regression.py > "$out/transport.json"
python3 -B -S clock_check.py > "$out/clock.json"
python3 -B -S notification_check.py > "$out/notification.json"
python3 -B -S -Werror verify_models.py > "$out/local.json"
python3 -B -S exercise.py lost-ack fail-before split split-no-read split-held installed partial held upstream \
  </dev/null > "$out/observations.log"
batch=$(head -n 1 "$out/observations.log")
python3 -B -S verify_models.py "$batch" > "$out/proof.json"
```

检查表中的模块位于 [组件](../../../continuity) 或 [隔离实验](../../../formal/continuity)。命令只允许访问受控测试资源。全批复核要求九种场景全部出现。重跑会产生新的 UUID、时间和回执，验收依据为原键、因果关系和不变量。原始归档的摘要用于复核对应批次，不能要求新一轮生成相同 UUID。

## 合同、反例与可重复证据

下表将 `CTR-OC-`、`ACC-OC-`、`OBS-OC-` 与 `EVD-OC-` 的末三位逐项对应。各项均适用。`VERIFIED` 仅指表头的受控环境及指定合同。对生产环境没有继承关系。

| 编号 | 实施与直接依赖 | 观测和可推翻条件 | 关系及结果 |
|---|---|---|---|
| 001 | `engine`、`evidence`、`contract`，保留既有身份、审计和授权边界 | 默认关闭。重算非空清单，拒绝空集、替换、未知审计、跨安装或异域证据。两域分开登记 1 和 3，交叉读写的 404、403 不改变原单 | SATISFIES · VERIFIED |
| 002 | `journal`、`engine`、`bundle`，宿主独立控制提交和高水 | 并发、预算预扣、失败、崩溃续读、过时写、时间倒退、软链接、缺库和单边回退。故意使首单反复变化或凭据过期，核对其他原单轮转。对双重回退的反例见下文 | SATISFIES · VERIFIED |
| 003 | `decisions.assistance`、`native.check`、`ledger`，SWEC、WEC、ADH、旧案和受管受理 | 完整投递组的原生开案后普通提交返回 `assistance_open`，补生被拒。已有合法 Owner 可补救。只有原投递、案、访问、结束、代次和未消费等同时吻合才复查。解案与原单推进分别在提交后丢应答，客户端退出 −9，按原键重读 | SATISFIES · VERIFIED |
| 004 | `registry`、`material`、`receivers`、`transport_regression`，工作台、运维和各自消费权限 | 两个非空声明在指定提交均缺对应项目对象。原运维检查对原值、替换值、空值分别报 0、0、2 错。候选以真实清单重生成，二次调用净预算 0。两点各须验权再取件，撤销后无受限读取，同哈希换根和协议混用被拒 | SATISFIES · VERIFIED |
| 005 | `recovery`、`archive`、`schedules`、`publication_check`、`native.canary`，发布和调度合同 | 恢复正例使用三个候选，四次中断，先拒绝丢代、再自动恢复缺收件的试版、再通过独立后验。重开账本、核查代指针和原单。验证一次自然运行、前后 SQL、同规范新图试点和受控通知，拒绝跨批替换、越槽、换作业和旧运行 | SATISFIES · VERIFIED |
| 006 | `decisions` 与独立 `provider`，既有提问与效果边界 | 两个平台键、各自读写域和原始意图。测试错户、换动作、过期、撤销、迟到、未知、无提交保护及唯一本人。已核效果可在合法读权内复查，不再发。无送达证据不计已问。测试提供方复读后拒绝二次写入 | SATISFIES · VERIFIED |
| 007 | `decisions.dedupe`、`native/controls.rs`、`verify_models`，授权查询及迁移 0036 | 实际受限投影三对逐字节相同。仅 HUMAN 在途时个人与 Agent 列表各 0，全量为 1。逐去三项过滤的实测见下文。原始同串约束命中 1 个，业务别名无保护可建 2 个，受控等价键串行后 1 个 | SATISFIES · VERIFIED |
| 008 | `mission`、`exercise`、`readback`、`evaluation`、`origin_checks`、`native.guard` | 关闭输入，固定进程组、故障和完整输入集。独立端从落盘验原单、高水、意图、发布、投递与效果。漏单、提前观察、夹入人工、域间交换、替换凭据、少件或多件均不得报无人完成 | SATISFIES · VERIFIED |

适用的上位不变量按实施规格第三节逐项保留。Product V16 与 Architecture v0.4.10 将修改限定在本地组件和测试面。ADH、AA、Owner Obligation、Governance Child Return、Activation、Anchored Succession、Core Stale Reentry 与 Pre Admission Recovery 的既有入口没有被扩展。通过安装前提、负例和变更范围核查这些约束。并未对其他仓的全部合同重新签发合规结论。

### 旧案与责任

旧案能否由当前 Owner 正常补救、可否增加委派权限、是否实际被受理、前次执行是否确证结束，是四个独立事实。Owner 与原执行人相同在原生测试中确实成立。能处理案件，不推出能拿到缺件、执行平台动作或签发新授权。无前序投递的对照允许合法处理已有求助，不能沿缺依据的路径再派。模拟部分投递时仅有两个回执，四单开案数为 0。跨域受限操作单独保留拒绝回执。

仅查历史摘要或只查自己的任务，都无法从未见记录推出没有业务在途。原生 HR 样本同时满足三条件的数量为 0。去掉状态、执行人、生命周期的结果分别为 1、1、0。最后一项在该样本中相同，因为终态未分配执行人。独立对照 24 种枚举，仍要求每个过滤条件。最终创建提交的业务等价键保护只在隔离受控端实现，不能推定现有生产唯一索引提供该保证。

### 版本、账本和修复顺序

1. 原始槽为工作台清单、基建读者和交换配置、工作流版本和适配协议、优化器策略。每次尝试使用持久意图与同一原单额度。目录内容始终为数据。测试优化器初次保留 3 项，新策略对相同输入只保留 1 项。没有对外写入工作台、仓库或调度器。
2. 候选一在归档存在较高代次的样本上复现从 2 到 1 的读者回退，切换前被拒。候选二切换后丢失一项授权消费证据，进入隔离并在新代恢复旧束。候选三分别核回两项实际消费，独立后验成功。完成三次尝试的域各累计扣 3 次，活动代从 0 经 1、2 到 3。
3. 强杀点为 `RESERVE:prepare`、`SWITCH:seal`、`ROLLBACK:commit`、`ACCEPT:seal`。新进程按原意图续行，核对故障前后事务、余额、业务键和完整四槽。切换后未决时若失去所需写权限，仅有检查和恢复权限仍不足以盲目完成原切换。
4. `boundaries.py` 复现必要假设。只恢复旧账本而保留独立高水返回 `UNKNOWN`。若把账本和见证同时原地倒回，原意图可再次被当成 `REPAIRED`。私有双文件能检出单边回退。正式宿主必须在回滚域外保持不可倒退的独立见证，并在提交时约束原生写权。尚无证据认定该生产前提已满足。
5. 合成私库升级分别记录版本、原生摘要、规范定义摘要、三条命令、六次被拒的不可变修改和零新增原单库实例。原生控制另验证发布后失联、原命令重放和十种输入篡改。双域另检异域发布 404。只有检查者和消费者均取得只读资格才能传递相应发布事实。

### 调度、交付和真实输入边界

- 真实 Core 自助调度层依次提交 1(v9)、2(v10)、3(v9)、4(v10)。两版实现的首次创建、更新、试点时间采用合成日历。存储锁的超时钟保持单调。跨槽 20.524 秒的负控由原生代码将下个时隙推至次日。旧授权不跟随，原时隙运行和投递均为 0。另检自然边界的 0、5、999、1000、1200 毫秒偏移，只有最后两个满足该样本的条件。
- 每次实际调用同时核对 `jobId`、`scheduleRevision`、`occurrenceId`、`runId`、`requestId`、`idempotencyKey`、`payloadHash` 和 `nominalScheduledAt`。按旧键重开后不得多执行一次。测试目的地始终为本地记录器。发送前失败与送达后应答丢失都产生 `not-delivered`。只有后者有独立落盘的同键收件记录。原调度状态原样保留。
- 试点在第二个独立私库重新发布相同的规范 v10 图。该库的版本 UUID 和原生摘要独立生成。用原调度调用与规范发布摘要绑定 `NON_BUSINESS_TEST`，从 `sourcing` 经 `outlining` 到 `outline_review`，重放建立和两次提交，原生实例仍只有 1 个，提交 2 次。两条 `EXECUTION_KICK` 对应提交后的新访问，尝试发送、真实送达、业务待派均为 0。该试点没有运行原库物理 v10 实例，也未替换原 v9 单。
- 文章目标边界为通过读者测试，停在 `approval`。平台目标为核回独立受控效果。两个测试平台在一个隔离 SQLite 内分键、分授权，均无外网。不得据此推断真实文章质量、草稿、最终审批、内容发布、真实平台幂等性或通知送达。
- 完整演练里的材料为测试字节。另做真实输入差分，从原始访问及两次提交绑定三个来源引用和提纲，在只读前后核对同一摘要。仅在隔离交换端用相同字节试验两个独立接收位置。引用控制载荷 389 字节。撤销一方后从 2 个收件变为 1 个，跨域和重复回执均不得通过。此项仅为隔离替代授权的输入差分。原文、私有坐标和通信未写入本仓。

### 审查发现与证明范围

1. 第一个实现头 `4930410` 曾接受观察区间右端点的过期证据，高代被拒后又放过低代，或允许第一单反复变更使第二单永不被选中。核账还可能误认没有触发的记录、其他单的决定和过早的干预读数。保留反例，按提交处重读、高水单调、持久轮转和逐单绑定修复。测试新增项用旧实现复查后，再对修正版核对。`Assurance`、`Progress`、`Coherence` 和 `CommitBoundary` 分别检验欠账、轮转、同源和提交条件。
2. `e6a56b1` 通过了当时七组演练，仍能在两域交换基础设施验收结果。单字段变更和整份调换曾被放过。另有先取件后拒绝的问题。当前在取件前检查，验证不可变业务坐标及其收件，用 SQLite 独立重建意图、代与阶段。七组不同绑定生成 14 份不同收件。`Custody`、`Lineage`、`Durability` 和 `Origin` 约束绑定、因果、耐久和来源。
3. `7f1afa6` 可单独误认来自另一批次的发布编号。改为直接从同库只读 SQL 见证重算投影。首次回归因文件白名单漏列新见证而中止，随后正反两类目录均要求同一证据。`Observation` 检验录入的值、原生见证和目录条件。`Dispatch` 区分安排、受理、持久送达与原单。
4. `29eebfa` 的独立调度检查对两处期限同时漂移不敏感。原封存字节核对会检出。六个已运行样本各 15 个副本变体，旧单项检查放过 90 个，新检查全部拒绝。两版固定 Core 在新建、无覆盖时使用第 3 版记录和 3600000 毫秒预算。受控时钟在时隙后 1200 毫秒录取并保持不动。`Timing.valid` 要求同一预期截止时间、三条历史的时点完全相符，另由原生检查逐条验明原因、状态和类型。两版独立通知试验各覆盖四种情形和 36 种拒绝。此处的等时历史不可作为真实长任务的一般判据。
5. `Limits` 及其他模块把条件和结论分开。反复出现某个解不足以保证轮到时仍有效。有限、持续可行、额度与有效期能覆盖选取至复核，有公平调度、可信输入和可终止的实际检查，才能用递减量推出有界进展。新的责任加入、证据撤回或目标变更均需重新核账。授权是有时效、有范围的事实。角色名、一次成功的巡检或历史意愿不能单独推出当前同意。

### 既有实现与分布式模型复核

- 从同一 `formal/unattended` 树复核 `formal/unattended/commitments/suite.py` 的 11 个阶段，独立比较记录中有 201 个既有定理、2004 个比较向量和 110 个项目测试。两个新目录的比较结果摘要相同。生产验收字段仍为 `UNPROVEN`。该树的历史比较保留原坐标。
- 只读取 `primitives` 的 `8e608dc618980a7208844643541e0ba426c17b4c` 与 `5a389dc9aa233e8014522565d68321c200d87240`，核对 `6eb0f30e408d33959f35c62a4aecf88c6f68b447` 的相关文件。在独立目录编译 27 个直接和传递模块。运行 `M5Oracle.exportVectors` 重建 13 项历史输入，另运行 `M5DistributedOracle.emit` 重建冻结 TSV。历史 13 项用于定位和选例，不作 13 项逐字段符合性声明。
- 对后者，以本次实施基线的 `src`、`tests`、`migrations` 树离线构造 `m5_delegation`、`m5_assistance`、`m5_repair` 和 Core 的 `peer.rs.txt` 测试。使用同仓 `46da7fb159605b214252098efc03378c8d18fb28` 下 `formal/m5distributed/autonomy/round4` 的构建和私库工装。在临时构建里绑定本次 Svc 基线，保留原生代码，增加测试输出和冻结的 T7 测试脚本执行许可。每个目标在独立 PostgreSQL 16 私库运行。另运行 Core `test/identity/m5-oracle.test.js` 的两项测试，核对实际跨进程 peer。受控主机使用 `agent-development-governance` 的 `ad0f3ab658755496fb425c1f0878ad15a693e5a5`。在 `8d73e89ab7fa84af53ab17f0e1e8de8dc7c1fcf1` 核对同一验证器，另跑 29 项原生测试。没有真实外部投递。
- `workflow-healing-sensors` 的安装版 `7e9281a214d5d63496b6c6be82e5fb5fe9287493` 在隔离测试三项列表中只复用了队首，后两项均未取到。简报版 `b572bc9b02536e94b98f181743ac865250f4faec` 和主干 `73eadc05d33895d258dc05298c9eb0d71f3c7ba4` 均扫描两项、复用一项、新建一项，未知结果预留名额。分别跑 36 和 80 项选择测试。仅比较桥接调度算法，动作与网络边界由隔离端替代。
- 新鲜 TSV 的对照覆盖为 Svc 的 `core` 16/16、`gate` 14/252、`ledger` 15/22、`policy` 12/12、`handoff` 1/3、`closure` 11/55，以及传感器 `tests/m5_02c_vectors.py` 的 34/137。斜线前为用例数，后为字段数。扣除重复的 `closure`，以及单独复核的 Core 项，合计 **92 项、442 个字段**，在该输入上无差异。该对照与本轮组件的定理及向量不合并计数。

对前述复用队首的样本，用原模型直接证明。在每轮重新读取同一队首、配额为 1 且先截断的假设下，任意多轮可有同样多的复用和零次创建。新样本的可达性不蕴涵后续任务必然完工。用上面的固定模块目录作 `LEAN_PATH`，可独立编译以下片段。

```lean
import AgentWorkflow.M5SystemSafe

set_option autoImplicit false
namespace FixedPoll
open AgentWorkflow.WpbB3FairReconcile

def count (q : List Candidate) : Nat → Nat × Nat
  | 0 => (0, 0)
  | n+1 =>
    let p := count q n
    let x := scanTruncated q 1
    (p.1 + x.reused, p.2 + x.created)

theorem stalled (tail : List Candidate) (n : Nat) :
    count (⟨"h", .reused⟩ :: tail) n = (n, 0) := by
  have same : scanTruncated (⟨"h", .reused⟩ :: tail) 1 =
      scanTruncated [⟨"h", .reused⟩, ⟨"b", .created⟩] 1 := by
    simp [scanTruncated]
  obtain ⟨hc, hr, _⟩ := fixed_head_starvation_counterexample
  induction n with
  | zero => rfl
  | succ n ih => simp only [count, ih, same, hc, hr, Nat.add_zero]

def q : List Candidate := [⟨"h", .reused⟩, ⟨"b", .created⟩, ⟨"c", .created⟩]
theorem one_reachable :
    let r := scan q none 3 1 1 {}
    r.scanned = 2 ∧ r.reused = 1 ∧ r.created = 1 ∧ r.cursor = some "b" := by
  decide
end FixedPoll

#print axioms FixedPoll.stalled
#print axioms FixedPoll.one_reachable
```

## 本次运行与独立读回

封存启动和结束时间为 `2026-12-13T03:06:16.908500+08:00`、`2026-12-13T03:13:40.480962+08:00`。九组独立进程顺序执行，进程计时合计 438.460 秒。正常退出全部为 0。封存输入检查、空标准输入、各自目录和结束后读回都通过。表中“收件”为受控通知目的地的记录数，和文章两处材料消费分开。`installed` 仅使用对应版本的被测模块，仍配有隔离传输适配、授权和恢复宿主。

| 用例 | 预设条件 | 原单达标 | 余量 | 调度通知状态 / 收件 | 平台效果 | 秒 |
|---|---|---:|---:|---|---:|---:|
| `lost-ack` | 通知落盘后丢应答 | 4/4 | 0 | not-delivered / 1 | 2 | 55.408 |
| `fail-before` | 收件前失败 | 3/4 | 1 | not-delivered / 0 | 2 | 57.008 |
| `split` | 两域独立就绪 | 4/4 | 0 | delivered / 1 | 2 | 60.797 |
| `split-no-read` | 缺跨域发布读权 | 3/4 | 1 | 未启动 / 0 | 2 | 56.747 |
| `split-held` | 两域均缺证 | 0/4 | 4 | 未启动 / 0 | 0 | 35.852 |
| `installed` | 安装版模块组合 | 4/4 | 0 | delivered / 1 | 2 | 50.520 |
| `partial` | 缺平台前提 | 2/4 | 2 | delivered / 1 | 0 | 44.428 |
| `held` | 单域缺证 | 0/4 | 4 | 未启动 / 0 | 0 | 28.786 |
| `upstream` | 主干模块组合 | 4/4 | 0 | delivered / 1 | 2 | 48.914 |

- 首尾两组以及 `split` 和 `installed` 各自的四个原目标均已达标。四组每组记录 8 次原始派发、12 次迁移，最终节点 `done`、`approval`、`done`、`done`。所有组均无辅助办结和新增责任抵消。四单完成时原单的实际业务目标仍受测试合同限制。
- 另五组分别保留 1、1、4、2、4 单。缺发布读权或缺可信送达的修复任务停留在 `step_2`。缺平台前提的原单仍在 `waiting_authorization`。全缺证时提纲仍在 `outline_review`。不得将预期阻断折算为清零。
- 七个执行升级的组含九份独立恢复账本。预置 36 个局部进程强杀点。九份均重读到四个完整槽位，代序列 `[0,1,2,3]`，每份实际扣 3 次。其余两组没有启动升级。两次原生提交后失联属另一种故障。全批 628 项来源检查均通过。私库退出控制另核对持有者死亡、独立实例仍存活与两套隔离资源释放。清理超时或有残留时只给 `UNKNOWN`。
- 本轮 `formal/continuity` 的 12 个 Lean 模块共 179 个定理，核对逐定理依赖，只允许 `propext`、`Classical.choice`、`Quot.sound`。比较 1999 个向量，包含独立可跑的 985 个及六组实际调度各 9 个时间对照。宿主原生行为是执行和差分证据，未证明 Python、Rust、JavaScript、SQLite 或 PostgreSQL 的编译实现等价于 Lean。队首补充证明和历史套件单列。
- 同一组 94 项库测试分别在两个 Python 版本通过。治理匹配、`git diff --check` 和指定 Ruff 规则均通过。上游自动化的 `formal-proofs` 与这次受控运行分开验收。未修改生产 Rust、迁移、发布入口、调度存储或外仓。

### 复验摘要

以下为当前批次的原始文件 SHA-256。`inputs.json` 包括结尾换行，`run.json` 内的规范输入摘要另为 `c95f22e1338fbf7e63d77e375b8d7237f11d89bae7866586c9e517329161a675`。`run.json` 内包含逐项证据摘要与判定。独立测试的文件名为本次封存名。`union.json` 汇总补充比较的各结果哈希，`FixedPoll.lean` 即上文代码。摘要便于有权复核者定位同一批次，无法单独替代原始记录。

| 记录 | SHA-256 |
|---|---|
| `inputs.json` | `5b3cec6563baa93905777c66dd232798876b8c9f12378022c82935e795c92c9c` |
| `run.json` | `39d462f16200c62c2b24cca930f0a75ced41d5cfae63b7eea31d090a1e152033` |
| `local-8.json` | `2ac0d6038967aaf72dfcedf8e2d1826361fbe60efbe8face1796d107b3336db6` |
| `proved-8.json` | `aae7de24b118cda6cd4ebf7e84d1ff429f6a33fa15b8e6afd37754b43d495f4d` |
| `quality-code.log` | `fac9aaec0fa0ebc15979964e99790a49a7e08ce2de532edea94f1ec9109036d7` |
| `native-integration6.json` | `d95c08fbc61d1b9d47313af5d966272b8eafdb512661f618e735da451b17d7f6` |
| `guard-6.json` | `0b10fd4b14d91cd6ea65610cd443379eea7b969c162873ef2d4eb6935badec91` |
| `boundaries-8.json` | `dfa596842d8c4bce7cf3bf619d2d998c7c698f3f6ba8416deea5c0ec20180dc1` |
| `clock-8.json` | `0138481a8efa5d521dc3cd78022bca121fb3276d490a1578af45bf5a3ecb9c5c` |
| `notification-8.json` | `74e552761258c3dd3059c76157e0568b5e5e2ea3f7e97d5bbf4bc8c53496f222` |
| `transport-8.json` | `fa22f7afd7e3f386d81632d2c31140a3fe7f8797cd840af7e98bda192422471b` |
| `comparison.json` | `6956775fe326fc4e5506ede8b8eea66e10f248e63111d9eef0a0ebc8b33b3eb4` |
| `fresh.tsv` | `686c2f2b29127d5208e02bb0c28ff9d878d894ee1348cbed73c06282019311da` |
| `union.json` | `abba42a2bfd2e6e56f7b79e63da5cf00790613b31e21f53687b413c982b3329e` |
| `FixedPoll.lean` | `3e771b50c9612b39687ed7d8e16a7b3d6d48bf327bd52b50db0cc85a86a8f836` |

## 实施合规与剩余边界

核查对象为实现提交。报告提交仅增加本文件。最终文本、远端基线、独立复审、合并及合并后树另在 [#161](https://github.com/mayf3/svc-workflow/pull/161) 核查。测试运行已经结束。此处的受控操作仅指本地隔离运行。尚待最终头复审和主干回读，不能据本文件自行放行。

```text
SPEC_GOVERNANCE_MODE = COMPLIANCE
REPOSITORY = mayf3/svc-workflow
PRIMARY_AUTHORITY = SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1
AUTHORITY_REVISION = 1d4ccbe2229ec6d118b482d7d5866a7f65430902
IMPLEMENTATION_BASE_COMMIT = 0f3ce273fc6e19f3d78058087e1f79652d1eb0be
IMPLEMENTATION_COMMIT = e1d9d5a2d9947a38da6ba373c18843547c9f244c
ENVIRONMENT = isolated-macos-arm64-pg16
EVALUATED_AT = 2026-12-13T03:14:21+08:00
EVALUATOR_ID = OC-20261213-IMPL/Root
ASSURANCE_LEVEL = CONTROLLED
REVIEW_SCOPE = FULL
EXECUTION_MANDATE = VALID
MANDATE_ID = OC-20261213-IMPL
RUNBOOK = OC-20261213-IMPL-RUN
RECEIPT = run.json SHA256 39d462f16200c62c2b24cca930f0a75ced41d5cfae63b7eea31d090a1e152033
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

**生产结论为未准入。** 依然缺少跨域实际取件、原键结束证明、受保护的独立高水、正式宿主接入和各操作本身的有效权威。安装版和主干的行为有差异，不能用安装最新版替代兼容性证明。真实旧案、正式平台效果和业务结果需由原系统另行给出。以上实验不授权补单、重放、解案、切换版本或联系本人。
