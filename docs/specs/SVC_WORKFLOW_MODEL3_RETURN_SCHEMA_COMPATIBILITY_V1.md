---
spec_id: SVC_WORKFLOW_MODEL3_RETURN_SCHEMA_COMPATIBILITY_V1
status: accepted
accepted_by: mayf3
accepted_date: 2026-12-28
accepted_at: "2026-12-28T05:58:03Z"
accepted_reviewed_head: 8c2c7acc083c43ff4608e27954daff49ad756f72
accepted_proposal_spec_sha256: 7a50b43db105466034cf76005969ce4feb1ea5599a625c88b522f0dbc12535a9
independent_review_result: ACCEPT
independent_review_blockers: NONE
acceptance_delta_class: lifecycle_provenance_only
semantic_delta_from_reviewed_head: none
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
scope: [mayf3/svc-workflow, model3-publish-return-admission]
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V18
  - SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3
  - SVC_WORKFLOW_DEFINITION_GRAPH_DIAGNOSTICS_V1
  - SVC_WORKFLOW_INVALID_RETURN_REFERENCES_HTTP_422_V1
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_12
storage_authority: POSTGRES_STORAGE_CONTRACT_V0_4
external_authorities: []
supersedes: []
superseded_by: null
owners: [mayf3]
candidate_base: a091632fa3572d62f5ef64e25508870db3e59b5a
---

# SVC_WORKFLOW_MODEL3_RETURN_SCHEMA_COMPATIBILITY_V1

## 1. Goal

在 Model 3 定义发布前，逐条核对带提交 Schema 的 RETURN 边。对任意合法 visit 身份，应能构造同时满足存储约束和引擎基本字段要求的提交，包含该边自己的业务必填项。本规则只证明结构层面的可表达性。

## 2. Scope and non-goals

范围包括授权发布入口、治理适配器、提交事务和共用判定的离线预检。依据语义模型、边效果与实际存储 Schema 判断，禁止按域、模板名、业务字段名清单、实例号或节点数选择受检对象。

保留草稿写入、原图规则、Model 1/2、已有发布、历史绑定、回执、运行期校验、权限和额度。无 Schema 的边保留原语义。本文不引入 Model 4、执行器、通道、授信、迁移、发布操作许可或对其他仓库的管辖权。

## 3. Authority and dependencies

基线为 `mayf3/svc-workflow@a091632fa3572d62f5ef64e25508870db3e59b5a`。在 Product V18 DEC-V6-007/008、Architecture V0.4.12 §§5.3、5.5 及 CTR-ARCH-005/008/016 下保留 TASK、TERMINAL、visit 和不可变版本。多段版本号的架构、存储 ID 分别列于 architecture_authority、storage_authority。

- 保留已接受的 `docs/contracts/POSTGRES_STORAGE_CONTRACT_V0_4.md` 对 workflow_submissions.payload 的 1 MiB JSONB 上限。原有服务层和存储层上限分别生效。

- CTR-VAI-011/012 保持原图验证与历史模型隔离。新增判据只补充 Model 3 的发布期提交 Schema 适用性检查，不替换规范图校验器或修改草稿图谓词。
- CTR-GD-001..005 继续管辖规范图错误的静态投影、受众、回执和重放。只在规范发布校验中产生已有的类型化提交 Schema 规则错误。保留现有诊断目录及 HTTP 范围。
- RETURN HTTP 422 V1 的 CTR-2 保留实际引用校验，CTR-SWEC-005 保留权威次数和到限交接。控制面扩展按本仓现行运行语义保留，本文不重新定义其来源或授予外仓实施权。

## 4. Current State

STATE-RSC-001。2026-12-28 UTC 在上述基线进行本地源代码和隔离样例核对。带提交 Schema 的边可能没有共同合法输入。存储、展示和实际执行的判定范围不同。依据为 OBS-RSC-001..005、CLM-RSC-001/002。未据此推断现网失败次数或任一实例的阻塞原因。

