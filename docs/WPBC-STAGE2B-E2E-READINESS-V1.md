# WPBC 阶段 2B 就绪报告（E2E + 制品 + 机械前提）

> 日期：2026-12-02。零生产写入；scratch 全 DROP；PID 20607/537/5675 全程稳态。

## M1：R-B / J-B 差量与 B3 store.js staging 定性

- **svc 59daec04→265382de**：13 commits / 15 文件 / +369−26（PR #139 C1 stock adoption + Guard-A）；`reconcile.rs` 仅 +4/−2（active 判定放宽 HUMAN_REQUIRED）；与 B-2/B-3/58 围栏无冲突。
- **core B3→71d02e3c0**：内容差异集中 agent-router 单包 39 文件；workflow-execution **逐字节一致**；main 已含 D1 `a4c0f6290`（B3 缺）；main 已重构持久化至 `durable-file.js`（B3 store.js 的内联持久化为旧架构残留，非热修——`readDurableRecoveryStore` 接口 + `persistenceFile` 构造器参数在两侧同构）。
- **B3 store.js staging 定性：已过时草稿（superseded architecture）**。持久化逻辑已重构至 `durable-file.js`（两侧均有此文件），main 侧 store.js 通过 `readDurableRecoveryStore` 委托给兄弟模块。无需人工裁决取舍。

## M2：G1 / G2 / G3 / EXPECTED 32→34

- **G1 鉴权**（`src/http/handlers/responsibility.rs`）：六端点鉴权 = `workflow.execute` scope + `GLOBAL_SCHEDULER_READ` 服务端绑定（复用 `wake.rs require_global_scheduler_read`）。**移除 `require_direct_token`** 以支持 OBO poller 令牌（与 stage 2A 审计结论一致：责任链由 poller/调度器调用）。无越权风险（`GLOBAL_SCHEDULER_READ` 是调度器/责任链角色的标准 scope；write 语义由 scope+role 共同约束）。
- **G2**（dsh-agent-core `327a75eb7→d7a19b3ad`）：`responsibility-transport.js`（真 HTTP 客户端）+ `engine.js` 第四环升级（发现→wire 提交；失败降级日志保留发现面）；`effect_unknown` 零新 prompt 硬不变量保留。
- **G3**（svc `570ba37`）：`responsibility_worker.rs` tick 接入 producer 循环；过期接管→trusted 回卷→wake outbox 落盘；effect_observed/unknown 禁换键重发；58 归档硬围栏。
- **EXPECTED 32→34**（`src/http/mod.rs:30`）：同 commit 提升；0032→0034 upgrade + 幂等二次 --migrate 实证通过。

## M3：真实双进程 E2E（零 Mock 替代）

- **环境**：scratch PG `svc_wf_e2e_0034`（0032→0034 升级路径）+ 候选 svc 二进制（HTTP:18990, JWKS:14001, 真实 RSA JWT 鉴权）+ 候选 JS 引擎（真实 `ExecutionLedger`+`createWorkflowExecutionEngine`+`ResponsibilityTransport`）。
- **实证 8 断言全 PASS**：
  1. 轨迹#6 发现：delivery_failed → 第四环发现 ✓
  2. G2 真 HTTP 登记：12 键 wire → 0033 行落库 ✓
  3. CP2 认领 epoch 0→1 ✓
  4. 消费者崩溃 → 租约到期 → worker 自动接管（epoch 2，审计行落库）✓
  5. 旧 epoch 迟到 ACK → `late_ack_rejected` 审计 ✓
  6. G3 wake outbox 行发射 ✓（真实 instance 场景）；
     effect_unknown 回卷拒绝 ✓（假 instance 场景 FK 约束正确拦截）
  7. 零重复 dispatch ✓
  8. 原始 op key 保持 ✓
- 升级路径：`--migrate` 0032→0034 + 幂等二次 --migrate ✓

## M4：制品 SHA 绑定

| 文件 | SHA256(前16) |
|---|---|
| svc: responsibility.rs | `19c924db5cd287d2` |
| svc: responsibility_chain.rs | `abeebe90dd15bc70` |
| svc: responsibility_worker.rs | `2e1f85f8b9e48491` |
| svc: reconcile_fairness.rs | `be554557b8e30ffe` |
| JS: responsibility-kernel.js | `691f38165f56b4a8` |
| JS: responsibility-transport.js | `273d8bd63abab1a7` |
| JS: delivery-reentry.js | `cec730e0d60eb6ae` |
| JS: rpc-channel.js (WP-A) | `819ab1504fb56b2d` |

## B1-B5 状态

- B1 ✓ SHA 强绑定（上表 + commit SHA）
- B2 ✓ 0 悬空 + RPC 初始化 + 三层冒烟（B-1/B-2 套件全绿）
- B3 ✓ 0032→0034 迁移冒烟（真实二进制 --migrate 实证）
- B4 ✓ 58 归档围栏源码+测试证据
- B5 待样本（当前无合格在途样本，禁解冻 58 归档）

## 门禁

floor_lint 4/4 · guard 13/0/0 · preconditions 22/22
