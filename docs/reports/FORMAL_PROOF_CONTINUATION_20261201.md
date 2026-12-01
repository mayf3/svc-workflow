# 形式化证明续修与集成记录

## 当前授权与范围

用户在本次任务明确要求“那你继续修复形式化证明”，承接前一轮“直接改了，优化了，解决这些问题”的源码修复授权。本记录沿用当前修复 PR 的目标，新增可重现证明及代码对应检查；不产生产品新语义、接受记录或生产操作权限。

- Repository: `mayf3/svc-workflow`
- 本轮隔离集成父提交: `d7f76817f7f5248a3da4907d841fc1efcc3f1f34`
- 观察到的 main: `ad24b568503c03266abdca9383be2a81b4661281`
- 隔离工作树: `/Users/yanfenma/workspace/worktrees/svc-workflow-formal-integration-20261201`
- PRIMARY_AUTHORITY: SVC_WORKFLOW_EXECUTION_CONTROL_V3、SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3；既有 Wake 证明仍按 SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3 与 POSTGRES_STORAGE_CONTRACT_V0_3 的原边界复核。
- AUTHORITY_ACTION = REUSE
- PLAN_LEVEL = EXEC_PLAN（独立证明切片、集成复核、同一 PR 交付）
- ASSURANCE_LEVEL = DURABLE（证明可信度及持续检查，独立复核）
- ROUTE_STAGE = IMPLEMENTATION
- MUTATION_AUTHORIZATION = VALID（上述用户请求）
- ISOLATED_WRITE_SURFACE = YES
- IMPLEMENTATION_ALLOWED = YES（仅证明、检查、证据与非 required CI）
- OPERATION_ALLOWED = NO（没有生产部署、恢复或状态写入）
- SPEC_GAP_DEPENDENCY = NONE（本轮不改变既有 Contract 含义）
- MERGE_READY = NO（待新证明的编译、实现对应与独立复核）
- 现有 authority 的 paired-merge、外部接受文件等边界保持原状态；本轮不把文档存在当成这些前提已成立。

## Gap 与完成条件

源码修复已有执行测试，但对应关键算术、有限进展与恢复状态性质尚缺少与这些源码一致的 Lean 证明。文件哈希只能绑定版本，不能替代实现精化。

DONE_WHEN：本仓库新增切片从实际定义的转移推导结论；Lean 4.19.0 干净编译与全部可审计声明的传递公理白名单检查通过；实际实现绑定与有意义的负控通过；前提与未证明范围明确；独立审阅通过后提交并更新当前源码 PR。EXPANSION_TRIGGER：发现当前证明依赖错误的产品语义、假证据或无法闭合的实际实现对应；只暂停受影响断言，不扩大为产品重设计。

## 执行阶段

1. 独立切片：分别建立模型、关键不变量/进展定理以及实际代码检查，保留前提。
2. 集成：root 审阅切片的定义和假设，复跑干净验证，核对修改未触及运行时源码或生产状态。
3. 持续复核：新增 GitHub Actions，对 PR/main 执行固定 Lean 版本、实现绑定及负控；输出回执。此 job 不设置 required branch protection，不代替语义审查或生产验收。
4. 交付：保持当前 PR 与 standalone G11 分支的既有边界，公布定理、源码坐标和残余前提。

## CI 工具链来源

`formal/ci/toolchain-linux.json` 记录官方 Lean 4.19.0 Linux release 的精确 URL、asset ID、尺寸与实测 SHA-256。安装脚本只向新目录写入，下载后先校验摘要再解包；复核器再次确认 Lean 版本。摘要是从官方 HTTPS 下载的实际字节计算的，不称为上游签名或可重复构建证明。

## 集成与执行证据

待切片完成后在此绑定最终提交、复核结果与 CI run。未执行的结果不记为 PASS。


## Independent integration review (completed)

The initial MERGE_READY entry above records the preflight state. This proof slice and selected-source binding passed independent review and a clean rerun. This does not grant overall authority acceptance, paired-merge effectiveness, production readiness or deployment permission.

- Author source: dca74f25ea5d477b5c78eb84bae8a157b4c1bff3.
- Author evidence: b3a12eedc1fd487a0fef26aa5d0cb24ea5abe819.
- Independently executed integration head: 221fb76ae46a02fac6bc21a7a93f89675f2e3728 (clean).
- Command: python3 formal/reliability/verify.py --lean /Users/yanfenma/.elan/toolchains/leanprover--lean4---v4.19.0/bin/lean --out /private/tmp/svc-reliability-root-review-20261201-t3e8n9sl.
- Result: exit 0; all seven recorded commands exit 0; 37 authored theorems (retry 17; Owner 20), 9 source-generated binding theorems; 148 safe compiled declarations including 120 compiled theorems; 36 rejected source controls. Compiled helper theorems are not 120 independent product claims. The 86 generated unsafe helpers are separately inventoried, with no theorem excluded. Allowed axioms are propext, Quot.sound and Classical.choice.
- All 16 proof, implementation, authority and schema files match the author's successful receipt. Generated source and audit digests also match. Runtime src, migrations and Cargo files are unchanged from d7f76817f7f5248a3da4907d841fc1efcc3f1f34.

The root reviewer read both mathematical models, the complete verifier and restricted source adapter, manifest, negative controls and README. First and optional wrap reads are now independent, and nondecreasing order permits duplicate keys. Progress is derived from the actual two-read transition. It requires a continuously eligible target in a fixed finite ordered universe and cursor continuity across completed successful queries. It counts selection, not successful business effects or wall-clock time. The reset-every-pass starvation counterexample remains.

Retry proofs cover the full signed-i32 domain, widened addition, saturation, clamping before exponentiation, and cap decisions. Generated mathematical SQL erases casts under separate range proofs. PostgreSQL arithmetic/date/transaction semantics, Rust/module resolution, eligibility, ownership and materialization remain explicit trusted or unproved obligations. A saturated INT_MAX counter is not claimed to be an exact unbounded attempt count.

An earlier audit timed out at 180 seconds and produced no PASS receipt. RUN_NOTES retains it. Single-worker Lean execution did not weaken the proof or axiom gate; final author and independent root runs passed. RUN_NOTES accurately distinguishes one structural control-flow insertion from the separate semantic unreachable-producer controls.

Independent evidence is in docs/evidence/reliability-proof-integration-20261201/: receipt, generated Lean, complete axiom output, controls and review. CI source was independently reviewed by /root/scheduler_code without blockers; its receipt is preserved. Linux CI is a separate observation to be linked in PR143 after this commit is pushed. CI also rebuilds the existing 44 Wake theorems, which are excluded from the new counts. Required branch protection has not been configured.
