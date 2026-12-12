# 跨版本恢复后，仍能按原键取得同一份执行结果吗

## 结论与适用条件

升级检查不能只比较代次、条数和归档。某个尚未释放的原始执行仍有消费者时，风险未填也需要证据。对当前输入，读者先证实无损且没有相反观察，或独立转存经重启后能由原权威按原键重新确认，才可能通过这一项。任何在用键的相反读回都阻止切换。通过此项仍要检查其他条件。`PENDING` 可以被原样保留，但不构成 `SETTLED`，更不能授权续跑。

本报告对应 [实施计划与再复核](PLAN.md)、[已接受规格](../../../specs/SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1.md) 及 [原九组验收方法](../REPORT.md)。本轮保留受控范围，只修复本仓可嵌入组件并增强隔离试验。默认关闭。未改动正式 Svc、外仓、生产数据和业务权限。

| 坐标 | 固定值 |
|---|---|
| 仓库与基线 | `mayf3/svc-workflow` · `bac87deb34f6a3c2ba800cdf750134c46d5fa3d0`，#161 合入点 |
| 实施权威 | `SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1` · Git blob `1d4ccbe2229ec6d118b482d7d5866a7f65430902`。在基线重查已接受治理、父权威与规格，无语义增量 |
| 开发 Agent 修正 | `e37f3dbc7092fcc9cce862049660ac56baea5d47`，组件树 `4e3f6ce2b93394be4209b074e46774c469ea8d33` |
| 本轮含检查器的实施头 | `2b70d3cd8e08371025ef1b39b287326c928b6964`，整树 `f7cf795a5f4a8f3e42274caf3ab349def154d6fe`，`formal/continuity` 树 `665fb0da6a228f923cee25d981a8114339f2b09a` |
| 受控运行环境 | macOS arm64、Python 3.15.2 和组件复测 3.11.15、Lean 4.19.0、Node v25.6.1、PostgreSQL 16.16。安装对应 Core `dffd802369f0633bc8bf09211989dc9526dac576`，比较版 `7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87`。其余原生输入按上轮固定坐标重新加载 |
| 复核责任 | 开发 Agent 实现组件与回归，Root 实现跨版本宿主验证、反例、模型、集成和批次复核。两名未创作本变更的独立 Agent 复核。最终头及合并条件在 [#162](https://github.com/mayf3/svc-workflow/pull/162) 单独记录 |

## 可推翻的旧结论

1. **风险未填**。在基线保留一个依赖，令账本、高水、候选和检查器其他项均通过，不给转存证据。省略 `would_discard` 时旧判定为真。修复后 `None` 保留未知，宿主另报风险时也不得用无损声明消去。最初 143 个合成组合中，26 个误放行被拒绝，42 个正例保留。开发 Agent 第一轮修复来自 `8b6f220`。
2. **旧重启或反证**。首轮实施头 `0342e87d52b9e6860b5a51b7d7bef9822081e669` 曾通过九组试验、193 条定理和 2482 个向量。两名独立审查者均给出 REVISE。可令 A 释放、B 仍在用，给出声称无损的检查和 B 被逐出的原生读回。也可将另一次重启的肯定证据整组搬来。原检验没有充分绑定。保留该轮作为负对照。新测覆盖 12 个反例和 2720 个组合，其中单键 240 个、部分释放 2352 个、时序 128 个。分别放行 98、727、18 个。它们是开发试验，和下文 Lean 计数有重叠。
3. **相同状态，结果不同**。用真实 Router 构造同一键和时刻下的两个分支，`settled` 内分别记录成功和失败。只看状态无法识别。`receipt.mjs` 检查 handle、原请求、执行者、代次和序号等字段，以及两个入口的完整快照相等，再按稳定字段序列计算整个结果的 SHA-256。两个快照摘要不同，不能作为同一回执。

### 受控实现与形式化

[组件判定](../../../../continuity/decisions.py) 对每个未释放键核对转存前的原结果。宿主给出独立的 `expected_restart`，绑定候选、唯一标识和完成时刻。检查器和原权威的 `RestartRead` 都不能早于它，二者顺序不限。任意一端单独换重启、两端合换旧标识、错域、重复、缺失、矛盾均有负对照。只释放 A 不影响 B 的义务。仍然允许可信检查器明确证明无损、无相反风险、未用转存读回且双方均未声明重启标识的既有调用。

[Disposition.lean](../../../../formal/continuity/Disposition.lean) 增加 22 条定理。记 V 为既有身份、完整性和恢复核验通过，L 为存在依赖，R 为全部释放，C 为仍在用键的证据一致，N 为读者明确无损且宿主未报风险，T 为每个未释放键都已独立转存并重验。判定为

`V ∧ (¬L ∨ R ∨ (C ∧ (N ∨ T)))`。

这解释了为何保留同一最高代、只转存一条或重用一次旧观察均不充分。时序、冲突、同状态异结果及归档反例单独建模。宿主唯一标识、真实时间与因果先后、凭证发行和撤销、原生来源完整、摘要无碰撞均为外部前提。若受信宿主声称无损并隐去所有反证，本组件无法从缺失输入中推翻它。不能把单个测试快照当作完整权威清单。

### 原生压力与升级

`pressure.mjs` 在独立临时目录打开同一批历史。分别覆盖同代追加 0、254、255、256、257 条和总共 16、17、18、24 代。对照热读、旧版首次打开、比较版直接打开、旧版后交给比较版、再换回旧版。第 17 代的样本中，原第 9 代在比较版直接打开仍可读。旧版先打开后交给比较版，最高代仍为 17，归档里仍有一条，原键已无法得到肯定回答。两种原生续跑检查器、原键和备用入口分别对照。归档和备用索引不能充当独立结束权威。

`ledger.mjs`、`reopen.py` 和 `readback.py` 将每个恢复账本发起者的原生实验快照与原投递摘要、键及独立挑战绑定。每次检查在新私有目录用指定的真实读者重新打开同一冻结图像，核对完整结果。受控图像是一次原生执行的单代副本。另设多代压力和代指针回退试验。没有声称混合生产历史已迁移。普通协助的 `bindings.py` 仍按已验证状态产生终态引用，完整结果摘要复验限上述发起者和压力对照。独立持久高水若和主库一起回退，单靠两份已回退数据仍无法发现。

## 完整验收与差分

先只读核验源，在私有区固定四项脱敏投影、两个域的同域关系、原有调度和清单状态。按缺证条件唯一选择 `split-held`，再运行其余八组。输入与读回逐项核对每单 16 字段及 16 对域关系，包括图版本、节点、原派发前版本、当前版本、案状态、受理与子项、主体相等性、两种结束查询及可重入判定。确认两个固定引用缺项、已发布图与调度目标不同，且没有将真实材料或权限带入工装。只读投影与隔离样本在这些坐标一致。生产的原始键、权限、实际效果、取件位置、宿主可用性和内容验收都没有等同。替身无法恢复已失去的真实历史。

运行窗口为 2026-12-13 04:10:59 至 04:19:21（UTC+8）。私有预检先锁定源码、选择、原生与模型结果摘要，逐进程关闭标准输入，九组预置条件无中途补值。故障由预置工装注入。组内耗时合计 493.558 秒。各组外层退出码均为 0，预置强杀单列。逐组与 #161 的原单账、效果、节点、通知、调度、收件、派发和迁移逐值相等。

| 执行次序 | 条件 | 达标 | 余量 | 账本数 | 来源核对数 | 原始派发 | 替身效果 | 秒 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `split-held` | 按只读输入选择，两域缺前提 | 0/4 | 4 | 0 | 40 | 4 | 0 | 47.918 |
| `held` | 单域缺前提 | 0/4 | 4 | 0 | 8 | 4 | 0 | 44.364 |
| `partial` | 平台前提缺失 | 2/4 | 2 | 1 | 82 | 6 | 0 | 63.309 |
| `fail-before` | 接收前失败 | 3/4 | 1 | 1 | 82 | 7 | 2 | 64.959 |
| `lost-ack` | 送达后失去应答 | 4/4 | 0 | 1 | 82 | 8 | 2 | 59.691 |
| `installed` | 安装模块加受控前提 | 4/4 | 0 | 1 | 82 | 8 | 2 | 52.758 |
| `upstream` | 比较版加受控前提 | 4/4 | 0 | 1 | 82 | 8 | 2 | 53.061 |
| `split` | 两域各自就绪 | 4/4 | 0 | 2 | 121 | 8 | 2 | 58.201 |
| `split-no-read` | 跨域缺发布读权 | 3/4 | 1 | 2 | 103 | 7 | 2 | 49.297 |

- 四个达标组的目标终点依次为 `done`、`approval`、`done`、`done`。文章到审批，平台由隔离提供方给出受控效果。五个未达标组全部保留原分母。最接近实际前提的首组为 0/4。启动频率无法代替缺失的原生事实。
- 七组走实际隔离升级，九个账本。每账本依次拒绝丢失代次的候选、试切后发现缺收件而恢复旧束、再通过下一候选。活动代依次为 0、1、2、3，恢复也使用新代。三次尝试，四个预置持久边界故障，按原键续读。每账本 8 次独立挑战，横跨两个版本。共 36 次局部强杀、72 次按原键重开、682 项来源核查。终端摘要与初次冻结值逐一相同。
- 本次组件在 Python 两版本各 105 测试通过。Lean 新编译 13 个模块、201 条定理，核验无占位或新增公理。纯比较 1306 项，结合原生和整批读回共 2677 项。相对上轮增加 678 项，含 240 个读者判定、81 个重启身份、351 个压力观察与 6 个同状态对照。封存后再独立复算，完整模型输出逐字节相同。证明以抽象模型为界，有限差分不构成程序全域等价证明。
- 实际受信输入、投递、回执和预置试验的范围仍遵循[原验收说明](../REPORT.md)。无人运行限于冻结后自主选择获准的有限数据候选及执行、回退与核验。开发、扩充试验和评审有 Agent 实施。未验证开放式自编程、正式宿主接入、真实平台发文或生产时限。

### 合同矩阵

依本次基线和实施头逐项重验。末三位同步标识 `CTR-OC-` 和 `ACC-OC-`。本表各行的 `OBS-PIN-` 和 `EVD-PIN-` 使用相同末三位，分别标识本次观测及其与合同的关系。

| 编号 | 核验面及反例 | 关系与结果 |
|---|---|---|
| 001 | `engine`、`evidence`、登记与新鲜度。缺授权、换域、错源拒绝。封存逐文件检查 183 项，拒收异输入和缺项 | SATISFIES · VERIFIED |
| 002 | `journal`、`bundle`、事务恢复与预算。检查冲突、并发、失败消耗、单边倒退和被挂起原单的轮转，双边倒退保留反例 | SATISFIES · VERIFIED |
| 003 | `decisions`、`native.check`、`ledger`。原生开放案阻止普通推进。原解案和原推进提交后退出分别重读。按尝试核查转存，未知、逐出与不一致保持阻断 | SATISFIES · VERIFIED |
| 004 | `registry`、`receivers`、`transport_regression`。固定对象缺项、授权前后、撤销、协议错配与每个消费点重新取件 | SATISFIES · VERIFIED |
| 005 | `recovery`、`reopen`、`pressure`、调度、发布和读回。检查跨重启复用、同状态异结果、读者顺序、试切失败回退、四槽重开及原任务再验 | SATISFIES · VERIFIED |
| 006 | `decisions`、隔离 `provider`。授权、撤销、效果未知、重复提交与未送达，平台无权组保留两项 | SATISFIES · VERIFIED |
| 007 | `dedupe`、原生受限列表和全量。保留三对相同响应、仅人类可见实例与缺查询时未知，未新增创建能力 | SATISFIES · VERIFIED |
| 008 | `origin_checks`、`readback` 和封存复核。九组原始分母不变，重算节点、版本、派发、原收件及效果，通知和成功分开核对，冲突拒收 | SATISFIES · VERIFIED |

## 复核与证据索引

在上述实施头或仅有报告增量的后继，按[上轮复核步骤](../REPORT.md#复核步骤)准备短路径环境和只读对象。`git diff --check` 的起点改为本轮基线。保持治理、Ruff、双版本单测、原生控制、边界、通知、时间、传输和本地模型命令，在 `formal/continuity` 目录将原九组执行和整批模型复核两条替换为以下步骤。每次复核使用全新私有输出目录。真实受限观察只保存在本地，公有复核使用仓内合成样本和上述固定顺序。`verify_models.py` 会独立打开封存文件并重跑原生压力分支。

```sh
python3 -B -S exercise.py split-held held partial fail-before lost-ack installed upstream split split-no-read \
  </dev/null > "$out/observations.log"
batch=$(head -n 1 "$out/observations.log")
python3 -B -S -Werror verify_models.py "$batch" > "$out/proof.json"
python3 -B -S -Werror verify_models.py "$batch" > "$out/readback.json"
cmp "$out/proof.json" "$out/readback.json"
```

原运行中的独立控制、全部回归、复算及预选对照均以退出码 0 通过。重复新运行时随机键、时间和摘要可变化。下表仅绑定本次证据。保留私档，不发布私有目录、业务实例、授权或消息。

| 对象 | SHA-256 |
|---|---|
| 初版与复审后开发试验索引 | `4beab1bea9846fe47ac29257b91de76919f16d667351a85e489f8109812fb5ba`、`1f447fca02919609dbdf629d30433d50ba6548f2cf675631c4bdce519029040b` |
| 两版本单测记录 | `cf3e9c3835117288ececf29061cc877391a9f7ec65e0e7f7d2546dd577eb38b3` |
| 原生独立控制与纯模型 | `45b640df99d3ac3f037418efc396f15cb0391fb54c3d71a8a8a8cc2a6b37049c`、`066397770fc09f0ba27e51c393ecd644da077be4ca7f726c1e13c43c0a46e6cc` |
| 预选及逐字段独立比对 | `e84980ec07372a5c620aa2e6f6681ae5501f7519b3fec1d538b0bba16d44ec39`、`4c5e0aea07ca5c97b766691162f4675f44f326717e0bc94b002be59f504016dd` |
| `inputs.json`、`run.json` | `96e1192de3ed2a6f3d9fc5d514f0c89c9c4c9eb14116a6b1afc1e107961f46df`、`505c90ce285af5dce3e9282be5d6e34bc10ee5077302ee248e005fb810f703f6` |
| `models.json` 与独立复算 | `994b0017cba8b105717d471b440b3336e10001336dfea7566cfdcee45d6e6644` |
| 清理与回退 | `0b10fd4b14d91cd6ea65610cd443379eea7b969c162873ef2d4eb6935badec91`、`dfa596842d8c4bce7cf3bf619d2d998c7c698f3f6ba8416deea5c0ec20180dc1` |
| 传输、时钟、通知 | `fa22f7afd7e3f386d81632d2c31140a3fe7f8797cd840af7e98bda192422471b`、`ac9a8528536ddf034d24ec3666b18484ef3afab9768e19a2a18914aaf2d39800`、`7212abe8a133f957173309bfb5d11c8c79ba14a1711e7a090b22f0fe7bb0beed` |

## 实施合规

```text
SPEC_GOVERNANCE_MODE = COMPLIANCE
REPOSITORY = mayf3/svc-workflow
PRIMARY_AUTHORITY = SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1
AUTHORITY_REVISION = 1d4ccbe2229ec6d118b482d7d5866a7f65430902
IMPLEMENTATION_BASE_COMMIT = bac87deb34f6a3c2ba800cdf750134c46d5fa3d0
IMPLEMENTATION_COMMIT = 2b70d3cd8e08371025ef1b39b287326c928b6964
ENVIRONMENT = isolated-macos-arm64-pg16
EVALUATED_AT = 2026-12-13T04:21:24+08:00
ASSURANCE_LEVEL = CONTROLLED
REVIEW_SCOPE = FULL
EVALUATOR_ID = OC-PIN-20261213/Root
EXECUTION_MANDATE = VALID
MANDATE_ID = OC-PIN-20261213
RUNBOOK_ID = OC-PIN-20261213-RUN
RECEIPT = run.json SHA256 505c90ce285af5dce3e9282be5d6e34bc10ee5077302ee248e005fb810f703f6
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

该时点已完成隔离运行，仍须对附报告的最后提交独立复审，核对基线、合并条件及合并后主干树。结论只覆盖上述本地受控合同。生产需要正式获准宿主、独立高水、原键正面结束证明、已有合法案补救与消费权限、逐项真实操作及恢复验收。遇到缺失保持阻断，禁止借助测试证据代发业务动作。
