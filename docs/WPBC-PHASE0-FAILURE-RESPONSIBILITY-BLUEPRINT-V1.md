# 工作包 B+C · 阶段 0：失败责任链精确入口与改动蓝图（纯只读勘察）

> 日期：2026-12-01。**本轮 100% 只读**：零代码修改、零生产写入；B3/8989/DB/plist/PID 20607/537/5675 未触碰。
> 取舍声明：本轮指令含 Gate B4-Adopt 文本与后段"暂不换装、直接进入阶段 0"的更新裁决——按后者执行，B4 换装暂缓待另批。

## 1. 失败责任断点盘点（精确文件:行号）

### 1.1 `resolution_blocked` 复用边界（已接受合同）
- `agent-core/packages/workflow-execution/src/ledger.js:22`（V2 recoverable-blocked live phase）、`:387-390`（admission callback 封闭联合：`run_delivered | delivery_failed | resolution_blocked`，其余 TypeError）、`:24` 事件词表（HISTORICAL `resolve_failed:*` 按 CTR-WAE-011 字节不变重投影为 blocked）。
- `engine.js:135,220-221`（blocked = 未起 Run，fence 站立）；`:346-356`（reconcile **跳过** blocked；仅正向业务证据允许 stale 重入——"never settle on age alone"）。
- **复用边界**：blocked ≠ terminal、可被 sweep 重查、重入必须挂在显式 ledger 事件上；新"等待外部条件/授权"责任必须沿用该形状。

### 1.2 `delivery_failed → NEEDS_REVIEW` 断链坐标（断点 1：三环皆不入）
- 投影链：`engine.js:154`（`delivery_rejected:{code}`）/`:180`（`engine_error:*`）→ `:217-218` action=needs_review → `ledger.js:458` recordDeliveryFailed（NEEDS_REVIEW；`:24` "post-invocation classes stay terminal"）。
- **断链根因**：`reconcileOnce()`（engine.js:347-437）三条恢复环路均收不到 delivery_failed attempt：
  1. ACTIVE 探测环（:352-403）：需 `delivered`/turnState 证据，delivery_failed 无；
  2. stale 重入环（:409-421）：`judgeStale()`（:275-281）直接读 `attempt.delivered.agentId`——delivery_failed attempt `delivered === undefined` → 抛错被 :418-420 捕获仅记日志，**永久跳过**；
  3. run-ended recheck 环（:425-435）：仅收 `run_ended_no_submission`。
- 下游投影：ledger 终态拒绝追加（"late writer fail-loud"，ledger.js:31-33）⇒ R22 解除围栏（fence-clear）/`recovery.js recoverAttempt` 清掉 Router 侧围栏后，**ledger attempt 仍 NEEDS_REVIEW、svc-workflow dispatch intent `next_eligible_at` 不回卷、owner_obligation 不认回**——即"解除围栏或恢复后原 attempt 未被真实消费者认回"的精确坐标。

### 1.3 Owner reconcile 固定前 64 项饥饿坐标（断点 2）
- `origin/release/prod-59daec04`（**现役 8989 加载线**）`src/store/postgres/workflow_instance_repository/owner_obligation/reconcile.rs:38,80,235,245`——四条 `WHERE kind IN ('INTAKE','REVIEW') AND state IN (...) ORDER BY intent_id/created_at … LIMIT 64`：严格序枚举 + 固定帽，**无错误分类、无退避、无跨页公平**；前 64 项持续失败即饿死第 65+（INTAKE/REVIEW PENDING/MATERIALIZED 全局队列）。
- 改动点：① 每行补 `last_error_class/next_eligible_at`（分类后按类退避）；② LIMIT 64 → keyset 分页游标（`after(intent_id)`，与 dispatch intents 的 keyset 同款）；③ 跨页公平 = 按 `next_eligible_at` 轮转（到期者优先）而非固定序；④ 失败行写回分类+退避（单事务）。

## 2. 工作包 B：四连接点最小复用方案（不另起炉灶）

复用底座：本分支 ZERO-OPS 2B 夜间成果（`99ab37f` migration 0029 `workflow_responsibility_records`（open|transferred|resolved + 24h 租约自动转交 `transfer_expired_leases`）+ `workflow_root_budget` 原子预留；`6dbc285` G5 OWNER_PENDING 诞生即同事务落责任记录；`9d8b075`/`330be4e` outbox+NOTIFY 三段顺序循环）+ 现役 8989 已上线的 outbox 三通道 claim（`59daec0` PR #123 + `a7568aa` P0-B `FOR UPDATE SKIP LOCKED`）。

