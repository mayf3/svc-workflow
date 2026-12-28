# 发布前检查 Model 3 的退回边

适用于手上已有候选定义、可以查看原始提交约束的作者。只读标准输入，不连接数据库或服务。这个工具与发布事务共用[同一判定](../src/application/definition/lifecycle/return_schema.rs)。完整规则见[已接受规格 §9](specs/SVC_WORKFLOW_MODEL3_RETURN_SCHEMA_COMPATIBILITY_V1.md#9-contracts)。

## 从一条会卡住的边开始

从同一候选版本按顺序取全部边，只保留下列字段。使用原始 `submission_schema`。实例详情可能为展示补过字段。省略字段或传入未约定的字段都会报输入错误。原本没有 Schema 时显式填 `null`。请在已具备依赖缓存的仓库根目录运行。

```sh
cargo run --locked --offline --quiet --bin return-schema-preflight <<'JSON'
{
  "semantic_model_version": 3,
  "transitions": [
    {
      "transition_effect": "RETURN",
      "submission_schema": {
        "type": "object",
        "properties": {"reason": {"type": "string", "minLength": 1, "maxLength": 320}},
        "required": ["reason"],
        "additionalProperties": false
      }
    },
    {"transition_effect": "ADVANCE", "submission_schema": null}
  ]
}
JSON
```

预期退出码为 1。报告含 `evaluated=1`、`out_of_scope=1`。按从 0 开始的 `index` 对照原数组。第 0 条是 `INCOMPATIBLE / CLOSED_MISSING_KEYS`。它只允许 reason，引擎需要的另两个键无法提交。第 1 条是 `OUT_OF_SCOPE`。

在这个例子中，可把第 0 条的 `submission_schema` 修成下面的对象，再检查一次。此时退出码为 0。真实候选还要保留原业务字段、必填性、约束及样本，逐边比较修订差异。

```json
{
  "type": "object",
  "properties": {
    "rootCauseNodeVisitId": {"type": "string", "format": "uuid"},
    "reasonCode": {"type": "string", "minLength": 1},
    "reason": {"type": "string", "minLength": 1, "maxLength": 320}
  },
  "required": ["reason", "reasonCode", "rootCauseNodeVisitId"],
  "additionalProperties": false
}
```

如有需要，另可声明可选的 `relatedSubmissionIds`，类型为数组，元素是带 `format: "uuid"` 的字符串。未声明的封闭对象会拒收该字段。保留封闭性，避免通过删除约束或把业务表单缩成三键来消除提示。

## 如何使用结果

| 每条边的结果 | 下一步 |
| --- | --- |
| `COMPATIBLE` | 三个引擎键与原必填键的并集，能为任意规范 visit UUID 构造满足结构与两层体量上限的示例。继续检查整图及实际业务输入。 |
| `INCOMPATIBLE` | 已有明确冲突。按 `reason` 和 `guidance` 对照键名、类型、键数和上下界。 |
| `UNPROVEN` | V1 无法证明。例如根级 `x-control-plane`、固定 UUID、混合类型、组合规则或见证超限。暂停新发布，保留原约束交给作者复核。 |
| `OUT_OF_SCOPE` | Model 1/2、其他效果或没有 Schema。跳过这项判定，仍受原有规则约束。 |
| `error=INVALID_SUBMISSION_SCHEMA` | 原 Schema 校验未通过。先核实语法、注解和引用。 |

退出码 0 表示输入范围内没有阻断项。先核对 `evaluated` 和原图的目标边集合，零条受检边不代表验证过退回。退出码 1 表示至少一项阻断，退出码 2 表示工具参数、输入或输出失败。工具只报告所给快照，无法核实是否漏传某条边或使用了旧版本。

原因字段要能给出非空字符串，不要求每个声明都写 `minLength: 1`。320 是单个最小见证字符串的构造上限。运行时仍受原有 Schema 约束。构造前分别估算紧凑 JSON 和 PostgreSQL 未压缩 JSONB。两者各不超过 1,048,576 字节。大量空字符串可能只在第二层超限。

发布时服务仍须核验权限、图和修订，在锁内重新判定。公开的 422 `graph_validation_failed` 保留旧码 `INVALID_SUBMISSION_SCHEMA` 和关于本地引用的原提示，以兼容旧回执。看到该提示时也应核对退回边。结果未知时先用原键核对，确认拒绝并修订后再按最新修订和新键发起有意的新发布。

本项不改变旧版本、已绑定的实例或运行期检查。真实引用归属、目标节点要求、职责分离、授权、退回次数与业务验收仍需各自满足。

## 复核判断依据

用 Lean 4.19.0 在仓库根目录运行 `lean -DwarningAsError=true formal/release_channel/ReturnSchema.lean`。该[模型](../formal/release_channel/ReturnSchema.lean)把三个引擎键和其他业务键分开，证明构造出的键集恰好是并集，必填业务值保持不变。固定某个 UUID 的反例说明单次验证的局限。只有根引用不能影响其他字段、其他谓词已经通过、两层体量均有界时，才可将一次构造推广到所有规范 UUID。

在 UTF-8 的 PostgreSQL 16 JSONB 布局下，令 m 为键数，K 为未转义键名总字节数，S 为所有标量值的字节数。每个字符串数组 i 含 nᵢ 项，元素字节合计 Bᵢ。根对象头用 8 字节，每对键值需要两个 4 字节的 JEntry。每个数组另计至多 3 字节对齐、4 字节容器头及各元素的 JEntry。未压缩上界为 `8 + 8m + K + S + Σ(7 + 4nᵢ + Bᵢ)`。紧凑 JSON 单独按转义后的键名、值及分隔符计数。规范 UUID 在两种计算中都占相同的 36 个内容字节。

Lean 的前提需要逐层核实。应对照 [字段识别](../src/application/definition/lifecycle/return_schema/shape.rs)、[分配前体量检查](../src/application/definition/lifecycle/return_schema/witness.rs) 与 [PostgreSQL 对照](../tests/return_schema/publication.rs)。模型未证明 Rust 实现、数据库布局或权限正确。

隔离测试使用仓库已有的临时数据库夹具和本机模拟身份服务。只在专用、可丢弃的空库中运行，先确认测试环境指向该库。运行 `cargo test --locked --offline --test 50_smv3_schema_persistence_and_control_plane_guard return_schema:: -- --test-threads=1 --show-output` 可查看逐边断言和合成样例的读回索引。`RSC_BOUNDARY` 和 `RSC_PROJECTION` 中的版本标识可与该临时库的定义、实例和事件关联。
