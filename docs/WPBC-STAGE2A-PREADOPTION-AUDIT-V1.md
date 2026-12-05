# WPBC-STAGE2A：上线前基线、跨进程接线与迁移路径审计（100% 纯只读）

> 日期：2026-12-02。零代码修改、零编译写生产目录、零生产库连接（本轮连只读 psql 均未执行——迁移角色实况以源码+阶段 1.1 证据定界）。生产面零触碰；PID 20607/537/5675 稳态。

## 审计 1：svc-workflow `59daec04..265382de` 差量与 R-A/R-B 推荐

- **差量**：13 commits（PR #139「ZERO-OPS M1: C1 stock adoption + Guard-A intent mutex」；MERGE_REPORT 载独立 QA 48/48、三点门 PASS、per mayf3 mandate 2026-11-21）；15 文件 +369/−26（src 10：assistance 域/应用/HTTP/write/binding/intents/**reconcile.rs 仅 +4/−2**；tests 5）。
- **核心语义**：① C1 stock intake adoption——已采纳 HUMAN_REQUIRED 案例可配对 owner intent（Guard-A 意图互斥防绕过）；② `reconcile.rs materialize` 的 active 判定从 `status='OWNER_PENDING'` 放宽为 `IN ('OWNER_PENDING','HUMAN_REQUIRED')`（**恰 1 个 hunk**）；③ HTTP handler 消歧 + 升级守卫；④ 测试基建 DB URL/端口修正。
- **R-A vs R-B**：
  - **R-A**（三包移植到纯 `59daec04`）：真实冲突面 = `reconcile.rs` 的 active-check hunk（B-3 与 #139 改同一位置，语义叠加需人工裁决）+ c1_adoption/HUMAN_REQUIRED 配对语义依赖（B-2/B-3 测试假设 #139 在场）；另需重验三包既有独立复审在该基线的结论有效性。
  - **R-B**（正式审计 #139 后沿用候选线）：#139 体量小（15 文件/+369/−26）且**自带独立 QA 48/48 记录**；三包（C-Wake 1296f20 / B-2 2c02a5c / B-3 a9e7aa7）的全部独立复审均在 265382de 基线上完成，零重移植成本。
  - **推荐：R-B**。审计范围收敛为「#139 一轮正式复审（15 文件）」，远小于 R-A 的「三包重移植 + 1 处语义冲突裁决 + 复审重验」；且 #139 是 Guard-A/C1 语义，与 B-2/B-3 责任链存在真实交互（adopted 配对影响 HUMAN_REQUIRED 分流），留在基线内一并审计更安全。

## 审计 2：dsh-agent-core B3 `f9849097` vs `71d02e3c0` 差量与 J-A/J-B 推荐

