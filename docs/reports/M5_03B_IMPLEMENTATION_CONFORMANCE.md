# M5-03B 源码与隔离验证记录

2026-12-12。记录类型为实现证据。没有生产操作授权。

## 基线与审查范围

- 本仓 `d8366c7e966899f47066e716e16cc30d17bc198d` 已包含 [Product V14](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V14.md)、[Architecture 0.4.8](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_8.md) 和 [委派与升级权威 V1](../specs/SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1.md)。执行范围为 CTR-M5B-001 至 009。PREFLIGHT 复用上述已接受契约，按 EXEC_PLAN、CONTROLLED 实施。仅在独立审查和持续集成通过后可合入源码。
- 保留 ADH V1、Owner Obligation V3、Execution Control V3、原查询边界和全局列表职责。决策入口复用原身份、可见性分类和详情投影。原生读者、审计员、任务协作者与独立核验者四者的权限分别裁决。Core 的会话证明和最终交付由另一仓负责。
- 本次顺序为核定实现基线、扩展 0037 至 0039、接通独立通道与两条出生路径、在原事务见证、隔离复现及独立审查。PR 记录绑定完整候选提交与测试树。新能力停用时保留证据、撤销路径、历史读取和受管写点保护。

## Wire V1 与权限边界

可执行输入 schema 在 [wire.rs](../../src/http/m5/wire.rs)，输出和哈希预像由 [decision.rs](../../src/http/m5/decision.rs)、[disclosure.rs](../../src/http/m5/disclosure.rs) 和 [evidence.rs](../../src/http/m5/evidence.rs) 构造。契约第 9 节列出每个闭集。协议版本不改变既有普通 HTTP 的响应体或 SDK。

| 入口 | 必需的独立权限 | 返回及重试边界 |
|---|---|---|
| GET 既有实例详情，协商 `snapshot-v1` | 实际 assignee 的原生完整读、独立 snapshot、consume 和当前披露关系 | 原 JSON，服务端请求 ID。满足要求才带不超过 4096 字节的 base64url JCS 快照。有限摘要来自预先核准的文本。关系、接收者和目的不可由模型补入。 |
| GET 同一路径，协商 `probe-v1` | 原读者及另一个核验主体的同域预登记探针 | 一次原读。不存在及不可见保持相同 404 与相同形状的两个服务 ID。无签发。 |
| POST `/internal/v1/m5/decisions` | 实际 actor 的逐动作许可。consume 另核原签发、双方许可、指定 Session、原绑定与当前权威状态 | 预检给出一次 allowed 或 denied。消费还需相同的 request_id、epoch、状态版本及两个肯定断言。投影不带动作权限，原生命令仍独立授权。 |
| POST `/internal/v1/m5/denial-verifications/{existence,denial}` | 独立核验者令牌、通道、原探针和原始拒绝坐标 | 两个不同的新关联分别核验两份原始依据。只返回三个关联字段和 MATCH 或 UNKNOWN。任一不确定，消费者须保留 unknown。 |

所有新调用都要求现有直接令牌、独立 mTLS 和服务端精确许可，只有专用监听器可注入 Peer。`WORKFLOW_M5_MTLS_BIND` 缺省关闭，配置时只接受固定回环地址和非零端口，另需独立的 `WORKFLOW_M5_MTLS_CERT`、`WORKFLOW_M5_MTLS_KEY`、`WORKFLOW_M5_MTLS_CLIENT_CA`。禁止使用转发身份头、共享调用者凭据和授权缓存。每个连接只交付一次。外部身份、信任材料或配置失效时，须先隔离旧发布方并在同一权威推进受影响域代次。没有独立凭据配置或不能证明失效写者全覆盖时，不得启用。

## 迁移、写者覆盖与回退约束

| 迁移 | SHA-256 | 约束和覆盖 |
|---|---|---|
| 0037 | `276e1f30e87b1e46d89d3fb72bed0f96f72927426f84ad27bd284d7397cc8e1c` | 域、角色、定义版本与图、实例、指派、Visit、激活及关闭、调度资格、上下文、提交、事件、协助单与父子关系按域失效。身份、全局绑定、身份继承、历史拒绝审计损失和无法确定范围的变动走全局屏障。 |
| 0038 | `4d11cf8c435c51f9e0ec89f50a52eeceaf046bd4d4d74a472fd0aec114ed8f05` | 逐操作许可、披露、探针分权。变更推进代次。两份证明只能与原读在同一事务形成。审计逻辑有效期为 8760 小时，过期物理清理由定时任务执行，运行中每分钟尝试一次。停机或失败可延后物理删除。 |
| 0039 | `08ff6c9a975576b788402026905dfa82bd690ce99bfd9327e3e08445f217575d` | 域开关、指定和证据源参与域屏障。普通与系统两条创建路径固定同一出生事实。已知 legacy 沿用 T7，缺出生依据的旧案不新增升级。普通与受管命令在同一原案状态写点判定。 |

