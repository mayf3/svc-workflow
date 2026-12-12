# M5-04B 实施与隔离核验

## 开工裁定

```text
REPOSITORY = mayf3/svc-workflow
REVIEW_TARGET_HEAD = BASE_HEAD = CURRENT_BASE_HEAD = 9d1ca4fa8ba81909c2b2e1cd01d0f4341adf3882
SPEC_GOVERNANCE_MODE = PREFLIGHT
AUTHORITY_ACTION = REUSE
PLAN_LEVEL = EXEC_PLAN
ASSURANCE_LEVEL = CONTROLLED
AUTHORITY_ACCEPTED_IN_BASE = YES
EXECUTION_MANDATE = VALID (M5-04B source, isolated evidence and PR only)
CONTROLLED_RUNBOOK_REQUIRED = YES
SPEC_GAP = NONE
LIVE_AUTHORITY = NONE
IMPLEMENTATION_READY = YES
```

依据已生效的仓内治理 1.1.0、[产品 V15](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V15.md)、[架构 v0.4.9](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_9.md) 与 [接替和交付规格](../specs/SVC_WORKFLOW_ANCHORED_SUCCESSION_AND_DELIVERY_V1.md) CTR-M504B-001..012，基线已有原生事务和受信通道，缺少原义务级防重、共同预算和远端效果账。用户授权在独立工作树实施、隔离验证及提审，作者不得合并。独立审查须绑定最终提交及其实施基线。主干变化、语义空缺或外部依赖越界须重新裁定。

1. 保留原命令、历史键、0036、0037、原生读写权限及审计。新增默认关闭的独立登记与全局停写闸，先在独立 PG 验证迁移和倒序竞争。
2. 以不可变原义务收敛各来源，接入实际创建和接替，分开提交预留与业务效果，验证崩溃、迟到和恢复。原生普通入口不得替代票据。
3. 按固定计划复核双单与双仓。用真实 ADG 与隔离 Git 对照，逐仓记录唯一承诺和真实效果。旧脚本须在接管前退出发送，不导入旧成功声明。保留兼容发现字段直至外部传感器完成切换。
4. 逐项记录 ACC-M504B-001..012 和指定差分。测试须隔离网络、数据库、授权与环境变量，使用合成身份和临时目录。任何非预期外联、写越界、无法核实效果、缺失证据或不符项都停止该路径。只清理由本次建立的测试资源，不清空业务数据。保持生产关闭，切换另需执行授权、独立清点和窗口。

## 受控实施与回退手册

本变更只交付默认关闭的服务能力。此处没有生产操作授权，任何环境均须先由该环境的独立控制者核实下列条件。实际 PR、检出与构建回执分别记录最终源码头、测试二进制摘要和测试结果。不能用包含自身摘要的文档声明已通过审查。

### 接入与前提

- 普通 HTTP 无此入口。受信监听以 `WORKFLOW_M5_MTLS_BIND`、专用证书、私钥和客户端 CA 启用。仅向 `POST /internal/v1/m5/repair` 发送 `M5RepairV1`。逐操作输入以 `src/http/m5/repair/wire.rs` 为准。分别登记证书、服务、Actor、域、来源、族、版本、队列及操作。写入同时要求独立执行范围和写开关。禁止复用生产身份跑测试。
- 在隔离库先验证 0037 至 0039 前身和 0040 至 0043 校验和。核对迁移 0040 的环境、权威和审计，0041 的根账与原生准入，0042 的切版和生命周期锁，0043 的计划、承诺及独立宿主许可。全部迁移完成前不开放新能力。只允许受权配置角色登记许可。运行角色不可拥有表、执行 DDL、伪造证明或调用切版函数。独立主库和唯一写者尚未证实时，保持停写。
- 独立审批人逐项清点原作业/工作流与别名、触发器、游标、完整请求摘要、当前 Visit、已发布图、允许的合约代、真实创建回执和不可增加的根预算。缺少历史的非空族不得在封印后加入。不同 Actor 分开承担申请、批准、对账和控制。禁止把发现脚本的成功布尔值或本地文件当作权威。
- 交付仅处理 `mayf3/mayf3-hybrid-workbench` 与 `mayf3/it-ops-control-plane` 的获批固定双仓计划。独立的 `WORKFLOW_M5_REPAIR_HOST_CONFIG` 为私有配置，结构见 `host/transport.rs`。读、写端有不同 socket、身份校验与密钥。各仓显式绑定仓库 ID、来源和基线、执行人与构建者、路径与数据种类。只支持经核准的交付 JSON 文件及完整限定的目标结构。缺宿主时拒绝。测试中的 Python 宿主不可部署。
- 宿主须在独立只读会话保有环境及域共享屏障，受限执行角色只获必要的 `m5r_host_enter` 执行权。在授权后重新核验最新提交、审批、检查、制品、目标文件和意图。T 的期限不得超出计划、原许可与来源中最早到期者。宿主必须能在真实效果提交点共同裁决期限、撤销、实时条件、幂等和意图归属。丢失许可或不能提供该原子性则不准执行。独立读取真实效果，不得将排队、ACK、脚本退出码或孤立的 merge SHA 当作合入。普通 GitHub 合并命令不能代替此能力。

### 启停、故障与恢复

