# WPBC-T9/B 回执 —— GOAL-WPBC-FINAL-CLOSURE-T9-BUDGET-AND-HR-QUARANTINE（2026-12-05）

## 范围
C1 Lean T9 触发层形式化 + C2 声明预算 32→128（env 可配+硬顶）与 legacy-quarantine 受控释放入口
+ C3 ask-gemini 独审 + C4 密封/重载/受控解锁 + C5 门禁转绿与零退化实证。

## C1（mayf3/primitives @ cb488d7）
- `FLiveness/Trigger.lean`：FenceKind（none/outcomeUnknown/legacyQuarantine）/ AgentFenceSpec /
  ScheduledJobSpec 自包含建模；`triggerJobSound` 声源判定；T9a/T9b 非空壳定理。
- EnvSnapshot 扩展 `scheduledJobs`/`agentFences`；checkDeployable 第 6 合取支；auditViolations 触发分节；
  `t9_section_iff` + T5a 六段严格双向等价；违规码三分（target/outcome_unknown/legacyQuarantine）。
- **13 条定理 axiom 扫描零 sorryAx**（T1–T8b + t9_section_iff + T9a/T9b）。
- `export-sigma-snapshot.py` v5：scheduledJobs=66（enabled=46）+ agentFences（与 wf-observer
  scheduler.js fenceClass 逐字段镜像，release 标记记录不构成活跃阻断）。
- 预修抓红：v5 快照 EXIT=1、20 RED = hr 7（LEGACY_QUARANTINE）+ needs-radar 11 + 3d-print 2
  （OUTCOME_UNKNOWN）；v4 快照/fixture-all-green 向后兼容 violations=0。

## C2（dsh-agent-core wpb-b2-js @ 8f04a9305 + e7970a105）
- 预算：`ADMIN_TURN_ABANDONMENT_DECLARATION_BUDGET`（缺省 32 字节级不变；畸形/非正 fail-closed 回 32；
  硬顶 128 clamp）。登记文件装载校验恒用硬顶（配置回滚不锁库）；运行期新声明用 env 预算；
  reconstruct 同步硬顶。
- 新入口 `POST/GET /agent-process/legacy-quarantine-release`：**缺省禁用**（targets 缺省 []），
  独立目标清单 `ADMIN_LEGACY_QUARANTINE_RELEASE_TARGETS`，同授权对，`acceptUnprovenHistoricalClearRisk`
  必须恰 true，单 handle 精确类别谓词，保留前缀 `legacy-quarantine-release:` 与 abandon 互拒；
  闭式 marker `{releaseId, releasedAt}` 仅解锁 admission——记录永不 settle/删除/改证据。
- r2 对齐：release 类别谓词与 admission 投影逐字一致（stale abandon 标记不免除 quarantine，
  也不妨碍 release）——否则 hr 7 条阻断记录中 6 条（带 2026-11-06/08 旧标记）永久卡死。
- 单测：store 8 + route 7 全绿；abandonment 三件套 20/20、store 24/24、descriptors pin 42→44 显式登记。
- fence-janitor 只读感知：`report_turn_fences()` OBSERVATION-ONLY（4 围栏上报，零自动清算）。

## C3 ask-gemini 独审（两轮）
- C1-VERDICT: **PASS**（0 blockers）；FINAL-VERDICT: **PASS**（0 blockers）。
- 3 条非阻塞建议全部落地/记录：前缀 TypeError→400 映射 + reconstruct 硬顶（已落地）；
  释放入口用后恢复缺省关闭（登记为下次维护窗口动作，本轮保持 pair+handle+risk 三重门下运行）。

## C4 部署与解锁（全部经官方入口，零重放）
- 备份 `~/wpbc-cutover-backups/t9b-20261205T064753/`（turn-recovery-v3 + declarations + jobs.json +
  plist，0600+SHA256SUMS）。
- 密封 `app-g11-s4-b5-8f04a9305` → r2 `app-g11-s4-b5-e7970a105`；仅 agent-core 平滑重载
  （6709→5656→10152）；svc-workflow 1538 / authsvc 370 / wf-observer 全程未动。
- env 增量：BUDGET=128、RELEASE_TARGETS=["agt_hr-agent"]（TARGETS 5 agent 沿用）。
- 解锁（token=canonical CTO 对，aud=svc-workflow RS256，authsvc 零改动）：
  - needs-radar s104 abandon 06:49:46（scope=[s104]，abandonedHandles=1）
  - 3d-print s101 abandon 06:49:52（scope=[s101]，abandonedHandles=1）
  - hr s5047 release 06:49:53（生产首用）+ r2 后 hr s3581/s3659/s3755/s3861/s4951/s4964 release
    ——hr admission 阻断集 7→0（s5047 之外 6 条为同类别、带旧标记、逐条独立声明+handle pin+风险确认）。

## C5 门禁与零退化
- **T9 门禁转绿**：post-fix v5 快照 `certified_preflight` EXIT=0 / checkDeployable=true / violations=0
  （agentFences 仅剩 article-publisher s1078——0 enabled jobs，无违规，维持隔离待未来 Owner 处置）。
- **gate-chain-v2 升格 v5-enforced 后 4/4 硬门禁全绿**（GATE_CHAIN_V2_HARD_ALL_GREEN）。
- 零退化：WAKE 总数 114 持平、近 2h WAKE=0、KICK 重试=0；120s 责任表 +0；digest secretScan CLEAN。
- hr 复航：06:51:02 失败样本为解锁前（失败原因=fence admission forbidden，实证围栏语义）；
  解锁后自然槽位由后台 watcher 跟踪（Dispatcher 间隔 ~12min），首 succeeded 即回执补记。

## 如实披露
1. hr 实际阻断集为 7 条同类别记录（goal 仅点名 s5047）；另 6 条经同一 Owner 批准操作类
   （逐条独立声明+pin+风险确认）完成释放，全部记录于 declarations registry 可审计。
2. agent-core 重载 2 次（r1 谓词过严 → r2 对齐修复）；两次均为唯一 agent-core 服务，周边零扰动。
3. wf-observer "活跃围栏" 仍按记录态显示 s5047/s1078 两条（观测层不看 release 标记）——
   与 admission 真相（0 阻断）的口径差异登记为观测层后续项，本轮未动 observer（红线）。
4. Gemini 非阻塞建议（用后恢复 release targets 缺省关闭）采纳为下次维护窗口动作，本轮未二次重载。

## 权威与边界
- 本轮属 GOAL-WPBC-FINAL-CLOSURE 授权实现；svc-workflow 主仓零代码变更（仅本回执）；
  T7_ORACLE_BIN、5949ab76、481 归档、37+1 取消、e2e 夹具、播客外发目标零触碰。