## 5. Observations

以下观察共用 §3 的精确源版本和 §4 的本地环境与日期。路径相对于仓库。测试文件的断言只标识现存的兼容预期。

### OBS-RSC-001 — 同一提交通过多道检查

读取 `src/store/postgres/workflow_instance_repository/` 下 `transition_transaction.rs:393–435`、`transition_validation.rs:508–710` 与 `query_detail.rs:26–78`。有 Schema 且未提交时要求提交。有提交时依次检查序列化体量、控制面策略、存储 Schema 及 RETURN 引用。查询投影可补字段，不能改变存储。

### OBS-RSC-002 — 可独立复现的封闭对象

在隔离纯函数中，只给 reason，存储通过而字段检查失败。给齐三个字段，详情投影通过而原存储拒绝。七条同形样本采用下列最小输入。

```json
{"type":"object","properties":{"reason":{"type":"string","minLength":1,"maxLength":320}},"required":["reason"],"additionalProperties":false}
```

### OBS-RSC-003 — 运行语义的边界

同 OBS-RSC-001，collect_return_contract_errors 对 reasonCode、reason 只检查键是否存在。无 Schema 且无提交时不进入该分支。另见 `src/domain/definition/control_plane.rs:85–171` 的 reference-only 模式、内联字段禁令和有效字节上限，以及 `transition_transaction.rs:743–759` 的目标节点硬门。

`transition_validation.rs:508–526` 核对 serde_json 序列化字节，`migrations/0006_triggers_constraints.sql:243–244` 核对 pg_column_size(payload)。两者计算对象不同。

### OBS-RSC-004 — 旧回执依赖静态原文

读取 `src/application/definition_governance/` 下 `diagnostics/catalog.rs:23`、`diagnostics.rs:59–74`、`receipt.rs:102–116`。历史规则消息与现行目录按字面比较。治理发布的请求哈希取自命令、版本及预期修订，见 `owner_publish.rs:16–33`。

### OBS-RSC-005 — 业务字段与发布写入路径

`tests/50_smv3_schema_persistence_and_control_plane_guard.rs:117–128,231–256` 的发布断言保留两个额外必填业务字段，包括字符串数组。`tests/33_return_contract_projection.rs:111–118` 另有开放对象的历史投影样本，使用 SQL 种子。读取 `src/store/postgres/definition_repository/lifecycle_transactions.rs:88–110,194–379` 可见简单写入方法和事务发布方法。静态发现写入方法不代表已观察到生产调用。

## 6. Claims and assumptions

CLM-RSC-001 为 SUPPORTED。OBS-RSC-002 的封闭对象无法表达要求的提交。EVD-RSC-001 支持，未见反证。结论限于该结构。

CLM-RSC-002 为 SUPPORTED。只核字段数、固定 UUID 样例或三键示例不能证明每次均能表达退回并保留业务字段。覆盖动态条件的结论仍未知。见 EVD-RSC-002，未见反证。

## 7. Evidence relations

- EVD-RSC-001。OBS-RSC-001/002 支持 CLM-RSC-001。若 K 为提交键集，则三键集 ⊆ K ⊆ {reason} 矛盾。
- EVD-RSC-002。OBS-RSC-003..005 和 §10 的对照支持 CLM-RSC-002。固定某 UUID 时另一个 UUID 不再成立。只保留三个键会拒绝五键样本的业务内容。即使基本字段通过，也可能缺少独立的目标节点运行凭据。旧诊断文案变化可使旧回执解码失败。

## 8. Decisions

DEC-RSC-001。决定权归 mayf3。授权发布时使用统一、保守的结构判定。V1 对无法证明的受检边暂停新发布。将完整业务键保留在原约束下，避免一次成功样例、自动改写模板或固定模板清单掩盖冲突。旧图、历史诊断和在途效果按原事实处理。

## 9. Contracts

### CTR-SD-005 — 可用退回的判定

