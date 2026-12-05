# WPBC 阶段 3：生产切流操作单（定稿 · 待 Owner 一次性审批）

> 状态：**阶段 3A 已执行完毕（S0–S3 全绿落地；S4 点火后按 anti-no-op 设计如实拒绝并精准回滚 B4-档2）。S4 激活前置=专用 system poller 身份决策，详见《WPBC-STAGE3-CUTOVER-RECEIPT-FINAL.md》（commit 见 git log）。本单转为历史回执文档。**
> R2-F 双态裁决（Owner 2026-12-02）：状态 A `CODE_AND_CUTOVER_READY`（r5 无条件 PASS + Owner 审批后方可切流）；状态 B `BUSINESS_AC_PENDING_SAMPLE`（无合格样本时诚实保持待样本，由上线后真实有效带授权任务自然闭环；**硬红线：永久禁止解冻 58 项已取消/归档历史实例凑数**）。
> 候选：svc-workflow `64f021a`（`wpb-b3-reconcile-fairness-v1`；二进制前16 `433e40c06f85c711`）；
> dsh-agent-core `c97197afb`（`wpb-b2-responsibility-chain-js-v1`；R2-A 主体 + R3-A 五模块 + compose TDZ 修正 + **r7 ledger 重放兼容 needs_review_recheck_started/result**〔生产账本 B3 遗留 42+42 条〕）。已部署 seal：`~/.local/libexec/agent-core/app-g11-s4-b4-c97197afb`（2026-12-03 换装，S4 LIVE）。
> 稳态基线：PID **20607**（B3 运行时）/**537**（web 网关）/**70523**（8989）；`SYSTEM_POLLER=0`。

## 0. 前置门禁（全部只读，任一失败即停机）

1. Owner 批准本单；窗口 = 深夜静默（无在途业务样本；B5 待样本）。
2. 现网稳态：`ps -p 20607,537,70523` 三者 ALIVE；`curl 127.0.0.1:8989/healthz` = 200（存活）；`/readyz` = 200（就绪/DB 校验）；
   `_sqlx_migrations max(version)=32`；`SYSTEM_POLLER` 未设/为 0。
3. **磁盘余量硬门禁（DB 备份前）**：`df -h /System/Volumes/Data` 可用 ≥ **15 GiB**
   （DB 5.1G + 全量 dump 余量 + 回滚空间）；低于 10 GiB 一律停止，不得备份/迁移。
4. 候选制品核验：
   - **release 制品必须现构建并留存**：`cargo build --release --bin svc-workflow`（源 `64f021a`），记录 SHA256；
     `target/debug` 制品不得用于切流（仅 E2E 证据用，SHA 前16 `38eca65b491529ee` 对应 `570ba37`）；
   - agent-core B4 候选密封目录：`~/wpbc-candidates/agent-core-b4-c97197afb`（B3 骨架 + `c97197afb` packages；运行时悬空 0〔11 未解析=9 测试夹具+2 JSDoc 类型引用〕、`farmLinks 10/10`；r7 独审 PASS + 真实生产账本 1215/1215 重放零 unknown）；
   - **B4 initialize 冒烟（已对密封目录实测 PASS，r5 证据 `wpb-m5-e2e/seal-init-smoke-r5.log`；换装前按同命令复跑）**：
     `WPBC_REPO=~/wpbc-candidates/agent-core-b4-<sha> DSH_HARNESS_ROOT=<pin> node init-smoke.mjs` →
     真实 worker JSON-RPC `initialize` 返回 `serverInfo=deepseek-harness-sdk-runtime` 且 `error=undefined`。
     若返回 `NATIVE_GOAL_PROTOCOL_UNAVAILABLE`：说明候选 profile 的 native-goal 外部队列面与当前 harness 不匹配——
     **必须** ①密封内固定匹配 harness，或 ②经复审批准在采用 profile 显式关闭 native-goal 面；两者皆无 → 停止切流。
5. **R2-A 余项门禁（已闭环，r5 终审 PASS）**：agent-router r22/r28×2/r30/operator 五模块 + dueWake/itops 控制面已移植（dsh `c97197afb`；r 线模块/测试与 B3 逐字节 IDENTICAL，compose TDZ 顺序修正 r6 PASS），Port-P0 清零；workflow-recovery-chain/r38 经零消费者实证为 Drop。
6. **B4 归档集漂移裁决门禁**：围栏本身已证（源码/测试/生产只读快照）；Spec 冻结 111 visits/58 instances/9 bindings 与现网快照 137/72/10 的漂移仍需 Owner 在切流前明确裁决（接受漂移 / 暂缓切流）并记录在案。
7. **B5 双态（R2-F Owner 裁决）**：状态 B `BUSINESS_AC_PENDING_SAMPLE` —— 无合格在途样本时保持待样本，业务 AC 由上线后真实有效带授权任务闭环；**永久禁止解冻 58 项已取消/归档历史实例凑数**；状态 B 不阻塞状态 A 的就绪判定，但严禁伪造样本。
8. 备份（0600，独立目录 `~/wpbc-cutover-backups/`）：
   - `pg_dump -Fc` 全量 `svc_workflow_dogfood_clean` → `db-<timestamp>.dump`，记录 SHA256；
   - 现网二进制、`com.svc-workflow` plist、`ai.agentcore.runtime` plist 时间戳备份。

## 1. 数据库备份与预迁移 32→34（零 sudo、服务角色）

```bash
# 1.1 备份（服务角色连接串来自服务自有 .env / 部署环境；不裸写生产）
pg_dump -Fc "$SERVICE_DATABASE_URL" -f ~/wpbc-cutover-backups/db-$(date +%Y%m%dT%H%M%S).dump
shasum -a 256 ~/wpbc-cutover-backups/db-*.dump

# 1.2 预迁移（候选二进制 + 现网同型环境；CWD 必须含 migrations/）
cd <candidate-svc-dir>
env DATABASE_URL="$SERVICE_DATABASE_URL" ./svc-workflow --migrate
# 断言：migrations applied successfully；_sqlx_migrations max(version)=34
env DATABASE_URL="$SERVICE_DATABASE_URL" ./svc-workflow --migrate   # 幂等复跑
# 断言：再次成功且版本恒 34（E2E 已实证；versions 33/34 各恰 1 行）
```

- 回滚边界：0033/0034 纯增量（新表/列/游标表 + 触发器 allowlist 扩展）；数据库级回滚 = 从 1.1 dump 恢复（见 §5）。
- **DB 预迁移与新二进制必须同窗口**：旧二进制 readiness 常量仍为 32，迁移后旧二进制 `/healthz` 会 fail-closed。

## 2. agent-core B4 候选换装（零 sudo，用户态）

1. 候选密封目录就位：`~/wpbc-candidates/agent-core-b4-<sha>`（B3 骨架 + 候选 packages；闭包 0 悬空、farmLinks 10/10）。
2. `PlistBuddy` 更新 `ai.agentcore.runtime.plist` 三处：ProgramArguments:1 路径 + WorkingDirectory + **`AGENT_CORE_DEPLOYED_SHA=<B4 sha>`**；`plutil -lint` = 0；42 项档 2 环境变量零漂移（重点 `SYSTEM_POLLER=0`）。
3. `launchctl bootout gui/502/ai.agentcore.runtime` → `launchctl bootstrap gui/502 <plist>`；记录新 PID（换装前先校验现役 PID = 20607）。
4. **B4 initialize 冒烟（换装后立即）**：对候选 worker 发 JSON-RPC `initialize`；PASS 条件见 §0.4；失败即回退。
5. **15s 预热 + 120s 延迟门**：
   - 先证明 8788 监听者 = 新 B4 PID（`lsof -nP -iTCP:8788 -sTCP:LISTEN` 与 `ps -p <new>` 对得上；若 8788 同时被 537/20607 监听，必须先澄清端口归属，否则门禁判 FAIL）；
   - 新 PID 就绪（8788 `/health` 连续 3×200）后固定 15s 预热；随后 120s 1Hz 四端点：8788 `/health`、8790 notification ingress `/health`（`/healthz` 为 404，不得探测错端点）、4001 JWKS、8989 `/healthz`；
   - 门限：0 超时、0 个 >2s、8788 p95 <2s（现网基线 p95≈0.599s，<500ms 不现实）；不满足即回退。
6. 失败自动回退：还原 plist（备份）→ bootout/bootstrap → 确认 B3 稳态（原 PID 语义：20607）。

## 3. 8989 二进制切换（候选 svc-workflow）

1. **KeepAlive 明确选项（二选一，执行前由 Owner 勾选）**：
   - **A（推荐，零配置变更）**：保持现 plist `KeepAlive={Crashed:true, SuccessfulExit:false}`。语义：仅崩溃拉起；干净退出/停机不自动重启。切换窗口全程人工值守，异常时以 `launchctl kickstart gui/502/com.svc-workflow` 显式拉起。
   - **B（窗口期临时改为无条件拉起）**：`PlistBuddy -c "Set :KeepAlive true"` → 切换完成后**必须恢复**原 dict（备份可还原）。适用于无人值守窗口。
2. 停止旧 8989：`launchctl bootout gui/502/com.svc-workflow`（**不 kill -9**；记录旧 PID 70523 退出码）。
3. 部署候选二进制至服务路径（沿用 0600/0755 现状；旧二进制移入备份目录，不删除）。
4. `launchctl bootstrap gui/502 <plist>`；记录新 PID。
5. 断言：8989 `/healthz` = 200（存活）+ `/readyz` = 200（就绪；服务端校验 DB 迁移版本 = EXPECTED 34）；`_sqlx_migrations=34`；`SYSTEM_POLLER=0`。
6. 观测 60s：无 ERROR/panic；outbox 三通道 dormant 日志；G3 正向 wake 已由 E2E 实证。
   阶段 3A 实测补充（2026-12-02）：①候选部署需同目录 `migrations/`（34 文件），否则 `VersionMissing(33)` 崩溃环；②服务角色需对 0033/0034 新表+序列 GRANT（`svc_wf`：SELECT/INSERT/UPDATE/DELETE + 序列 USAGE/SELECT）；③**S3 前置新门禁**：生产 incident 状态需先通过候选的 `validateIncidentDeliveryBindings`——现网存在 `incoherent incident delivery binding`（R7-A），未决前不得重试 S3。
7. 回滚（任一断言失败）：bootout → **先从 §1.1 dump `pg_restore --clean --if-exists` 恢复 DB 至 32** → 还原旧二进制 + 旧 plist（KeepAlive 选项 A 原状；B 恢复原 dict）→ bootstrap → `/readyz`=200（旧二进制 + 32 库）。仅还原二进制而不还原 DB 必然 readyz 503。

## 4. F12 档 3a 通电门禁（`SYSTEM_POLLER=1`，Owner 单独批准）

- 仅在 8989 稳态 + 120s 门通过后，由 Owner **单独**批准：plist 增加 `WORKFLOW_EXECUTION_SYSTEM_POLLER_ENABLED=1`，并带 `--expected-current-pid <新 B4 PID>` 重载。
- 观测窗口：poll 周期 2s × 5 分钟；核验 due-feed=0、janitor 0/0、无 EXITED 风暴、无重复 dispatch。
- 任何一项异常：移除该环境变量 → 重载 → 回到档 2（`SYSTEM_POLLER=0`）。

## 5. 回滚矩阵（完整命令）

| 阶段 | 回滚动作 | 目标状态 |
|---|---|---|
| DB 已预迁移 34、未切二进制 | 从 dump 恢复：`pg_restore --clean --if-exists -d "$SERVICE_DATABASE_URL" <dump>` | 0032 + 旧二进制 |
| B4 换装失败 | 还原 plist 备份 → `launchctl bootout/bootstrap gui/502/ai.agentcore.runtime` | B3 PID 原状（20607 语义） |
| 120s 延迟门失败 | 同上自动回退 | B3 |
| 8989 切换后异常 | bootout → `pg_restore --clean --if-exists` 恢复 dump（DB 回 32）→ 还原旧二进制 + plist（含 KeepAlive 原状）→ bootstrap | `59daec04` 原二进制 + 迁移 32 就绪 |
| 档 3a 异常 | 移除 `SYSTEM_POLLER=1` → 重载 | 档 2 |
| 需要完全回退 DB | 停 8989 → `pg_restore --clean --if-exists` dump → 还原旧二进制/plist → bootstrap | 切换前全量状态 |

## 6. 零红线复核（执行前逐条打勾）

- [ ] 未触碰 B3 原目录（只读）
- [ ] 未改 `jobs.json`/凭据/89 员工会话/58 归档
- [ ] 无 sudo / 无裸 psql 写
- [ ] 未开 `SYSTEM_POLLER=1`（除 §4 单独审批）
- [ ] 未对外发飞书
- [ ] 全程无广域进程清扫命令；仅按显式 PID 或 launchd 标签操作
