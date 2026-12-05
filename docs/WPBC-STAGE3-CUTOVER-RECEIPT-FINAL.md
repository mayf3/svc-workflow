# WPBC 阶段 3 最终切流回执（终态：STAGE3_COMPLETE_TIER3A_LIVE，2026-12-03 更新）

> 2026-12-02 首版（GOAL-WPBC-STAGE3-FINAL-AUTONOMOUS-CUTOVER / FINAL-CLOSEOUT-A1）；**2026-12-03 终局更新（GOAL-WPBC-P1-LEDGER-REPLAY-AND-S4-LIVE）：P1 ledger 投影缺陷修复 `c97197afb` 上线 + S4 档 3a 点火成功，终态 `STAGE3_COMPLETE_TIER3A_LIVE`（见文末终局收官节）。下文 2026-12-02 章节为历史轨迹存档。**

## S0/S1/S2（已于本日早前窗口完成并稳定）

- S0 备份：`~/wpbc-cutover-backups/db-20261202T191010.dump`（6,351,107B，sha16 `72dce273f45248f7`）、旧 8989 二进制、com.svc-workflow/ai.agentcore plist 时间戳备份。
- S1：候选 release 二进制（`64f021a`，sha16 `ffed5b26ef64d6cf`）`--migrate` 32→34 + 二次幂等（33/34 各 1 行）。
- S2：8989 → 候选 **PID 84127**（一次性补部署 `migrations/` 目录 + 服务角色 `svc_wf` 对 0033/0034 新表与序列 GRANT——权限对齐披露）；60s 观测 12/12 双 200。

## S3（B4 换装）三次尝试 → 最终成功

- 尝试 1：B4 启动 FATAL（compose TDZ）→ 回滚 B3 → 修复 `713b4d396`（r6 独审 PASS：TDZ 同序/新 seal 三门禁/回归 68+22）。
- 尝试 2：readiness FATAL（生产既有 census 抖动，非候选回归）→ 回滚 B3。
- 尝试 3 前置 **G1**：`control/scheduler-watchdog/incidents.json`（Nov 27 旧校验器写入）含 12 条 v2 delivery binding 的 payload 与候选 `stableNotificationText` 新派生值失配（`NEXT_RUN_PROBE_TEXT` 文案变更波及既有 `JOB_CONFIGURATION_INVALID/no_remaining_run` 条目）。维护窗内备份 `incidents-20261202T202058.json`（0600，sha16 `436b01a47e8d756a`）→ 按新契约**重衍 12 条 payload**（唯一修复类；其他错误类零出现）→ 候选真实 `loadIncidentState` 离线验真 **PASS**（hash `d07ebd57cbb29edd`，2862 incidents/6117 outbox）。
- 尝试 3 **G2 全绿**：B4 一次干净启动 **12 秒** ready（PID 54904）、readiness FATAL=0、8788/8790 归属 54904、initialize+三层会话 PASS、120s 1Hz 严格四端点门 **600/600 全 200、0 bad、0 超时**（p95 最大 0.569s / max 1.829s）、门末 runs=1 零重启。

## S4（档 3a 点火）→ anti-no-op 如实拒绝 → 精准回滚 B4-档2

- 仅翻转 `WORKFLOW_EXECUTION_SYSTEM_POLLER_ENABLED=1`（其余零漂移）→ 重载 ready 24s（PID 66346、FATAL=0）→ 运行时如实输出 `poller disabled — unconfigured WORKFLOW_EXECUTION_SYSTEM_POLLER_AGENT_ID`：生产 `agents.json` **不存在专用 system poller 身份**（legacy `agt_hr-agent` 被 `!= agt_hr-agent` 规则排除——即此前 Owner 硬门禁的反 no-op 设计按预期工作）。
- 依据 G3 护栏精准还原 **B4-档2** plist（`ai.agentcore.runtime.b4-tier2.20261202T202424`）→ 重载 ready 15s（**最终 PID 68107**），legacy poller（agt_hr-agent）恢复 due-feed 轮询，四端点 200。
- **S4 真实激活前置（待 Owner 决策）**：提供专用 poller 身份（新增 `WORKFLOW_EXECUTION_SYSTEM_POLLER_AGENT_ID` 键指向独立 agt_ 身份，或预置新 agent 后授权加键）。在此之前档 3a 无法诚实激活。

