---
spec_id: SVC_WORKFLOW_TIMER_ESCALATION_V1
title: 工作流持久化定时驱动与事件驱动 HR 异常升级
status: proposed
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_11
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: 9a2c191fc52c48ae8700fdf4251ea286c96b7b49
revision: proposal-2
date: "2026-12-25"
scope:
  - durable-workflow-timers
  - skip-locked-timer-reconciler
  - hr-escalation-outbox-wake
  - execution-unrunnable-fast-feedback
  - legacy-hr-polling-retirement
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3
  - SVC_WORKFLOW_OWNER_FOLLOWUP_V1
  - SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1
external_authorities:
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_TIMER_ESCALATION_V1
    revision: 6362486212506e38ec7260794f436f8673abfa19
    relation: interoperates_with
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_EXECUTION_CONTROL_V5
    revision: 6362486212506e38ec7260794f436f8673abfa19
    relation: interoperates_with
supersedes: []
superseded_by: null
owners:
  - mayf3
---

# 工作流持久化定时驱动与事件驱动 HR 异常升级（V1）

## 1. 背景与目标

历史无人值守推进依赖本地 HR Agent 周期性唤醒并轮询所有待办执行人，存在空转成本高、计时基准漂移、故障恢复后重复催办、以及执行人不可用（`AGENT_NOT_FOUND` / `AGENT_DISABLED`）时需等待整轮周期才被发现的问题。

本规格确立以下职责分离：
1. **系统侧运维看门狗与 SLA 升级计时权威收口到 `svc-workflow` 主库**：通过持久化 `workflow_timers` 表与 `timer_reconciler`（`FOR UPDATE SKIP LOCKED`）按主库时钟 `clock_timestamp()` 驱动 `BUSINESS` 实例的系统侧运维看门狗与 SLA 升级定时器（不引入定义图级 `WAIT_TIMER` 或第二套通用调度器）。
2. **复用既有的 `workflow_outbox` 推送唤醒模型**：在既有 `FORUM_EVENT`、`EXECUTION_KICK`、`OWNER_ASSISTANCE_WAKE` 之外，新增受控的 `HR_ESCALATION_WAKE` 事件类型（默认关闭开关 `WORKFLOW_TIMER_ESCALATION_ENABLED=false`），仅在真实异常或 SLA 耗尽时事件驱动唤醒 HR。
3. **新增不可执行快速反馈通道**：开放受限接口 `POST /internal/v1/workflow-execution/execution-unrunnable`，允许 Core 在命中 `AGENT_NOT_FOUND` / `AGENT_DISABLED` 时立即上报，无需苦等 SLA 到期。
4. **先模型后实现**：在 Stage 2 编码前，先在 `formal/` 中对 `workflow_timers` 生命周期、租约互斥与单调终态建立 Lean 4 形式化证明并通过 `formal-proofs` 门禁。

## 2. 非目标与边界

- 不新建第二套通用任务调度器或替代 `OWNER_FOLLOWUP`（`SVC_WORKFLOW_OWNER_FOLLOWUP_V1`）的既定三轮复核与 `GOV_REQUIRED` 交接路径。
- 不允许通过唤醒正文授予 HR Agent 超出既有 Broker / Svc 授权体系的隐式权限。
- 仅限 `execution_class = 'BUSINESS'` 的活跃工作流实例与当前有效 Visit；测试/演练/已终结/已取消/已归档实例禁止触发 `HR_ESCALATION_WAKE`。
- 不在本规格阶段直接切换生产流量或停用现有 HR 巡检，必须按第 5 节三阶段灰度执行。

## 3. 核心数据模型

### 3.1 `workflow_timers`

- 主键与幂等键：`id UUID PRIMARY KEY`；唯一约束 `UNIQUE (timer_kind, target_key)`。
- `timer_kind` 闭集枚举：`STEP_SLA | WAITING_RESUME | OWNER_FOLLOWUP_DEADLINE | HR_ESCALATION_SLA | PERIODIC_CHECK`。
  - **当前已接线写入口（`main@9a2c191`）**：仅 `HR_ESCALATION_SLA`（由 `assistance_transaction/write.rs:186` 武装、解决时在 `write.rs:565` 取消，以及候选热修 `execution_escalation.rs` 在策略创建 `OWNER_PENDING` 时原子武装）。
  - **保留未接线变体**：`STEP_SLA`、`WAITING_RESUME`、`OWNER_FOLLOWUP_DEADLINE`、`PERIODIC_CHECK` 仅为闭集 schema 保留，启用前须另行通过独立合同评审。