- **差量**：`packages/` 全树 diff，**内容差异集中在 agent-router 单包（39 个文件）**（process/*：agent-process/event-correlation/rpc-channel/spawn/state-machine/turn-execution/provider-errors…；reconciliation/*：admin-abandonment/authority-capacity…；ingress-delivery/binding-resolution 等）；**workflow-execution 与其余包 B3↔main 逐字节一致**（engine.js/ledger.js difflines=0）。另：B3 树含 **未入任何提交的 staging 态**（如 reconciliation/store.js 与全部本地提交都不匹配）。
- **主题**：main 侧已合入 D1 修复（`exactTurnOutcome`，`a4c0f6290`——B3 无此修复，正是被 N1 证伪的缺陷之一）+ transport/HR de-specialization 等主线推进；B3 侧 = a35862c95 旧线 + 未版本化 staging。
- **J-A vs J-B**：
  - **J-A**（移植 WP-A/B-1/B-2 到 B3 基线）：WP-A hunk 锚点在 B3 rpc-channel **恰好各命中 1 次**（可干净落地）；B-1/B-2 文件零冲突；**但必须追加 cherry-pick `a4c0f6290`（D1）**——其 state-machine/event-correlation/spawn 在 a35862c95 线上有未知冲突成本；且 B3 的未版本化 staging 态（store.js 等）永远无法从 git 审计。
  - **J-B**（审计 `f9849097→71d02e3c0` 后换基 main）：D1 免费带入（已审 `a4c0f6290`）；WP-A/B-1/B-2 候选**原样可用**（三包均构建/复审于 main 基线）；审计面收敛为「agent-router 39 文件差量 + B3 未版本化 staging（store.js 等）的运行时 QA（scratch 环境行为对拍）」。
  - **推荐：J-B**。J-A 的"最小"是幻觉（D1 必须补、39 文件漂移最终仍要收敛）；J-B 的审计面有界且机械（scratch 对拍可证）。

## 审计 3：【关键】跨进程运行时接线真相

**结论：双端目前是"纯核与表结构对齐，但缺少跨进程 HTTP/胶水层"——不可直接拉双进程跑端到端。** 逐跳证据（候选分支坐标）：

1. **JS→svc 传输：不存在。** `workflow-execution/src/delivery-reentry.js`（纯核）与 `engine.js` 第四环（reconcileOnce 内，summary.push 后**仅 log.warn**，无任何 transport 调用）；`responsibility-kernel.js toResponsibilityRegistration` 为纯映射；全仓 grep `responsibilit*` × `fetch/http/gateway/post/client` 零命中（workflow-execution/src、production-runtime/src）。
2. **svc 接收端点：不存在。** `src/http/` 与 `src/main.rs` grep `responsibility` 零命中——`responsibility_chain.rs` 的 register/claim/acknowledge/take_over/rewind/close 六函数**仅被 `tests/wpb_b2` 调用**，无 HTTP handler、无 producer 循环接线（main.rs:61 的 producer 只跑 `reconcile_configured`，即 B-3 改造后的公平扫描——已上线路径）。
3. **回程驱动（svc→agent-core 恢复投递）**：既有机制可用但未接入责任链——`OWNER_ASSISTANCE_WAKE` outbox 通道（0028/0032 + P0-B）与 outbox reconciler 三通道循环（main.rs，`OutboxReconcilerConfig`）已存在；B-2 的 `register_failure` **未写任何 outbox 行**，claim/resolve 后也无 wake 发射。

**最小补齐清单（阶段 2B 胶水层，预估三段）**：
- **G1 svc 端点**：`src/http/handlers/` 新增 internal 责任链路由（register/claim/ack/takeover/close/rewind），挂既有 internal 鉴权与服务主体（复用 wake HTTP 的鉴权模式，`wake_receipts.rs` 同型测试）；将 `responsibility_chain.rs` 六函数接为 handler。
- **G2 JS 传输缝**：`production-runtime/src/workflow-execution-runtime.js` 增加责任链 seam（复用 broker gateway 既有 `workflow_instance_detail.read` 同款调用路径），engine 第四环从"仅汇总"升级为"汇总 + 经 seam 提交 CP1 wire"（seam 失败降级为重试性汇总，绝不丢发现面）。
- **G3 回程 wake**：svc 侧责任登记/认领状态变化处按既有模式落 `OWNER_ASSISTANCE_WAKE` outbox 行（复用 0028 通道与 P0-B claim），使 agent-core 因恢复而重新 poll。
- 验收：隔离双进程 e2e（scratch PG + 双候选二进制）走通 轨迹#6 全程。

## 审计 4：DDL 迁移机制、角色实况与 B1-B5 缺口

- **机制实况**：svc 二进制**每次启动自动执行 `migrations::run(&pool)`**（`src/main.rs`：`create_pool()` 后 `migrations applied successfully`），并内置 `--migrate` 一次性模式（`src/main.rs:27-43`）；迁移器 = `src/store/postgres/migrations.rs`（sqlx Migrator over `migrations/` 目录）。**现役 0001..0032 即由服务二进制以 launchd 环境的 DATABASE_URL 角色自动应用**——无需 sudo/手工 psql。
- **角色实况**：launchd plist EnvironmentVariables **不含 DATABASE_URL 键**（grep=0）→ 服务角色来自 `HttpConfig::from_env` 的运行环境（服务自有凭证）；阶段 1.1 的本地 `.env` 探针角色确无 `_sqlx_migrations` SELECT（**角色分离，fail-closed**——迁移由服务角色执行，探针角色只读业务面）。
- **0033/0034 合法应用路径**：与历史完全同构——采用轮以候选二进制（含 0033/0034 文件与 `EXPECTED_MIGRATION_VERSION=32→34` 就绪闸提升，`src/http/mod.rs:30`）替换/启动，或以同二进制 `--migrate` 预应用；零 sudo、零手工 psql。前置：① readiness 常量必须同 commit 提升（否则 /healthz 就绪失败触发回滚）；② 部署前 DB 备份（`svc-workflow/db-backups/` 先例）；③ `EXPECTED` 提升与回滚边界（还原二进制 + 0032 注释载明的 ledger 严格检查）写入采用说明书。
- **B1-B5 缺口清单**：B1 密封闭包 0 悬空 —— **待阶段 2B**（B4/B5 密封构建时）；B2 真实 worker RPC initialize —— **待 2B**（候选未编译部署）；B3 真实存储校验器三层冒烟 —— **待 2B**（工具就绪：fix4-triple.mjs 模式）；B4 58 归档 DB 围栏核验 —— **部分就绪**（源码层围栏已证：C-Wake :405/:415/:456 + B-2 rewind/close 围栏测试；生产 DB 只读 count 核验待 2B）；B5 真实业务样本 —— **待样本**（不变）。

## 结论

阶段 1 全部候选可进入阶段 2B；两条基线推荐均为"审计小差量 + 沿用候选线"（svc=R-B 审 #139；core=J-B 审 agent-router 39 文件 + staging QA）；跨进程缺 **G1/G2/G3 三段胶水**（已逐跳定位）；迁移机制与角色无新增授权需求（readiness 常量 32→34 同 commit 必改）。