Svc 对拟发布定义中的每条 Model 3 RETURN 且存在 submission_schema 的边 MUST 按 CTR-RSC-001 判定。其余边、无 Schema 和 Model 1/2 在本规则内为 OUT_OF_SCOPE，不能计入通过数。仅当每条适用边均为 COMPATIBLE 才通过本项。INCOMPATIBLE 与 UNPROVEN 均阻止该候选的新发布。原有其他校验照常生效。

令 U 为小写、带连字符、36 字节的规范 UUID 身份集合，E 为 `rootCauseNodeVisitId`、`reasonCode`、`reason` 三个键，R 为原存储 Schema 的 required 集。COMPATIBLE MUST 保证对每个 v ∈ U 都存在一个对象 P，满足以下全部条件。

1. P 的键集合为 E ∪ R。引用为 v，两项文本为非空字符串。最小见证不使用可选的 `relatedSubmissionIds`。
2. P 满足原存储 Schema、既有整包体量上限、适用的控制面约束和 RETURN 纯字段检查。不能删除、放宽、重命名或改写原有业务字段来构造见证。证明仅依赖实际受检定义，不推断旧版业务意图。
3. 仅证明存在可用提交。没有要求 Schema 必须显式写 `minLength: 1` 或排除所有空串。不得从通过本项推断已经核实数据库归属、目标硬门、职责分离、授权、预算或实际业务结果。

### CTR-RSC-001 — 有限可判定范围及先后顺序

MUST 按下列顺序处理。已有验证器先处理不合法 Schema 和禁止的外部引用。本项不进行网络解析，不调整已有拒绝优先级。以下仅针对原校验可以接受的 Schema。任何内部错误或依赖失败保持其原错误路径，不得冒充结构判定。

1. **控制面边界。** 根对象只要含 `x-control-plane`，V1 一律为 UNPROVEN 并阻断新发布，包括 reference-only、未知模式和畸形值。不得剥离扩展、借默认上限放行或改变历史运行期解析。仅在属性名中出现同名业务字段不触发此规则。
2. **识别结构。** 根对象只接受 type、properties、required、布尔 additionalProperties、maxProperties 及 title、description。properties、required、additionalProperties、maxProperties 缺省依次为空映射、空集合、true、无上限。根含其他语法包括 patternProperties、组合、局部引用、常量和方言覆盖时一律 UNPROVEN。其余根若 type 明确排除 object 则 INCOMPATIBLE。V1 仅对显式 type=object 继续，其他情形为 UNPROVEN。
3. **可证冲突。** 若 maxProperties 小于 |E ∪ R|，或 additionalProperties=false 且 properties 未覆盖 E ∪ R，判 INCOMPATIBLE。对根下三个引擎成员的直接字段声明，若 type 明确排除字符串，或原因文本 maxLength 小于 max(1,minLength)，判 INCOMPATIBLE。明确排除字符串包括 `"integer"`、`"boolean"`、`"number"`、`"object"`、`"array"`、`"null"` 及不含 `"string"` 的合法 type 数组。与根的 object 类型判定同理。直接字段判据只用于无引用、无组合且未覆盖方言的字段对象。缺省 minLength 为 0。其余语法限于下一项的支持集，未支持时 UNPROVEN。
4. **字段与业务必填项。** 支持的字段均可含 title、description。允许但未声明的 E 成员按无额外限制处理。已声明的根引用只支持 type=string，format 缺省或 uuid。原因文本只支持 type=string 及 minLength、maxLength。业务字段支持同样的字符串，或 type=array 且 items 为上述字符串约束的数组，允许 minItems、maxItems。业务字段可必填、可选，非 E 的未声明必填键在开放对象内为 UNPROVEN。相关提交数组可不声明，声明时须为可选的 type=array 且 items 为 type=string、format=uuid。要求该数组必填时，除已证冲突外为 UNPROVEN。字段 type 数组含 string、固定值、模式、额外谓词、未支持类型均不能仅凭命中样例放行。
5. **构造有界见证。** 必须保持所有 required 名称与类型。只放入 E ∪ R，同名只计一次。字符串用 ASCII 字符 x 重复到最小合格长度。文本的最小长度为 max(1,minLength)，业务字符串为 minLength，缺省 minLength 和 minItems 均为 0。必填数组放 minItems 个合格元素。仅对必需出现的值判断上下界矛盾，最小项数为 0 时空数组无需构造元素。必需值的最大界低于最小界为 INCOMPATIBLE。长度和个数按非负整数比较，不截断或回绕。任何必需字符串的最小长度超过 320、超出安全数值或不能在 1 MiB 的现有提交预算内构造见证，均为 UNPROVEN，已证明的冲突优先。分配前必须检查长度、重复次数和总开销，实际计入键名、转义与 JSON 结构字节。整包上限须分别满足紧凑 JSON 字节数 ≤ 1,048,576 与 PostgreSQL JSONB 的 pg_column_size ≤ 1,048,576。对支持子集采用同一可核验的保守上界覆盖所有规范 UUID 替换。不得用紧凑序列化长度或一次压缩观测替代 JSONB 上界。无法同时证明两层合格则为 UNPROVEN，不产生试写。不为运行期新增 320 字符上限。见证通过不表示所有合法业务取值均在体量范围内。
6. **最终核实。** 见证须通过实际存储 Schema、原有提交体量、控制面和 RETURN 基本字段的同义纯检查。否则不得判 COMPATIBLE。没有可证冲突时判 UNPROVEN。仅当根引用在上述子集内独立于其他字段，任意规范 UUID 替换均保持长度、格式与其他约束，才可由一次构造推出全称结论。不得把抽样当作替换不变性证明。

