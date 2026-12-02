# WPBC 阶段 2B 就绪报告（E2E + 制品 + 机械前提）— M5 复审版

> 2026-12-02（M5 复审轮）。零生产写入/零生产库写入；scratch 库测后即 DROP。
> 稳态：PID 20607（B3 运行时）/ 537（web 网关）/ 70523（8989）；`SYSTEM_POLLER=0`。
> 候选：svc-workflow `3c79ac6`（`wpb-b3-reconcile-fairness-v1`，`570ba37` + 注释对齐 + BLK-2 修复）、
> dsh-agent-core `b24c49f83`（`wpb-b2-responsibility-chain-js-v1`，`d7a19b3ad` + BLK-1 装配修复）。

## M1：R-B / J-B 差量与 B3 store.js staging 定性

- **svc 59daec04→265382de**：13 commits / 15 文件 / +369−26（PR #139 C1 stock adoption + Guard-A）；`reconcile.rs` 仅 +4/−2（active 判定放宽 HUMAN_REQUIRED）；与 B-2/B-3/58 围栏无冲突。
- **core B3→71d02e3c0（M5 r1 复核更正）**：真实差量 **376 文件**（含 132 条 src 变更）跨 **15 包**；`workflow-execution` **并非逐字节一致**；`store.js` 为**活代码**，不能定性为 superseded 草稿。main 已含 D1 `a4c0f6290`。J-B 承诺的 staging 行为对拍**尚未执行** → 列为切流前硬门禁（见 §M5 修复状态）。
- **结论：R-B 维持；J-B 维持但补齐 differential QA 后方可切流**。

## M2：G1 / G2 / G3 / EXPECTED 32→34

- **G1 鉴权**（`src/http/handlers/responsibility.rs`）：六端点 = `workflow.execute` scope + 服务端 `GLOBAL_SCHEDULER_READ` 绑定；**不要求 direct token**（OBO poller 可用）。注释已对齐实现（纯注释）。
- **G2（含 M5 BLK-1 修复）**：`responsibility-transport.js` 真 HTTP + `engine.js` 第四环缝；**生产装配已补齐**——`production-runtime` 新增 `responsibility-registration.js`，以 poller broker 凭据取得 `workflow.execute` OBO 令牌并 POST G1（失败抛错→engine 降级日志，发现面不丢）。见 `b24c49f83`。
- **G3（含 M5 BLK-2 修复）**：tick 在 producer 2s 循环；接管 epoch+1 → trusted 回卷 → 其余证据发 `OWNER_ASSISTANCE_WAKE`。**wake 载荷已对齐 product-api 五键闭包**（workflowInstanceId/nodeVisitId/assistanceCaseId/ownerPrincipalId/reason；case/owner 真实解析，缺失则 fail-closed 不发）；wake 分支新增 **archived/cancelled 硬围栏**。见 `3c79ac6`。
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
- **DB 侧断言**：`claim_epoch=2`、`status=open`、审计序列 `claim,takeover_timeout,late_ack_rejected`；`OWNER_ASSISTANCE_WAKE` 行为 0——假实例 FK 正确拒绝。**更正（r2）**：B-2 套件无 `responsibility_worker` 专属测试；wake 正向由 r1/r2 复审者 scratch 复算（真实实例 1 条五键 wake、archived 0 条）证明，worker 专项测试仍缺失（已列开放项）。
- **边界如实登记**：本 E2E 不拉起完整 `engine.js` 进程（第四环由 JS 套件 6/6 真 HTTP 覆盖）；wake 正向不在本 E2E（FK 约束拦截假实例）。
- 证据：`artifacts/.../systemic-formal-v1/wpb-m5-e2e/e2e-20261202094349.log`（SHA256 前16 `3010c31b1e32c6a4`）、驱动脚本同目录；scratch 库已于收尾 DROP。

## M4：制品 SHA 绑定与 B1–B5

| 文件 | SHA256(前16) |
|---|---|
| svc: responsibility.rs | `c00f3a9c6c0b665d` |
| svc: responsibility_chain.rs | `abeebe90dd15bc70` |
| svc: responsibility_worker.rs | `8fcb9f9faea51032` |
| svc: reconcile_fairness.rs | `be554557b8e30ffe` |
| JS: responsibility-kernel.js | `691f38165f56b4a8` |
| JS: responsibility-transport.js | `273d8bd63abab1a7` |
| JS: delivery-reentry.js | `cec730e0d60eb6ae` |
| JS: rpc-channel.js (WP-A) | `819ab1504fb56b2d` |
| JS: responsibility-registration.js (装配) | `806b275188ab9e9e` |
| JS: workflow-execution-runtime.js (poller/seam) | `d99396dba47a0f68` |
| JS: capability-runtime.js (dueWake/itops) | `544c7c2760383c4f` |
| JS: workflow-execution-routes.js (due-wake) | `733bf7cee5f731e5` |

