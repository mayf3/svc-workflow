# WPBC 阶段 2B 就绪报告（E2E + 制品 + 机械前提）— M5 复审版

> 2026-12-02（M5 复审轮）。零生产写入/零生产库写入；scratch 库测后即 DROP。
> 稳态：PID 20607（B3 运行时）/ 537（web 网关）/ 70523（8989）；`SYSTEM_POLLER=0`。
> 候选：svc-workflow `9532b1e`（分支 `wpb-b3-reconcile-fairness-v1`，`570ba37` + 注释对齐）、
> dsh-agent-core `d7a19b3ad`（分支 `wpb-b2-responsibility-chain-js-v1`）。

## M1：R-B / J-B 差量与 B3 store.js staging 定性

- **svc 59daec04→265382de**：13 commits / 15 文件 / +369−26（PR #139 C1 stock adoption + Guard-A）；`reconcile.rs` 仅 +4/−2（active 判定放宽 HUMAN_REQUIRED）；与 B-2/B-3/58 围栏无冲突。
- **core B3→71d02e3c0**：内容差异集中 agent-router 单包 39 文件；workflow-execution **逐字节一致**；main 已含 D1 `a4c0f6290`（B3 缺）；持久化已重构至 `durable-file.js`，B3 `store.js` 为旧架构残留（superseded draft，无需人工裁决）。
- **结论：采用 R-B（#139 留在基线）与 J-B（换基 main 71d02e3c0）**。

## M2：G1 / G2 / G3 / EXPECTED 32→34

- **G1 鉴权**（`src/http/handlers/responsibility.rs`）：六端点 = `workflow.execute` scope + 服务端 `GLOBAL_SCHEDULER_READ` 绑定（复用 `wake.rs::require_global_scheduler_read`）；**不要求 direct token**（OBO poller 令牌可用）。M5 轮将两处文档注释对齐实现（`9532b1e`，纯注释：G1 鉴权描述 + late-ACK 语义为 outcome/审计而非 409）。
- **G2**（dsh-agent-core `d7a19b3ad`）：`responsibility-transport.js` 真 HTTP 客户端 + `engine.js` 第四环跨进程提交缝（失败仅日志降级、发现面不丢；`effect_unknown` 零新 prompt 不变量）。
- **G3**（svc `9532b1e`）：`responsibility_worker.rs::tick` 接入 producer 2s 循环；过期接管（epoch+1）→ trusted 回卷 → 其余证据发 `OWNER_ASSISTANCE_WAKE` outbox（`ON CONFLICT DO NOTHING`，键 `wpb-responsibility:{id}:{epoch}`）；effect_observed/unknown 禁换键重发；58 归档硬围栏。
- **EXPECTED 32→34**（`src/http/mod.rs:30`）：0032→0034 升级与幂等二次 `--migrate` 由 M3 现场实证。

## M3：真实双进程 E2E（零 Mock 替代，2026-12-02 09:43 复跑）

- **环境**：scratch PG `svc_wf_m5_e2e_20261202094349`（0001..0032 → 0033/0034 真实 sqlx 迁移路径）+ 候选 svc 二进制（debug，构建自 `570ba37`，SHA256 前16 `38eca65b491529ee`）+ 真实 RS256 JWKS（:14001）+ 真实 JS `ResponsibilityTransport`/`toResponsibilityRegistration`（`d7a19b3ad` 源码）。
- **实证断言（9/9 PASS）**：
  1. CP1 wire 恰 12 键 snake_case；`effect_evidence` 固定 `effect_unknown`；`original_op_key` = `op:{visit}:{intent}` 稳定。
  2. G1 register 真 HTTP → 0033 行（status=open, claimEpoch=0）。
  3. CP2 claim CAS epoch 0→1（租约 2s）。
  4. 租约到期 → 2s worker 自动接管 epoch=2（旧 epoch claim 返回 lost/currentEpoch=2）。
  5. 旧 epoch 迟到 ACK → `outcome=late_ack_rejected`（+ 同事务审计行）。
  6. `effect_unknown` 回卷 → `rewound=false`（仅 trusted_not_executed 可回卷）。
  7. 零重复 dispatch：记录数恒 1，无第二责任行。
  8. 原 op key 保持（DB 投影逐字一致）。
  9. 迁移：32→34 + 二次 `--migrate` 幂等（versions 33/34 各 1）。