- 绑定坐标：`workflow_instance_id UUID NOT NULL`、`node_visit_id UUID NOT NULL`、`owner_principal_id UUID`、`execution_class TEXT NOT NULL`（强制 `= 'BUSINESS'` 才允许触发外部唤醒）。
- 调度与状态：`state TEXT NOT NULL`（闭集 `ARMED | FIRED | CANCELLED | EXHAUSTED`）、`next_fire_at TIMESTAMPTZ NOT NULL`、`hard_deadline_at TIMESTAMPTZ`、`lease_until TIMESTAMPTZ`、`lease_owner TEXT`、`attempt_count INT NOT NULL DEFAULT 0`、`max_attempts INT NOT NULL DEFAULT 3`、`last_error_code TEXT`。
- 终态单调约束：数据库触发器禁止已进入 `FIRED | CANCELLED | EXHAUSTED` 的定时器反向回切为 `ARMED`。

### 3.2 `workflow_outbox` 扩展

沿用 `src/store/postgres/outbox.rs` 现有 `UNIQUE (outbox_kind, event_key)` 与指数退避（上限 600 秒、零静默丢失），新增 `outbox_kind = 'HR_ESCALATION_WAKE'`。

## 4. 契约规范（`CTR-WTE-001` .. `CTR-WTE-008`）

### CTR-WTE-001 — 持久化定时器注册与幂等性

所有系统侧运维看门狗与 SLA 升级定时需求 MUST 在同一数据库事务中随状态推进写入 `workflow_timers`，以 `(timer_kind, target_key)` 保证幂等唯一。重启、重复请求或配置重载 MUST NOT 延长既有 `hard_deadline_at` 或重复创建同键定时器。当对应 Visit 离开、实例终结/取消/归档或异常已解决时，须在同一事务内将未触发定时器置为 `CANCELLED`。

### CTR-WTE-002 — 主库时钟与 `SKIP LOCKED` 有界协调器

`timer_reconciler` MUST 以 PostgreSQL 主库 `clock_timestamp()` 作为唯一到期判定基准，按 `(next_fire_at, id)` 稳定 keyset 分批扫描 `state = 'ARMED' AND next_fire_at <= clock_timestamp() AND (lease_until IS NULL OR lease_until <= clock_timestamp())`，使用 `FOR UPDATE SKIP LOCKED` 跳过争用行并授予有界租约（上限 30 秒）。不同 `timer_kind` 保留独立批配额，单条坏行或单一实例积压 MUST NOT 饿死后续批次。HTTP I/O 期间严禁持有数据库锁或长事务。

### CTR-WTE-003 — `HR_ESCALATION_WAKE` Outbox 与封闭载荷

默认关闭总开关 `WORKFLOW_TIMER_ESCALATION_ENABLED`（默认 `false`）。启用后，当定时器到期且判定需升级 HR，或收到有效不可执行上报时，MUST 在短事务内写入 `workflow_outbox`（`outbox_kind = 'HR_ESCALATION_WAKE'`，唯一键 `wfhr-<workflowInstanceId>-<nodeVisitId>-<reason>-<generation>`）。投递路径严格复用 `src/forum_sync.rs` 已验证的 loopback 唤醒基址，仅替换路径为 `POST /workflow-execution/hr-escalation-wakes`（可选独立覆盖环境变量 `WORKFLOW_HR_ESCALATION_WAKE_URL` 及 `WORKFLOW_HR_ESCALATION_WAKE_*` 认证参数，同样受 loopback 与无重定向约束），禁止重定向、任意目标与凭据回退。请求体为封闭 JSON：