1. 仅在隔离集群验证扩展。已部署的应用栈不得在本次 PR 执行迁移。正式运行前另行核定唯一写者、原案与原键责任、备份高水位、回退读取、主库一致性、时钟、审计清理、连接池容量和所有撤销来源。必须逐域有证，禁止把探针或迁移版本号用作运营授权。
2. 先停新增和隔离旧写者，再验证 0037 至 0039 顺序、约束、触发器生效及全部副本实际版本。旧程序可能绕过升级见证，只能验证其只读兼容，不能混合承写。恢复备份前须把各域高水位和删除墓碑与独立记录核对，绝不从回滚后的本地值自行推定。未知、时钟不可信、失效来源不完整、版本耗尽或外部隔离未证时禁止提供新增能力。保留原只读、查回和合法旧案处置。
3. 主库的共享事务锁跨过审计提交及最终重新取时、核代次和响应交付。连接断开或拿不到共享锁即拒绝。写者使用同一锁空间，数据库回滚不使新状态生效。受管升级的 TTL 只在最终条件写取样，提交确认后才有业务效果。确定拒绝回滚业务，未决责任保留原键，禁止换键或重投。停新后保留围栏、撤销、查回、通知期限和原账。不得撤表、重置代次或把写点交回不支持见证的旧版本。

## 隔离复核

Rust 1.98.1，PostgreSQL 16.16，`Cargo.lock` SHA-256 为 `c5b6befdad8d8702070e3ace062c29f572dbea6f73f246ff0f3cc9c194c99531`。按[专用夹具要求](../../tests/m5_delegation_transport/README.md)隔离。实际先在清空环境的离线构建目录执行 `cargo check --offline --locked --tests` 及 `cargo test --no-run --offline --locked` 指定下列目标，均退出 0。再对每个受审程序使用独占的 Unix socket、临时证书、临时非超级用户、受限回环端口和串行目标。默认拒绝其他文件、进程和网络。没有用默认 PG 回退。合计 25 项通过，10 组执行退出码均为 0。

| 验收点 | 入口与取证 | 结果 |
|---|---|---|
| 001 至 005 | `m5_delegation`、`m5_publication`、`--lib m5` | 3 项。真实双向 TLS、合成令牌与独立通道，普通详情 JSON 逐字节对照，1630c051 受限披露、97cab340 互证、错绑、撤销、过期、换人、审计失败、保留期、删后重建、耗尽回滚。 |
| 006 至 009 | `m5_assistance`、`49_assistance_decision_handoff_v1` | 3 项。两路出生与首配竞态、开关翻转、历史案、并发撤销与写点等号、原键、真实 REVIEW 成功和拒绝、未决、末写故障回滚，保留 24h 期限。 |
| 原生边界 | `17_workflow_runtime` 两个过滤器 `query_detail_visibility::` 和 `query_guards::`，`25_workflow_assistance` 的 `permissions::`，`31_global_workflow_auditor` | 5 + 4 + 4 + 2 项。仅损坏夹具所在的私有集群角色可设置 session_replication_role，正常执行角色没有此额外授权。 |
| 旧 T7 | `43_t7_escalation_oracle_guard --skip test_real_oracle_` | 4 项，受控进程替身。排除三项依赖外部 Lean 二进制的测试，未宣称原生 T7 集成通过。 |

[primitives 固定导出](https://github.com/mayf3/primitives/tree/5a389dc9aa233e8014522565d68321c200d87240/domains/agent-workflow/lean)的完整 TSV SHA-256 为 `686c2f2b29127d5208e02bb0c28ff9d878d894ee1348cbed73c06282019311da`。两个子集与原字节相等。`core.*` 共 16 个 accepted 坐标，工作区资格是独立夹具输入，与真实 Svc 判词取交集。`gate.*` 共 14 组，逐组 11 个场景输入和 7 个实现输出，包括重放差量。16 + 98 个输出一致，另 154 项为输入核对。`IMPLEMENTATION_CONFORMANT` 限于这些坐标和实际断言。

未演练跨主库切换、全副本停写、真实外部撤销、生产密钥发放、独立证据源接入或 Core 实际 Session 交付。不得据此标记 ASSUMPTIONS_VERIFIED 或 PRODUCT_ACCEPTED。
