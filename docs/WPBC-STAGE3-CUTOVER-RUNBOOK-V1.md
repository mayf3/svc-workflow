# WPBC 阶段 3：生产切流操作单（待人工一次性审批）

> 状态：**READY_FOR_CUTOVER（待独立复审最终 PASS 后生效）**。本单为候选草案，未经执行。
> 候选：svc-workflow `570ba37`（分支 `wpb-b3-reconcile-fairness-v1`）；dsh-agent-core `d7a19b3ad`（分支 `wpb-b2-responsibility-chain-js-v1`）。
> 前置：REVIEW-WPBC-STAGE2B-E2E-READINESS.md = 无条件 PASS；Owner 一次性审批。

## 0. 审批与前置检查（全部只读）

1. Owner 批准本单；确认窗口 = 深夜静默（无在途业务样本，B5 待样本）。
2. 核验现网稳态：PID 20607（B3）/ 537（web 网关）/ 5675（8989）存活；`SYSTEM_POLLER=0`。
3. 核验候选制品 SHA（与 READY 报告表一致）：
   - svc 二进制 `target/release/svc-workflow`（构建自 `570ba37`）
   - agent-core 候选密封 `~/wpbc-candidates/agent-core-b4-<sha>`（B3 骨架 + 候选 packages）
4. 备份：`svc_workflow_dogfood_clean` 全量 dump 至 `~/wpbc-cutover-backups/db-<timestamp>.sql`（0600）；plist 时间戳备份 0600。

## 1. 数据库预迁移 32→34（零 sudo、服务角色）

```bash
# 以候选二进制 + 现网 launchd 环境角色执行一次性迁移（与历史 0001..0032 同机制）
cd <candidate-svc-dir>   # 含 migrations/ 目录
env $(launchctl-getenv DATABASE_URL 或部署环境变量文件) ./svc-workflow --migrate
# 断言：migrations applied successfully；_sqlx_migrations max(version)=34；二次 --migrate 幂等
```

- 幂等：二次 `--migrate` 必须输出 "migrations applied successfully" 且版本恒 34（E2E 已实证）。
- 回滚边界：0033/0034 为纯增量（新表/列/游标表 + 触发器 allowlist 扩展）；回滚 = 还原 0031 函数 + DROP 两表三列（迁移文件头注明）。

## 2. agent-core B4 候选换装（零 sudo，用户态）

1. 候选密封目录就位：`~/wpbc-candidates/agent-core-b4-<sha>`（复制 B3 骨架 + 覆盖候选 `packages/`，0 悬空闭包已验）。
2. `PlistBuddy` 更新 `ai.agentcore.runtime.plist` 两处路径（ProgramArguments:1 + WorkingDirectory）→ B4 候选；`plutil -lint` = 0；42 项档 2 环境变量零漂移（`SYSTEM_POLLER=0`）。
3. `launchctl bootout gui/502/ai.agentcore.runtime` → `launchctl bootstrap gui/502 <plist>`；记录新 PID（`--expected-current-pid` 更新为换装前 20607 的反向语义：换装前校验 20607）。
4. **120s 延迟门**（Wall A 规）：新 PID 就绪（8788 /health 连续 3×200）后固定 15s 预热，随即 120s 1Hz 四端点（8788 /health、8790、4001 JWKS、8989 /healthz）：0 超时、0 >2s、8788 p95 <500ms。
5. 失败即自动回退：还原 plist（备份）→ bootout/bootstrap → 确认 B3 稳态。

## 3. 8989 二进制切换（候选 svc-workflow）

1. 停旧 8989（PID 5675，经既有 launchd 控制路径；**不 kill -9**）。
2. 候选二进制部署至服务路径（0600/0755 按现状），启动；`/healthz` 200 + `EXPECTED_MIGRATION_VERSION=34` 就绪断言（健康检查返回 migration ok）。
3. 首启自动 `migrations::run`（与历史一致）——若已预迁移则幂等通过。
4. 观测 60s：无 ERROR/panic；outbox 三通道 dormant 日志（未启通道=零行为变化）。

## 4. F12 档 3a 通电门禁（SYSTEM_POLLER=1）

- 仅在 8989 稳态 + 120s 门通过后，Owner 单独批准：plist 增加 `WORKFLOW_EXECUTION_SYSTEM_POLLER_ENABLED=1` + `--expected-current-pid <新 B4 PID>` 重载。
- 观测窗口：poll 周期 2s × 5 分钟；核验 due-feed=0、janitor 0/0、无 EXITED 风暴。

## 5. 回滚矩阵

| 阶段 | 回滚动作 | 目标状态 |
|---|---|---|
| DB 预迁移后 | 无需回滚（纯增量，旧二进制继续可用但 readiness 失败——故 DB 迁移与新二进制必须同窗口） | 0032 + 旧二进制 |
| B4 换装失败 | 还原 plist → bootstrap | B3 PID 原状 |
| 120s 门失败 | 同上自动回退 | B3 |
| 8989 切换后异常 | 还原旧二进制 + 重启 | 59daec04 原二进制 |
| 档 3a 异常 | 移除 SYSTEM_POLLER=1 → 重载 | 档 2 |

## 6. 零红线复核（执行前逐条打勾）

- [ ] 未触碰 B3 原目录（只读）
- [ ] 未改 `jobs.json`/凭据/89 员工会话/58 归档
- [ ] 无 sudo / 无裸 psql 写
- [ ] 未开 SYSTEM_POLLER=1（除 §4 单独审批）
- [ ] 未对外发飞书
