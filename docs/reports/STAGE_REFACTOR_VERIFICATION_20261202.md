# 阶段性重构验证记录 · 2026-12-02

## 授权与坐标

本次用户请求对本地 svc-workflow 按既有原语全面审查、记录四层关系并阶段性重构。审查、文档和两项既有 Contract 的源码修复在单独工作树完成。代码候选相对 `origin/main@ad24b568503c03266abdca9383be2a81b4661281`；最终受评代码为 `0c42789ea830302288bb4d920606633b0d8eaa9b`，结论绑定该树的源码和测试。报告后续增补不改变被测代码。

| PREFLIGHT 项目 | 本次取值 |
|---|---|
| Goal / Gap | 消除已有时间投影和确定性拒绝的两个反例；把全库的权威、证明、实现、运行证据放回各自坐标。 |
| Authority / Plan / Assurance | REUSE / EXEC_PLAN / DURABLE。先固定基线和适用合同，再取反例、修复与证明、独立复核、记录。ROUTE_STAGE=IMPLEMENTATION。 |
| 局部实施授权 | WEP V2 §2–3、VAI V3 CTR-VAI-012/014 均已在 Base，声明 implementation_authority=contracts；两种版本线上相关旧命令的禁止语义与既有时钟规则确定。 |
| 父权威缺档 | 主线有接受的治理锁。WEP V2 的主线 Spec blob 与带原接受记录的历史提交 2cfbbad 相同；VAI V3 文本与本任务使用的受限条款可在 Base 读取。V13/0.4.7 的外部接受回执和跨仓生效条件本次未验证。只对各代一致、局部合同直接决定的语义做 REUSE。 |
| 写入与退出 | 单一集成工作树，分项在精确父提交隔离完成后合入。本次完成条件是两项反例闭合、现有入口回归、证明边界与独立审查落盘。扩大到新的产品语义、线上配置、跨仓状态或发布时重新 PREFLIGHT。 |
| 结果 | 两项源码修复在候选上通过受影响范围复核。权威索引的整体可解析性仍 FAIL，见 EVD-STAGE-01。整库合规、生产部署和发布验收不在本记录的通过范围。 |

代码提交为 `748bee35ece21e336c04e0a32c4e7d3662f98a77`（共用时间投影）、`cd5bdf895767f5177c318409f531086a8afc750f`（Lean 模型）和 `0c42789ea830302288bb4d920606633b0d8eaa9b`（拒绝回放）。原工作目录没有应用这些提交。独立评审在上述最终实现 SHA 检查了 SQL 的三个调用者、详情/工作清单的 visit 别名与权限条件、两个精确解码分支、测试红绿和模型假设，并独立复跑 Lean 与 git diff --check。结论为这两项影响范围内 ACCEPT。

## 执行证据

本机 Darwin arm64，Rust 1.98.1、Lean 4.19.0、PostgreSQL 16.14。数据库测试使用任务新建的临时 PostgreSQL 集群及不同测试库，监听私有 Unix socket。每项结果是 2026-12-02 当日的 Observation；下列 EVD 关系指出它具体支持的 Claim。