- **B1 ✓ SHA 强绑定**（上表 + commit `64f021a` / `88e5fc326`）；密封闭包扫描 852 文件：运行时相对导入 0 悬空；21 条未解析均为测试夹具路径（19）与 JSDoc 类型引用（2，非运行时）；`farmLinks 10/10` 目标可达。
- **B2 ✓ 真实 worker RPC initialize + 三层会话冒烟（密封目录实测）**：`~/wpbc-candidates/agent-core-b4-88e5fc326` → initialize PASS；session/prepare 三层握手 PASS（main 创建 → 幂等 resume → fresh 独立）；闭包 852 文件 / 运行时悬空 0、farmLinks 10/10（r5 证据 `seal-init-smoke-r5.log`）。前提不变：native-goal 外部面需匹配 harness，临时 profile 副本停用后验证（切流前按 §0.4 对 seal 复跑）。
- **B3 ✓ 0032→0034 迁移幂等与健康冒烟**：见 M3（真实二进制 `--migrate`；`/healthz` 200）。
- **B4 ✓ 生产库纯只读 58 归档围栏（快照与漂移如实登记）**：源码/测试围栏已证（C-Wake + B-2 rewind/close）。生产 `svc_workflow_dogfood_clean` 只读快照：OLD(`3e2439d2…`) assigned visits=137、ever-assigned instances=72、enabled bindings=10；Spec 冻结事实为 111/58/9 → **数值漂移，需 Owner 裁决（本轮零写入）**。围栏测试语义（archived/cancelled 不可回卷/接管回卷拒绝）不受影响。
- **B5 双态（R2-F）**：状态 B `BUSINESS_AC_PENDING_SAMPLE`——上线后真实带授权任务闭环；永久禁解冻 58 归档。

## 门禁

- `floor_lint` 4/4 · `guard` 13/0/0 · `wpb_stage0_preconditions.py` 22/22（沿用 M4 前序运行：`/tmp/wpbc-review/floorlint-run*.log` 等）。
- 双仓套件基线（前序独立复审已 PASS）：WP-A 10/10、B-1 9/9、B-2 Rust 25/25 / JS 5/5/6/6、B-3 46=53/53、28=25/25、48=18/18、Lean 16+7+6 双端。
- 全程零广域进程清扫：E2E 与冒烟子进程均以显式 PID 句柄（`kill -TERM <pid>` / `child.kill`）定点回收；证据脚本目录已 grep 审计通过。

## M5 r1 复审结论与修复状态（2026-12-02）

- r1 独立复审：**FAIL，11 blockers**（报告：`artifacts/.../REVIEW-WPBC-STAGE2B-E2E-READINESS.md`）。
- 已修复（隔离候选树，未部署）：BLK-1（`b24c49f83` 生产装配 G2 seam）、BLK-2（`3c79ac6` wake 五键闭包 + archived/cancelled 围栏）；BLK-5/6/7/8/9/10/11 已写入操作单硬门禁（readyz、DB 回滚顺序、AGENT_CORE_DEPLOYED_SHA、release 制品、seal 冒烟、漂移裁决、B5 停机）。
- **仍开放**：BLK-3（J-B staging 对拍未做；M1 事实已更正）、BLK-4（B5 待样本按契约停机，需 Owner 决定是否允许「代码就绪/采用待样本」双态）。⇒ 当前**不具备**无条件 PASS，不得宣称切流就绪。

## M5 r2 增量复审（2026-12-02）

- 结论：**FAIL**（BLK-1/2 修复在代码/复算层面成立；剩余 R2-A..F）。
- 已修：R2-B（runbook SHA 同步 `5e01893`/`b24c49f83`，状态 BLOCKED）、R2-C（init-smoke `WPBC_REPO` 支持 seal）、R2-D（8790 改 notification ingress `/health`）、R2-E（围栏先于接管/审计 + case 按 node_visit 过滤，`5e01893`）、报告 wake 覆盖更正。
- **开放（需 Owner 裁决，非树内可修）**：
  - **R2-A（致命）**：B3 部署态 `workflow-execution-runtime.js` 含 system poller / `AdmissionPauseControl` / `recoveryObserver` / `dueWake/pollGovern`，候选 J-B 基线全部缺失且差 91/122 行；`SYSTEM_POLLER=1` 在候选中为 no-op，J-B staging 对拍未做。⇒ 采用路径（J-B 补齐移植 vs 退回 J-A）超出本轮授权，须 Owner 裁决。
  - **R2-F（治理）**：B5 待样本 = stage-0 停机信号；是否允许「代码就绪 / 采用待样本」双态须 Owner 书面裁决。
- 在此之前：**不得宣称无条件 PASS，不得执行切流**。

## M5-r3/r4 修复与证据（2026-12-02）

- **R3-A 清零**：agent-router r22/r28×2/r30/operator 五模块 + fault store + index 接线 + dueWake/itops 暴露面移植（dsh `2ce006093`）；workflow-recovery-chain/r38 零消费者实证 Drop；两处偏差（wake 门 legacyEnabled、sweep 级暂停窗口）已声明。
- **Owner 硬收口②（G3 正向 wake）**：E2E 播种真实合法在途 instance/case/OWNER 后，worker 写入 1 条五键 `OWNER_ASSISTANCE_WAKE`（case/owner/event_key 逐项断言）；archived 实例负向 epoch/audit/wake 全 0（`wpb-m5-e2e/e2e-r4.log`）。
- **重验**：Rust 28=25/25、46=53/53、48=18/18；JS 受影响面全绿（含 r 线 24 例、反 no-op 6 例）；Lean build+AxiomCheck+16+7+6 对拍 6/6；三门禁 PASS；PG 严格 299。

## M5-r4/r5 修复（2026-12-02）

- R4-A/B：dueWake/itops 四源码补交（dsh `88e5fc326`）+ product-api `/internal/workflow/due-wake` 独立分发分支（loopback+digest+空载荷）+ 五态 HTTP 冒烟 5/5。
- R4-C：B4 密封目录实建并实测（852 文件、运行时悬空 0、farmLinks 10/10、initialize+三层会话 PASS）。
- R4-D/E：runbook/本报告坐标与 runtime SHA 同步（dsh `88e5fc326`、runtime `d99396db`、capability `544c7c27`、routes `733bf7ce`）；guard 以规范根 `impl` 口径复跑 = PASS（dominated 13 / allowlisted 0 / bypass 0）；Rust/Lean 结果注明「svc `64f021a` 未变，沿用 r3 回执」。
