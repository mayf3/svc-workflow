# 失败责任与原访次的隔离核验

本次只复用既有契约，范围为模型、断言、合成 PG 试验与 CI。基线 `a091632fa3572d62f5ef64e25508870db3e59b5a`，Product V18，Architecture v0.4.12。依据 [FRC-001..006](../specs/SVC_WORKFLOW_FAILURE_RESPONSIBILITY_CHAIN_V1.md)、[DKC-002..004](../specs/SVC_WORKFLOW_DISPATCH_INTENT_KEYSET_CONTINUATION_V1.md)、[VAI-009](../specs/SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3.md) 和 [SWEC V3](../specs/SVC_WORKFLOW_EXECUTION_CONTROL_V3.md)。未改产品及迁移，待独立复核。无生产、合入或分支保护结论。

## 旧证据退场

`formal/Liveness/UnifiedLiveness.lean` 原 T1–T8 退出验收。原 T1 只给计数加一，T2 和 T4 重述前提，T8 把阈值当成自己的结论。T3、T5、T6、T7 涉及 Core、Auth 和 Personal，必须由实际消费者独立验收。SWEC V3 对 EXECUTION_KICK 和 OWNER_ASSISTANCE_WAKE 的失败处理不同，禁止统一声称固定次数后必死信。原验证器在 Lean 成功且打印禁用公理时，报告 bad_axioms=1 仍返回 0。新验证器检查完整定理清单、逐条公理和进程状态，允许 propext、Quot.sound。

## 本地观测与边界

[模型](../../formal/Liveness/UnifiedLiveness.lean) 的一个轨迹限定同一实例、访次、激活、原操作键与证据类别。首次登记给行序号 1，换行递增序号，行内 epoch 按实物重新计数。每步只读已提交状态。锁、授权、时间和原始证据真实性仍为环境前提。程序与模型进行有限轨迹对拍，未证明全体 Rust、SQL、并发交错或外部执行。

| 证据 | 观察 | 对应性质和限制 |
| --- | --- | --- |
| EVD-FRC-LIVE-01 | [实测](../../tests/wpb_b2/liveness_postgres.rs) 中四类证据各 21 步。两个连接竞争同代，按实测胜方标记 actor 1。旧代、错人、旧行 ACK 均被拒绝并审计。正确 ACK 后换连接、重登记，同一业务又出现新行。 | `sameEpochSingleWinner`、`wrongAck`、`originalClosure`。ACK 可关闭责任行。原激活只有真正的 ADVANCE 后才出现 TRANSITIONED，此后 close-ac 成功一次。该证据只覆盖原访次。 |
| EVD-FRC-LIVE-02 | 同一激活先置未来到期，可信未执行行跨重登记复用第一命令，再追加第二命令。两条命令事实，只有一次有效前移。其他三类没有回卷事实。 | `exposureConserved`、`untrustedNeverRewinds`、`replayIsStable`。假设没有新延后、时钟倒退或其他并发改期。另见 [游标保持证明](../../formal/rewind_cursor/Cursor.lean)。 |
| EVD-FRC-LIVE-03 | Worker 无目的地反复申请没有静默关行。已有合法案后两个 tick 竞争，换行再试，同案一个唤醒键。锁住前 256 行，第 257 行仍被认领。七个相同到期时间的激活每页两条逐项读到。 | `oneCaseWake` 只约束本地插入。`visitsEveryKey` 和 `exclusiveCursor` 限于成功读取的有限稳定有序集合。持续插入、长期锁住或依赖永久不可用时，没有无条件处理时限。 |
| EVD-FRC-LIVE-04 | 在候选副本删除回卷证据谓词、禁止第二页，迁移后两处 Rust 断言失败。把 ACK 后投影改成已有原闭包，Lean 对拍失败。禁用公理返回非零。 | 故障对照与本地重启核验是独立试验。CI 检查模型变体和新生成的 PG 原始投影，不运行这些源码改写。 |

**未覆盖的冲突**。FRC-002 只按开放中的 `(instance, visit, original_op_key, effect_evidence)` 去重。在同一隔离种子上固定实例、激活、访次、原操作、attempt 和 generation，先以 effect_unknown 登记，再仅把类别改为 trusted_not_executed。两行过期后调用真实 tick，旧行保持 open、epoch 0，新行 open、epoch 1，并产生一条资格回卷事实。用与游标测试相同的未来到期种子再做一次，实际提前到期一次。见 [登记与回卷](../../src/store/postgres/responsibility_chain.rs) 和 [worker](../../src/store/postgres/responsibility_worker.rs)。这只说明 Svc 依赖上游证据分类的一致性。未确认 Core 会产生矛盾输入，未观测业务重发。跨类别仲裁须有明确授权和来源约束，禁止用本次单类别证明替代。

## 复验

- 运行 `python3 -IB formal/Liveness/verify.py --lean lean` 检查 Lean 4.19.0，16 条定理及 14 个错误变体。默认明确标为 proof-only。
- 按 [recovery-postgres](../../.github/workflows/formal-proofs.yml) 使用全新 PG16、临时 Unix socket、合成主体、随机批次号和真实迁移。两套测试串行执行，提取 87 个检查点，以 [独立轨迹解释器](../../formal/Liveness/traces.py) 生成闭合 Lean 命题。不得使用已有数据库或默认连接。批次号防止误拼，不证明签发者身份。
- 本地 PG 16.16，49 条迁移，60 + 5 项通过。独立重启该临时 PG 前后比对责任行、认领审计、资格事件、激活闭包、Owner 唤醒的有序整行摘要，均保持一致。无断电或远端效果承诺。候选模型 SHA-256 为 `ee268f8d238d881461b507da1d1b52365371dd6ce376ee5dfc0339220de206e7`，本次合成轨迹摘要为 `5bff65106eb07fa4a03615c67e09287337fbc62399d311e1c413e189f06cdc27`，新批次重新核验。
