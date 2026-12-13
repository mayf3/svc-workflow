# 启动者退出后，旧案能否跨版本恢复

## 判定

**能自主完成有限的隔离批次。缺少可用修复候选、受理或原生证据时，不能据此保证原单完成。** [计划](PLAN.md)第一个问题是升级时能否保住旧案。第二个问题是原任务是否交付。二者分别核账。

- 隔离宿主接替后独立跑完一次混合对照和十一组试验，连同模型复验自行退出。五组达到各自的四项目标。混合对照五案归属四单，仍欠四单。保持未决也是必须验真的结果。
- 开发 Agent 事先写了实施、检查器、候选生成规则和故障。启动后没有补给、改源、重启批次、手动解案、代提交或替业务方回答。原生操作由受控宿主依据预置授权执行。外层独立复算、留档、开发及审查都不能算入无人完成的步骤。
- **未验证自主开发。** [恢复实现](../../../../formal/continuity/recovery.py)的 `catalog` 构造三个有界配置。工作台绑定、读者与授权适配、流程定义引用和优化规则可随候选整组切换。`optimize` 只能筛选已有候选。没有未预置源码的生成、独立接单开发、审查合入后自主安装的证据。本文也不证明平台效果、整机重启、任意时限清零或正式宿主准入。

## 坐标