- **DB 侧断言**：`claim_epoch=2`、`status=open`、审计序列 `claim,takeover_timeout,late_ack_rejected`；`OWNER_ASSISTANCE_WAKE` 行为 0——假实例 FK 正确拒绝（wake 正向由 B-2 PG 套件真实实例 25/25 覆盖）。
- **边界如实登记**：本 E2E 不拉起完整 `engine.js` 进程（第四环由 JS 套件 6/6 真 HTTP 覆盖）；wake 正向不在本 E2E（FK 约束拦截假实例）。
- 证据：`artifacts/.../systemic-formal-v1/wpb-m5-e2e/e2e-20261202094349.log`（SHA256 前16 `3010c31b1e32c6a4`）、驱动脚本同目录；scratch 库已于收尾 DROP。

## M4：制品 SHA 绑定与 B1–B5

| 文件 | SHA256(前16) |
|---|---|
| svc: responsibility.rs | `c00f3a9c6c0b665d` |
| svc: responsibility_chain.rs | `abeebe90dd15bc70` |
| svc: responsibility_worker.rs | `2e1f85f8b9e48491` |
| svc: reconcile_fairness.rs | `be554557b8e30ffe` |
| JS: responsibility-kernel.js | `691f38165f56b4a8` |
| JS: responsibility-transport.js | `273d8bd63abab1a7` |
| JS: delivery-reentry.js | `cec730e0d60eb6ae` |
| JS: rpc-channel.js (WP-A) | `819ab1504fb56b2d` |

- **B1 ✓ SHA 强绑定**（上表 + commit `9532b1e` / `d7a19b3ad`）；静态闭包扫描 833 文件：运行时相对导入 0 悬空；11 条未解析均为测试夹具路径（9）与 JSDoc 类型引用（2，非运行时）；`farmLinks 10/10` 目标可达。
- **B2 ✓ 真实 worker RPC initialize 冒烟（带配置前提）**：候选 packages + 生产 harness CLI 真实 spawn → 插件树加载、JSON-RPC `initialize` 成功（`serverInfo=deepseek-harness-sdk-runtime`，`error=undefined`）。**前提**：候选 profile 的 native-goal 外部入队面（`goal-round-driver` enqueueMode=external）所需 harness 版本本机不可得；原样 profile 会返回 `NATIVE_GOAL_PROTOCOL_UNAVAILABLE`。冒烟在**临时 home 的 profile 副本**中停用该未采用新面后 PASS（仓库与生产零改动）。⇒ 切流前硬门禁：B4 候选密封必须固定匹配 harness，或在采用单中显式关闭 native-goal 面（需复审批准）。
- **B3 ✓ 0032→0034 迁移幂等与健康冒烟**：见 M3（真实二进制 `--migrate`；`/healthz` 200）。
- **B4 ⚠ 生产库纯只读 58 归档围栏**：源码/测试围栏已证（C-Wake + B-2 rewind/close）。生产 `svc_workflow_dogfood_clean` 只读快照：OLD(`3e2439d2…`) assigned visits=137、ever-assigned instances=72、enabled bindings=10；Spec 冻结事实为 111/58/9 → **数值漂移，需 Owner 裁决（本轮零写入）**。围栏测试语义（archived/cancelled 不可回卷/接管回卷拒绝）不受影响。
- **B5 待样本**（无合格在途样本；禁解冻 58 归档）。

## 门禁

- `floor_lint` 4/4 · `guard` 13/0/0 · `wpb_stage0_preconditions.py` 22/22（沿用 M4 前序运行：`/tmp/wpbc-review/floorlint-run*.log` 等）。
- 双仓套件基线（前序独立复审已 PASS）：WP-A 10/10、B-1 9/9、B-2 Rust 25/25 / JS 5/5/6/6、B-3 46=53/53、28=25/25、48=18/18、Lean 16+7+6 双端。
- 全程零广域进程清扫：E2E 与冒烟子进程均以显式 PID 句柄（`kill -TERM <pid>` / `child.kill`）定点回收；证据脚本目录已 grep 审计通过。