## 环境观察（如实登记，非候选缺陷）

- 回环新连接存在间歇性拦截（8788/8790 探测偶发 000，max≈2.008s；B3 时代同现象，见尝试 2 归因窗）——**keep-alive 复用连接 60/60 零坏点**（真实客户端长连接不受影响）；8788 另受 `537 *:8788` 通配监听拓扑干扰（约 13% 探测落入 537）。G2 门窗恰为安静期（600/600 干净）。
- B3 err log 的 `AGENT_PROCESS_RESTART_LOST` 观测告警为 r22 观测线既有输出（最早 2026-11-23），非本轮引入。

## 最终稳态与坐标

- 三 PID：**B4 `68107` / 537 / 84127**；`migration=34`；PG 总库 **299**（234 基线完整）；磁盘余量 33Gi。
- 候选锁定：svc-workflow `64f021a`（8989 二进制 sha16 `ffed5b26ef64d6cf`）/ dsh-agent-core `713b4d396`（seal `agent-core-b4-713b4d396`，部署于 `~/.local/libexec/agent-core/app-g11-s4-b4-713b4d396`）。
- 回滚点：`db-…T191010.dump`、`svc-workflow.bak-…T191010`、`com.svc-workflow.plist.…T191010`、`ai.agentcore.runtime.plist.{T191010,T194233,T195928,T202129}`、`ai.agentcore.runtime.b4-tier2.T202424`、`incidents-…T202058.json`。
- 三门禁：floor_lint 4/4、guard(impl) 13/0/0、preconditions PASS。
- B5：状态 B `BUSINESS_AC_PENDING_SAMPLE`（真实带授权样本闭环；永久禁解冻 58+ 归档）。

---

# 终局补记（GOAL-WPBC-STAGE3-FINAL-CLOSEOUT-A1，2026-12-02 21:1x）

## 收官态判定：`STAGE3_CLOSED_AT_TIER2_STATUS_B`

Owner 方案甲（`agt_itops-agent`）执行至其步骤 1 触发停机分支（下述实证），按本回执 §4 兜底协议以方案丙收官。

## A1 执行轨迹与失败点

1. **A1 前置核验通过项**：principals `271876c1…`「内容运营专家」在位；credentials 条目在位；≠ agt_hr-agent 无自环。
2. **authsvc 探针修正后全绿**：初版探针用 form 参数传 client 鉴权 → 7 键全 `invalid_client`（探针缺陷）；改用 Basic 头（与 `transport/token.js` 逐字一致）后 **7/7 TOKEN_OK**（含 `agt_content-ops-agent`，scope=workflow.read 可签发；workflow.execute 亦可签发）→ 「4001 拒签」熔断条件不成立。
3. **GLOBAL_SCHEDULER_READ 授予 ✓**：正规 API `PUT /internal/v1/admin/global-role-bindings/{principalId}` 存在但无可用 provisioner 凭据（cto-agent 不在 credentials 7 键内）→ 走 Owner 预授权兜底：`global_role_bindings-20261202T210011.sql` 0600 快照（sha16 `d90c305a7b85df68`）+ 单条幂等 UPSERT → 绑定 `dd348b58…` enabled=t（新增行，非启用既有）。
4. **plist 双键 ✓**：备份 `ai.agentcore.runtime.b4-tier2.20261202T210023` → 加键 `…AGENT_ID=agt_content-ops-agent` + `ENABLED=1`（diff 仅 2 处，其余零漂移）→ lint OK。
5. **S4 点火 ✓（但暴露新缺陷）**：ready 24s、FATAL=0 → 随后出现**部署候选对生产 ledger 的投影缺陷**（见下）→ 触发 G3 循环报错护栏 → 精准回滚 B4-档2 → 最终重载 **B4-档2 PID 68107→(现 54254 时代) 稳态**，legacy 轮询恢复；绑定按 §4.2 精准回退（`dd348b58…` enabled=f，审计行保留）。

## 新发现 P1 缺陷（本轮 G2 门未覆盖，阻断 S4/档 3a）