```json
{
  "phase": "HR_ESCALATION",
  "workflowInstanceId": "<uuid>",
  "nodeVisitId": "<uuid>",
  "ownerPrincipalId": "<uuid|null>",
  "targetAgentId": "<string|null>",
  "reason": "AGENT_NOT_FOUND|AGENT_DISABLED|SLA_EXHAUSTED|OWNER_UNASSIGNED|GOV_ESCALATION",
  "generation": 1,
  "deadlineAt": "<RFC3339-UTC>",
  "requestId": "wfhr-<workflowInstanceId>-<nodeVisitId>-<reason>-<generation>"
}
```

仅 HTTP `200` 闭集 `{"ok":true,"requestId":"<精确requestId>"}` 视为对端持久受理；401 立即失效令牌缓存并按退避重试；确定性 4xx 协议错误（非 401/408/429）停止重投并保留可观测故障记录。

### CTR-WTE-004 — `/execution-unrunnable` 不可执行快速反馈

开放 `POST /internal/v1/workflow-execution/execution-unrunnable`，复用现有 `workflow.execute` 认证与可信 Core 主体校验。接受封闭载荷：`workflowInstanceId`、`nodeVisitId`、`targetAgentId`、`errorCode`（闭集 `AGENT_NOT_FOUND | AGENT_DISABLED`）、`idempotencyKey`、`observedAt`。Svc 在短事务内重验实例活跃、当前 Visit 匹配且为 `BUSINESS` 后，以 `idempotencyKey` 幂等落库并立即入队一条 `HR_ESCALATION_WAKE`（同时取消同一 Visit 上已无意义的等待重试计时器）；对过时 Visit、已终结实例或同键异体返回确定性 409，不得静默吞掉或制造重复升级。

### CTR-WTE-005 — HR 事件驱动边界与零轮询不变量

`svc-workflow` 不提供任何“全量扫活跃任务交给 HR 逐一催办”的批量轮询接口。HR 仅在 `CTR-WTE-003` / `CTR-WTE-004` 定义的 5 类确定异常原因下被事件唤醒，且每次升级均携带精确坐标与 `generation` 围栏；原案已恢复、已换人并恢复可运行、或已进入终态时，迟到回执或历史异常不得再次触发 HR 唤醒。

### CTR-WTE-006 — 退避、熔断与防风暴保护（Timer 与 Outbox 双层分离）

Timer 调度层与 Outbox 投递层职责严格分离：
- **`workflow_timers` 层**：单条定时器受 `attempt_count <= max_attempts` 约束；达到上限后转入终态 `EXHAUSTED` 并保留未闭环审计记录，永不回切 `ARMED`。
- **`workflow_outbox` (`HR_ESCALATION_WAKE`) 层**：遵循有界退避（15s / 60s / 300s，上限 600s）与同 `(workflowInstanceId, nodeVisitId, reason)` 冷却窗口；遇到确定性 4xx 协议错误（非 401/408/429）时由 `forum_sync.rs:1886-1890` 记入死信并停止重投，严禁无限重试风暴或静默丢弃。

### CTR-WTE-007 — 可观测性、投影与审计

为既有内部运维查询与审计视图补充只读定时器及升级状态字段（`timerKind`、`state`、`nextFireAt`、`attemptCount`、`lastErrorCode`、`hrEscalationRequestId`），不向无权调用方泄露内部坐标或凭据；所有唤醒、快速反馈、取消与耗尽事件均写入结构化审计日志。

### CTR-WTE-008 — 三阶段迁移与旧 HR 轮询退场

1. **Phase 1（影子观测）**：上线迁移与只读定时器记录，关闭 `WORKFLOW_TIMER_ESCALATION_ENABLED`，对比统计定时器触发与旧 HR 轮询差异。
2. **Phase 2（单域灰度）**：在隔离/试点域开启 `WORKFLOW_TIMER_ESCALATION_ENABLED=true` 与 `/execution-unrunnable`，关闭该域的旧 HR 定时轮询，核验连续 72 小时零漏单、零重复唤醒。
3. **Phase 3（全面切换与退场）**：全量开启后下线旧 HR 定时轮询任务，保留回滚开关以防回归。

## 5. 形式化建模与证明状态