### CTR-RSC-002 — 同一候选、权限和拒绝回执

离线预检和发布 MUST 共用一个纯判定。预检对有权持有候选的人给出每条边的分类、稳定原因及修正方向。离线明细不进入 HTTP、历史回执或开放日志。预检结果不授予发布权，不能代替事务内重查。

有权发布时保留既有的身份、域、图、版本、并发与回执语义。最终判定 MUST 绑定锁内重读的语义模型、边和实际存储约束，在摘要与 expected_revision 核对后、任何策略批复写入与发布效果前进行。先前读取或预检失败不得抢占本应先返回的鉴权和修订冲突。所有能使本范围版本生效的服务写入路径都必须经过该约束。包括直接服务、治理入口和旧仓储简单写入方法。不能等价复核的旧直接写入方法 MUST 拒绝本范围发布。不得以未发现调用者证明不存在旁路。

准入拒绝只在规范发布校验中产生类型化 GraphValidationFailed 和已有 INVALID_SUBMISSION_SCHEMA，HTTP 为 422 graph_validation_failed。严格保留 CTR-GD-001..005 的封闭静态投影。V1 有意保留 `diagnostics/catalog.rs` 中现有提示 `Fix the transition submission schema using supported local references.` 及其回放解码，接受它不能区分 RETURN 的限制。禁止按消息匹配转换 Schema 解析、存储或依赖异常。不得向公开面添加规则码、边或节点 ID、原始 Schema、任意内容或底层异常。已有合同要求的关联文档与检查保持一致。

确定拒绝不改变图、修订、摘要、状态、策略批准或实例事件。原有命令回执与法定审计按既有权威处理。相同主体、操作、键及请求哈希重放原有安全回执，不重新校验或重做效果。同键不同请求哈希维持冲突。改草稿不必然改变命令哈希，修订后的有意新发布使用新键和最新预期修订。未确认结果先按原键核对，不能换键重发。

### CTR-RSC-003 — 运行期与兼容边界

运行期 MUST 保持原存储 Schema、提交体量、控制面、真实引用归属、目标节点硬门、当前授权、职责分离和 CTR-SWEC-005 的权威次数。查询投影不能替代存储校验。无 Schema 且无提交保留原无提交分支。有 Schema 缺提交仍走原拒绝。已有版本和回执不重新判废。不得自动补投、重开、迁移旧任务或重做未知效果。