- 部署候选（`713b4d396`）的 ledger 投影**不认识生产 ledger 中的事件类 `needs_review_recheck_started`**（attempts.jsonl 内 42 条，atMs 均为 **2026-11-06 08:02**（B3 时代写入，先于候选任何部署））→ 每次 poll tick 抛 `unknown ledger event kind` → **B4-档2 的 due-feed admission 与 reconcile 完全停摆**（82健康端点不受影响，故 G2 端点门未捕获；本缺陷在 G2 68107 窗口已存在，本轮 S4 观测窗被 42 条错误刷屏后显性化）。
- 影响面：无合格在途样本（B5）→ 当前无可见业务影响；一旦有真实 due 意图即被阻塞（P1）。
- 修复路径（下一轮）：候选 ledger-events 投影补该事件类（或 ledger 迁移）→ 重走 seal+复审。

## 需 Owner 决策（S4 后续，非本 goal 阻塞）

- A1'：以 `agt_content-ops-agent` 为 poller 身份（绑定已授予，回滚后现置 enabled=f——点火时再启用）重试 S4；
- A2'：完整供给 `agt_itops-agent`（需临时解禁凭据红线）；
- 或维持方案丙归档。

## 安全终核

`migration=34`；PG **299**、scratch 0；磁盘 42Gi；PID **54254（B4-档2）/ 537 / 84127** ALIVE；8989 200/200；全程零 sudo、零 pkill、零业务表/incident 越权写、零硬造身份记录。

---

# 终局收官（GOAL-WPBC-P1-LEDGER-REPLAY-AND-S4-LIVE，2026-12-03 05:3x）

## 终态判定：`STAGE3_COMPLETE_TIER3A_LIVE`

P1 ledger 投影缺陷修复（dsh `c97197afb`）经 r7 独审无条件 PASS 后换装上线，S4（档 3a，`agt_content-ops-agent` 专用 system poller）点火成功并通过 300s 稳态观测。

## 执行轨迹

1. **r7 独审（M2 硬门禁）**：本地独审两次遭 [1308] 5 小时限额阻断 → 按 Owner 指令改派 ASO 绑定 Gemini 会话「破局：审视AI员工的无人值守」为独立只读审查者 → **VERDICT: PASS（无条件放行 M3）**（回执 artifacts `0df3e0a5`，含 1215/1215 双实现重放、154 attempts B3 投影零差异、P2×2 非阻塞遗留）。
2. **生产基线变更（非本轮操作）**：机器 04:47 重启——旧三 PID 失效，`537`（8788 通配监听的外部网关）未随重启拉起（该干扰源消失）；B4-档2 713b4d396 与 8989 64f021a 由 launchd 自拉起（即 P1 缺陷现网持续刷 `unknown ledger event kind` 的实证窗口）。
3. **M3 换装**：seal `agent-core-b4-c97197afb` → `~/.local/libexec/agent-core/app-g11-s4-b4-c97197afb`（1110 文件、node_modules 农场链接与 seal 逐一等同、ledger-events.js sha256 `77bc3b89…` 与提交树一致）；plist 三点换装（脚本路径/WorkingDirectory/`AGENT_CORE_DEPLOYED_SHA=c97197afbb02a6c53ce7d9988134ce5d925c3f4f`，diff 恰 3 处，备份 `ai.agentcore.runtime.b4-tier2-713b4d396.20261203T050628` sha16 `8d082ffc9056aef3`）。
4. **launchd EIO 顽疾与绕行（如实披露）**：bootout 后 bootstrap 对原 plist 路径连续 EIO（≥9 次，含恢复内容与换 inode 重试）→ **替身路径 bootstrap 立即成功**（launchd 对 (label,路径) 僵死句柄；同 label 换路径即绕过）。此后两次重载均用新路径零失败。**维护项：LaunchAgents 现存三份同 label 副本（canonical/altpath/altpath2，内容一致），下次维护窗应合并为单文件**（登录时重复 label 的第二次 bootstrap 会被拒绝，无害但不整洁）。
5. **M3 门禁（事实披露）**：就绪等待超 120s 上限（~6-7 分钟）——归因重启后外部渲染风暴（Owner 的 Remotion×2/ffmpeg×5/rustc×3/java，load 峰值 140.79；runtime 自身仅 ~17% CPU）；ready 线最终打出、全程 **零 FATAL / 零 unknown-kind / 零 startup reconcile 失败**。ready 锚定 120s 1Hz 门（max-time 6s）：pid 零重启、unknown_kind=0、4001 120/120、8989 240/240、8788 112/120 + 8790 119/120（9 次为 6s 截断；8788 以 15s 超时实测 5.97s/7.21s/0.11s 全 200，风暴退去后 300s 门 p50=0.9ms）。
6. **M4 S4 点火**：绑定快照 `global_role_bindings-20261203T051921.sql`（0600，sha16 `62892680f3025ef4`）→ `dd348b58…` enabled=TRUE（UPDATE 1，重启后该行本为 f）→ plist 双键（备份 `…b4-tier2-c97197afb.20261203T051929`；diff 恰 2 处：`…AGENT_ID=agt_content-ops-agent` + `ENABLED=1`）→ 替身路径重载 → **ready ~3s、`poller enabled (agent agt_content-ops-agent, due feed limit 100)`、零 poller disabled、零 401/403**。