条件符号模型已落地在 `formal/timer_escalation/WorkflowTimer.lean`（由 `formal/timer_escalation/verify.py` 验证并纳入 `.github/workflows/formal-proofs.yml`）。截至 `2026-12-25`（在 `main@9a2c191` 实测通过：`PASS_CONDITIONAL_MODEL_PROOFS`，`theorem_count=71`，公理仅 `["Quot.sound", "propext"]`），已机器证明以下条件不变量：
1. **终态单调性**：`FIRED | CANCELLED | EXHAUSTED` 永不回切为 `ARMED`。
2. **租约互斥与有界重试**：单次租约内仅允许一个有效领取者，且 `attempt_count <= max_attempts`。
3. **快速反馈幂等与去风暴**：同 `(workflowInstanceId, nodeVisitId, reason, generation)` 至多入队一条 `HR_ESCALATION_WAKE`。

## 6. 验收矩阵（`ACC-WTE-001` .. `ACC-WTE-006`）

所有验收项使用真实 Rust、PostgreSQL、Core loopback 端口及隔离域身份执行，禁止手工改库或 mock 状态机替代。

| ID | 覆盖契约 | 验收方法 | 环境 | 必需证据 | 预期结果 | 失败条件 |
| --- | --- | --- | --- | --- | --- | --- |
| ACC-WTE-001 | CTR-WTE-001, CTR-WTE-002 | 多 worker 并发扫描 `workflow_timers`，注入租约过期、首批坏行与进程重启 | 真实 Svc + 隔离 PG | 定时器表快照、租约日志、批处理计数与时钟记录 | 每条到期定时器有界触发，坏行不饿死后批，重启不延长 `hard_deadline_at` | 重复触发、死锁、后批饥饿或截止漂移 |
| ACC-WTE-002 | CTR-WTE-003, CTR-WTE-006 | 触发 `SLA_EXHAUSTED` 写入 `HR_ESCALATION_WAKE`，注入 401、503、错键 200 与超时 | 真实 Svc + Core loopback + PG | Outbox 行、令牌刷新日志、退避时间戳与对端受理回执 | 401 刷新令牌，仅精确 200 认 ACK，退避受控，超限转 `EXHAUSTED` | 错键当成功、凭据回退、无限风暴或静默丢失 |
| ACC-WTE-003 | CTR-WTE-004 | Core 命中 `AGENT_NOT_FOUND` / `AGENT_DISABLED` 立即调用 `/execution-unrunnable`，另测同键重放、同键异体与旧 Visit | 真实双端 HTTP + 隔离 PG | 请求/响应脱敏记录、Outbox 计数与旧定时器 `CANCELLED` 证据 | 秒级触发单条 `HR_ESCALATION_WAKE`，同键幂等、异体/旧 Visit 拒单 409 | 重复升级、吞掉 409 或仍等待 SLA 超时 |
| ACC-WTE-004 | CTR-WTE-005 | 验证活跃正常执行期间零 HR 唤醒，以及实例完成后迟到异常不唤醒 HR | 真实双端 + 隔离 PG | 全程 HR 入口请求计数与审计日志 | 正常执行期间 HR 唤醒数为 0，终态后迟到异常被拒绝 | 周期性空转唤醒 HR 或终态误唤醒 |
| ACC-WTE-005 | CTR-WTE-007 | 授权与未授权调用方分别读取定时器与升级状态投影 | 真实 Svc HTTP + 隔离 PG | 脱敏响应体与权限拒绝记录 | 仅授权方可见完整状态，无凭据泄漏 | 未授权泄露或缺少审计追踪 |
| ACC-WTE-006 | CTR-WTE-008 | 隔离域完成 Phase 1→2 切换与开关回滚演练 | 隔离域双端 + 真实 PG | 开关前后触发对比、回滚日志与零漏单核验 | 灰度关闭旧轮询后异常仍 100% 及时触达，关闭开关后零副作用 | 切换漏单、双发风暴或无法回滚 |

## 7. `SPEC_FORMAT_V0` 现状、观察、论断、证据、决策与验收就绪声明