| Evidence | 执行、结果、坐标 | 支持与边界 |
|---|---|---|
| EVD-STAGE-01 | 主线执行 `python3 .agents/tools/verify_governance.py --target . --require-accepted` 成功。用 17c47b5 的 check_authority_closure.py 对候选的原主线权威文件执行返回 1，报告缺 V13、V0.4.7 以及空 ID。对 17c47b5 自身返回 0，检查 41 个权威、73 条本地边。 | 治理包完整性已通过；主线及本轮候选仍存在权威引用缺口。另一候选只证明引用可解析。 |
| EVD-STAGE-02 | 用新增同一 PG 回归在原 SQL 上执行，`eligibility_uses_the_initial_instant_until_an_event_overrides_it` 实得 ActionableNow、期望 WaitingForTime(2027-01-15T09:00:00Z)。修复后，空事件、事件恰好到期、事件覆盖为更晚时间三组均通过。 | WEP §2 的缺失初值反例在实际 PG 片段与 Rust classifier 中成立。fixture 是读时钟与存储时钟的合成边界，未声称线上出现，也未将其当作一次真实 HTTP 请求。普通创建按事务 NOW() 写初值。 |
| EVD-STAGE-03 | 在 ad24b56 上用同一模型 3 PG fixture 调用两个公开 Rust application 入口，两条 fresh 均为 422、两条同键 replay 均为 500/storage_error。补映射后四次均得 422/legacy_command_not_supported_for_semantic_model，并校验每键唯一回执及业务事实。独立切片另跑 41_acceptance_context_binding_v1 的 acc4_model3_combined_still_rejected_as_legacy_command，1/1。 | CTR-VAI-012 的两种拒绝满足同键结果稳定和无额外业务事实；未知标签、损坏回执、其他命令家族另行验证。 |
| EVD-STAGE-04 | 在集成代码 0c42789 运行 tests/28_visit_activation_v1，18/18；tests/23_global_coordinator，10/10；tests/17_workflow_runtime 中域列表、工作清单、query_detail 选集，59/59；eligibility 单元测试，8/8。合计 95 个 Rust 用例，0 失败、0 忽略。 | 既有真实查询、鉴权、时序、分页、回执和两项新增断言回归。完整 Rust 发布矩阵未执行。 |
| EVD-STAGE-05 | 在 0c42789 编译 formal/eligibility/Eligibility.lean，7 个具名定理通过。逐项 #print axioms 的并集为 propext、Quot.sound。 | 形式化建立有序同激活输入上的规范与实现抽象等价；Rust 和 SQL 的对接由代码复核、PG 反例与回归支持。 |
| EVD-STAGE-06 | 在干净 ad24b56 单独复跑 formal/wake/verify.py，44 条显式定理，审计 828 个声明，PASS_CONDITIONAL_MODEL_PROOFS，12:33:40 UTC。执行回执 SHA-256 为 `ad2d92625c053cf40201a3876f07f4b6654e46aa65bbfb6f55f3b7ebec5db44a`。 | Wake 的条件模型成立。未把该结果推广到 revise 回放或数据库的所有故障。 |
| EVD-STAGE-07 | 在干净 17c47b5 单独复跑 formal/reliability/verify.py，37 个手写定理、9 个源码绑定命题、36 个负控按预期拒绝、148 个声明经审计，12:33:42 UTC。回执 SHA-256 为 `cc3a339d873135e07dd8a599ddd0b1956ef20c290ab0f83f21fbe5f9e1524995`。 | 该候选的重试算术、有限 keyset 进展以及选定源码绑定通过。此证明和实现均未合入本次基线；多次重启可反复重置游标。 |
| EVD-STAGE-08 | 独立复核 0c42789 相对 ad24b56 的产品 diff，git diff --check 返回 0，独立 Lean 编译通过。 | 源码修复和新模型的精确 Head 复核；文档与生产发布另计。 |
| EVD-STAGE-09 | 在隔离工作树安装锁定依赖，执行 npm run build:sdk 和 npm run test:sdk。Node 26.7.0；TypeScript 构建通过，Vitest 42 passed / 1 skipped。 | 未设置实进程 fixture 的 URL 和身份，明确跳过的是 real-process 用例。其余 SDK 用例不能代替服务互操作验收。 |
| EVD-STAGE-10 | 取 64f021a 的 responsibility_worker.rs 中生产 SELECT 原文，在 PG 16.14 的事务临时表生成按 UUID 排序的 257 条 open/expired 行与对应实例，前 256 条有 archived_at，第 257 条为活动实例；连续两次执行相同选页并按 worker 围栏检查。结果均为 256 条选中 / 0 条可处理，事务回滚。 | 证明固定前缀可使下一项长期饥饿，条件是前缀状态持续且无其他 writer 改变选集。仅运行选页与归档谓词，未调用完整 worker 或查询生产。 |

## 重现

在一次性测试库设置 TEST_DATABASE_URL。下面命令从对应 Git 工作树运行；SQLx 也支持这里使用的 PGHOST（专用 Unix socket）、PGPORT、PGUSER 和 `postgresql:///测试库名`。为避免相同 suite 的历史数据干扰，每次整组重跑可以新建库。SDK 的实进程 suite 及故障注入套件有各自的 fixture 要求。

```sh
cargo test --offline --locked --lib application::workflow_instance::eligibility::tests
cargo test --offline --locked --test 28_visit_activation_v1 -- --test-threads=1
cargo test --offline --locked --test 23_global_coordinator -- --test-threads=1
cargo test --offline --locked --test 17_workflow_runtime -- http_domain_list:: http_worklists:: query_detail --test-threads=1
lean +leanprover/lean4:v4.19.0 -DwarningAsError=true formal/eligibility/Eligibility.lean
```

对 ad24b56 和 17c47b5 分别运行下列命令。LEAN_419 指向 4.19.0 的 lean 可执行文件，两个输出目录均放在工作树外。

```sh
python3 formal/wake/verify.py --lean "$LEAN_419" --out "$WAKE_EVIDENCE"
python3 formal/reliability/verify.py --lean "$LEAN_419" --out "$RELIABILITY_EVIDENCE"
```

从 ad24b56 重现两个红例，可只取候选的 tests/28_visit_activation_v1.rs，在隔离库分别筛选 `eligibility_uses_the_initial_instant_until_an_event_overrides_it` 和 `legacy_protection_and_v1_command_guards`。其余实现仍取基线。首次使用了未匹配测试模块的 `query::` 筛选，执行数为零；已改用上面命令，59 个实际执行用例计入 EVD-STAGE-04。