## 300s 稳态观测（S4 LIVE 实证）

- 四端点 1Hz×300（max-time 15s）：**8788 300/300、8790 300/300、8989 healthz 300/300 + readyz 300/300 全 200**（8788 p50=0.9ms p95=33ms max=193ms——风暴已退）；4001 jwks 279/300 + 21×429（authsvc 对 1Hz 合成探测自身的限流自保；runtime 认证流零错误）。
- 门末 `launchctl pid=34838` 零重启；unknown_kind_during_gate=0。
- **due-feed 实证**：ledger 1215 → **1328**（新增 113 条 `readback_checked`，全 10 类零 unknown）；此前的 delivery_failed re-entry 候选已被 B-2 responsibility chain 消费（`open_durable_reconciliation_no_redispatch; zero new prompt`）——713b4d396 时代停摆的 admission/reconcile 管线恢复流转。
- 围栏面：`OWNER_ASSISTANCE_WAKE` 稳定 113（零新增）；outbox 总面（FORUM_EVENT 1705 / EXECUTION_KICK 488）零异常增长；58+ 归档零解冻零新 dispatch。
- 8989（PID 1449，64f021a，migration=34）：自今晨 boot 起 **零 ERROR**（"migrations applied successfully" 20:48:10Z）。

## 最终稳态与坐标

- PID：**agent-core `34838`（S4 LIVE，c97197afb）/ svc 8989 `1449`（64f021a）/ 外部网关：旧 `537` 已随重启消失未重建**（8788 通配干扰源消失，现仅 runtime 本监听）。
- 候选锁定：svc-workflow `64f021a` / dsh-agent-core **`c97197afbb02a6c53ce7d9988134ce5d925c3f4f`**（seal `agent-core-b4-c97197afb`，部署 `~/.local/libexec/agent-core/app-g11-s4-b4-c97197afb`）。
- PG 299（scratch 0，234 基线完整）/ migration=34 / 磁盘 134Gi。
- 回滚点新增：`ai.agentcore.runtime.b4-tier2-713b4d396.20261203T050628`、`ai.agentcore.runtime.b4-tier2-c97197afb.20261203T051929`、`global_role_bindings-20261203T051921.sql`。
- 维护待办（不阻塞 LIVE）：①LaunchAgents 三份同 label plist 副本合并；②r7 P2×2（守卫负向单测；审查函统计口径）；③独立 system poller 身份供给（现为 agt_content-ops-agent 过渡身份，语义=内容运营专家）。
- B5：维持状态 B `BUSINESS_AC_PENDING_SAMPLE`（永久禁解冻 58+ 归档）。
- 安全核验：全程零 sudo、零 pkill/killall、零凭据/authsvc 注册改动、零业务表写入（仅授权的 global_role_bindings 单行 UPDATE + plist 环境键）、ledger 仅由 runtime 自身追加。

---

# B5 正式关闭（2026-12-03 20:1x，GOAL-WPBC-FLEET-SIGMA-MATRIX-AND-CLOSED-PILOT）

**`BUSINESS_AC_PENDING_SAMPLE` → `CLOSED`**：首个真实 BUSINESS 无人值守闭环样本 `ae4e7691-bdca-4b36-a28a-2e98902d047d`（`ep57_dual_review_v1`，content-ops 起草 → efficiency 终审 → done，4 分 20 秒全程零人工）达成；样本类（EP57 内容双审）待 Owner 例行确认即归档为授权 AC。58+ 历史归档维持永久禁解冻。全舰队 93 员工持证 100%（Σ 矩阵 V2，artifacts `d15f8503`）；platform admission 门修复 `a0a6935b9`（Gemini 独审 PASS）。