当一项修改被宣称为兼容修复时，修复验收 MUST 对照原业务字段的声明、必填性、约束与合法有效样本，保留其业务投影。不得把删除 Schema、允许任意附加字段、缩减为三键、放宽或重命名业务义务当作兼容修复。改变业务含义须单独审议。此项是变更验收要求，不引入跨版本数据库查询、模板特判或运行时补字段。

## 10. Acceptance

以下均为实施验收要求，须绑定代码版本、输入、环境、命令、结果和原始读回。源码审阅、纯函数样例或形式模型不能抵扣真实事务验收。

### ACC-SD-002 — 退回与业务投影

- Contracts — CTR-SD-005、CTR-RSC-001、CTR-RSC-003。
- Method — 用 OBS-RSC-002 构造七个独立目标，分别为 plan-redo、handoff-redo、candidate-redo、close-redo、guide-redo、proposal-redo、report-redo。各修成只声明三键，以及三键加可选 UUID 数组两种形状。三键均 required。另测试开放对象、闭合五键、改变字段名及有业务必填字符串和字符串数组的形状。
- Environment — 隔离 Model 3 图、真实服务、一次性 PostgreSQL 和独立读回。
- Required evidence — 逐边保存原约束、修订差异、原始存储和投影、发布结果、真实引用和业务字段回读。保留 OBS-RSC-005 的发布及持久性断言。开放历史样本另造 Model 3 发布对照。核变更集合，不只对数量。
- Expected result — 原七份在新发布时受阻，十四份修订通过本项。已有合格五键与开放两业务键均通过。原业务必填项缺失仍拒绝。可选数组不存在可提交，未声明且封闭时多传仍由原 Schema 拒绝。
- Failure condition — 模板特判、误删业务字段、漏掉一条后重复另一条、误改终止边、只看投影或不受支持的声明被假报通过。

### ACC-RSC-001 — 提交、竞争与回放

- Contracts — CTR-SD-005、CTR-RSC-002。
- Method — 枚举所有可写路径。并发改草稿与发布，比较预检、最终校验和锁定原文。挑战旧直接写入、未授权、相同键同哈希、相同键异哈希、旧诊断重放、内部失败与未知提交。
- Environment — 隔离真实服务与 PostgreSQL。覆盖直接服务、治理命令与仓储调用，检查受影响的 HTTP 合同制品。
- Required evidence — 锁内版本、摘要、预期修订、策略、授权顺序及前后状态。新旧安全回执逐字比较。包含改图后重放同一命令与用新修订新键重交的对照。
- Expected result — 无权请求保留原不透明行为，修订冲突不被新错误覆盖。准入拒绝按 CTR-RSC-002，不发布、不产生策略批准。错误码和原静态提示保持不变。未知只核对。
- Failure condition — 任一可写路径绕过、重放结果变化、越权透露信息、失败落入半提交，或用内部错误伪造 422。

### ACC-RSC-002 — 历史、真实引用与额度

- Contracts — CTR-RSC-002、CTR-RSC-003。
- Method — 固定存量绑定与回执，演练合法退回、补正、跨实例 visit 或关联提交、目标硬门、最后一次允许的退回、已耗尽状态及重放。另验 Model 1/2 与无 Schema 既有行为。
- Environment — 隔离真实服务、临时数据库和独立回执读取。
- Required evidence — 真实源与目标 visit、事件、次数、求助、上下文、提交及原回执。已耗尽测试须保证其他前提有效并能到达次数检查，不能拿被其他门槛阻断的请求代替。
- Expected result — 合法退回创建新 visit，读回补正值。错误归属和缺少目标凭据仍按原规则拒绝。最后一次允许的退回在目标 visit 开 OWNER_PENDING，已耗尽同边命中既有 409。重放零增量。
- Failure condition — 隐式换版、旧值替代补正结果、重放再计次、求助冒充交付、错误引用通过或凭空推断旧无提交分支已被校验。