### 7.1 Current State (`STATE-WTE-*`)
- **`STATE-WTE-001`**：`main@9a2c191` 已部署 `migrations/0047_workflow_timer_escalation_v1.sql`、`formal/timer_escalation/WorkflowTimer.lean`、`src/store/postgres/timer_reconciler.rs`、`assistance_transaction/write.rs:186,565` 的 `HR_ESCALATION_SLA` 写入口以及默认关闭开关 `WORKFLOW_TIMER_ESCALATION_ENABLED=false`，本规格当前处于 `status: proposed` 待最终复核签收。

### 7.2 Observations (`OBS-WTE-*`)
- **`OBS-WTE-001`**：直接审阅 `main@9a2c191` 源码确认：`TASK | TERMINAL` 节点闭集未扩张，`nextEligibleAt` 仍为 `DISPATCH_INTENT` 唯一时间资格投影，仅 `HR_ESCALATION_SLA` 存在写入口。
- **`OBS-WTE-002`**：`2026-12-25` 独立运行 `formal/timer_escalation/verify.py` 通过 `71` 条 Lean 4 定理（`PASS_CONDITIONAL_MODEL_PROOFS`），隔离 PG16 迁移账本 `47/47` 全绿。

### 7.3 Claims & Assumptions (`CLM-WTE-*`)
- **`CLM-WTE-001`**：将 `workflow_timers` 严格限定为 `BUSINESS` 实例的系统侧运维看门狗/SLA 升级定时器，与 `SVC_WORKFLOW_PRODUCT_BOUNDARY_V17` 无产品边界冲突。
- **`CLM-WTE-002`**：复用 `workflow_outbox` loopback 推送与 `FOR UPDATE SKIP LOCKED` 有界租约，可在零轮询空转前提下实现秒级异常上报与确定性退避。

### 7.4 Evidence Relations (`EVD-WTE-*`)
- **`EVD-WTE-001`**：`OBS-WTE-001` 与独立语义评审报告 `docs/reports/SVC_WORKFLOW_TIMER_ESCALATION_V1_ACCEPTANCE_REVIEW_20261225.md` 支撑 `CLM-WTE-001`。
- **`EVD-WTE-002`**：`OBS-WTE-002`（71 条 Lean 4 定理与 PG16 验证）支撑 `CLM-WTE-002`。

### 7.5 Decisions (`DEC-WTE-*`)
- **`DEC-WTE-001`** (`proposed`)：在 `svc-workflow` 主库收敛系统侧 `HR_ESCALATION_SLA` 定时器与 `/execution-unrunnable` 快速反馈，保留 `WORKFLOW_TIMER_ESCALATION_ENABLED=false` 默认关闭开关并按三阶段灰度切流。

### 7.6 Alternatives & Disposition (`ALT-WTE-*`)
- **`ALT-WTE-001`** (`rejected`)：继续依赖本地 HR Agent 周期性全量轮询活跃实例——存在空转成本高、计时漂移与故障发现滞后问题。
- **`ALT-WTE-002`** (`rejected`)：在工作流定义图中引入 `WAIT_TIMER` 节点——违背 `SVC_WORKFLOW_PRODUCT_BOUNDARY_V17`。

### 7.7 Migration, Compatibility, and Rollback
- 迁移 `0047_workflow_timer_escalation_v1.sql` 为纯增量表与触发器扩展，向后兼容既有表与接口。
- 回滚路径：保持或切回 `WORKFLOW_TIMER_ESCALATION_ENABLED=false` 即可立即停止新 `HR_ESCALATION_WAKE` 投递且零数据破坏。

### 7.8 Open Questions
- 无阻断性未决问题（保留变体 `STEP_SLA` / `WAITING_RESUME` / `OWNER_FOLLOWUP_DEADLINE` / `PERIODIC_CHECK` 的未来启用须另行提交独立 Spec 评审）。

### 7.9 Acceptance-Readiness Block (§13)

```text
OPEN_OWNER_DECISIONS          = NONE
NORMATIVE_TBD                 = NONE
UNRESOLVED_AUTHORITY_CONFLICT = NONE
PARTIAL_SUPERSESSION          = NONE
READY_TO_MARK_ACCEPTED        = YES (pending final-head independent recheck & Owner mayf3 acceptance)
```