1. 先取得证据清单和前身可恢复制品，隔离旧写者及独立收口器。在单主库中从暂停状态登记，控制角色按精确环境、旧 epoch、操作、清点摘要、身份和有效期使用一次性许可。停写后仍保留已发承诺和查回。逐根证明历史守恒、未决归属、禁用旧路径和恢复副本高水位一致。
2. 已接单的写者只按原 Principal 和外层键查询。查回重验原授权，独立对账者可用已知票据查事实，不能借此发送。保留封票、原生回执、外部效果和防重事实。审计与业务历史分开，到期清理仅适用于 365 天审计。审计写失败或授权在发布前失效时不得发布受保护内容。
3. 未封印时只有受同一闸控制的旧适配器可经重新批准恢复。任何未知效果、未闭合预留、重复主库、旧发送者存活或导入不一致都阻止封印。完成全域核验后，`cut` 只封印，不开写。另行核准 `resumeNew`。开闸前必须确认全部接入方已兼容且唯一，不能直接启用旧脚本。
4. 封印后异常先 `stop`，不回旧代、不逆向迁移、不删账。核实已承诺交付是否迟到，保留单边效果，只接受原意图独立证实的结果或永久无效果封禁。修复后复核未决、兼容制品、域授权、宿主能力与当前 epoch，再决定是否恢复现代写者。恢复演练使用独立会话和重启测试前端，只读角色模拟拒写，未证明生产备库提升或跨系统容灾。

## 复验入口与证据索引

测试使用审核过的隔离运行器。默认拒绝对外网络与非夹具目录，清空继承环境。每个独立场景使用一次性 PG16 Unix socket、临时测试库、合成证书和本地认证替身。先证明越界访问、非许可进程、无关 socket 和证书用途交叉均失败。每组完成后核实临时库停止并移除。不要直接在开发机默认环境执行测试二进制。

1. 对固定头导出只读树，核验 `python3 -IB .agents/tools/verify_governance.py --target . --require-accepted`、`cargo check --offline --locked --tests` 及 `cargo test --offline --locked --no-run --test m5_repair`。编译和运行使用不同隔离目录。迁移、源文件或测试变更后整组重新构建，不能拼接不同头的通过结果。
2. 固定 `primitives@5a389dc9aa233e8014522565d68321c200d87240` 的 `M5DistributedOracle.emit`，`M5_VECTORS` SHA-256 为 `686c2f2b29127d5208e02bb0c28ff9d878d894ee1348cbed73c06282019311da`。固定 `agent-development-governance@ad0f3ab658755496fb425c1f0878ad15a693e5a5` 的 Git 对象目录与只读导出。核对 `tools/validate_anchored_delivery.py` SHA-256 为 `f43b9d0bd3be67f256a18c186df40c8b5de584c45d23d65b3466ee07dbf85688`。依赖变量为 `M5_ADG_REPO`、`M5_ADG_GIT_DIR`、`M5_TEST_GIT`、`M5_HOST_TEST_DIR`。禁止换用同名脚本。
3. 运行器逐一传入 `--exact <完整测试名> --nocapture --test-threads=1`。宿主组可在独立库串行使用 `m5_host` 过滤器。逐组检查实际运行数，全部用例只计一次。逐字段按场景名和字段名连接观测与 Lean，拒绝重复、缺项、额外值或仅比较字段数。以 `tests/m5_host/verifier.rs` 的脱敏 argv 和真实冻结 CLI 退出码、六门报告为准。

| ACC-M504B | 实施与隔离检查 | 关键反例及观察量 |
|---|---|---|
| 001–002 | `authority.rs`、`ledger/order.rs`、`tests/m5_repair_cases/{ledger,guard,versions}.rs` | 换通道、同值恢复、错作业、同作业错触发器、正文漂移、许可失效、审计失败、图和合约代 |
| 003–004 | `ledger/mod.rs`、`tests/m5_repair_cases/{ledger,oracle}.rs` | 历史 7→8、别名、跨根、跨种类、兼容复用、零预算、真实票据与原始实例数 |
| 005–006 | `native_repair`、`ledger/commit.rs`、`races.rs`、`guard.rs`、`tests/m5_delivery/boundary.rs` | 取消、激活、结算中断，原生双回执，撤权后换证查回，已拒绝的同键异体，无半边效果 |
| 007 | `0042_m5r_cutover.sql`、`races.rs`、`review_order.rs` | 停写竞争、旧唤醒与换主、逆序原生键、暂停期迟到、封印后禁止导入已有族 |
| 008–010 | `delivery/plan.rs`、`host/{tools,checks}.rs`、`tests/m5_host`、`tests/m5_delivery` | 双工作流、独立审批、来源与制品，CLI 缺参、未推送、伪链、关闭 PR、弱策略及工具不可用 |
| 011–012 | `0043_m5r_delivery.sql`、`delivery/{mod,settle}.rs`、`tests/m5_delivery/{timing,boundary,mod}.rs` | 预留后撤权、实际执行前过期、同值恢复、Git 真实分支变更、重启查回、双仓效果次数及独立确认 |

仅对 15 组账本 22 字段、1 组迟到 3 字段、12 组策略 12 字段、11 组收口 55 字段作模型差分判定。抽象历史和实际历史的对应遵守规格第 10 节。实际执行器、组织权限、传感器跨工作区制品读取、单主库恢复、现网部署及业务结果仍须独立证明。