| 对象 | 固定值 |
|---|---|
| 实施基线 | `mayf3/svc-workflow@1596b0d531cc0be195e8c93e20372707e3e30c30`，[#162](https://github.com/mayf3/svc-workflow/pull/162) 已在祖先链 |
| 生效权威 | [实施规格](../../../specs/SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1.md) Git blob `1d4ccbe2229ec6d118b482d7d5866a7f65430902`，含第 2 节的隔离限制。父权威与复核见计划。治理已接受，锁与文件一致 |
| 批次提交 | `97f69dbc2eb4748c7c305a6c09347b6c165c578c`，整树 `9932227c41173891a9ce0d5d9f19b29f4eb4e6c8`，`formal/continuity` 树 `f10b134e8c069b28f2821e6243ab532334db1d34` |
| 组件 | `continuity` 树 `4e3f6ce2b93394be4209b074e46774c469ea8d33`，与基线相同。两次 Python 单测各 105 项。Rust 服务、迁移、生产接口和外仓均未改动 |
| 原生输入 | Svc 前身 `bec3aebe5f11aa6545ab957b554791a8adabc291`，后继取 `bac87deb34f6a3c2ba800cdf750134c46d5fa3d0`，服务和迁移字节与本轮一致。安装对应 Core `dffd802369f0633bc8bf09211989dc9526dac576`、比较版 `7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87`。工作台和 IT 固定对象见[规格第 3 节](../../../specs/SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1.md) |
| 环境 | macOS arm64、Python 3.15.2 与组件复测 3.11.15、Lean 4.19.0、PostgreSQL 16.16、Node v25.6.1。仅本地私库和隔离提供方 |
| 受控区间 | 2026-12-13 08:52:55 +08 预选，08:53:01 启动与接替，09:06:27 核验落盘并退出。外层启动摘要另存。退出码由独立的进程退出事件读回 |

## 逐项观察

### CLM-PAST-001 版本恢复与责任

旧二进制使用 35 次迁移建四个原单和四个求助。新二进制在第 42 次迁移遇到试验事务持有的冲突，SQLSTATE `55P03`，已提交前缀为 41。原生旧迁移集合在水位 41 和 44 均以 `VersionMissing(36)` 拒绝。试验程序解除故障后在**同一私库**续升至 44，再跑一次保持不变。`past-held`、`past` 及 `reentry` 分别核对七个时点、原始数据库和进程、迁移版本与校验和、原访问和原派发。没有用新库代替恢复。这是故障注入，不能反推存量缺证的历史原因。

旧案缺少出生行时，真实读者仍提供原有合法解案，受管受理与路由请求被拒，升级给人的请求返回 503。事后出现的当前配置不能证明当时的出生事实。`past-held` 没有增加可用授权，故仍欠四单。`past` 在预置条件满足时沿原单恢复。

`reentry` 单独复现同一访问先解案后再次求助。版本 3、4、5 分别对应原案、解案、新案。旧命令重读 200，只能取回旧结果。复用旧键处理新案失败。实际原生拒绝包含相异持有人 403、错版本或命令冲突 409、缺提交或路由条件 422。新案有独立的受管出生记录，实例纳管、匹配受理和原节点新增提交均为零。私库唤醒排队，未投递。旧案与新案不能共用一次受理，也不能把版本增加记成原任务交付。

### CLM-PAST-002 观测与差分

- 在试验前单独固定两份只读投影。每份按完整原键核对四单及 16 个域关系。全旧对照每单 21 个字段。跨代混合对照每单 17 个字段。两者分别与对应隔离读回相符。没有将受保护键、内容或真实授权交给私库。投影不含所有事实，例如真实送达与私库未送达严格分开。两时点不能拼接成同一事务。
- 复核原生图投影共四版本、32 个节点和 38 条边。比对实际声明、所指提交、工作台清单、作者和接收端工作区证据。源码中可用的传输控制在隔离授权下可供两处消费，撤销一处后只剩一处。缺少接收凭据的当前样本不因此变成已送达。安装对应版本没有该传输模块。历史请求、后继请求和边的提交约束分别核对。
- Core 旧执行通过原受信读者核对。两个有正面结束证据，另两个主记录被逐出，备用读出从未存在。后者不能恢复普通执行或重放外部效果。保留撤权、归档、高水、同状态异结果和受限列表无法判重的反例。平台操作在本地隔离提供方执行，禁止据全量审计视图给受限角色扩权。
- 事前使用 #161 实施头 `e1d9d5a2` 的九组业务结果预选期望值。退出后另核对 #161 合并树 `bac87deb`、#162 实施头 `2b70d3cd` 和 #162 合并树 `1596b0d5` 的九组结果。分别核对原目标、节点、效果、通知、调度、收件、派发与转换，八项均一致。前两份基准各有 628 个来源检查标签，后两份各有 682 个，未混用检查总数。两组新增历史样本只在这些维度与相应分域对照等价。历史原生事实仍需另行验证。

### CLM-PAST-003 封存与进度

外层一次登记，保留独立的 `launch.json` 摘要，启动进程退出。接替进程新建会话，在父进程为 1、会话号与自身进程号一致、标准输入为 `/dev/null` 且封存值一致后取件。外层故障观测订阅了该进程的退出事件，读回退出状态 0。没有系统任务注册或后续执行指令。该证据限本机和本次进程。程序自身的观察和摘要不能单独证明操作系统历史或没有其他参与者。

| 批次，按取件顺序 | 达到原定隔离目标 | 仍欠 | 关键事实 |
|---|---:|---:|---|
| `reentry` 独立混合对照 | 0 | 4 | 五案四单，原访问没有新增提交 |
| `past-held` | 0 | 4 | 历史缺证，同库升级完成 |
| `held` | 0 | 4 | 无可用授权 |
| `partial` | 2 | 2 | 两个平台缺条件 |
| `fail-before` | 3 | 1 | 修复单缺必要证明 |
| `lost-ack` | 4 | 0 | 应答丢失后核原结果 |
| `installed` | 4 | 0 | 安装版本模块对照 |
| `upstream` | 4 | 0 | 比较版本模块对照 |
| `past` | 4 | 0 | 旧案升级后沿原任务完成 |
| `split` | 4 | 0 | 分域各自行权 |
| `split-held` | 0 | 4 | 分域缺条件 |
| `split-no-read` | 3 | 1 | 修复单缺发布读权 |

原目标沿用[隔离验收定义](../REPORT.md)。文章的目标是通过读者测试并到达 `approval`，没有验证最终成文、人工审批或上线。两平台只确认受控效果。各行是同类四个目标在不同条件下的独立试验，不能相加当作真实订单，也不能按正对照比例估计生产成功率。

十一组共有 11 个启用恢复的本地存储实例，各有 4 次预置中断、8 份重开后的逐次审计。合计 44 个工作进程退出码为 -9，88 次重开读回。对同一原生回执逐次核对不同读者、唯一请求和返回。后验不通过时回退，再按已登记候选恢复，代次 0、1、2、3，耗用三次。进程中断试验与数据库升级故障分别成立。

### CLM-PAST-004 开发能力与独立验收

1. 复审发现视图挪用、原生进程记录缺失或插入、跨代复用命令或事件号未被拒绝。改按原始图、独立 SQL、预定操作序列和同表已见身份核对。原生混合样本 31 个命令键及 11 个事件键，同表两两替换共 520 对，另有 84 个重入变异。独立事实不许复用同表键。同一事实的重复读取单记。没有把不同表的同号当成重复。未暴露的创建键不计入可核集合。
2. 接替进程完成 17 个模块的 281 项 Lean 内核审计，完整批次 4,056 个差分向量，另有 21 个退出与原单结果对照。仅本地模型的 1,820 个向量是子范围。退出后独立重算原批次，结果逐字节一致。附录 [AbsentSources.lean](AbsentSources.lean) 另行验证 10 个命题，未加入原接替进程的计数。
3. 在独立观察中，对实际三个候选的八种子集和四种策略组合共做 32 个对照。用原生读者高水 1 和 2 重算。升级策略同时要求无倒退和逐接收方授权。全给时只剩第三个候选，拿掉第三个时为空。附录证明任意有限层次的筛选和重复从原集合重试都不能生成集合外的补丁。即使知道启动者退出且原单通过，也无法只据这两个布尔值推断谁写了修复。此结论的前提仅覆盖筛选过程。
4. 首次退出后对账误将 `split` 专属的两条检查也预计入 `past`，实际内置来源检查 **1,101** 项，外层按 1,103 项的假设报错。按名称核对前轮标签后，在原历史只读副本另跑两项。撤掉本域后验时另一域成功不能代偿，保留本域而去掉另一域材料及恢复记录仍可核对。两项独立结果不改变原批次计数。附录区分事后覆盖和原始执行。
5. 一次退出后并发复算与组件单测重叠，触发 `unknown library overlay`。单测在组件目录内创建临时目录，快照检查要求观测文件名集合精确相等。未知项足以拒绝快照。未记录冲突瞬间的完整目录，具体来源保持推断。原检查未放宽，改为顺序复核后通过。已完成的批次未受影响。

## 核验入口

按[原验证环境](../REPORT.md#复核步骤)和[私库约束](../../../../formal/continuity/native/README.md)准备已固定的离线输入和独占短路径。使用本轮实施树或仅附加本报告及附录的后继。在根目录执行，关闭 Git 网络访问，顺序执行单测和复核。先保存外层返回值，不对不明结果重新发起同一批次。

```sh
set -eu
umask 077
export GIT_ALLOW_PROTOCOL='' GIT_NO_LAZY_FETCH=1 GIT_OPTIONAL_LOCKS=0
export GIT_TERMINAL_PROMPT=0 PYTHONDONTWRITEBYTECODE=1
python3 -B .agents/tools/verify_governance.py --target . --require-accepted
git diff --check 1596b0d531cc0be195e8c93e20372707e3e30c30 HEAD
git diff --exit-code bac87deb34f6a3c2ba800cdf750134c46d5fa3d0 HEAD -- src migrations tests Cargo.toml Cargo.lock build.rs
ruff check --isolated --no-cache --select F,B continuity formal/continuity
python3 -B -Werror -m unittest discover -s continuity -t .
python3.11 -B -Werror -m unittest discover -s continuity -t .
"$LEAN_BIN" docs/reports/obligation-continuity/pre-upgrade/AbsentSources.lean
base="$PWD/target"
out=$(mktemp -d "$base/oc-check.XXXXXX")
python3 -B -m formal.continuity.native.check </dev/null > "$out/regular.json"
python3 -B -m formal.continuity.native.check_history </dev/null > "$out/historical.json"
python3 -B -m formal.continuity.native.check_reentry </dev/null > "$out/observed.json"
cd formal/continuity
python3 -B -IS native/check_guard.py > "$out/guard.json"
python3 -B -S boundaries.py > "$out/rewind.json"
python3 -B -S transport_regression.py > "$out/transport.json"
python3 -B -S clock_check.py > "$out/clock.json"
python3 -B -S notification_check.py > "$out/notification.json"
python3 -B -S -Werror verify_models.py > "$out/local.json"
python3 -B -S absence.py </dev/null > "$out/launch.json"
```

登记返回后在独立观察端保存 `folder`、`launch` 及进程号，按平台能力独立核对接替、退出事件和退出码。仅启动者退出不能证明工作完成。在原目录和环境中，确认接替进程正常退出、`checked.json` 存在后再执行以下复核。退出证据缺失、记录冲突或超时保留未知。不要在执行中补材料。

```sh
name=$(python3 -ISc 'import json,sys; print(json.load(sys.stdin)["folder"])' < "$out/launch.json")
digest=$(python3 -ISc 'import json,sys; print(json.load(sys.stdin)["launch"])' < "$out/launch.json")
python3 -B -S absence.py --verify "$name" "$digest" > "$out/reread.json"
cmp "$out/reread.json" "$base/$name/checked.json"
batch=$(head -n 1 "$base/$name/runs.log")
python3 -B -S -Werror verify_models.py "$batch" > "$out/recalculated.json"
cmp "$out/recalculated.json" "$base/$name/models.json"
python3 -B -S - "$batch" <<'PY'
import json, sys
from pathlib import Path
from recovery import catalog, optimize
from sources import encode
raw = json.loads((Path(sys.argv[1]) / "past.json").read_bytes())
ref, options = catalog(raw["inventory"])
diff = raw["compatibility"]["scenarios"][0]
assert [diff[k]["high"] for k in ("main", "old")] == [1, 2]
assert len(options) == 3 and raw["recovery"]["active"] == options[2].key
assert optimize(ref.optimizer, options, diff) == options
for mask in range(8):
    offered = tuple(x for i, x in enumerate(options) if mask & (1 << i))
    for a in (False, True):
        for b in (False, True):
            policy = encode(dict(avoidRegression=a, allReceivers=b))
            expected = tuple(x for x in offered if (not a or x != options[0])
                             and (not b or x == options[2]))
            assert optimize(policy, offered, diff) == expected
assert optimize(options[-1].optimizer, options[:2], diff) == ()
PY
```

每次重建私库产生独立键和时间。摘要仅绑定当次证据。独立检查要核原始输入、进程和完成回执、真实主键和域关系、原单结果、后验以及禁止效果。单独重读 `checked.json` 不足以复核全部证据。只读投影和退出观测仅在本地私有证据保管区可查，不能从可公开复现的私库样本反推它们。

## 合规矩阵

本轮适用全部八项。每行末三位对应 `CTR-OC-`、`ACC-OC-`、`OBS-PAST-` 和 `EVD-PAST-` 四个编号。观察坐标为上列实施树、环境与本次时间区间。关系仅覆盖受控合同。

| 编号 | 实施面、观察和反例 | 关系与判定 |
|---|---|---|
| 001 | CLM-PAST-002、003，`engine`、`evidence`、`exercise`。核对 203 个封存文件、作用域、授权、生时证据和原键。跨根视图、错授权与身份重复被拒 | SATISFIES · VERIFIED |
| 002 | CLM-PAST-003，`journal`、`bundle`、`boundaries`。双进程、轮转、耗用及中断。单边回退触发未知。双边回退反例保留，正式宿主需要独立高水 | SATISFIES · VERIFIED |
| 003 | CLM-PAST-001、002，`native`、`ledger`、`decisions`。缺出生、已证未纳管及后继出生分别读回，拒绝旧案权利移植、原执行结束缺证与错误重入 | SATISFIES · VERIFIED |
| 004 | CLM-PAST-002，`registry`、`receivers`、`transport_regression`。固定提交、缺清单、逐端收取、撤权与协议变更，拒绝 18 个变异 | SATISFIES · VERIFIED |
| 005 | CLM-PAST-001、003、004，`native.history`、`recovery`、`reopen`、`pressure`、调度和发布。错误旧读者、试切失败、同库恢复、后验及原单复核 | SATISFIES · VERIFIED |
| 006 | CLM-PAST-002、003，`decisions`、`provider`、`notification_check`。分平台效果、无权、旧结果、未送达、撤销及真实本人条件分别核验，零真实发问 | SATISFIES · VERIFIED |
| 007 | CLM-PAST-002，判重和原生受限列表。相同返回下取消与仍在途有不同真实结果。不能判重时不构造新单 | SATISFIES · VERIFIED |
| 008 | CLM-PAST-003、004，`origin_checks`、`native.runs`、`evaluation`、`absence`。核对 903 条原生进程记录、不同域及新旧案，拒绝移除、插入、错序和替换，保留完整分母 | SATISFIES · VERIFIED |

## 受控回执

| SHA-256 对象 | 值 |
|---|---|
| 预选观察 | `145151e2f88cc818bd5b4f77b61c48f9ed678e2114efc2ac3e274c93bc183e61` |
| 输入规范编码、`inputs.json` 文件 | `72b9d04d53526df097a65ec0338acca42e918a1fb61558ff4011467575abe928`、`735b6b86a87d437a862828ba8f59b75e55cadf60a2034e86d672bdda57dab4df` |
| 接替登记、独立退出事件 | `4fd82693374a526675ad4ce34d13cf386e4b2ddabc75ee0876b9a69c097198cf`、`f31390ac6ac195d037769d8150b716af4d75f4ccc7c82d7407eeab1cea0e95c4` |
| `run.json`、`reentry.json` | `64756c43a5933abbb221c7dd2bb0145eb66b9a29880fd7397ff763609e3fe941`、`65c5cb65456d5ddb54b030372312763d39e90c7203f13334150aface9bf0472c` |
| `checked.json`、`models.json` 及独立重算 | `79327e0908ddbe08c5420c8934952745f69f2339d7a0f92f85bcb234bf650f29`、`6169285145c592bd338c07a3c99d52ad9ea46bc0928505ff0bfa3807bc75200d` |
| 原生独立索引、纯模型 | `7604d6011938682dbe86c874ac1af9895383d33276c8cb5da67224614a83040f`、`3332e89e654ce91ebaf19feb062374db2ceb5c7da42027dba510ed1f472ef9d0` |
| 退出后两项检查、独立对账 | `611633e100a4310c304a6c1bd9c7a5940d454c4dbae50f65bcc2f19b2f7e9660`、`8c7b342fed50442ca7369569f8c958d92d80b4f99b64f2842cb5f80fdc2b86fe` |
| 四份前身按场景逐项对账 | `03dd4fcc450f4d74e075208350270d551d300a7e634c98a275806b0ae85713f1` |
| 附录源码、独立内核审计 | `f79f3e1dbf06b88ab01016cdc880ea376556be938daf9afbbc9f7a1e6c01f308`、`87140d95eb5d0ee1dfa00e224951909d9ccea19e6734b905672e374bf0a2ec94` |

## 实施合规

```text
SPEC_GOVERNANCE_MODE = COMPLIANCE
REPOSITORY = mayf3/svc-workflow
PRIMARY_AUTHORITY = SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1
AUTHORITY_REVISION = 1d4ccbe2229ec6d118b482d7d5866a7f65430902
IMPLEMENTATION_BASE_COMMIT = 1596b0d531cc0be195e8c93e20372707e3e30c30
IMPLEMENTATION_COMMIT = 97f69dbc2eb4748c7c305a6c09347b6c165c578c
ENVIRONMENT = isolated-macos-arm64-pg16
EVALUATED_AT = 2026-12-13T09:13:19+08:00
ASSURANCE_LEVEL = CONTROLLED
REVIEW_SCOPE = FULL
EVALUATOR_ID = OC-PAST-20261213/Root
EXECUTION_MANDATE = VALID
MANDATE_ID = OC-PAST-20261213
RUNBOOK_ID = OC-PAST-20261213-RUN
RECEIPT = run.json SHA256 64756c43a5933abbb221c7dd2bb0145eb66b9a29880fd7397ff763609e3fe941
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
MERGE_READY = NO
OPERATION_COMPLETE = YES
OPERATION_ALLOWED = NO
NEXT_ACTION = CONTINUE
```

以上时间点已完成隔离核验，后续仍需精确提交独立终审、合并及远端树复核。正式运行需要另有获准宿主、真实职责受理及原生核验能力。未建立授权或执行证据时，维持未决。不能用本报告发起真实操作。