### ACC-RSC-003 — 控制面、类型与判定边界

- Contracts — CTR-SD-005、CTR-RSC-001、CTR-RSC-003。
- Method — 从三键合法对象分别变异。一组加入根级 x-control-plane，覆盖 reference-only、极低 maxBytes、未知模式和畸形值。另一组对三个键分别给非字符串、混合类型与空串约束。再对照固定 UUID、组合、模式、业务数组、键数上限、超长键、转义和见证资源边界。
- Environment — 纯函数与实施后的离线预检、真实发布入口、临时 PostgreSQL、历史提交对照。
- Required evidence — 每例逐条记录预期分类、实际分类、发布效果和独立的现有运行时判断。两个不同 UUID、缺键、空字符串、null、minLength 缺省或为 0、maxLength 为 0、下界 320 与 321，包含同一键在 E 与 R 重合时不得重复计数的对照。对照一个必填 items 字符串数组，minItems 分别取 1 和 270000，元素允许空串。独立读取最小见证的紧凑 JSON 长度和 pg_column_size(jsonb)。
- Expected result — 根扩展一律 UNPROVEN。受支持结构内明确的非字符串和无法给出非空原因的上限为 INCOMPATIBLE。下界缺省或为 0 且允许非空时可通过。320 可构造，321 无其他冲突时 UNPROVEN。含字符串的联合类型、固定值与组合未证，不放行。小数组通过。大数组紧凑 JSON 可低于 1 MiB，JSONB 超限时应为 UNPROVEN，不得通过。运行时只检查存在的历史口径不因本规则变化。
- Failure condition — 扩展被剥离或透传、样例命中被当作全称证明、把声明 minLength 当成强制条件、拒绝原因混淆、资源失控或历史行为漂移。

| Contract | Acceptance | Evidence class | Covered |
|---|---|---|---|
| CTR-SD-005 | ACC-SD-002, ACC-RSC-001, ACC-RSC-003 | 定义、模型与发布 | YES |
| CTR-RSC-001 | ACC-SD-002, ACC-RSC-003 | 正反例与差分 | YES |
| CTR-RSC-002 | ACC-RSC-001, ACC-RSC-002 | 事务、权限与回放 | YES |
| CTR-RSC-003 | ACC-SD-002, ACC-RSC-002, ACC-RSC-003 | 存量、业务字段与引用 | YES |

## 11. Alternatives and disposition

ALT-RSC-001。排除只比字段数或单一样例。前者会放行同名错类型，后者不能排除固定 UUID。仅支持三键的白名单还会误拒已有五键用例。

ALT-RSC-002。暂缓通用 Schema 求解器、控制面扩展和运行时必填语义变化。后续支持需证明整个扩展的上下文依赖、有效上限与实际见证一致。不得靠删除限制扩大覆盖。

ALT-RSC-003。保留公开提示。单改目录会使原有持久化规则消息与新目录不匹配。未来修改需同时解决版本化解码、原文回放与受众合同。

## 12. Migration, compatibility, and rollback

不迁移数据。受权环境中启用前须按模型、版本、边和分类了解影响，逐项审阅 UNPROVEN。宿主未证明新旧版本并读和未知请求按原版核对前，不向其真实单版本定义追加草稿。误拒时暂停新增发布，保留既有状态、审批、回执和审计。服务版本切回、历史处置与业务重试各需独立授权。

## 13. Open questions

```text
OPEN_OWNER_DECISIONS = NONE
NORMATIVE_TBD = NONE
UNRESOLVED_AUTHORITY_CONFLICT = NONE
PARTIAL_SUPERSESSION = NONE
```

实施须以获得接受并已在有效实施基线中的完整规格为准。本规格不授予部署、数据迁移或业务执行权限。
