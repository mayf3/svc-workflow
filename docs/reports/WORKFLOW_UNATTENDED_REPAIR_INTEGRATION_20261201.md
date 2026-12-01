# Workflow 修复交付索引 — 2026-12-01

用户要求直接修复无人值守、调度及需求/模型/Lean/实现对齐问题。本轮代码和验证分开记录；源码修复没有被表述为已部署或最终业务完成。

## 当前主线修复

| 事项 | 已执行结果 | 前提与边界 |
| --- | --- | --- |
| Outbox 算术 | 先钳指数再 POWER；bigint 递增、INT_MAX 饱和；真实 PG 9/9 | 覆盖负数与 INT_MAX；饱和计数是下界遥测值，投递/责任语义保留 |
| Owner 批处理 | 单项失败继续、整轮仍 Err；四类独立 keyset 游标在生产循环外保存；45 个 PG 集成 + 1 个分页测试通过 | 每类每轮最多 64 项、最多一次回卷；需要足够连续轮次、有限遍历或不无限阻塞回卷的到达集合 |
| 调度公平性 | 最近持久 admission 排序用于 tick 与 catch-up；旧代码 5/5 失败，修复 5/5，通过相关回归 130/130，独立另跑 5/5 | 有限且最终稳定的竞争集合、目标持续可接纳、槽位和依赖持续进展；不是墙钟或业务完成保证 |
| 权威引用 | 恢复 17 份原 Git blob；机械修复两个 spec_id；13 测试通过，41 本仓节点闭包通过 | 15 外仓引用未验证；原接受回执未伪造，paired-merge 条件未升级 |
| Wake Lean | Lean 4.19.0 重新执行原验证器，44 显式定理及公理审计通过；实际公理 propext、Quot.sound | 六个模型/验证器与八个实现/权威输入在源码集成后全部相同；不是 SQL/Rust/JS 精化或全系统活性证明 |

Svc base 为 ad24b568503c03266abdca9383be2a81b4661281，已审查运行源码为 1f27493d6b4026abc6fe285aebcde5d985b485dd；独立审查为 4014466765271d8449f82aad7e2e8ccd7f586511。本集成分支为 codex/workflow-unattended-fixes-20261201：[Svc PR #143](https://github.com/mayf3/svc-workflow/pull/143)。交付时两个主线 PR 均开放，源码尚未合并到 main 或部署。

Core 源码为 5d54bee50eccd07ced12718b1a12cb968593a5ba，独立复核为 85d754c4184e5d1de362a5110ac646665e203e1b：[PR #715](https://github.com/mayf3/dsh-agent-core/pull/715)。独立审查执行了无限新增身份的反例，因此“每时刻仅两个活跃 job”不能替代有限最终稳定总集合。

Authority CI 已实际通过：[run 46617370774](https://github.com/mayf3/svc-workflow/actions/runs/46617370774)，绑定 0c8eca195aafa54b8ae73a0050f26de4dd4fd9f3；最终提交另以 PR 检查为准。

## 历史 G5/G6 补丁

删除空成功回调及消费者；旧 true flag 无法再启用伪确认。撤下 G5 三段未完成预算/责任接线，transition 恢复为 G5 前业务实现，原型 helper 仅编入测试。没有任意 seed、迁移重编号或新的启用后门。历史 execution-control 实跑 7/7，包括实际服务启动/重启保持 outbox 未投递及原 payload、无 seed 转换和耗尽原型预算下幂等重放。

源码 base 330be4efe430a37536fd3dc89b2de877bc589125，与 main 无共同祖先且远端查询不到；已测试 head 801a5c65ec0b04191430480c9587a046f36daa81。完整两提交补丁位于 ../patches/workflow-candidate-g5-g6-retirement-20261201.patch，来源与哈希在同名 JSON。独立干净基线上 git am 成功，结果 tree 与已测试 head 完全一致；未重新发布旧历史或跨线复制 0029。此处是隔离不完整原型，完整预算/租约实现仍未完成。

## G11 与现场恢复边界

G11 最终补丁修改三个运行源码文件。carrier base 为 21696607eab1d1f22db6261c711533f021e34255，已验证源码为 b32c66870b9b04d5bce343ea5d250090361616d1；连同两轮独立复核记录的交付提交为 [397bb402](https://github.com/mayf3/dsh-agent-core/commit/397bb4025bed96f7dda69b077422fd86d5fe9c00)。该分支只交付有安装字节绑定的补丁，不能整包覆盖安装版或合入当前 main 的无关历史。

安装原版的错误清理尝试会被更下层 durable projection 拒绝并回滚，不能写成现场已经能错误清 fence。入口与核心门槛修复的安装源码隔离测试为 13/13。独立审查又发现 REAP commit 后、real exit 前 terminal/idle 可能丢失后续退出收尾；该窗口已实际 RED→GREEN：保留 matcher/parsed outcome，等待既有 exit 回调；清理拒绝时保留 local fence。直接受影响的原 18 项加新时序测试为 19/19，结果、输出和重载断言保持且只有一次结算、一次 prompt。三个源码文件的 carrier/安装 preimage 与最终测试字节均有哈希绑定。

最终独立复核为 PASS_BOUNDED_SOURCE_DELTA，G11-REVIEW-001 已关闭，OPEN_BLOCKERS=0（仅此补丁范围）。no-replay 的原安装/补丁同一既有 2/3 失败，以及旧 carrier 整包四项原有存储重载失败，仍明确保留且未混入 PASS。初审阻塞和其解决证据都在 G11_RECOVERY_GUARD_INDEPENDENT_REVIEW_20261201.md 中。

2026-12-01 17:50（Asia/Shanghai）只读复查：HR 仍有七条 active fence，均缺 live_generation_ownership，terminationEvidence/exitObservedAt 均为空。Svc healthz/readyz 为 200，但原安装二进制 SHA256 仍为 d8599050fc0843024aab81a3ec8840493110496110aaaf0804aa2959411d7b5f；Core 仍为原 G11 安装。普通进程缺席、普通重启或换 Agent 不能补足终止证据，当前 main 也不能整包覆盖 G11 增量。现场闭环需要绑定实际产物及可信恢复窗口，沿原责任身份读回终止/业务结果并满足原 AC。

## 完整证据

详见本目录的 WORKFLOW_AUTHORITY_CLOSURE_REPAIR、UNATTENDED_RELIABILITY、UNATTENDED_RELIABILITY_INDEPENDENT_REVIEW、WAKE_LEAN_RECHECK 四组 20261201 报告及其 JSON/日志。Core PR 保存独立数学论证与源码映射；历史补丁内含完整验证 receipt/日志。任务专属 PostgreSQL 已正常停止，测试数据与日志保留，生产数据库和原工作树未改。
