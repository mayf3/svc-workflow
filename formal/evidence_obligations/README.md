# 本地责任关闭与原业务验收

研究基线 `6ba73344cb572ccdff78e2bf5221cba350fb7002`。本地研究沿用已有规则（PREFLIGHT 选 REUSE / BRIEF / ROUTINE），不改变服务行为或验收契约。该独立切片用合成记录研究已有 [CTR-ADH-005、007](../../docs/specs/SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1.md) 中接手、恢复与交付的区别。证明涵盖单原操作、单产物以及要求验收人复核该产物的原验收条件。

| 基线的源码写点 | 本次可复验的结论 |
|---|---|
| [责任行 ACK、超时接管、激活闭包、冻结归档](../../src/store/postgres/responsibility_chain.rs)（232、287、411、487 行） | ACK 读取锁定行的 epoch 和状态，记录 actor；该函数自身没有比较 actor 与 claimed_by。超时接管递增 epoch 并替换认领者、租期。另一个写点凭原 Visit 的 activation/closure 连接写 `ac_closed`。历史归档可保留 `effect_unknown` 同时写 `resolved`。这三个关闭写点各自的 SQL 均未核验原业务交付物及其验收人。 |
| [接手写入](../../src/store/postgres/decision_handoff/custody.rs)（30–87、131–225 行） | 查询并重验当前 Case、修订、主体与原始引用，按 request/修订持久化接手或等待凭证及责任投影。Lean 直接调用已有的 [接手后 ACK 丢失定理](../handoff/TechnicalCustody.lean)，在同一原操作构造“乙持有且可查回接手凭证，原效果和业务验收均无可用凭证”的历史。 |

**两个反例。** `local_row_cannot_decide_delivery` 固定模型中整张责任行、原操作及同一份可信效果。一个世界缺原业务验收记录，另一个有针对同一产物的批准。任何只读该责任行的函数都会对两者给出相同答案。`after_cutover_stale_ack_and_readback` 从甲持有 epoch 7 开始。租期过后乙接成 epoch 8，甲的旧 ACK 被拒，行仍由乙持有。同一原操作却仍可读出产物 42，加上匹配的验收凭证后可证明通过。单有回读时，是否满足原业务交付仍待取证。[定理与合成数据](ResponsibilityEvidence.lean)

**证据边界。** `effect_iff` 核对原操作的域、实例、Visit、命令、尝试和载荷摘要，以及权威效果账本的来源。`acceptance_iff` 另要求指定验收人的账本记录绑定原受益人、原条件、同一效果凭证、同一产物和明确批准。账本按来源与记录号唯一查回。这些是研究模型的输入约定，Rust 中的 `effect_evidence` 标签不提供这些原始记录。返回 `none` 表示现有证据不足。模型分别分析责任行和 custody 事实，未假定二者共用 epoch 或原子事务。身份、读权限、摘要抗碰撞、原操作实际产生效果、外部记录的真实性与完整性、数据库并发及全链路交付均在本次验证范围之外。

**多次接手。** `local_writes_preserve` 和 `stale_after_any_suffix` 把一次接手的例子推广到四种本地更新组成的任意有限后缀。接手成功后，持续携带接手前 epoch 的 ACK 始终失效。原操作未变，所以用同一可信快照按原键查证的结果不变。切换快照可能获得新事实。这里没有推出“原执行者永久无权”，也没有授权任何重发。

模型保留既有非空 Visit 的一行，把计数器和时间刻度限制为自然数，按顺序分析已选写入。未覆盖空 Visit、行消失、整数溢出、并发提交、整库所有写点或执行环境。受益人与验收人分别绑定到原约定，例中的批准只证明指定验收账本有相应记录。

## 离线复验

用已安装的 Lean 4.19.0 在仓库根目录执行。检验程序先在临时目录生成依赖，再对本切片逐项运行 `#print axioms`。不连接服务或数据库。

```sh
ELAN_TOOLCHAIN=leanprover/lean4:v4.19.0 python3 -B formal/evidence_obligations/verify.py
```

本地复验覆盖 11 项定理。其中 5 项无公理依赖，其他只用 Lean 标准的 `propext` 和 `Quot.sound`。源码映射来自静态核对，尚无 Rust 与该模型的逐步对应证明。
