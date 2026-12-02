# WPBC 阶段 3 最终切流回执（阶段 3A 自主执行）

> 2026-12-02。执行依据：GOAL-WPBC-STAGE3-FINAL-AUTONOMOUS-CUTOVER（Owner 一次性授权 G1–G3）。
> 最终态：**S3 完成——B4-档2 已上线（`SYSTEM_POLLER_ENABLED=0`）；S4 点火被 anti-no-op 设计如实拒绝，已精准回滚 B4-档2**；S4 激活需先解决专用 poller 身份（见 §5）。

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