| 连接点 | 复用 | 改动清单 |
|---|---|---|
| ① 失败登记 | `responsibility_repository.rs`（record_failed_isolated） | 责任记录增列：`origin_task`(instance/visit/dispatch_intent)、`exec_identity`(attempt_id/generation/reconciliation_handle)、`effect_evidence` ∈ {trusted_not_executed, effect_observed, effect_unknown, missing_external}、`wake_condition`(事件+deadline)；登记点 = transition 主事务同事务（G5 模式）+ engine delivery_failed 事件回流 |
| ② 版本化发现与认领 | outbox claim（SKIP LOCKED=租约，连接死亡即释放）+ 责任租约转交 | 认领令牌 `(record_id, claim_epoch)`；ACK 必须携带 epoch，**迟到/旧 epoch ACK 拒绝并审计**；接管者竞争=双连接争抢恰一胜（N3 并发负控同款）；崩溃重入=租约到期转交（transfer_expired_leases） |
| ③ 按证据分类动作 | `engine.js:228-243 queryTurnReconciliation`（handle→requestId 回退）+ `probeSettle`(:266-272)/`judgeStale`(:275-281) + Router reconciliation 状态 | trusted_not_executed→按已接受合同重入（走 1.2 断链修复：delivery_failed 增加 eligibility 回卷事件）；effect_observed→取回结果、**零新 prompt** 直接收口；effect_unknown→持久对账+**禁止换键重发**；missing_external/authorization→resolution_blocked 式等待责任+wake_condition |
| ④ 原任务原 AC 闭环 | owner_obligation reconcile（materialize/retire）+ assistance case 收口 + transition 原子化 | 认回路径 = 责任记录 resolved + 原 visit `next_eligible_at` 回卷/结算 + 原 AC（assistance case）receipt/readback 判定（F11R-3 既有模式），全程原 operationKey，**严禁换键重发** |

**隔离的跨代合同差量**：跨代续接依赖 Router C-010（结果封套）与 C-019（recovery 状态 `restart_lost|never_existed`）的**跨代语义尚未接受**——首闭环把两态一律归 `effect_unknown`（持久对账），**不**作为可信重入/续接依据；首闭环只覆盖单代内、当前已接受合同（attempt 封闭联合 + keyset due feed + settle probe）可达的路径。

## 3. 工作包 C：现役 8989 vs 主线精确差分（祖先关系实测）

| 提交 | 现役 release/prod-59daec04 | origin/main | 本分支 |
|---|---|---|---|
| `59daec0`/`a7568aa` outbox 三通道独立 + kick 分类（P0-B） | ✔ 已上线 | ✘ | ✘ |
| `6cdd116` owner intents reconcile 认回修复 | ✔ | ✘ | ✘ |
| `ad24b56` PR #142 Wake 修复（`wake_transaction.rs` 重写 +402/−104 + `wake_receipts.rs` 485 行 PG 回归 + Lean proofs） | ✘ | ✔（11-29） | ✘ |
| `bd76ae2` `SVC_WORKFLOW_WAKE_ALREADY_DUE_SEMANTICS_V1` spec | ✘ | ✔ | ✘ |

- **首个小闭环最小必需采用集**：PR #142 的 `wake_transaction.rs` 代码差量 + `wake_receipts.rs` 回归 + WAKE_ALREADY_DUE spec（回执重放 / 确定拒绝记账 / 审计）——这是 B 连接点②④的唤醒/回执合同底座。
- **可拆并行项**：main↔release 双线收敛（release 有 C1 stock adoption/Guard-A-139，main 有 wake #142）；本分支 G6 outbox NOTIFY 快速路径（默认关，无行为变化）。

## 4. 首批真实模块反例与四阶段隔离验收

**反例测试清单（全部真实模块/真实表，一次性库）**：
1. ACK 后消费者崩溃重入：连接死亡 → 行锁释放 → 租约到期转交 → 新认领 `claim_epoch+1`；
2. 活消费者与接管者竞争：双连接争抢同一记录恰一胜（N3 并发负控模板）；
3. 迟到 ACK：旧 epoch ACK 被拒、状态不被覆盖、审计留痕；
4. UNKNOWN 零新 prompt：`outcome_unknown` → 仅责任记录+对账，断言无第二次 dispatch（复用 WP-A 的 D2 守卫思想）；
5. 第 65 项防饿死：构造 ≥65 条待 reconcile 意图 + 前 64 恒失败 → 断言第 65 项在退避轮转内被处理；
6.（断点 1 回归）delivery_failed NEEDS_REVIEW 在 eligibility 回卷事件后可被真实 due feed 重新认回，且 ledger 无 fail-loud 误触。

**Lean 决策表守卫映射**：认领状态机决策表（pending→claimed(epoch)→ack/deny/expire）映射 WAKE_ALREADY_DUE_SEMANTICS_V1 + PR #142 wake Lean proofs（`docs/evidence/wake-final-20261129/`）；证据分类×动作表映射 CTR-WAE-012/013（resolution 可阻塞、delivery_started 后失败终态）与 CTR-SRE-002/004；防饿死分页表映射 dispatch intents keyset 游标协议（`query_dispatch_intents.rs` continuation 语义）。

**四阶段验收边界**：① 隔离故障验证（一次性库 + /tmp 模块副本，零生产）；② 候选审查（writer/reviewer 分离，无条件 PASS 硬门）；③ 受控采用（单一金丝雀实例/jobs 隔离灰度）；④ 原业务 AC 验收——**不重跑已取消的 58 项历史归档实例**；若届时无合格在途样本，明确标记 **待样本** 后停机，严禁造样本。

## 5. 建议实施拆包顺序

1. **C-Wake（最小）**：PR #142 wake_transaction 差量采用到集成线（回执/审计底座，先行解锁②④合同）；
2. **B-1（断链修复）**：1.2 的 delivery_failed 三环修复 + eligibility 回卷事件（最小闭环，纯 agent-core workflow-execution + ledger 事件）；
3. **B-2（责任链）**：责任记录增列 + claim_epoch 认领 + 按证据分类动作（复用 0029/三通道）；
4. **B-3（防饿死）**：owner_obligation reconcile keyset 化 + 分类退避（纯 svc-workflow SQL 层）。
每步独立 commit + 反例先行（红→绿）+ 独审硬门。
