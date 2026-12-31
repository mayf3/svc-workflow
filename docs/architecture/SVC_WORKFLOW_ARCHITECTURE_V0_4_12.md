---
authority_id: SVC_WORKFLOW_ARCHITECTURE_V0_4_12
status: superseded
accepted_by: "Codex Root under explicit owner delegation"
accepted_date: "2026-12-26"
accepted_at: "2026-12-26T01:54:32+00:00"
accepted_proposal_head: 124e901d239d5fc4abf52e5136fdbb964d731d0c
accepted_proposal_spec_sha256: b3e870df3c511aef371593664263b4d53fea55204d8cf0b3ced5f81704a50b57
independent_proposal_review: "ACCEPT by /root/consumer"
integration_base: c4a49c543d73cb9284bfcfa99cb6ef825fe86f27
acceptance_scope: "Effective on main after the independent final-head check. No production apply authority."
authority_kind: architecture
owning_repository: mayf3/svc-workflow
implementation_authority: none
production_apply_authority: none
authority_action: SUPERSEDE
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V18
supersedes:
  - SVC_WORKFLOW_ARCHITECTURE_V0_4_11
superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_13
owners:
  - mayf3
date: "2026-12-26"
revision: proposal-1
candidate_base: 75e447ef6f003645d7faff57b724d97e77b7bdd6
predecessor_sha256: e449441cb8dc9f22ce33c7a8cac9558984df93188527b02d0d9c7a48f48e4be6
---

# Architecture v0.4.12 · 受保护来源与发布屏障

## 决定和优先级

**DEC-A412-001**　按照 Product V18 的 CTR-P18-001..004，允许 Svc 在既有领域逻辑之外设置独立的入口准入、来源记录、域内验证和只读取证通道。这是 CTR-ARCH-040 要求的显式上位决定。CTR-ARCH-032..039 对旧接口、兼容行为、审计和外部所有权继续适用，新增通道仅有以下范围。CTR-ARCH-041..045 及后来各限定例外原义不变。下方完整保留 v0.4.11 正文，旧接受记录不代表本次接受。

## 契约

- **CTR-A412-001**　受保护入口与普通路由隔离。接入层先按可信部署策略识别范围，登记创建前预留及发送者，剥离身份材料和专用交接头，再交给原鉴权、业务校验及命令。未经可信绑定的传入参数不得选择根、身份或保护模式。普通路由、内部写者、重试和恢复均不得绕过已登记范围。来源不就绪时在接入层拒绝，已进入业务的写事务由同事务配对约束守住。资格失效不允许无记录降级。保留原业务协议、锁序和权限。不可兼容的路径不得接入。
- **CTR-A412-002**　新增单域私有 WTI/1 适配器，仅允许打开、分页读取、联合签封、取得和结束一次发布屏障。界面层验证协议版本、签名、通道和现有直接机器身份。应用层独立校验当前主体、定义版本、精确资源、目的、接收方与源许可。存储层在相同隔离域内提供独立清册、只读原生依据、不可变来源段和可验证的固定切点。检查前不发目录，检查失败不发正文。适配器不受理任意查询、引用地址、原业务命令或权限变更。不得借用原 HTTP 列表、工作清单、协作探针或调度端点。
- **CTR-A412-003**　认证签名、来源核验、原始对象读取、准入配置及日常业务写者须分权。来源证明签名只认证服务持有的固定事实。禁止签发身份票据、签任意字节或导出私钥。凭单域核验权只能在域内检查分母、事实链和已有审计的必要存在性，核验器不得代读者取得明文或越权授予可见性。域外只接收已获准证据或最小判定，不得列举未知根和隐匿分区。
- **CTR-A412-004**　每次受控放行必须与本源可见性、主体和策略的变化串行。取得当前的发布屏障、复验授权和审计后才可释放对应范围，直到实际不可收回的交付点。再展示和跨进程缓存亦须当次屏障。不得将离线票、签章、超时或断线当作撤销已生效的证据。撤销方先停发，隔离旧出口并排空在途，再提交权限收窄，不反向持锁等待其他来源。紧急停用须独立可行，不能由 Trace 阻塞。无法证明上述顺序即禁用该域保护性披露。
- **CTR-A412-005**　入口与外呼先持久预留。原生事务绑定实际效果，异步交接另核收件。保留处理结果未知和合法在途两种状态。运行切点与最终封印使用独立于业务版本的来源前缀。各来源候选先冻结，最终签章绑定同一跨源向量。不得互等最终签名或将未来结果拼到旧切点。继续保留现有首发、复核、投递握手和回执处理语义。读取不得触发执行、关闭或回放。

## 验收

独立审查边界图，后续在两进程、隔离主库和真实配对读取端记录下列各步的请求范围、时序与脱敏结果，不以静态图证明运行成功。

- **ACC-A412-001** 对应 CTR-A412-001。注入直达旧处理器、旧写者、未签名交接和重启恢复。要求保护范围无绕行，普通范围契约套件无变化，否则失败。
- **ACC-A412-002** 对应 CTR-A412-002。通过真实私有通道读取已获准历史。替换域、对象、用途、主体或协议类型均不得取得任何越权字节。检查原公开路由、权限与分页语义完全保留。
- **ACC-A412-003** 对应 CTR-A412-003。分别以核验者、业务写者与读者尝试其他角色动作。未经授权读到原文、审计或密钥，以及单凭身份令牌取得取证权限均失败。
- **ACC-A412-004** 对应 CTR-A412-004。停发和逐片交付两种先后次序均需证据。在途故障、失联副本和两个并发撤销不允许产生撤销后交付、误报排空或反向锁等待。
- **ACC-A412-005** 对应 CTR-A412-005。对比无变化重放、已发送未确认、回滚、双亲子任务和换向量重签。原生事实独立可核验，任一遗漏、重复效果、旧前缀误签或探测驱动执行均失败。

## 生命周期

本文件是 v0.4.11 的整份继任候选，接受时原子反链并更新索引，和 Product V18、Storage v0.4 一同进入 main 才生效。不授权本仓实现、外仓变更或运行部署。

## 完整保留 Architecture v0.4.11 正文

# Architecture v0.4.11 — independent development and witnessed return

## Scope and decision

Under CTR-ARCH-040 this whole successor adds the following boundary for CTR-P17-001..003. The full v0.4.10 body follows. CTR-A410-001..004 still govern the V16 component without exception. The new component runs separately, disabled by default, with no listener, ambient credentials, production entry point, command interpreter or direct native writer. It can persist local facts, check a bounded plan and return a typed result to the same admitted host. Only an offline, explicitly isolated host may be implemented here for exercising real dependencies. A future live host and any live action require their own authority.

**DEC-A411-001.** Separate the coordinator, the unique development writer, the independent recovery supervisor, the independent verifier and the original native consumer. The writer can be wrong or disappear. The verifier cannot approve changes to itself. The recovery mechanism cannot depend solely on the service it must recover. Keep at least one explicitly trusted, versioned foundation outside the repair target. Beyond that fault boundary preserve debt.

## Contracts

- **CTR-A411-001**. A trusted host pins one installation and Domain, immutable original set, exact goal, observation sources, capabilities, budgets, versions, inventory and verification rules before execution. Revalidate permissions and evidence at use. Persist identity, dependencies, decision, exposure, unresolved results and recovery point across restarts. Reject stale, conflicting, ambiguous, unavailable or cross-boundary inputs.
- **CTR-A411-002**. After demonstrated insufficiency accept work only through the sole authorized development path. In the isolated host the pinned controller owns the launch. An offline model may author bounded, pure source in a disposable workspace. Neither model nor generated program gets protected material, authority, general execution, publication rights, test answers or control of the verifier. No write to any source checkout by an exercise. A local substitute for transport is explicitly labeled.
- **CTR-A411-003**. Serialize local transitions against one durable head and bind every exposure to a unique intent. Validate termination or enforce exclusion before succession. Restart from exact evidence and remaining allowance, never a fresh budget. A complete verified bundle is the only activation unit. Fence old writers, verify actual consumers and retain compatible predecessors, pending facts and high water even after rollback. Unknown external effects require inquiry and prohibit blind retry.
- **CTR-A411-004**. Bind the actual accepted artifact, active bytes, original operation and downstream receipts. Independent post-exit observation must cover the original set, faults and absence of intervention. Raw evidence remains in an access-limited local area. A missing witness cannot be replaced by a controller assertion, terminal projection, disappearing queue item or local proof. No cross-repository or platform operation is implied.

## Acceptance and lifecycle

- **ACC-A411-001** covers CTR-A411-001. Verify nonempty immutable membership and persistence through restart. Reject stale capabilities, substituted receipts and changed baselines, including across two simultaneous callers.
- **ACC-A411-002** covers CTR-A411-002. Compare a catalog miss followed by real acceptance and new code with a queued-only request, an old answer and an unsafe or self-grading patch. Require isolation evidence, real launch and source lineage.
- **ACC-A411-003** covers CTR-A411-003. Inject loss after reservation, during development and during upgrade. Independently check operation history, recovery owner, remaining spend, rollback, no mixed publication and rejection of late writes. Exercise an ambiguous control.
- **ACC-A411-004** covers CTR-A411-004. After the initiator and worker exit, inspect original native records and artifact lineage. Reject missing receipts, assisted execution, simulated business claims or a live operation.

Effective on reviewed acceptance and merge with the product successor. Implementation and production require separate gates.

## Preserved Architecture v0.4.10 body

# Architecture v0.4.10 — fenced local recovery

## Scope and decision

The complete v0.4.9 body follows this addition. Under CTR-ARCH-040 this is the sole addition for CTR-P16-001..003. CTR-ARCH-024..025, 033..040 and CTR-A49-001..005 retain their terms. This is a recovery component owned by this repository, separate from the Svc daemon, normal dispatch, Scheduler management, external approval, the V15 host adapter and all native business writers. It exposes no network service. It has no credentials, Authority of its own, command-line bypass, arbitrary execution, live database writer or background job. Neither native persistence nor a historical read model changes.

**DEC-A410-001.** Use a private local transactional journal shared by all enrolled callers on one host, scoped to one installation and Domain, with recovery independent of model availability. A trusted, explicitly admitted host supplies the immutable plan and typed, current, independently obtained native evidence. A candidate cannot provide that host, validate itself or select a more favorable journal. The local writer controls only the journal and a private content-addressed candidate area. Native authority and external effects stay at their original commit points.

## Contracts

- **CTR-A410-001**. Enroll only a bounded, independently enumerated original set. The host must validate authority before each protected read, successful publication or mutation, enforce native denials and native protected audit before publication where required, preserve identity, Domain, epoch and least visibility, and bind exact evidence to its target. No substitute identity, ordinary discovery by scan, cross-Domain material, new self-service or production interface. Stale, unavailable or conflicting inputs cannot authorize an action.
- **CTR-A410-002**. Serialize local state changes including persistent frontier, per-intent spend, ambiguity, evidence dependencies, active bundle and generation by a single transaction boundary. Reserve against the latest head before work. After interruption check the original intent and external state before further action. Neither replay, reader downgrade, clock drift, competing writer nor restored backup may reset exposure or conceal a dependency. Refuse operation when continuity is unproven.
- **CTR-A410-003**. Stage immutable closed-set data in isolation. The independently verified, complete tuple is the unit of local activation and rollback. Persist validation, predecessor, postcondition and original recovery point. On candidate failure recover autonomously to an independently verified compatible tuple or retain an explicit hold. Do not reload an incompatible old writer or downgrade the ledger.
- **CTR-A410-004**. Deliver only least-privilege, typed local outcomes to the same authorized host. Receiver proof, schedule storage, actual execution, native operation authority, effect inquiry and business acceptance are distinct. Preserve all unknowns. No export of protected data, wake, task submission, owner mutation, publication or external lifecycle command is part of this channel. Component records do not replace native audit, authorization or termination evidence.

## Acceptance and lifecycle

- **ACC-A410-001** covers CTR-A410-001. In a private host test valid enrollment, wrong Domain, stale authority, unavailable native audit, missing or substituted member and fabricated receipt. Inspect native access trace and state. Fail on a leak, widened action or lost original.
- **ACC-A410-002** covers CTR-A410-002. Use two independent processes, interruption before and after commit, storage and evidence loss and replay. Require durable original-key decisions and at most one exposure. Reject another dispatch, reset budget, stale publication or unsupported recovery.
- **ACC-A410-003** covers CTR-A410-003. Interrupt each phase of a real isolated multi-artifact upgrade and feed a reader that loses an issued generation. Verify all active digests, high water, prior debt, subsequent resumption and absence of mixed activation. Fail on blind rollback or fallback success without readback.
- **ACC-A410-004** covers CTR-A410-004. Record typed results and native traces from a private authorized control and unauthorized, unbound and ambiguous controls. Fail on secret or body exposure, unobserved effect, synthetic authority passed as live, or any new command path.

Effective only after whole-authority acceptance and merge. Requires a separate implementation Spec and later operational authorization. All parent source, release, migration and production gates remain distinct.

## Preserved Architecture v0.4.9 body

# Architecture v0.4.9 — repair admission and conditional delivery

## Scope and decision

This accepted whole successor carries the complete normative v0.4.8 body below. Under CTR-ARCH-040 the following is the entire new boundary for CTR-P15-001..003. CTR-ARCH-018, 021, 032..036, 038..039 and CTR-A48-001..004 still apply. CTR-ARCH-037 applies subject only to the following explicit exception. This scope adds no generic dispatch feed, timer, worker management, assignment, grant, transport platform, unrestricted effect runner or audit export. Existing activation delivery modes, their exclusivity and the one-time migration exceptions retain their original meanings.

**Precedence of CTR-A49-004.** Under CTR-P15-003 the sole exception to the external lifecycle prohibition in CTR-ARCH-037, ACC-ARCH-037 and ACC-V6-057 is an independently approved conditional host request for the exact pair of delivery PRs, one in `mayf3/mayf3-hybrid-workbench` and one in `mayf3/it-ops-control-plane`, with bounded verification and fencing of those intents. When applying CTR-ARCH-040 and ACC-ARCH-040, evaluate the carried V6 boundary plus the explicit CTR-P15-001..003 delta. Only the specified trust addition and that host request are permitted. No Svc authority to approve, directly execute a merge, alter external governance, change policy or protection, or define or control dsh-agent-core implementation or PR lifecycle is created. In particular PR #87 remains provenance only. Periodic recovery stays Reconciler-only with separate Scheduler management. All broader actions still fail the inherited checks.

**DEC-A49-001 (accepted by Root under delegated M5 authority).** Put the only active-key decision and creation exposure in the Svc transaction domain. A client lookup followed by an ordinary create cannot serialize aliases or preserve spending. Treat replacement as a composite transaction over distinct existing authorized commands. The root counter measures repair creation, never ordinary Visits, Owner effects or Git merges.

**DEC-A49-002 (accepted by Root under delegated M5 authority).** Separate a durable Svc delivery decision from an independently authorized host effect. An adapter can collect evidence and make one narrowly conditional request. No Svc lock alone can make a remote comparison atomic or prove an earlier attempt absent.

## Contracts

- **CTR-A49-001**. Svc owns a versioned, default-off ingress for authenticated same-Domain requests. Independent policy must bind the actual actor, channel, operation, eligible Definition family, immutable source identity, target and authority epoch. The current Domain and native action grants remain necessary. Approval, verification and execution stay separate. Incorporate enrollment and invalidation in the existing publication barrier. Audit before protected release and atomically with writes, retaining redacted audit internally for exactly 365 days. Never expose credentials, an audit query or another Domain's identity.
- **CTR-A49-002**. The primary PostgreSQL transaction domain owns normalized keys, one root reservation, immutable tickets, generation high-water marks, durable result links and an environment mode fence. Acquire the common gate first, all relevant native receipt identities in a single stable order before the Domain gate, then root, obligation key and ticket locks before affected business rows. Preserve authenticated Principal and idempotency key as the command identity under CTR-ARCH-021. Concurrent and delayed requests must compare the complete expected state. No alternate admission path can insert an enrolled repair outside this protocol. A seal cannot be undone by rollback, restart, import or restore.
- **CTR-A49-003**. A confirmed admission MUST bind to an actual authorized CREATE in the same transaction as settlement. Live replacement also requires a lawful native CANCEL in that transaction. Each uses its own original receipt, idempotency scope and event cardinality. Preserve Visit activation, current-owner rules, semantic gates, cancellation and query behavior. Never edit a historical Instance's pinned Version or transfer its execution. Unknown attempts block all conflicting re-entry, even after cancellation, terminal completion or import. Reconcile using the original ticket and authority.
- **CTR-A49-004**. Svc owns the only enrolled unattended closure state machine. A trusted read adapter independently establishes the repository, protected branch tip, graph, head, exact checks and artifact. Run the frozen M5-C gate while each PR is OPEN. For the second request, require that the first has a verifiable live queue entry with a still-valid OPEN anchor or has already been confirmed by authoritative readback. A missing acknowledgement alone never suffices. A separately authorized effect endpoint MUST compare the entire immutable intent with live authority atomically at the host and durably prevent a second effect. Unsupported comparison blocks sending. Preserve the original intent and reconcile through independent readback after uncertainty. Network effects never depend on the survival of a local transaction. Svc cannot confer host authority.
- **CTR-A49-005**. The mode fence applies to all enrolled roots and all old and new effect writers. Pause closes fresh admissions and new send commitments. For a previously committed request the local mode at commitment remains a historical binding. The host may commit a late effect only after validating that binding and all live authority, version, policy, expiry and fencing conditions at execution. Settlement and restricted readback continue. Sealing requires positive coverage of legacy writers, drained or conclusively fenced risk and a complete import with no unresolved exposure. Recovery preserves all irreversible facts. Separate source integration, isolated proof, operational admission and business acceptance.

## Acceptance and lifecycle

- **ACC-A49-001** covers CTR-A49-001. In an isolated dual-Domain stack compare policy revocation and ABA recovery, native fixtures, authenticated denial audit and retention boundaries. Require unchanged ordinary wire behavior. Fail on any bypass, disclosure or audit loss.
- **ACC-A49-002** covers CTR-A49-002. Inspect real PG constraints, races and separate-session crash recovery including an ordinary insert into an enrolled Version. Fail on any duplicate, budget revival, stale commit, lock-order cycle or writer outside the gate.
- **ACC-A49-003** covers CTR-A49-003. Exercise native creation, cancellation, a mid-transaction fault and lost acknowledgement. Reconcile actual Versions, Events, activations, roots and receipts. Require atomic replacement and a single charge only for the real creation. Any half-result or changed legacy semantics fails.
- **ACC-A49-004** covers CTR-A49-004. Use an isolated authority mirror, original M5-C verifier and a stateful two-PR host. Move policy, base or head at execution, lose replies and pause before a late effect. Compare both legal second-request paths with missing evidence. Include out-of-profile PRs, missing approval, governance changes and dsh-agent-core PR #87 as mandatory denials. Fail on unchecked execution, repeated uncertain sends, missing identity, mismatched readback or false success.
- **ACC-A49-005** covers CTR-A49-005. Race two writers, a new root and a delayed effect with the cutover in an isolated environment. Inspect barrier history, recovery and mode-dependent rejection. Fail on overlapping authority, release without proof, blind restoration or a post-seal legacy write.

Root accepted Product V15, this Architecture and the implementation Spec under delegated M5 authority after independent review. The three become effective together upon independently verified merge of #155 to main. Earlier acceptance statements below refer to their own revisions. This Architecture grants no implementation, host, deployment, migration or production permission.

## Preserved Architecture v0.4.8 body

# Architecture v0.4.8 — authorization at publication

This accepted whole successor carries the complete normative v0.4.7 body below. Its only new trust boundary implements the bounded Product V14 decisions CTR-P14-001..003. Under CTR-ARCH-040, no further reach can be inferred. CTR-ARCH-032..039 remain in force, including the closed legacy interfaces and the absence of any audit-read or export surface.

**Decision DEC-A48-001 (accepted by Root under delegated M5 authority).** Keep native access and disclosure separate. Serialize publication with the authority changes that could invalidate it. Cached approvals and generic audit access would break revocation or the masked-read boundary.

## Contracts

- **CTR-A48-001**. A separately negotiated envelope on the existing detail operation MAY provide an issuance basis from that same authenticated snapshot. Preserve the original response JSON and native visibility classifier. The versioned exchange MUST have its own mandatory publication audit outside the native action projector. All its successful and authenticated-denied protected reads require durable non-sensitive audit before publication. Protected writes and audit commit atomically. Retain required audit for exactly 365 days, keep audit content internal and fail closed when audit or authorization is unavailable.
- **CTR-A48-002**. Svc owns durable, strictly advancing authority generations. A change capable of invalidating a binding MUST participate in the same serialization domain as decisions and advance the affected generation atomically. A return to the same values, rollback, identity reuse or recovery cannot revive earlier grants. An unprovable barrier or freshness result yields no release. An authorization decision for one use cannot authorize another. Core owns target Session and transport integrity. Svc owns publication of the trusted decision and neither selects a Session nor operates an external scheduler.
- **CTR-A48-003**. Separate the actual reader, trusted executor, recipient and verifier. Bind each disclosure to one independently approved relation. A trusted internal probe verifier may receive only correlated verdicts derived from independently sourced immutable facts. Even an authorized verifier cannot retrieve an audit entry. Both sides of the proof must match at one original decision coordinate, with no inspection of unrelated records. Missing, unavailable, stale or mismatched evidence cannot confirm a denial.
- **CTR-A48-004**. Preserve the accepted Assistance Decision Handoff cohort and both ordinary and managed transaction rules. Bind evidence lifetime to the new guarded write and retain the existing idempotency authority. No independently polling escalation path or new workflow state is introduced.

## Acceptance and lifecycle

- **ACC-A48-001** covers CTR-A48-001. In isolated paired reads and writes, compare access traces, commit order, redaction, 365-day retention boundaries and pre-existing HTTP fixtures. Require audit before any positive result. Any failed audit followed by disclosure or wire drift fails.
- **ACC-A48-002** covers CTR-A48-002. In isolated multi-writer tests, pause a protected read before publication, commit each relevant revocation first, then restore the same values. Require no earlier decision to be published, a new epoch and a fresh decision. Any stale release or reused decision fails.
- **ACC-A48-003** covers CTR-A48-003. Exercise two isolated Domains, wrong-actor and replay controls, a corroborated probe and failed audit. Require redacted results confirming only the original decision. Fail on any unbound proof or enumerable read.
- **ACC-A48-004** covers CTR-A48-004. Inspect isolated managed and legacy births and concurrent escalation. Require one lawful transition with its original receipt. Fail on any unauthorized upgrade, extra question or notification, or lost existing exit.

Independent review and authorized acceptance must cover this whole successor with Product V14. Keep the paired predecessor links and local authority map atomic at acceptance. Until a compatible implementation authority has also been accepted into main, implementation remains blocked. A rollback disables new admissions and retains prior audits, generations, original command receipts and unresolved obligations.

## Preserved Architecture v0.4.7 body

# SVC_WORKFLOW_ARCHITECTURE_V0_4_7 — accepted whole-authority successor

**Accepted whole-authority successor.** Root acceptance under the user-delegated authority, recorded in `ROOT_OWNER_ACCEPTANCE.json` (SHA-256 `f9fd9a3e8d5578dc9a1a309c0290f975fff8bb68861c3644eb02166616d572a4`), binds reviewed semantic heads Svc `39587c33c8bcf26ad5689127f5c92a6abc8b562e` and Core `ac83fe5cea3701eb9436f74d1b5f6ed0013256a9`. This lifecycle-only transaction records accepted status and reciprocal direct-predecessor links; the reviewed semantics are unchanged. This Product/Architecture authority retains `implementation_authority: none` and `production_apply_authority: none`; it does not authorize production apply, migration execution, deployment, runtime changes, or A75 mutation. The carried predecessor text below is preserved as historical authority and rationale.

## Architecture V0.4.7 bounded successor delta

This whole successor preserves Architecture V0.4.6 except the exact DEC-ARCH-005 / CTR-ARCH-008 / ACC-ARCH-008 exception stated in this delta and the corresponding amended clauses in the carried body. The existing transition command may append an immutable Context revision only for a managed INTAKE ADVANCE/RETURN entering a Definition-declared gated TASK with a Svc-verified real producer binding. All normal transition identity, authorization, CAS, receipt, immutable Submission, and one-Event/version rules continue. Event `context_revision_id` remains bound to the source revision; only EventData adds actual `previousContextRevisionId` and `newContextRevisionId` when the new effective Context differs. No new fact family, permission, command, Event, or general Context editing route is introduced. Production authority remains none.

## Complete predecessor body carried forward from `SVC_WORKFLOW_ARCHITECTURE_V0_4_6`

# SVC_WORKFLOW_ARCHITECTURE_V0_4_6 — accepted whole-authority successor

Accepted whole-authority successor. Root acceptance under the user-delegated authority, recorded in `ROOT_OWNER_ACCEPTANCE.json` (SHA-256 `43eef302fb86cf131106fd6d39c0e338abc0acf9f14fb0210a5e51918d91448e`), binds the independently reviewed semantic heads Svc `b115c0641e4c2b6b965a6a3cd24252734754c14f` and Core `0629858c08029ebcaed39b012b4c4a2a2a8078fb`. This lifecycle-only transaction records acceptance and reciprocal predecessor links. Accepted governing Specs with `implementation_authority: contracts` authorize later source implementation within their Contracts once present in its base; Product, Architecture, and Storage authority retain `implementation_authority: none`. Production apply, migration execution, deployment, and A75 mutation remain unauthorized. It carries forward the predecessor contracts with the explicitly stated bounded additions below; the predecessor source remains unchanged.

## Bounded contract delta

Retain CTR-ARCH-041's no wait writer/ledger/timer/outbox/work identity, CTR-ARCH-042's existing authorized current-read visibility, and CTR-ARCH-043's live readiness recomputation. The five proposed Owner-obligation relations record immutable approval, responsibility, effect, and causal lineage facts; they are not prerequisite WAIT state or Scheduler projection. The narrow managed relation/effect GET is limited to the existing authorized current Owner/assignee read audience. It does not expand timeline/history, generic instance detail, or global Scheduler visibility.

The existing `DEFINITION_PUBLISH` route remains the only policy publication seam. Its successful opted-in publication has zero runtime workflow Events and links the actual completed receipt to the immutable approval. The opted-in publish receipt, approval relation, and Version publication must be composed in one transaction. Preserve the actual opaque authorization mapping (`definition_not_found` 404 for the mapped permission/disabled/not-found class; direct `NotDomainOwner` 403); no new publish event/API is introduced.

CTR-ARCH-044 remains intact for `CREATE_AND_BIND_GOVERNANCE_CHILD`; its exact two-Event guard is narrowly extended to `AUTO_CREATE_AND_BIND_OWNER_INTAKE` for the same real child `INSTANCE_CREATED` plus source `GOVERNANCE_CHILD_BOUND` pair, one actual receipt, and one named composite integrity exception. No other cross-Instance command gains multi-Event authority. The opted-in Assistance request writes its INTAKE responsibility in the existing request transaction, then the new `AUTO_CREATE_AND_BIND_OWNER_INTAKE` command commits the exact two GCR Events under one actual receipt. The child terminal transaction writes REVIEW responsibility; separate `AUTO_CREATE_OWNER_REVIEW` birth commits exactly one `INSTANCE_CREATED` Event and is not a GCR child. All governed ordinary create, resolve, escalation, transition, return, replacement, and cancellation actions reuse their existing named command/receipt/Event behavior; no wrapper receipt/Event is added. Only the two named AUTO commands are new business command types. Deterministic non-2xx receipts remain valid with zero business facts; UNKNOWN remains distinct.

Svc-owned effect/readback and STOP guards validate the actual current Owner/assignee, trusted managed visit, receipt, pinned target, leaf, and late node-readiness facts. Use actual WAE at-most-three-per-Visit, Svc at-most-three RETURN Events per edge, and a published acyclic ADVANCE DAG for the finite bound. Owner replacement fences old-Owner writes and records `OWNER_CHANGED_UNSUPPORTED`; it never reassigns a Visit or resets identity/budget. The exact five relation fields/keys/FKs, publication transaction composition, command matrix and migration invariants are specified in the paired Svc Spec and Storage V0.3.

The managed REVIEW route uses only the exact closed service-owned `currentNode.reviewAdmission` projection and same-caller source detail read; it bypasses the inherited DELIVERED/OUTSTANDING gate only for that trusted opted-in REVIEW node, while legacy review keeps that gate. Ordinary-create source CAS is sourced once from the real Assistance detail response and independently rechecked by Svc. A gated TASK may be entered only when its real supplier binding is validated in the same atomic Context-plus-transition transaction; WAITING remains non-dispatchable. If Owner replacement wins before intake materialization, it stops the existing unique INTAKE responsibility without inventing a managed Instance ID. These clauses are explicit narrow successors; CTR-ARCH-041/042/043 remain effective as stated above.

Paired authority reference: `SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V1 §§2–11; preserves CTR-ARCH-041..045 except the explicitly named lifecycle/read/effect clauses above`. No tests or runtime conformance are claimed.

## Complete predecessor body carried forward verbatim

# SVC_WORKFLOW_ARCHITECTURE_V0_4_5 — Exact create-bind event pair

This accepted whole-authority successor preserves the complete accepted
Architecture V0_4_4 body below. It adds the only bounded exception to the
single-command Event rule: the already-authorized atomic governance-child
create-and-bind operation commits the exact two-Instance Event pair under one
real command receipt. All other command, activation, readiness, and delivery
semantics remain unchanged. V0_4_4 remained current until acceptance recorded
its reciprocal successor backlink below.

## WPOA-V2 — Atomic create-bind facts and malformed-reference UNKNOWN

### CTR-ARCH-044 — One exact cross-Instance command pair

The named `CREATE_AND_BIND_GOVERNANCE_CHILD` command is the sole additional
cross-Instance Event exception. A completed successful 2xx receipt MUST commit
exactly one child `INSTANCE_CREATED` Event at child version 1 and exactly one
source `GOVERNANCE_CHILD_BOUND` Event at source version +1. Both carry the
receipt's actual command ID, belong to distinct same-Domain Instances, and are
committed with the child, activation, GCR binding, response and receipt
atomically. A completed deterministic non-2xx receipt MUST commit zero
business Events or child/source/activation/binding facts and retain existing
failure-receipt replay. Inflight/PROCESSING and abort behavior otherwise
retain existing receipt semantics; no partial pair or business facts may
commit as a successful result. Proposed PostgreSQL Storage Contract V0.2
defines this receipt-state matrix and MUST validate it both on receipt
completion and Event mutation, serializing on the actual command receipt row
before cardinality reads. A deferred count check alone is insufficient. The
rule MUST preserve the former global at-most-one Event behavior for every
other command under concurrency and preserve the independently specified
`ONE_TIME_MIGRATE` pair unchanged. This authorizes no additional
cross-Instance writes, receipts, or component commands.

The required forward integrity migration MUST validate existing Events before
changing enforcement, preserve all immutable rows and stable IDs, and fail
closed on pre-existing violations. No physical or logical history deletion is
authorized. A rollback MUST NOT remove or rewrite a committed pair; restoring
the former global unique index is permitted only when it can be installed
without error and without deleting history. If pairs exist, rollback through
that index is rejected and the service remains on the pair-aware constraint.
Every direct command-to-Event reader MUST handle the exact pair for this
command and retain its existing result for other command types.

### CTR-ARCH-045 — Missing prerequisite coordinates

The existing readiness DTO remains unchanged for `READY`, `WAITING`, `CLOSED`,
and identified-reference `UNKNOWN`: each carries all three actual
`sourceInstanceId`, `sourceDefinitionVersionId`, and `transitionId` UUIDs. Only
`UNKNOWN / LINEAGE_INCONSISTENT` may omit that coordinate triple, and then it
MUST omit all three fields. No partial triple, null, placeholder, or invented
identifier is permitted. This alternate variant represents persisted missing
Context or unparseable/missing reference coordinates. If the real complete
triple is recoverable, all three actual UUIDs remain present. Database/storage
unavailability continues through the existing transport-error path; it is not
fabricated as an UNKNOWN success response. The READY proof, receipt projection,
and Scheduler's literal READY-only row are unchanged.

## V0_4_5 acceptance boundary

Implementation requires accepted Product V10, Architecture V0_4_5, Storage
Contract V0.2 and Svc prerequisite orchestration V2 in their implementation
bases, then a separate exact-scope mandate. This accepted authority grants no
production apply, merge, migration, or runtime permission.

---

# SVC_WORKFLOW_ARCHITECTURE_V0_4_4 — preserved accepted predecessor body

# SVC_WORKFLOW_ARCHITECTURE_V0_4_4 — workflow prerequisite admission

This accepted whole-authority successor to `SVC_WORKFLOW_ARCHITECTURE_V0_4_3`,
governed by accepted Product Boundary V9, preserves the complete V0_4_3
authority body below, with only the bounded workflow prerequisite admission and
receipt visibility rules in this successor section. The reciprocal lifecycle
transaction supersedes V0_4_3 in this candidate; this accepted candidate
becomes active after merge to main. Architecture implementation authority and
production apply authority remain none.

## WPOA-V1 — Fixed prerequisite admission and bounded readiness receipt

### CTR-ARCH-041 — Admission conjunction

This is the narrow exception to inherited CTR-ARCH-013's exclusive admission
predicate; CTR-ARCH-013 continues to govern raw time due and its raw projection.
The canonical Dispatch Intent and `nextEligibleAt` retain their existing work
identity and time-eligibility meanings. For an
explicitly opted-in immutable Context, the Svc scheduler projection additionally
admits an item only when its fixed `TERMINAL_SUBMISSION` prerequisite evaluates
`READY`. The combined normal dispatch predicate is active Visit + time due + prerequisite READY;
for dependency-free Definitions it remains active Visit + time due. The
existing raw time-only API stays available to its existing consumers and is
never a fallback in the Core readiness-aware poll. The fixed predicate is
computed from immutable Context and existing Instance/Visit/Event/Submission
facts on each normal poll, before pagination. It creates no wait writer,
ledger, timer, outbox, or new work identity.

A valid exact terminal Event/Submission proof takes precedence over later
archival of the source; archive cannot erase immutable proof. Without valid
proof, an irreversible source end before the selected transition is
`CLOSED`; unavailable or inconsistent evidence is `UNKNOWN`. These states
remain readable and cause no attempt. No automatic recovery is promised.

### CTR-ARCH-042 — Exact bounded receipt projection

At opted-in ordinary or GCR creation, the current dependent-Domain Owner must
have fresh existing visibility to the exact same-Domain source Instance.
Readiness may expose only its closed typed status/reason, `sourceInstanceId`,
`sourceDefinitionVersionId`, and actual Submission, Event, transition IDs and
digest to a currently authorized dependent reader who is the current assignee
or current Domain Owner. This is a bounded explicit
same-Domain permission; it does not grant source payload/history/Context,
general source read, UUID-based authority, a role, scope, or Grant. The global
scheduler receives only readiness status and existing due-work coordinates.
Current cross-Domain restrictions remain unchanged.

### CTR-ARCH-043 — Single evaluation and pre-plan checks

Svc is authoritative for readiness and time admission in each ready-page
query. Core performs its existing fresh pre-plan check of the exact dependent
Visit/assignee tuple, configured runtime binding, Domain enablement, and current
authorization before WEC planning. The exact upstream terminal proof is
immutable and cannot be revoked by later source archive; no second Core
readiness truth or lease is needed. Any failed dependent tuple/config/Domain/
authorization check yields zero new attempt and no Router call.


## Concurrent Architecture candidate gate

A separate unmerged remote branch
`docs/instance-collaboration-authority-v1@183c85c8766e6fc0b3451820f0be7fda16b4afe6` currently proposes
`SVC_WORKFLOW_ARCHITECTURE_V0_4_2`, also as a whole successor of V0_4_1.
It is not accepted authority and is not modified by this candidate.

Exactly one acceptance order is lawful:

1. if V0_4_2 is accepted first, this candidate must be regenerated as a
   byte-complete successor of accepted V0_4_2, preserving its collaboration
   exception, before review/acceptance;
2. if this V0_4_3 is accepted first, the collaboration candidate must be
   regenerated and renumbered as the next whole successor of V0_4_3.

No review or Owner approval of one candidate accepts, composes, supersedes, or
disposes the other. Silent partial composition is forbidden.

## Active-Agent discovery exception: AAD-V0

### AAD-V0.1 — Canonical current-executor relation

For the global list only, current executor type is derived from the exact
current Visit assignee Principal in the same read snapshot:

```text
current Instance
  -> exact current Node Visit
  -> exact assignee Principal
  -> principal_type HUMAN | AGENT
```

This relation is owned by svc-workflow. It is not inferred from Agent session,
display name, external reference, title, metadata, activation, eligibility,
execution class, node key, or external runtime state. SERVICE is not an
executor value. A Terminal node has no current executor.

### AAD-V0.2 — Product ACTIVE and exact HR V0 predicate

For this exception, product ACTIVE is exactly:

```text
cancelled = false
AND archived_at IS NULL
AND current node type is not TERMINAL
```

The split wire expression is exactly:

```text
lifecycle=active
&status=active
&currentExecutorType=AGENT
```

The existing `lifecycle` and `status` parameters keep their established
independent meanings and defaults. No caller may treat `lifecycle=active`
alone as the dispatch pool.

### AAD-V0.3 — Bounded compatibility exception

V0_4_1 §5.11 and §5.14 continue to make activation-driven delivery the normal
new-model Scheduler path. Product V8 creates one bounded exception: HR V0 may
use the exact AAD-V0.2 global-list result as normal work discovery and may send
only to the exact current owner resolved from that result.

This exception does not make the global list an Activation or Dispatch Intent
feed, does not change activation facts, and does not let any other Scheduler or
Dispatcher scan Workflow Instances for normal work.

### AAD-V0.4 — No hidden dispatchability classifier

The list predicate contains only product ACTIVE plus exact current executor
type. Identity health, runtime presence, Domain enabled state, Definition
future-chain health, test/canary status, quarantine, owner-required disposition,
visibility inference, title/content, activation, eligibility, and external side
effects are not list filters.

An ACTIVE+AGENT row with an invalid current owner is a data or Definition
invariant violation. It remains visible until repaired or lawfully removed from
ACTIVE. Failed exact owner resolution never authorizes a fallback identity or a
send.

### AAD-V0.5 — Single delivery authority mode

Activation-driven normal delivery and HR V0 list-driven delivery are two
mutually exclusive production delivery-authority modes for one environment.
They must not concurrently consume work.

Activating HR V0 requires durable operational evidence that activation-driven
normal delivery is stopped and cannot admit new sends for that environment.
Activating activation-driven delivery requires HR V0 normal delivery to be
stopped. Mode transition is serialized through the existing production
mutation/runtime lane and independently authorized; this Architecture adds no
Workflow field, lease, claim, tombstone, consumption key, dispatch ledger, or
retry engine.

Read-only diagnostic use of either surface may coexist. Only delivery authority
is exclusive. An outcome-unknown send is never replayed under the other mode.

### AAD-V0.6 — Exact current-owner delivery boundary

For each returned row, HR passes
`current_assignee_principal_id` to the accepted exact Principal-to-Agent
resolver. A successful canonical enabled Agent resolution may be delivered
through the accepted Agent Session Messaging path using trusted
`workflow_execution` origin metadata bound to the exact
`workflowInstanceId` and `nodeVisitId`. The executor acts with its own
credential and grants.

This Architecture adds no transition authority. HR does not impersonate the
executor, fabricate completion, or use the source Agent credential in the
target run.

### AAD-V0.7 — Production data invariant

Before HR V0 delivery activation, the complete paginated ACTIVE+AGENT set must
equal the independently frozen canonical dispatchable-Agent ledger:

```text
HR_FALSE_POSITIVE_COUNT=0
HR_FALSE_NEGATIVE_COUNT=0
HR_VISIBLE_SET_EQUALS_CANONICAL_DISPATCHABLE_AGENT_SET=YES
```

Invalid/historical rows must be repaired, normalized, cancelled, archived, or
terminalized under their own accepted authorities. Adding a query filter to
make the counts pass is forbidden.

Post-snapshot new ACTIVE rows are audited separately and cannot be silently
added to an earlier frozen denominator.

### AAD-V0.8 — Authority and gate separation

Architecture acceptance grants no implementation or production authority.
Required downstream authorities are:

1. accepted svc-workflow implementation Spec for the canonical projection and
   server-side filter;
2. accepted dsh-agent-core Broker companion for transparent pass-through;
3. independently reviewed implementation heads;
4. separate merge, deployment, cleanup, data-invariant, runtime-mode, and real
   dispatch gates.

## AAD-V0 contracts

### CTR-AAD-001 — Same-snapshot canonical derivation

The server derives nullable `current_executor_type` only from the exact current
Visit assignee Principal within the list snapshot. Its only non-null values are
HUMAN and AGENT.

### CTR-AAD-002 — Exact query composition

HR V0 uses all three filters from AAD-V0.2. Missing any one of them is not an
equivalent query.

### CTR-AAD-003 — Transparent Broker

The Broker may expose and forward `currentExecutorType` and return
`current_executor_type` verbatim. It does not derive, filter, classify,
resolve, cache, or map executor semantics.

### CTR-AAD-004 — No local compatibility authority

Session IDs, display names, legacy external references, canonical-agent
successor enrichment, or historical assignee IDs never become business
ownership authority.

### CTR-AAD-005 — Invariant defects stay visible

Server projection is not permitted to suppress an ACTIVE AGENT merely because
external identity resolution, runtime validation, Domain state, or future-chain
validation fails.

### CTR-AAD-006 — Exclusive delivery modes

No environment may have activation-driven normal delivery and HR V0 list-driven
normal delivery active concurrently. Exact activation/stop evidence and the
shared runtime lane are acceptance requirements, not list filters.

### CTR-AAD-007 — Exact-set production acceptance

Production activation requires complete, cursor-exhausted API and canonical DB
sets, a frozen denominator plus separately recorded new rows, and exact
zero-difference comparison.

### CTR-AAD-008 — No product/data mutation

This candidate performs no data cleanup, Definition repair, identity migration,
Workflow transition, role/grant change, deployment, or runtime mode switch.

## AAD-V0 acceptance

### ACC-AAD-001 — Query truth table

Required evidence covers HUMAN, AGENT, cancelled, archived, terminal, invalid
enum, cursor boundaries, and same-snapshot concurrent-change behavior. The
three-filter result equals the DB relation exactly.

### ACC-AAD-002 — No inference

Static and behavioral evidence proves no title, metadata, session, display
name, external reference, activation, eligibility, execution-class, or external
identity source participates in executor derivation.

### ACC-AAD-003 — Compatibility

With the new parameter absent, existing list authorization, fields, ordering,
pagination, lifecycle/status semantics, error envelope, and diagnostic behavior
remain compatible.

### ACC-AAD-004 — Broker equality

Wire capture proves the Broker forwards the input and output without local
classification or semantic transformation.

### ACC-AAD-005 — False-positive/negative closure

After separately authorized instance cleanup/repair, a complete real HR query
and independent DB ledger comparison prove both false counts are zero. One
fresh legal Agent-owned instance then completes HR fetch, exact owner
resolution, one accepted send, target execution, transition, and persisted
readback under separate production authority.

### ACC-AAD-006 — Delivery-mode exclusion

Operational evidence proves only one normal delivery authority is active, the
other cannot admit sends, and an outcome-unknown receipt is not replayed across
the mode boundary.

### ACC-AAD-007 — Concurrent-candidate lifecycle safety

Fresh branch/authority census proves the candidate is a whole successor of the
currently accepted Architecture and preserves every separately accepted
intervening exception. Any V0_4_2/V0_4_3 ordering drift stops acceptance.

## AAD-V0 rejected alternatives

- Client-side HUMAN/AGENT inference or filtering: duplicates svc-workflow
  semantics and creates drift.
- A stored executor field or compatibility mapping: introduces a second
  authority.
- A broader dispatchability/readiness classifier: exceeds Product V8.
- Concurrent activation and HR list dispatch: permits duplicate delivery.
- Filtering invalid owners from discovery: hides invariant violations.
- Reusing the historical V5-bound dispatchability proposal: stale and expressly
  rejected by Product V8.
- Treating an Architecture or Spec acceptance as cleanup/deploy authority:
  violates gate separation.

## Complete accepted V0_4_1 baseline restatement

---
authority_id: SVC_WORKFLOW_ARCHITECTURE_V0_4_1
status: accepted
authority_kind: architecture
owning_repository: mayf3/svc-workflow
implementation_authority: none
production_apply_authority: none
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V7
supersedes:
  - SVC_WORKFLOW_ARCHITECTURE_V0_4_0
superseded_by: null
owners:
  - mayf3
accepted_by: mayf3
accepted_date: 2026-09-06
accepted_reviewed_spec_commit: 0a85e909572d92dfe90c5a925f817ee2182336f4
acceptance_review_verdict: PASS
acceptance_record: docs/reports/WORKFLOW_CANONICAL_IDENTITY_AUTHORITY_ACCEPTANCE_V1.md
owner_acceptance_attachment_sha256: 0899cec0aa54725fedc3f130a686fb6331728ac0f8bb09d3bfce5b8139cd822b
---

# SVC_WORKFLOW_ARCHITECTURE_V0_4_1 — proposed identity-only bounded successor

This is a whole-authority candidate, not an accepted change. It contains the complete predecessor body below so no reader-side composition across files is required. Predecessor lifecycle, PR state, source observations, reviewed-head records and old version labels in that reproduced body remain historical provenance only; they do not accept this candidate. Its substantive baseline obligations are fully restated here, with the sole explicit WACI exception above/below governing the exact frozen scope. Outside that scope the baseline obligations remain unchanged. The predecessor remains accepted and the repository authority map is unchanged until a separate Owner exact-head acceptance and atomic lifecycle transaction.

Predecessor source: SVC_WORKFLOW_ARCHITECTURE_V0_4_0 at e297ff1f3913133058d97bb30bcf8f63b3e137f9; file SHA256 45040e43e9a1ce9335a1a239178144f2c7ca5f9de52ed0f0ee177cefd85ac0cd.

## Identity-only exception: WACI-V1

The Owner instruction on 2026-09-06 is to keep previous business behavior, including choosing canonical personnel per creation. Fresh evidence shows 9 affected Legacy versions use INSTANCE_INPUT_PRINCIPAL and 2 use multiple ADVANCE choices. Converting them to model3 would change owner/branch semantics. This candidate therefore chooses a finite identity-only exception rather than a graph-model conversion.

The exact source scope is docs/evidence/workflow-canonical-identity-reconciliation-v1/scope.json, SHA256 99e35b9b64275787e8516d7df4cefa7e147e6a940b68e3b69c4c89652b1338c0:203 observed Instance/Visit/version tuples,55 affected published source versions,69 total inspection versions. This is an upper bound and observation, never a count-forcing selection rule. No runtime discovery may widen it. Newly discovered work is classified and held for a separately reviewed exact-scope authority change; it is never silently added to this exception.

DEC-WACI-001 (proposed, Owner mayf3): preserve workflow behavior while replacing provably equivalent stale Principal references in a one-time exact plan. Names, normalized agent IDs and intuition are not identity evidence. Auth owns the exact Principal/agent_id/type/status relation and Agent Definition owns exact enabled Agent existence.

CTR-WACI-001 — The only additional Legacy intake permitted is through exact identity-corrected successor versions of this frozen source set, and only after the complete paired source/instance plan is reviewed. These versions retain semantic_model_version1, graph topology, node and transition keys/types/order, ADVANCE/RETURN choices, submission schemas, context/revise semantics, and per-creation personnel selection. Only exact identity-bearing values and explicit reconciliation provenance may differ. No other new Legacy definition, semantic change, template family or arbitrary runtime replacement is authorized. Ordinary unrelated new traffic remains model3. This finite exception is the sole WACI-specific departure from the predecessor no-new-Legacy-intake rule; it is not a general Legacy authoring mode.

CTR-WACI-002 — Published predecessors remain immutable and must be deprecated atomically with activating their approved corrected successors. Every still-published affected predecessor is addressed; correcting only the newest version is insufficient. Callers select the corrected source via existing Definition lifecycle/catalog surfaces and audited source configuration changes, not a hidden mutable Principal remapper. Owner fields still accept per-creation exact canonical Principal selection with their original role meaning; no fixed-person specialization, new default person or topology simplification is implied.

CTR-WACI-003 — Current work whose current or future reachable assignment needs reconciliation may move only by an exact preassigned identity-only successor Instance of the same model1 and business node, bound to the approved corrected DefinitionVersion and a new Context fact. The original Instance's Definition/model, Context rows, Visits, Submissions, Events, Receipts and attribution are never rewritten. The source is closed for further business writes by an immutable migration lineage/closure fact in the same transaction that creates the successor, target Visit, dedicated Events, Receipt and audit. This changes neither existing ordinary assignment semantics nor existing CTO/fleet exceptions. Original source history remains readable and visibly links to its successor; it must not be disguised as successful completion or cancellation of the business task.

CTR-WACI-004 — The successor preserves exact current business position, all context business values, creator provenance, artifact bindings and relevant prior submission/RETURN evidence. Only mechanically proven identity-valued Context or per-instance owner fields may change in the new snapshot, with old/new path/value evidence. A successor that loses a required upstream submission, RETURN reference, revision capability, permission, branch choice or business invariant is ineligible. The child must freeze an executable preservation model before implementation; resemblance of graphs is not proof.

CTR-WACI-005 — All changes remain exact-plan, append-only, fail-closed and atomic. No fuzzy pair selection, arbitrary OLD/NEW flags, generic migration service, second Principal identity store, same-Visit owner update, original Instance rebind, completed-task reactivation, Auth/client/Grant rewrite or HR proxy transition. Invalid and unprovable assignments stay explicitly classified no-send; no automatic cancellation/archive/deletion follows from an identity failure. Domain authority transfer is not implied by identity equivalence; any required exact least-privilege Domain tuple change must be listed and independently authorized in the child, with no global role changes.

CTR-WACI-006 — Acceptance of this parent selects only the finite semantic exception. It grants no implementation or production permission itself. A separately accepted implementation child must close graph/context/history compatibility, target bound plan, failure/replay/recovery, tests and actual HR acceptance. No accepted-looking metadata, plan, audit or deployment receipt alone satisfies the full Goal. Native Owner authentication and actual new semantic exact-head acceptance remain gates; routine work already authorized by the Goal is not a reason for repeated Owner orchestration.

CTR-WACI-007 — Bounded source evidence exception. Only a source/successor pair in the accepted frozen WACI plan may expose sealed source Visits, Submissions and Context revisions to its successor. Ancestor depth is exactly one; the source must not itself be a successor, and neither endpoint may be reused in another migration. Both Instances belong to the same Domain, with an exact node-key correspondence. This explicitly replaces the retained same-Instance-only RETURN-reference rule for typed WACI source evidence only. Ordinary Event foreign-key references still belong to the Event's own Instance. Old UUIDs are retained as origin-bearing evidence, never relabeled as successor facts. Lineage does not grant access: source evidence through the successor requires the actual actor to have current full successor visibility under the existing Domain Owner, current-assignee, or creator-on-DRAFT predicate, and the Domain to be enabled. Historical-participant-only visibility, unrelated actors, disabled Domains and unrelated source facts do not qualify. The implementation child must define sealed membership, replay validation and the same predicates for read and command use.

CTR-WACI-008 — Bounded creator stewardship and business reference. The successor's created_by_principal_id is the exact currently valid original creator, or the proved canonical successor of that same creator fixed in the accepted per-Instance plan. The operator is never substituted. This is an explicit per-Instance transfer of creator stewardship, including creator-only revise after RETURN to DRAFT; equivalence evidence alone does not authorize it before acceptance. Original source creator attribution remains immutable, and migration actor/provenance remain separate. Within the frozen203 scope, this exception may cover only the exact53 observed overlaps with the historical99 protected draft tuples when individually eligible; it expressly replaces the historical no-successor restriction for those approved overlap tuples alone and leaves all99 source rows immutable. Missing creator proof blocks that row. The original external_reference remains uniquely owned by the source row; the successor stores NULL and exposes a typed inherited business-reference projection pointing to that source and its one successor. Lookup by external reference returns the original identity and explicit closure/successor linkage. It cannot silently redirect commands, create a second reference owner, or free the original uniqueness reservation.

CTR-WACI-009 — Canonical assignment admission. Retaining per-create personnel choice means choice among currently valid canonical identities. Before an affected corrected source accepts identity-bearing configuration or a command persists any Agent assignment or personnel Context value, Workflow must obtain fresh authoritative exact Principal/type/status/cardinality and Agent existence/enabled validation. Dispatch-time rejection alone does not satisfy this obligation. Direct creation, revise, revise-and-transition, future transitions and administrative assignment-producing paths must not bypass it. Missing, disabled, ambiguous or unavailable validation commits no new assignment or Context value. The owning Auth/dsh authorities and actual backend caller authorization must exist before implementation; this parent does not supply a new service identity, Grant, HR impersonation or external endpoint authority.

CTR-WACI-010 — Exact unresolved-source intake hold. The two frozen published versions 9b07afc4-d3a2-456d-8b96-13fdffbaf995 (agent_self_task_v1 version1) and e01d1f3a-661b-468f-9eda-0506abaa5c0b (idea_pool_v1 version2) contain Auth-missing fixed identities ...0020/...0030 with no proved successor. Under the separately accepted child and audited exact plan, they may be deprecated without a replacement version, with a durable SOURCE_IDENTITY_UNRESOLVED disposition and no new intake. This is the sole exception to CTR-WACI-002's paired activation rule. Their graphs, all current tasks and historical facts remain intact; no cancellation, completion, archival, replacement owner, auto-redirect or silent fallback is authorized. Existing assignments remain explicitly classified/no-send where unresolved. This preserves business records while preventing more invalid assignments; it does not mean the affected real work is obsolete or the overall Goal is complete. Reopening intake or selecting replacement owners requires exact proved equivalence or separately accepted business authority. No other source version may use this hold exception. Source hold acceptance must be explicit in the final Owner packet.

ACC-WACI-008 verifies CTR-010 by exact two-version disposition, deprecation receipt and new-create denial, unchanged source graphs/current task facts, no fallback, no guessed owner and an explicit unresolved-work census that prevents premature completion.

ACC-WACI-005 verifies CTR-007 with exact one-level sealed membership, same-Domain/node relations, actual successor full-visibility predicates, a same-lineage unauthorized denial, typed old-fact identifiers and deterministic replay. Ordinary cross-Instance Event references continue to fail.
ACC-WACI-006 verifies CTR-008 with creator/draft/RETURN inventory, every historical99 overlap disposition, immutable source creator values, separate operator audit, creator-only revise after RETURN, inherited reference lookup and duplicate external-reference denial.
ACC-WACI-007 verifies CTR-009 with negative identity inputs through every affected assignment-producing surface, resolver unavailability with zero persisted business delta, different valid personnel choices and exact external authorization evidence.

ACC-WACI-001 verifies CTR-001/002 using before/after graph/schema digests and every owner-input/multiple-ADVANCE case; changing personnel flexibility or business branch choices fails.
ACC-WACI-002 verifies CTR-003/004 with current-node, Context, upstream Submission, RETURN and revision traces plus immutable source-row digests. Unavailable or guessed history linkage fails.
ACC-WACI-003 verifies CTR-005 on wrong/missing/disabled/duplicate mapping, plan drift, excluded identity, concurrent transition and every mutation failure. All failures commit zero business writes; no scope expansion occurs.
ACC-WACI-004 verifies CTR-006 by exact source/authority/plan/review and runtime evidence. Completion requires all current work classified,100% valid canonical resolution,canonical future sources/new-instance proof and normal HR>=3 real items across>=2Domains and>=2Agents with self-read/self-transition,zero duplicate/fallback,and health.

The new CTR-WACI identifiers own these selected exceptions; historical predecessor Contract IDs keep their historical meaning under their original authority. Whole-authority lifecycle transition must replace the predecessor atomically with backlinks and local authority map only after exact-head acceptance. No such lifecycle action is performed in this proposal.

## Complete baseline restatement (historical source labels retained)

# svc-workflow Serial Visit-Activation Architecture v0.4.0

## 1. Goal and lifecycle

This document is the complete Owner-accepted core Architecture for the V6
Product Direction. It is a whole-authority successor to
SVC_WORKFLOW_ARCHITECTURE_V0_3_1, not a partial patch and not an instruction
to compose selected paragraphs from both versions.

~~~text
AUTHORITY_ID = SVC_WORKFLOW_ARCHITECTURE_V0_4_0
STATUS = accepted
ARCHITECTURE_ACTION = SUPERSEDE
WHOLE_AUTHORITY_SUPERSESSION = YES
SUPERSEDES = SVC_WORKFLOW_ARCHITECTURE_V0_3_1
GOVERNED_BY = SVC_WORKFLOW_PRODUCT_BOUNDARY_V6
IMPLEMENTATION_AUTHORITY = none
PRODUCTION_APPLY_AUTHORITY = none
PARTIAL_SUPERSESSION = NONE
~~~

V0.4.0 is Owner-accepted on the PR branch and remains non-active repository
authority until this lifecycle-only final accepted candidate is independently
rechecked and merged to `main`. The authorized atomic acceptance transaction
has marked v0.4.0 accepted, marked v0.3.1 superseded with its backlink, and
switched `.agents/local/README.md` to v0.4.0 in the same docs-only change.
While unmerged it does not authorize implementation, schema changes,
migration, deployment, dispatch cutover, production apply, or work in another
repository.

The Goal is to preserve the reusable serial kernel, Domain isolation,
immutable workflow facts, deterministic Transition authority, idempotency,
audit, recovery, and compatibility boundaries of v0.3.1 while replacing its
Legacy-only node and work-discovery model with the explicit V6
Visit-activation model for new traffic.

## 2. Scope and non-goals

### 2.1 In scope

This Architecture defines:

- one explicit immutable semantic-model discriminator for Definition Versions
  and Instances;
- the Legacy and V6 new-traffic semantic-model boundary;
- Domain, Principal, Definition, Context, Instance, Node Visit, Submission,
  Event, Receipt, audit, and projection invariants;
- TASK and TERMINAL node semantics, deterministic serial graph rules, and
  Human/Agent TASK owner resolution;
- Node Visit as the only runtime work identity;
- exactly one canonical Human Work Item or Dispatch Intent for each active
  non-terminal TASK Visit;
- the immutable activation facts and rebuildable active/closed and
  nextEligibleAt projections;
- create, Transition, RETURN, graph TERMINATE, Cancel, Archive, administrative
  move/terminate, wake, repair, and one-time migration transaction boundaries;
- idempotency, retry, timeout, outcome_unknown, and attempt-scoped lease
  separation;
- activation-driven bounded delivery and recovery-only periodic scans;
- replay, rebuild, repair, event, fact, and projection integrity;
- a one-way new-traffic barrier with bounded Legacy drain, exact one-time
  migration, manual termination, historical replay, containment, and rollback;
- the exact relationship to v0.3.2, accepted child Specs, legacy implementation
  contracts, current list/worklist/HTTP compatibility, and external
  interoperability authority.

### 2.2 Explicit non-goals

This Architecture does not define or authorize:

- parallel nodes, dynamic forward branching, claim/pull, reassignment,
  handoff, delegation, WAIT_EVENT, WAIT_TIMER, HUMAN_TASK, AGENT_TASK,
  SERVICE_TASK, SLA orchestration, arbitrary script guards, or built-in LLM
  execution;
- a generic Scheduler, Dispatcher, Agent mapping, Session, message transport,
  fairness, priority, quota, retry policy, resource manager, event platform,
  Kafka platform, generic Outbox platform, or Operator;
- a second Scheduler wait field, wait status, blocked-reason predicate,
  business-node convention, or lease-backed workflow state;
- new Product Direction permissions, role grants, credentials, identity
  linkage, trust boundaries, cross-Domain authority, or cross-repository
  permission;
- an endpoint, table name, index, DDL encoding, timestamp precision,
  delivery transport, deployment release, production barrier coordinate, or
  migration plan;
- modification, acceptance, implementation, or lifecycle control of any
  dsh-agent-core authority or PR;
- a direct product-code implementation Spec.

Upper-layer Todo, Requirement, Article, Campaign, task label, priority, and
business objects remain outside svc-workflow. Workflow Context is bounded
workflow input, not an upper-layer database.

## 3. Authority and exact coordinates

~~~text
REPOSITORY = mayf3/svc-workflow
AUTHORING_BASE_REF = github/main
AUTHORING_BASE_COMMIT = efdfb7e1a0e6a381b2ab000d48f842991d5c0bb6
ACTIVE_PRODUCT_DIRECTION = SVC_WORKFLOW_PRODUCT_BOUNDARY_V6
ACTIVE_PRODUCT_DIRECTION_ACCEPTED_HEAD = e9f13ace910b2b35037ac62e4d33c9305979ae4e
ACTIVE_PRODUCT_DIRECTION_MAIN_MERGE = efdfb7e1a0e6a381b2ab000d48f842991d5c0bb6
ACTIVE_PRODUCT_DIRECTION_BLOB = fecca7168b8a9e043664842cd92557fd09615c82
CURRENT_PRIMARY_ARCHITECTURE = SVC_WORKFLOW_ARCHITECTURE_V0_3_1
CURRENT_PRIMARY_ARCHITECTURE_BLOB = 98c78dcc8d07fb5b4148860962be080ddac2d182
RETAINED_REFINEMENT = SVC_WORKFLOW_ARCHITECTURE_V0_3_2
RETAINED_REFINEMENT_BLOB = eaa256cbcdf655a1fde72e85aafb12b0a2767648
PREFLIGHT_MODE = SUPERSEDE
IMPLEMENTATION_ALLOWED = NO
~~~

Authority precedence is V6 Product Direction, then the accepted primary
Architecture and compatible refinements, then accepted governing child Specs,
then descriptive code, schemas, tests, runtime, and operations.

### 3.1 Whole-supersession boundary

If accepted through a later lifecycle transaction, v0.4.0 replaces all
v0.3.1 Architecture meaning for new authority. It restates the reusable
v0.3.1 kernel here and does not require a reader to consult v0.3.1 to
understand new implementation obligations. v0.3.1 remains historical
authority for revisions and Legacy facts created while it governed.

SVC_WORKFLOW_ARCHITECTURE_V0_3_2 remains unchanged and separately effective
for Cancel and Archive. This Architecture incorporates its meaning without
editing or superseding that file. The only new-model extension is that Cancel
and every other current-work closure must close the current canonical
activation in the same transaction.

### 3.2 Accepted child and legacy authority relations

| Authority | Exact base object | Relationship under v0.4.0 |
|---|---|---|
| SVC_WORKFLOW_GLOBAL_WORKFLOW_READER_V1 | a6944973ff8010fdb3ba338ce06143df0d8b3ffc | retain the current route gate, role compatibility, wire/error/pagination meaning, and no-write boundary only; it is not a Dispatch Intent feed or permission grant |
| SVC_WORKFLOW_INVALID_RETURN_REFERENCES_HTTP_422_V1 | e86166fec095ac536b8b188d7c6b891eac36c501 | retain HTTP 422 code/detail and aggregate RETURN-reference validation; it does not choose node or activation semantics |
| SVC_WORKFLOW_PRINCIPAL_SUCCESSOR_MIGRATION_V1 | 67bcdf75c13c092efcea092b9b918c413fe12504 | retain the exact bounded Legacy successor exception; it creates no general reassignment or new-model authority |
| AUTH_PRINCIPAL_SELF_PROJECTION_AND_DOMAIN_MEMBERSHIP_V1 | afeee332776391281548f4f7ffecde913880eeef | retain verified token.sub self-projection and Domain-member limits; projection does not grant TASK ownership or global permission |
| v0.3.1 legacy implementation contracts | exact blobs at the authoring base | remain descriptive/implementation authority for their accepted Legacy scope and compatibility history; they cannot authorize VISIT_ACTIVATION_V1 |
| contracts/workflow-http/v1/contract.md | 9d81acb167567d9309846da504af2a5b73b86390 | retain existing wire surfaces until a later accepted implementation Spec explicitly versions or proves compatibility |

The existing legacy contracts include Definition, Create, Transition, Query,
PostgreSQL storage, Admin Recovery, Legacy Import, identity/auth, and internal
HTTP contracts. Their stable legacy meanings remain historical. Any conflict
with this higher Architecture is a future implementation-Spec reconciliation
item, not permission to silently change either side.

The exact legacy contract coordinates inspected for that relation are:

| Base path | Exact blob at efdfb7e1 | v0.4.0 relationship |
|---|---|---|
| docs/contracts/DEFINITION_SERVICE_CONTRACT_V0_1.md | b23ed1340ad26480ae919e56fb25c8e08abeed7a | retain Definition lifecycle/digest/immutability kernel; reconcile new semantic model and graph |
| docs/contracts/WORKFLOW_INSTANCE_CREATE_CONTRACT_V0_1.md | 853dd60c7f62563cb756578fce428216c4ea40c1 | retain create idempotency/atomicity; replace Legacy initial-node/work semantics for new model |
| docs/contracts/WORKFLOW_TRANSITION_CONTRACT_V0_1.md | 7a9a1cb6602d490fa3bbd008fa679ddc40dc4869 | retain serialization/Submission/Visit/Event closure; add activation closure/creation and new graph rules |
| docs/contracts/WORKFLOW_QUERY_CONTRACT_V0_1.md | a24b08ea5f2e7e9c89fb201e55379faa6f9e454d | retain Legacy/query compatibility only; never canonical dispatch feed |
| docs/contracts/POSTGRES_STORAGE_CONTRACT_V0_1.md | aa9e942878305c3e0e1100b7287d8df9747d430e | retain sole-store/constraint/transaction authority; extend only through later implementation Spec |
| docs/contracts/ADMIN_RECOVERY_CONTRACT_V0_1.md | aa4c436548a4662137b6657c71a3728246a2c44b | retain bounded recovery and Visit immutability; add correct activation outcome |
| docs/contracts/LEGACY_IMPORT_CONTRACT_V0_1.md | 88b96c27b84fd0f6bc6a64f3038aa33f2cca05c5 | retain exact Legacy/import history scope; no new-model or barrier bypass authority |
| docs/contracts/IMPLEMENTATION_CONTRACT_V0_1.md | 0618f60248046e7972970a13ca8d0ee8d87c37cd | historical implementation baseline only; does not authorize V6 code |
| docs/contracts/IDENTITY_PROVISIONING_API_V0.md | 0e01a15b28268a2c99871df1f4408ae22ff4f61b | retain bounded Principal projection/provisioning compatibility; no owner-type inference |
| docs/contracts/JWKS_OBO_AUTH_V0.md | 226c2d9e018bd2fa17b9dbf14593f9b1a35aa0d3 | retain verified authentication/actor boundary; no work or global permission grant |
| docs/contracts/INTERNAL_API_CONTRACT_V0_1.md | c76fb8d28de7590f5c8fcaa4cb30dfe428f0ee20 | retain Legacy internal HTTP adapter compatibility scope; no new-model or canonical dispatch feed authority |

The contracts/workflow-http/v1/contract.md wire contract is blob
9d81acb167567d9309846da504af2a5b73b86390 at the base. Its wire objects remain
compatibility authority only until a later accepted implementation Spec maps
every affected surface.

### 3.3 External authority boundary

svc-workflow defines only local interoperability acceptance conditions:

~~~text
PERIODIC_EXTERNAL_RECOVERY = RECONCILER_ONLY
SCHEDULER_MANAGEMENT = SEPARATE_FROM_NORMAL_DISPATCH
EXTERNAL_AUTHORITY_PATH = EXTERNAL_REPOSITORY_CHOICE
DSH_CONSUMER_DESIGN_IN_THIS_ARCHITECTURE = NONE
~~~

dsh-agent-core may satisfy those conditions through PR 87, a replacement
authority, or another locally lawful authority. This repository does not
prescribe that choice and cannot author, accept, amend, split, close, merge,
supersede, or implement an external authority.

## 4. Current State, Observations, Claims, and Evidence

All State in this section is descriptive and bound to exact coordinates.
Descriptive implementation never rewrites the Architecture.

### 4.1 Current State

Unless a State item names a narrower subject, its subject is
mayf3/svc-workflow; as_of_commit is efdfb7e1a0e6a381b2ab000d48f842991d5c0bb6;
the environment is the clean local authoring worktree plus the fetched GitHub
authority ref; and observed_at is 2026-09-01. Each item names its own basis.

- STATE-ARCH-001 — At svc-workflow efdfb7e1, V6 is active and v0.3.1 remains
  the primary Architecture; v0.4.0 does not yet exist. Basis:
  OBS-ARCH-001, OBS-ARCH-002, EVD-ARCH-001.
- STATE-ARCH-002 — v0.3.1 freezes DRAFT, NORMAL, TERMINAL node kinds and has no
  canonical activation or nextEligibleAt. That conflicts with active V6 for
  new traffic. Basis: OBS-ARCH-003, EVD-ARCH-002.
- STATE-ARCH-003 — v0.3.2 adds graph-external Cancel and non-destructive
  Archive, keeps current Visit unchanged on Cancel, and does not alter node
  semantics. Basis: OBS-ARCH-004, EVD-ARCH-003.
- STATE-ARCH-004 — Current source has a descriptive Definition-Version
  semantic_model_version with values 1 Legacy and 2 Minimal. Descriptive
  Minimal permits multiple ADVANCE edges and forbids TERMINATE, so it is not
  V6 VISIT_ACTIVATION_V1 authority. Basis: OBS-ARCH-006, EVD-ARCH-004.
- STATE-ARCH-005 — Current global list is gated by
  GLOBAL_WORKFLOW_READER or legacy GLOBAL_WORKFLOW_COORDINATOR and returns
  Instance summaries; current assigned-to-me reads current Visit/assignee.
  Neither is a canonical activation feed. Basis: OBS-ARCH-007,
  EVD-ARCH-005.
- STATE-ARCH-006 — Current schema/source has no Human Work Item, Dispatch
  Intent, canonical activation, or nextEligibleAt persistence. Basis:
  OBS-ARCH-008, EVD-ARCH-006.
- STATE-ARCH-007 — Phase-2 preflight classifies the change as SUPERSEDE,
  requires this exact successor/path, retains v0.3.2 unchanged, reports no
  child collision and no Owner decision, and forbids implementation. Basis:
  OBS-ARCH-009, EVD-ARCH-007.

### 4.2 Observations

#### OBS-ARCH-001 — Exact repository base

- Subject: mayf3/svc-workflow authority branch.
- Source revision: efdfb7e1a0e6a381b2ab000d48f842991d5c0bb6.
- Environment: fetched GitHub remote plus clean local authoring worktree.
- Observed at: 2026-09-01, Asia/Shanghai authoring session.
- Method: fetch github/main; inspect Git ref, worktrees, changed paths, V6,
  local authority map, and governance lock.
- Result: requested base equals current github/main; authoring branch started
  clean at that commit.
- Provenance: Git objects and repository files at the exact base.

#### OBS-ARCH-002 — Active V6 authority

- Subject: SVC_WORKFLOW_PRODUCT_BOUNDARY_V6.
- Source revision/blob: accepted head e9f13ace; main efdfb7e1; blob
  fecca7168b8a9e043664842cd92557fd09615c82.
- Environment: repository authority documents at the exact authoring base.
- Observed at: 2026-09-01, Asia/Shanghai authoring session.
- Method: complete document inspection.
- Result: V6 freezes TASK or TERMINAL, Human or Agent owner, Node Visit
  identity, exactly one activation, same-transaction server timestamp,
  activation-driven delivery, one-way cutover, bounded Legacy drain, and
  external authority separation.
- Provenance: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V6.md.

#### OBS-ARCH-003 — v0.3.1 reusable kernel and conflict

- Subject: SVC_WORKFLOW_ARCHITECTURE_V0_3_1.
- Source revision/blob: efdfb7e1 /
  98c78dcc8d07fb5b4148860962be080ddac2d182.
- Environment: repository authority documents at the exact authoring base.
- Observed at: 2026-09-01, Asia/Shanghai authoring session.
- Method: complete document inspection.
- Result: it freezes the serial kernel, Domain/Definition/Context/Visit/
  Submission/Event/Receipt model, but new instances begin at DRAFT and no
  activation/wait fact exists.
- Provenance: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_3_1.md.

#### OBS-ARCH-004 — v0.3.2 compatible refinement

- Subject: SVC_WORKFLOW_ARCHITECTURE_V0_3_2.
- Source revision/blob: efdfb7e1 /
  eaa256cbcdf655a1fde72e85aafb12b0a2767648.
- Environment: repository authority documents at the exact authoring base.
- Observed at: 2026-09-01, Asia/Shanghai authoring session.
- Method: complete document inspection.
- Result: Cancel is graph-external, keeps currentNodeVisitId and creates no
  Visit; Archive is non-destructive metadata; both increment version once and
  append one Event.
- Provenance: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_3_2.md.

#### OBS-ARCH-005 — Accepted child and legacy contracts

- Subject: accepted governing child Specs and legacy bridge contracts listed
  in section 3.2.
- Source revision: efdfb7e1.
- Environment: repository authority and contract documents at the exact base.
- Observed at: 2026-09-01, Asia/Shanghai authoring session.
- Method: complete inspection of the named child Specs and relevant Definition,
  Create, Transition, Storage, Query, Admin Recovery, Legacy Import, auth, and
  HTTP contracts.
- Result: the reusable transaction, idempotency, visibility, RETURN 422,
  Principal projection, recovery, and compatibility rules are separable from
  the V6 node/activation delta.
- Provenance: exact paths and blobs in section 3.2.

#### OBS-ARCH-006 — Descriptive semantic-model code is not V6 authority

- Subject: migration 0019 and current Definition/runtime code.
- Source revision: efdfb7e1.
- Environment: descriptive repository source at the exact authoring base.
- Observed at: 2026-09-01, Asia/Shanghai authoring session.
- Method: inspect migration, model enum, minimal validator, create, and
  Transition dispatch.
- Result: value 1 means Legacy; value 2 means descriptive Minimal with
  multiple ADVANCE support and TERMINATE rejection. These semantics differ
  from V6 deterministic primary ADVANCE and configured TERMINATE.
- Provenance: migrations/0019_add_definition_semantic_model_version.sql and
  current source at efdfb7e1.
- Limitation: source is descriptive, not accepted Architecture.

#### OBS-ARCH-007 — Current list/worklist compatibility

- Subject: global-list role gate and assigned worklist.
- Source revision: efdfb7e1.
- Environment: descriptive repository source and accepted route authority at
  the exact authoring base.
- Observed at: 2026-09-01, Asia/Shanghai authoring session.
- Method: inspect query_visibility.rs, query_global_instances.rs,
  query_worklists.rs, handlers, and accepted Global Reader Spec.
- Result: global list uses Reader or Coordinator compatibility; assigned
  worklist derives from current Visit assignee; neither reads activation facts.
- Provenance: source and SVC_WORKFLOW_GLOBAL_WORKFLOW_READER_V1.

#### OBS-ARCH-008 — No canonical activation persistence exists

- Subject: migrations and current source.
- Source revision: efdfb7e1.
- Environment: descriptive repository source at the exact authoring base.
- Observed at: 2026-09-01, Asia/Shanghai authoring session.
- Method: search migrations/source for Dispatch Intent, Human Work Item,
  canonical activation, and nextEligibleAt.
- Result: no persistence or command boundary for these V6 facts exists.
- Provenance: repository search at efdfb7e1.

#### OBS-ARCH-009 — Phase-2 authority investigation

- Subject: coordinator-persisted read-only preflight.
- Source revision: efdfb7e1.
- Environment: local coordinator evidence plus the exact repository base.
- Observed at: 2026-09-01, Asia/Shanghai authoring session.
- Method: read
  ~/.codex/goal-coordination/GOAL_WORKFLOW_DISPATCH_CUTOVER_V1/state.json
  field LATEST_EVIDENCE.phase2_architecture_authority_investigation.
- Result: SUPERSEDE v0.3.1, implementation NO, required successor and path,
  v0.3.2 reuse unchanged, Global Reader compatibility only, no child
  collision, no Owner decision, no blocker.
- Provenance: coordinator state outside the repository.
- Limitation: this is preflight evidence, not semantic review or acceptance.

### 4.3 Claims and assumptions

#### CLM-ARCH-001 — Whole supersession is required

- Support state: SUPPORTED.
- Supported by evidence: EVD-ARCH-001, EVD-ARCH-002, EVD-ARCH-007.
- Contradicted by evidence: none known.
- Uncertainty: none affecting classification.

#### CLM-ARCH-002 — The serial kernel remains reusable

- Support state: SUPPORTED.
- Supported by evidence: EVD-ARCH-002, EVD-ARCH-003.
- Contradicted by evidence: none known.
- Uncertainty: exact implementation encoding remains child-Spec work.

#### CLM-ARCH-003 — Explicit model identity is mandatory

- Support state: SUPPORTED.
- Supported by evidence: EVD-ARCH-004.
- Contradicted by evidence: none known.
- Uncertainty: storage encoding is not selected here.

#### CLM-ARCH-004 — Immutable activation facts plus projections close replay

- Support state: INFERRED.
- Supported by evidence: EVD-ARCH-002, EVD-ARCH-006.
- Contradicted by evidence: none known.
- Uncertainty: exact table/event encoding requires implementation Spec.

#### CLM-ARCH-005 — Bounded activation delivery removes normal discovery scans

- Support state: INFERRED.
- Supported by evidence: EVD-ARCH-005, EVD-ARCH-006.
- Contradicted by evidence: none known.
- Uncertainty: exact bounded transport is deliberately deferred.

#### CLM-ARCH-006 — Compatibility views cannot grant dispatch authority

- Support state: SUPPORTED.
- Supported by evidence: EVD-ARCH-005.
- Contradicted by evidence: none known.
- Uncertainty: future permission-key mapping requires child authority.

#### CLM-ARCH-007 — One-way routing is compatible with bounded Legacy drain

- Support state: SUPPORTED.
- Supported by evidence: EVD-ARCH-002.
- Contradicted by evidence: none known.
- Uncertainty: exact barrier coordinate and inventory are later gates.

#### CLM-ARCH-008 — External interoperation can be constrained without
governing the consumer

- Support state: SUPPORTED.
- Supported by evidence: EVD-ARCH-002, EVD-ARCH-007.
- Contradicted by evidence: none known.
- Uncertainty: external repository chooses its own authority path.

### 4.4 Evidence relations

#### EVD-ARCH-001 — Base and authority graph

- Source observations: OBS-ARCH-001, OBS-ARCH-002.
- Target: STATE-ARCH-001, CLM-ARCH-001.
- Relation: SUPPORTS.
- Bound coordinates: svc-workflow efdfb7e1, 2026-09-01.
- Strength/sufficiency: direct Git and accepted-authority evidence.
- Limitations: does not accept this proposal.
- Provenance: exact repository refs and blobs.

#### EVD-ARCH-002 — V6 versus v0.3.1 semantic comparison

- Source observations: OBS-ARCH-002, OBS-ARCH-003.
- Target: STATE-ARCH-002, CLM-ARCH-001, CLM-ARCH-002,
  CLM-ARCH-004, CLM-ARCH-007.
- Relation: SUPPORTS.
- Bound coordinates: V6 and v0.3.1 blobs in section 3.
- Strength/sufficiency: complete normative comparison.
- Limitations: implementation state is not conformance.
- Provenance: exact authority files.

#### EVD-ARCH-003 — Cancel/Archive compatibility

- Source observations: OBS-ARCH-004, OBS-ARCH-005.
- Target: STATE-ARCH-003, CLM-ARCH-002.
- Relation: SUPPORTS.
- Bound coordinates: v0.3.2 and legacy contract blobs at efdfb7e1.
- Strength/sufficiency: complete authority/contract inspection.
- Limitations: activation closure is new-model elaboration under V6.
- Provenance: exact local files.

#### EVD-ARCH-004 — Descriptive semantic-model mismatch

- Source observations: OBS-ARCH-006.
- Target: STATE-ARCH-004, CLM-ARCH-003.
- Relation: SUPPORTS.
- Bound coordinates: current source and migration at efdfb7e1.
- Strength/sufficiency: direct code comparison.
- Limitations: code cannot authorize the replacement semantics.
- Provenance: repository source paths named in OBS-ARCH-006.

#### EVD-ARCH-005 — Compatibility route/worklist boundary

- Source observations: OBS-ARCH-005, OBS-ARCH-007.
- Target: STATE-ARCH-005, CLM-ARCH-005, CLM-ARCH-006.
- Relation: SUPPORTS.
- Bound coordinates: accepted Global Reader and source at efdfb7e1.
- Strength/sufficiency: direct contract and query evidence.
- Limitations: no future Dispatch Intent API is selected.
- Provenance: exact child Spec and source paths.

#### EVD-ARCH-006 — Activation implementation gap

- Source observations: OBS-ARCH-008.
- Target: STATE-ARCH-006, CLM-ARCH-004, CLM-ARCH-005.
- Relation: SUPPORTS.
- Bound coordinates: svc-workflow efdfb7e1.
- Strength/sufficiency: complete repository search for named facts.
- Limitations: absence does not select an implementation.
- Provenance: migrations/source inventory.

#### EVD-ARCH-007 — Preflight classification

- Source observations: OBS-ARCH-009.
- Target: STATE-ARCH-007, CLM-ARCH-001, CLM-ARCH-008.
- Relation: SUPPORTS.
- Bound coordinates: coordinator evidence for efdfb7e1.
- Strength/sufficiency: sufficient for authoring route and no-owner-decision
  result.
- Limitations: not semantic review.
- Provenance: coordinator state field named in OBS-ARCH-009.

## 5. Complete core Architecture

### 5.1 Semantic-model identity and routing

Every Workflow Definition Version has one required, immutable, explicit
semantic model ID. Every Workflow Instance records the same model ID at
creation and is immutably bound to a Definition Version carrying that exact
value.

~~~text
LEGACY_V1
  node model = DRAFT | NORMAL | TERMINAL
  authority = historical v0.3.1 and compatible Legacy contracts

VISIT_ACTIVATION_V1
  node model = TASK | TERMINAL
  authority = V6 plus accepted v0.4.0 successor
~~~

The logical IDs above are normative. A later implementation Spec must choose
their wire/storage encoding and prove a database-enforced equality between
the Instance discriminator and its immutable Definition Version. It must not
reuse or reinterpret a pre-existing descriptive numeric value whose meaning
differs. In particular, current descriptive Minimal value 2 is not silently
aliased to VISIT_ACTIVATION_V1.

No graph shape, node key, metadata, created time, migration time, environment
label, global flag, current route, or caller field may infer or override the
model. Unknown, null, mismatched, or unsupported model IDs fail closed before
Definition publication, Instance creation, Transition, migration, repair, or
delivery.

The cutover barrier selects which explicit model new traffic may request; it
does not change the meaning of an existing Definition Version or Instance.

### 5.2 Serial kernel and ownership boundary

svc-workflow owns one serial Workflow Instance state machine:

~~~text
one immutable Definition Version per Instance
one current Node Visit projection
one current Context Revision projection
one workflowStateVersion
one deterministic primary forward path
configured backward RETURN paths
configured graph TERMINATE paths
graph-external Cancel and bounded administrative recovery
~~~

Each Definition and Instance belongs to exactly one Domain. Domain is the
Definition-management, workflow-ownership, authorization, isolation, and
audit boundary. Domain Owner is represented only by the enabled
DOMAIN_OWNER DomainRoleBinding. One enabled Domain has exactly one effective
Owner. Owner replacement is atomic and never rewrites old Visits.

PostgreSQL remains the sole formal workflow database, and only svc-workflow
may write workflow-owned tables. A cache, delivery mechanism, external
consumer, compatibility view, or upper-layer shadow never becomes workflow
fact authority.

Normal data-plane isolation is strict. An ordinary Principal, member, Owner,
scope, allowlist, UI label, or combination of Domain-local roles does not
create cross-Domain authority. Lookup, list, count, cursor, denial, and
serialization must not leak another Domain. Only higher accepted Product
Direction permissions and their independently accepted implementation gates
may cross Domains.

V6 defines exactly two independent cross-Domain Product capabilities:

~~~text
GLOBAL_SCHEDULER_READ = bounded read of canonical active due Dispatch Intents
GLOBAL_DOMAIN_ADMIN   = bounded Domain create/initial-owner/owner-replace and
                        minimum selection directory
ONE_IMPLIES_THE_OTHER = NO
COMPOSITE_PERMISSION  = NONE
~~~

GLOBAL_SCHEDULER_READ grants no execution, Transition, Context, Submission,
reassignment, cancel/archive, Definition, membership, Assistance, credential,
or audit-content authority. GLOBAL_DOMAIN_ADMIN grants no workflow content or
command authority, self-grant, or self-Owner; self-Owner denial compares exact
canonical Principal identity, while distinct canonical identities remain
distinct absent an accepted linkage authority. Its selection directory stays
within V6's minimum Domain/Principal fields. A later implementation Spec must
freeze the fail-closed server mapping for these Product capabilities. Existing
Reader/Coordinator roles receive no automatic mapping or new Grant.

The current TASK owner naturally receives the bounded Instance access and
Transition authority needed for that Visit; membership is not implicitly
required. Historical participation and Domain-local views remain governed by
accepted query contracts.

### 5.3 Definition and publication

A Workflow Definition is Domain-owned. Each Version has lifecycle:

~~~text
DRAFT      -> PUBLISHED
PUBLISHED  -> DEPRECATED | REVOKED
DEPRECATED -> REVOKED
~~~

Here DRAFT is a Definition-Version lifecycle state, never a
VISIT_ACTIVATION_V1 node kind.

- DRAFT versions may be edited and validated but create no normal Instance.
- PUBLISHED versions create Instances and are immutable.
- DEPRECATED versions create no new Instance; existing Instances may continue
  only through their explicit semantic model and accepted lifecycle rules.
- REVOKED versions permit no ordinary create or Transition; only separately
  authorized recovery/containment applies.

Publication freezes semantic model ID, graph, node/Transition identity,
ordering, owner references, Context and Submission schemas, validator
identity, digest inputs, and complete canonical bytes. Canonicalization is
JCS plus SHA-256. Published/Deprecated/Revoked business meaning and child
graph rows are immutable.

VISIT_ACTIVATION_V1 graph rules:

- node kinds are exactly TASK and TERMINAL;
- exactly one entry TASK exists;
- every TASK has exactly one primary ADVANCE Transition;
- primary ADVANCE edges form one acyclic deterministic path ending at a
  TERMINAL node;
- a primary ADVANCE into the success terminal remains ADVANCE;
- RETURN targets only an earlier reachable TASK and never reopens an old
  Visit;
- non-primary TERMINATE targets only a TERMINAL node;
- TERMINAL has no owner and no outgoing edge;
- all nodes are reachable from the entry TASK;
- order is publication structure for validating earlier RETURN and forward
  progress, not runtime work identity.

Dynamic forward branching, multiple primary successors, parallelism, DRAFT
or NORMAL new nodes, WAIT nodes, or metadata-driven execution are invalid.

### 5.4 TASK owner resolution and Principal boundary

Each TASK carries one owner reference from the retained closed set:

~~~text
WORKFLOW_CREATOR
DOMAIN_OWNER
FIXED_PRINCIPAL
~~~

On every Visit entry the server resolves the reference in the locked
transaction and snapshots one canonical principalId. The resolved Principal
must exist, be enabled, and have canonical type HUMAN or AGENT. A later
Principal, Owner, Domain, or Definition change does not rewrite the Visit.

SERVICE remains valid for authentication and separately accepted service
commands. It is authentication-only with respect to TASK ownership. It cannot
be a TASK owner, cannot be auto-converted to AGENT, cannot receive either
activation kind, and cannot enter Scheduler-visible work. Caller bodies,
display names, roles, scopes, service credentials, and external Agent mapping
cannot override canonical Principal type.

The descriptive INSTANCE_INPUT_PRINCIPAL/ContextPrincipal behavior in current
code is not added to this Architecture. A future authority would be required
before it could become a new-model owner reference.

### 5.5 Context and Submission

Workflow Context is bounded, schema-validated input for one Instance. Context
and Submission payloads are JSON; the kernel validates shape and digest, not
business truth.

For VISIT_ACTIVATION_V1:

- initial Context Revision is created with the Instance;
- it forms immutable Revision number 1 with no predecessor;
- post-create Context mutation is not authorized by V6 or this Architecture;
- currentContextRevisionId remains that immutable fact unless a later lawful
  authority explicitly changes the rule.

LEGACY_V1 retains its historical immutable Revision chain and creator-on-DRAFT
mutation only in permitted Legacy operation modes. A new-flow command cannot
invoke Legacy revise-only or revise-and-transition semantics.

Submission is the immutable stage-delivery primitive. At most one committed
Submission exists per source Visit. It is server-bound to the current Context
Revision, author, Transition, payload digest, and Instance. Large resources
use bounded URI/digest references. No cross-Instance reference is valid.

RETURN preserves the accepted required fields and integrity checks:
rootCauseNodeVisitId and every relatedSubmissionId must already exist in and
be readable within the same Instance; reasonCode and reason are required.
Invalid references retain accepted HTTP 422 invalid_return_references with
aggregated details where that HTTP contract applies.

### 5.6 Instance and Node Visit

An Instance is one execution of one immutable Definition Version in one
Domain. Its domainId, definitionVersionId, semanticModelId,
createdByPrincipalId, and creation identity never change.

The current Context, current Visit, active activation, and workflow state
version are projections over authoritative facts. No normal physical DELETE
exists.

A Node Visit is one immutable entry into one definition node:

~~~text
nodeVisitId
workflowInstanceId
nodeId
visitNumber
resolved ownerPrincipalId or null for TERMINAL
enteredByTransitionId or bounded governance cause
createdAt
~~~

nodeVisitId is the sole runtime work identity. nodeId is reusable template
structure. Each RETURN, repeated entry, administrative move, or planned
successor entry creates a distinct Visit and monotonically valid per-node
visitNumber. No old Visit is reopened, retagged current, reassigned, updated,
deleted, or given an authoritative exitedAt/open/closed flag.

Activation, work item, dispatch, attempt idempotency, wake, reconciliation,
repair, and delivery bind nodeVisitId. They never bind nodeKey, display name,
business label, metadata, DRAFT, test_env_deploy, ops-lock, environment, or a
global switch.

### 5.7 Canonical activation facts and projections

Every active non-terminal VISIT_ACTIVATION_V1 TASK Visit has exactly one
canonical activation:

~~~text
resolved HUMAN owner -> HUMAN_WORK_ITEM
resolved AGENT owner -> DISPATCH_INTENT
TERMINAL             -> no activation
~~~

The activation kind derives only from the canonical resolved Principal type.
The caller never supplies it.

The logical immutable fact set is:

1. ActivationCreated — activation identity, Instance, nodeVisitId, kind,
   ownerPrincipalId, server activation timestamp, and, for Dispatch Intent,
   the same timestamp as initial nextEligibleAt.
2. ActivationClosed — at most one closure for the activation, linked to the
   closing command/Event, lifecycle reason, and server time.
3. DispatchEligibilityChanged — each later concrete nextEligibleAt change,
   linked to the exact Dispatch Intent, nodeVisitId, attempt/wake identity,
   command/Event, previous value, new value, and non-sensitive cause class.

These are logical Architecture facts; a later implementation Spec chooses
their tables and wire encoding. It must preserve their immutability,
uniqueness, referential integrity, and replay order.

Active/closed and current nextEligibleAt are rebuildable projections:

~~~text
activation active = ActivationCreated exists and no ActivationClosed exists
current nextEligibleAt = initial value followed by the ordered accepted
                         DispatchEligibilityChanged facts
~~~

Exactly-one means an enforceable mutual-exclusion invariant, not a best-effort
application query. One nodeVisitId cannot have both Human and Dispatch
activation facts, cannot have two of either kind, and cannot be active after
closure.

The minimum Scheduler-facing Dispatch Intent projection is exactly:

~~~text
dispatchIntentId
nodeVisitId
workflowInstanceId
ownerPrincipalId
nextEligibleAt
createdAt
updatedAt
~~~

It excludes Context/title, task label, definition/node/business names or
keys, Submission/history, EventData, Assistance content, credentials, tokens,
Receipt/audit payloads, Transition options, and metadata.

### 5.8 Canonical activation timestamp and wait semantics

The transaction that creates an Agent-owned TASK Visit generates one
canonical server-authored activation timestamp and persists it in that same
transaction both as activation creation time and initial nextEligibleAt.

The initial value:

- is required and non-null;
- is never client-authored;
- is never filled after commit;
- does not require equality to a physical or true commit instant;
- must not weaken Visit/activation atomicity merely to obtain commit time.

The only Scheduler-facing time-due predicate is:

~~~text
Dispatch Intent is active
AND nextEligibleAt <= authoritative server now
~~~

No status, blocked reason, lease, retry flag, DRAFT convention, node key,
metadata, timer node, event node, or external label changes time due. Product V9
authorizes one fixed schema-declared readiness input as a separate admission
conjunct for the new ready projection only.

An authorized early wake command binds the exact active nodeVisitId and
activation and sets nextEligibleAt to server now. It cannot choose another
timestamp, create an activation, mutate node/owner, perform a Transition, or
start an Agent. Stale/closed/current-mismatch wake is a no-workflow-side-effect
result with durable receipt/audit semantics selected by the child Spec.

After a deterministic non-execution outcome, an independently authorized
Scheduler policy may request one concrete future nextEligibleAt through the
bounded command. The server validates actor, current Visit/activation,
attempt identity, request identity, time bounds, and current state under its
accepted implementation Spec.

### 5.9 Command serialization and atomic closure

All state-changing commands use canonical request hashing, idempotency, fixed
lock order, current Instance serialization, and fail-closed authorization.
The retained lock order is CommandReceipt idempotency identity, then the
existing source WorkflowInstance row, then required Domain/Definition reads;
no command may invert it. A migration successor row does not pre-exist and is
inserted only after its source is locked and every preassigned identity is
validated.
A successful ordinary single-Instance state command increments that Instance's
workflowStateVersion exactly once and creates exactly one WorkflowEvent. The
Event may reference multiple immutable facts created by the same command; the
one-Event rule does not weaken activation fact identity. ONE_TIME_MIGRATE is
the only cross-Instance exception: it atomically creates one source migration
Event and version increment plus the successor's one initial Event and version
1, all linked to one completed command Receipt and audit envelope.

Create VISIT_ACTIVATION_V1 Instance atomically commits:

~~~text
Receipt ownership
Instance with explicit semantic model
Context Revision 1
entry TASK Visit
resolved Human Work Item or Dispatch Intent ActivationCreated
initial Dispatch nextEligibleAt when applicable
current projections and workflowStateVersion 1
INSTANCE_CREATED Event
required audit
completed Receipt
~~~

Any owner, type, timestamp, uniqueness, activation, Event, audit, Receipt, or
constraint failure commits none of those facts.

Normal Transition atomically commits:

~~~text
authorization by current TASK owner
expected workflowStateVersion and exact Transition validation
Submission when required
ActivationClosed for source TASK
new target Visit
ActivationCreated for target TASK, or none for TERMINAL
current projections and one version increment
one WORKFLOW_TRANSITION_COMMITTED Event
required audit
completed Receipt
~~~

ADVANCE uses only the primary Transition. RETURN uses a configured earlier
TASK, creates a new Visit and activation, and never reopens an old Visit.
Graph TERMINATE uses a configured non-primary edge to TERMINAL, requires its
accepted Submission, closes source activation, creates a new terminal Visit,
and creates no target activation.

Cancel preserves v0.3.2 exactly: Domain Owner invokes a graph-external command,
currentNodeVisitId remains the current Visit, no Visit is created, cancelled
metadata/version/Event/Receipt/audit commit atomically, ordinary flow is
blocked, and the current source activation is closed in that same transaction.

Archive preserves v0.3.2: only terminal/cancelled Instance, no Visit,
non-destructive metadata, one version/Event/Receipt/audit, immutable history.
An active activation at Archive time is invariant drift and fails closed.

ADMIN_EMERGENCY_OVERRIDE remains bounded to MOVE_TO_NODE and
TERMINATE_INSTANCE under accepted Admin Recovery authority:

- MOVE_TO_NODE closes source activation, creates one target TASK Visit and
  correct activation, increments once, and appends Event/Receipt/audit;
- TERMINATE_INSTANCE closes source activation, creates one terminal Visit and
  no target activation, increments once, and appends Event/Receipt/audit;
- neither modifies the old Visit or creates a business Submission.

REBUILD_PROJECTION does not change authoritative facts or state version. It
replays and validates all fact families, including activations, and updates
only corrupted projections with durable security audit.

### 5.10 Idempotency, attempts, timeout, and lease boundary

State commands retain:

~~~text
idempotency scope = authenticated principal plus idempotency key
request identity = JCS complete command envelope plus SHA-256
same key + same request = original outcome replay
same key + different request = conflict, no mutation
PROCESSING = not taken over
deterministic failure = stable completed outcome when child contract says so
infrastructure failure = transaction rollback
~~~

Create requires its idempotency identity and has no pre-existing Instance
version. Every state-changing command against an existing Instance also
requires the caller's expected workflowStateVersion and fails without
mutation on mismatch.

Activation/wake/eligibility/repair commands additionally include exact
nodeVisitId, activation identity, expected workflowStateVersion, and complete
operation meaning in the request hash.

An external execution attempt has a stable attemptId owned by the external
Scheduler/Dispatcher authority. Its Workflow-facing identity is
nodeVisitId plus attemptId plus exact request. If a response is lost and
commit status cannot be known, the result is outcome_unknown. Reconciliation
repeats the exact same Visit/attempt/request/idempotency identity. Blind retry
with a new identity is forbidden.

A resource lease is attempt-scoped external mutual exclusion. It is not
Workflow node syntax, Visit identity, activation identity, current status,
nextEligibleAt, or a second wait predicate. Lease acquisition/loss never
creates or closes a Visit/activation and never changes the Definition graph.

### 5.11 Activation-driven bounded delivery

The normal new-work path begins only from committed Dispatch Intent
ActivationCreated. The same state transaction must create either:

- a bounded durable delivery obligation linked one-to-one to that activation;
  or
- another implementation-Spec mechanism proving that committed activation is
  durably discoverable by the Scheduler without scanning Workflow Instances,
  Domain/global summaries, node keys, or metadata.

The bounded delivery subject carries only stable activation/Visit identifiers
and delivery-control metadata. It cannot become a general business event
platform or a second work authority. Delivery retry preserves the same
Dispatch Intent and nodeVisitId; it never creates a duplicate activation.

A dedicated queue/table poll over bounded activation delivery obligations is
activation-driven consumption, not a Workflow Instance discovery scan.
Exact transport, cursor, acknowledgement, and retry scheduling remain for the
implementation and external authorities.

Periodic scans are allowed only for Reconciler, Watchdog, or Repair:

- detect missing, duplicate, stuck, stale, or inconsistent activation/delivery;
- preserve the canonical nodeVisitId and activation identity;
- never branch on nodeKey/business/metadata;
- never dispatch healthy ordinary work;
- repair only through accepted idempotent audited commands;
- never fabricate a second activation.

### 5.12 Fact, Event, replay, and repair integrity

The retained immutable workflow fact families are:

~~~text
WorkflowContextRevision
NodeVisit
Submission
WorkflowEvent
~~~

v0.4.0 adds immutable activation and eligibility fact families described in
section 5.7. CommandReceipt identity/completion and required audit remain
durable command/accountability records.

For each Instance:

- eventSequence equals successful state-command version progression;
- every successful state command has one Event and one completed Receipt;
- every Event reference belongs to the same Instance and exact semantic model;
- every Visit belongs to the Instance fixed Definition Version;
- every Submission binds its source Visit and current Context;
- every activation binds exactly one eligible TASK Visit;
- every closure/update follows an existing activation in command/Event order;
- projections can be rebuilt from facts without inventing facts;
- unknown Event/fact versions, gaps, duplicate command linkage, digest failure,
  orphan fact, semantic-model mismatch, or impossible activation cardinality
  fails closed.

Replay never recreates immutable facts from Events. It validates Events
against facts and recomputes projections. Repair cannot edit or delete facts.
A missing activation may be restored only by a separately accepted repair
command using the original Visit-entry Event's server activation timestamp and
proving no competing activation. If the original timestamp or uniqueness
cannot be proven, repair fails closed and requires an exact plan.

No global Event cursor or generic delivery platform is created here.

### 5.13 One-way cutover and Legacy modes

The later implementation/cutover authority defines one auditable immutable
barrier coordinate. Once lawfully applied, it cannot move, clear, or change
meaning. The caller-routing decision at that coordinate is atomic. After it,
every new-traffic Definition Version and Instance must explicitly use
VISIT_ACTIVATION_V1 or fail closed.

Post-barrier prohibitions apply to new traffic and new Legacy identity:

- no new LEGACY_V1 Definition Version, Definition clone/publication, or
  Instance;
- no route or fallback from new traffic to Legacy;
- no silent fallback, reverse routing, dual authority, or permanent dual
  track;
- no unknown/model-less Instance.

An Instance that existed before the barrier remains explicitly LEGACY_V1 and
may operate only in:

~~~text
DRAIN
ONE_TIME_MIGRATE
MANUALLY_TERMINATE
HISTORICAL_REPLAY
~~~

DRAIN may append only the accepted Legacy Visit, Submission, Event,
Receipt/audit, Context facts where the accepted Legacy flow requires them, and
other necessary accepted Legacy facts to finish that already-existing
Instance. It creates no new Legacy Definition or Instance identity and no
new-model activation. Rejecting a valid bounded drain solely because it
appends facts after the barrier is non-conforming.

HISTORICAL_REPLAY reads/reconstructs only; it writes and schedules nothing.
MANUALLY_TERMINATE uses accepted bounded governance, preserves facts, and
cannot reactivate or create new Legacy identity.

ONE_TIME_MIGRATE is exact-plan, idempotent, fail-closed, append-only, and
separately production-authorized. Because Definition Version and Instance
semantic-model identity are immutable, migration creates one preassigned
VISIT_ACTIVATION_V1 successor Instance with one target Visit/activation and an
immutable mapping from the source Legacy Instance. It atomically:

- validates a plan that preassigns source expected version, successor Instance
  ID and Definition Version, Context digest, target nodeVisitId, target node,
  resolved owner, semantic model, and idempotency identity;

- validates and closes/marks complete the exact source Legacy current work
  under its accepted migration plan;
- creates the successor Instance, Context fact, target TASK or terminal Visit,
  and correct activation;
- records source-to-successor mapping, exactly one source migration Event and
  version increment, exactly one successor initial Event/version 1, one
  Receipt, audit, and command linkage;
- preserves every source Legacy Definition, Instance, Context, Visit,
  Submission, Event, and attribution byte-for-meaning;
- makes exact rerun a no-write replay.

Migration does not mutate a Legacy Instance into another semantic model,
create general reassignment, accept runtime OLD/NEW parameters, or rewrite
history.

Rollback before facts exist may revert candidate code/config. After
VISIT_ACTIVATION_V1 facts exist, rollback is containment: pause intake and
delivery, preserve facts, revoke/disable compromised access, and repair under
accepted authority. It never routes new traffic to Legacy, deletes/relabels
activation, or fabricates Legacy identity.

### 5.14 Compatibility surfaces

Existing Domain/global lists, assigned-to-me, creator-owned drafts, details,
timeline, Submission history, current HTTP envelope, stable error codes,
pagination, and control-plane surfaces retain their accepted compatibility
meaning until separately superseded.

They are diagnostic, Domain/participant worklist, Legacy drain/history, or
compatibility surfaces. They are not Dispatch Intent feeds, permission grants,
or substitutes for ActivationCreated. In particular:

- GLOBAL_WORKFLOW_READER and legacy GLOBAL_WORKFLOW_COORDINATOR remain only
  the current global-list route gate;
- neither role automatically reaches Dispatch Intents;
- assigned-to-me may continue to serve Human/Legacy compatibility but a new
  Scheduler/Dispatcher cannot use it for normal work discovery;
- no existing list field, dispatchable projection, node key, or current
  assignee row becomes canonical activation.

Future wire/schema changes require an accepted implementation-authorizing
Spec. Compatibility does not require preserving a Legacy route as a normal
new-model dispatch mechanism.

### 5.15 Identity, successor, and child sequencing

Auth-service remains global identity/authentication authority. svc-workflow
stores bounded local projections and bindings. Verified token.sub is actor;
act.sub, client, Feishu, body, display name, scope, and self-report cannot
substitute.

Accepted Agent self-projection remains direct-token token.sub projection only
and creates no Domain/global binding. Domain Owner membership management
remains Domain-local. New TASK entry requires an existing enabled canonical
Human/Agent projection; it cannot silently self-provision from request data.

SVC_WORKFLOW_PRINCIPAL_SUCCESSOR_MIGRATION_V1 and the V6 trusted-fleet
exception remain exact Legacy exceptions. They do not authorize ordinary
reassignment, new-model same-Visit owner change, generic migration, or a
caller-parameterized successor API.

SVC_WORKFLOW_INVALID_RETURN_REFERENCES_HTTP_422_V1 retains its accepted
wire/error behavior. It does not authorize DRAFT/NORMAL or alter new-model
Transition selection.

Architecture acceptance, implementation-Spec acceptance, code merge, schema
migration readiness, external Scheduler readiness, barrier selection,
production cutover, and Legacy migration/apply are distinct gates. None
implies the next.

## 6. Decisions

### DEC-ARCH-001 — Whole-supersede v0.3.1

- Decision owner: mayf3 through accepted V6 and later Architecture acceptance.
- Decision: replace v0.3.1 as a whole while fully restating its reusable core.
- Rejected alternatives: partial supersession; reader-side composition;
  silently editing v0.3.1.
- Reason: the V6 node and activation model changes primary Architecture
  semantics while the reusable kernel must remain readable in one authority.
- Owner input remaining: none.

### DEC-ARCH-002 — Explicit immutable semantic models

- Decision owner: mayf3 through V6.
- Decision: use LEGACY_V1 and VISIT_ACTIVATION_V1 logical IDs on Definition
  Version and Instance, never inference.
- Rejected alternatives: graph/metadata/nodeKey/global-flag inference; aliasing
  descriptive Minimal value 2 to V6 without semantic equality.
- Reason: stable replay, routing, and migration require identity that cannot
  change when graph or deployment state changes.
- Owner input remaining: none.

### DEC-ARCH-003 — Preserve the deterministic serial kernel

- Decision owner: mayf3 through V6.
- Decision: one current Visit, one primary forward path, configured RETURN and
  TERMINATE.
- Rejected alternatives: multiple primary ADVANCE, dynamic branching,
  parallelism, claim/pull.
- Reason: V6 preserves one deterministic serial route and excludes those
  product concepts.
- Owner input remaining: none.

### DEC-ARCH-004 — Closed TASK/TERMINAL model and owner set

- Decision owner: mayf3 through V6.
- Decision: VISIT_ACTIVATION_V1 nodes are TASK or TERMINAL; TASK owner reference
  is Creator, Domain Owner, or Fixed Principal and resolves Human/Agent only.
- Rejected alternatives: DRAFT/NORMAL new nodes, typed TASK variants, SERVICE
  ownership, ContextPrincipal without new authority.
- Reason: the V6 closed sets are deliberate product and authorization
  boundaries.
- Owner input remaining: none.

### DEC-ARCH-005 — New-flow Context is create-time immutable with one gated-entry exception

- Decision owner: mayf3 through V6; the narrow exception is proposed in Architecture V0.4.7.
- Decision: VISIT_ACTIVATION_V1 creates Context once; Legacy revision rules remain only for permitted Legacy modes. V0.4.7 adds only an atomic append of a Context revision during the existing managed-INTAKE ADVANCE/RETURN that enters a declared gated TASK, carrying the Svc-verified real producer binding.
- Rejected alternatives: importing Legacy DRAFT editing into new traffic or enabling general Context mutation.
- Reason: new traffic starts at one executable TASK activation; only a real future producer UUID needs this bounded late binding.
- Owner input remaining: none.

### DEC-ARCH-006 — Node Visit is sole work identity

- Decision owner: mayf3 through V6.
- Decision: every entry has a new immutable nodeVisitId; all work operations
  bind it.
- Rejected alternatives: nodeId/nodeKey/business/environment identity; Visit
  reopen/reassign.
- Reason: re-entry can repeat every weaker label while nodeVisitId remains
  unique and immutable.
- Owner input remaining: none.

### DEC-ARCH-007 — Immutable canonical activation facts

- Decision owner: mayf3 through V6.
- Decision: exactly one Human Work Item or Dispatch Intent per active TASK
  Visit, with immutable creation/closure/eligibility facts and projections.
- Rejected alternatives: read-time synthetic work, mutable fact overwrite,
  dual/duplicate/no activation.
- Reason: atomic closure, delivery, replay, and repair need one durable source
  of activation truth.
- Owner input remaining: none.

### DEC-ARCH-008 — Same-transaction initial timestamp

- Decision owner: mayf3 through V6.
- Decision: server activation timestamp is persisted as initial
  nextEligibleAt in the Visit/activation transaction, without physical commit
  instant equality.
- Rejected alternatives: client time, post-commit fill, split transaction,
  commit-instant atomicity weakening.
- Reason: one server-authored timestamp in the activation transaction closes
  the null and split-brain window without pretending to know commit instant.
- Owner input remaining: none.

### DEC-ARCH-009 — One state command, one atomic closure

- Decision owner: mayf3 through V6 and retained serial kernel.
- Decision: Visit, source activation closure, target activation, facts,
  projection/version, Event, Receipt, and audit commit all-or-nothing.
- Rejected alternatives: eventual activation, partial workflow commit,
  best-effort audit.
- Reason: a visible state change without its activation and evidence would be
  unrecoverably ambiguous.
- Owner input remaining: none.

### DEC-ARCH-010 — Preserve v0.3.2 Cancel/Archive

- Decision owner: existing effective Architecture plus V6.
- Decision: Cancel keeps current Visit/no new Visit and now closes activation
  atomically; Archive remains non-destructive.
- Rejected alternatives: Cancel as TERMINATE edge; new Visit on Cancel;
  rewriting v0.3.2.
- Reason: v0.3.2 already owns Cancel/Archive semantics and V6 only requires
  their current-work activation closure.
- Owner input remaining: none.

### DEC-ARCH-011 — Singular wait and attempt boundary

- Decision owner: mayf3 through V6.
- Decision: due is active plus nextEligibleAt; attempts/leases remain external
  and bind nodeVisitId plus attemptId.
- Rejected alternatives: second wait field/status/reason; lease as Workflow
  syntax; blind new-identity retry.
- Reason: nextEligibleAt is the singular Workflow wait fact while delivery
  attempts are external, recoverable work.
- Owner input remaining: none.

### DEC-ARCH-012 — Activation-driven bounded delivery

- Decision owner: mayf3 through V6.
- Decision: committed activation drives normal delivery; scans are
  Reconciler/Watchdog/Repair only.
- Rejected alternatives: global/Instance/nodeKey periodic discovery; generic
  event platform.
- Reason: canonical activations already identify due work and permit explicit
  concurrency bounds.
- Owner input remaining: none.

### DEC-ARCH-013 — Rebuild from immutable facts

- Decision owner: retained serial-kernel Architecture.
- Decision: validate facts/Event relations and rebuild projections without
  creating or rewriting facts.
- Rejected alternatives: Event-only fact recreation; best-effort repair;
  silent cardinality healing.
- Reason: immutable workflow facts remain authoritative and corruption must be
  visible rather than normalized away.
- Owner input remaining: none.

### DEC-ARCH-014 — One-way new-traffic barrier

- Decision owner: mayf3 through V6.
- Decision: post-barrier new traffic is VISIT_ACTIVATION_V1 or fail closed;
  pre-barrier Legacy may bounded-drain append necessary facts.
- Rejected alternatives: new Legacy identity, fallback, dual authority,
  categorical rejection of valid drain facts.
- Reason: V6 requires deterministic post-barrier routing while expressly
  preserving bounded append-only completion evidence for older work.
- Owner input remaining: none.

### DEC-ARCH-015 — Migration creates an immutable successor Instance

- Decision owner: entailed by V6 migration plus immutable Definition/Instance
  semantic-model identity.
- Decision: exact migration maps immutable Legacy source to one new-model
  successor Instance/Visit/activation.
- Rejected alternatives: mutating source semantic model/Definition; history
  rewrite; general migration/reassignment.
- Reason: both semantic identity and source history are immutable; a uniquely
  mapped successor is the only deterministic migration form.
- Owner input remaining: none.

### DEC-ARCH-016 — Compatibility and external authority stay bounded

- Decision owner: mayf3 for local Architecture; external repository for its
  own design.
- Decision: lists/routes remain compatibility only; external periodic recovery
  is Reconciler-only and Scheduler management is separate.
- Rejected alternatives: implicit permission grant, old list as dispatch feed,
  local dsh consumer design or PR lifecycle command.
- Reason: compatibility and cross-repository ownership are frozen authority
  boundaries, not implementation conveniences.
- Owner input remaining: none.

## 7. Normative Contracts

### CTR-ARCH-001 — Lifecycle and authority

This proposal MUST remain non-authoritative while proposed/unmerged, MUST
whole-supersede v0.3.1 only through a later atomic accepted lifecycle
transaction, and MUST NOT authorize implementation or production apply.

### CTR-ARCH-002 — Explicit semantic-model discriminator

Every Definition Version and Instance MUST carry an immutable explicit
LEGACY_V1 or VISIT_ACTIVATION_V1 identity with enforced equality. Unknown,
missing, mismatched, inferred, or caller-overridden identity MUST fail closed.

### CTR-ARCH-003 — Descriptive Minimal non-reuse

Current descriptive semantic model value 2 MUST NOT be treated as
VISIT_ACTIVATION_V1 unless a later accepted authority proves complete semantic
equality or assigns a distinct non-conflicting encoding. Existing descriptive
rows MUST be inventoried and contained by the implementation/migration Spec.

### CTR-ARCH-004 — Product and Domain boundary

svc-workflow MUST own only the serial workflow kernel and MUST preserve
single-Domain Definition/Instance ownership, unique effective Domain Owner,
strict normal cross-Domain isolation, PostgreSQL as the sole formal workflow
database, and exclusive svc-workflow workflow-table writes.
GLOBAL_SCHEDULER_READ and GLOBAL_DOMAIN_ADMIN MUST remain independent and
bounded exactly to the V6 Scheduler-read and Domain-administration subjects;
neither grants workflow execution/content or implies the other, and no existing
compatibility role receives automatic mapping.

### CTR-ARCH-005 — Definition lifecycle and immutability

Definition lifecycle, publication digest, semantic model, graph, schemas,
owner refs, validator, and published child rows MUST satisfy section 5.3 and
remain immutable after publication.

### CTR-ARCH-006 — VISIT_ACTIVATION_V1 graph

New-model graphs MUST use exactly TASK or TERMINAL, one entry TASK, one
primary ADVANCE per TASK, one deterministic acyclic primary path, earlier TASK
RETURN, configured terminal TERMINATE, reachable nodes, and no excluded
orchestration concepts.

### CTR-ARCH-007 — Owner resolution and SERVICE rejection

TASK entry MUST resolve exactly one enabled canonical HUMAN or AGENT through
the closed owner-reference set. SERVICE remains authentication-only and MUST
NOT own, activate, schedule, or be converted.

### CTR-ARCH-008 — Context and Submission integrity

New-model Context MUST be create-time immutable except for the V0.4.7 bounded managed-INTAKE transition-entry operation: the existing ADVANCE/RETURN into a declared gated TASK may append a new immutable Context revision only when the existing command atomically validates the real producer binding. No existing Context row is updated or deleted. Legacy revisions remain only within accepted Legacy modes. Submission and RETURN references MUST preserve same-Instance binding, immutability, schema/digest, and accepted RETURN 422 semantics. The source Submission and transition Event foreign-key binding remain on the pre-transition Context; when changed, actual previous/new Context references are added only to the existing transition EventData as specified by Product V13 and the paired Owner Specs.

### CTR-ARCH-009 — Instance and Visit immutability

Instance identity fields and semantic model MUST be immutable. Each node entry
MUST create a distinct immutable nodeVisitId; old Visits MUST NOT reopen,
reassign, mutate, delete, or become identified by node/business labels.

### CTR-ARCH-010 — Exactly-one activation

Every active new-model TASK Visit MUST have exactly one mutually exclusive
Human Work Item or Dispatch Intent derived from owner type; TERMINAL MUST have
none. Cardinality MUST be mechanically enforceable and fail closed. Activation
creation MUST NOT itself start Human or Agent execution.

### CTR-ARCH-011 — Immutable activation lifecycle

Activation creation, closure, and eligibility-change facts MUST be immutable,
ordered, command/Event-linked, and rebuildable into active/closed and current
nextEligibleAt projections. A closed activation MUST NOT reopen.

### CTR-ARCH-012 — Initial nextEligibleAt

The Agent TASK Visit transaction MUST generate one server activation timestamp
and persist it atomically as initial nextEligibleAt. It MUST NOT accept a
client value, post-commit fill, or physical commit-instant requirement that
weakens atomicity.

### CTR-ARCH-013 — Singular due predicate and allowlist

Time eligibility MUST be exactly active Dispatch Intent with `nextEligibleAt`
at or before authoritative now. The raw Scheduler projection contains only
section 5.7 fields. Product V9's narrow exception permits the separate normal
ready projection to append only `readinessStatus: "READY"` after Svc has also
proved its fixed prerequisite. No Context, source receipt IDs/digest, content,
business keys, or other predicate is exposed to Scheduler.

### CTR-ARCH-014 — Create atomic closure

New-model Instance, Context 1, entry Visit, correct activation/initial time,
projections/version 1, one Event, Receipt, and audit MUST commit in one
transaction or all commit zero.

### CTR-ARCH-015 — Transition authority and closure

Only the current TASK owner MAY execute a normal Transition. Submission,
source activation closure, target Visit/activation or terminal none,
projection/version, one Event, Receipt, and audit MUST commit atomically.

### CTR-ARCH-016 — RETURN and re-entry

RETURN MUST target a configured earlier TASK, validate accepted same-Instance
references, close source activation, create a distinct target Visit and
activation, and never reopen an old Visit.

### CTR-ARCH-017 — Graph TERMINATE

Graph TERMINATE MUST use a configured non-primary edge and accepted reason
Submission, close source activation, create one terminal Visit, create no
target activation, and commit the complete command closure atomically.

### CTR-ARCH-018 — Cancel and Archive

Cancel MUST preserve current Visit and create no Visit while atomically
closing source activation and committing v0.3.2 cancellation facts. Archive
MUST remain non-destructive and MUST fail closed if an active activation
contradicts terminal/cancelled state.

### CTR-ARCH-019 — Administrative move and manual terminate

Accepted administrative MOVE_TO_NODE and TERMINATE_INSTANCE MUST preserve old
Visit immutability, close source activation, create the correct new TASK or
terminal Visit/activation outcome, and atomically commit Event/Receipt/audit
and one version increment.

### CTR-ARCH-020 — State-command version and Event invariant

State-changing commands MUST acquire CommandReceipt identity before source
Instance and required Domain/Definition reads and MUST NOT invert that order.
Every successful ordinary single-Instance workflow/activation command MUST
increment workflowStateVersion once and create exactly one same-Instance
WorkflowEvent linked to one completed Receipt. ONE_TIME_MIGRATE MUST create
exactly one source migration Event/version increment and one successor initial
Event/version 1 linked to its one Receipt. Infrastructure failure MUST roll
back the complete transaction.

### CTR-ARCH-021 — Idempotency and unknown outcome

Commands MUST use authenticated-principal/idempotency-key identity and JCS
complete-request SHA-256. Same request MUST replay, changed request MUST
conflict, PROCESSING MUST not be taken over, and outcome_unknown MUST reconcile
the exact same request identity.

### CTR-ARCH-022 — Wake and later eligibility update

Authorized wake MUST bind the exact current Visit/activation and set server
now only. A later future time MAY be set only through an accepted,
authenticated, attempt-bound command. Neither path may mutate node/owner,
create activation, or start execution.

### CTR-ARCH-023 — Attempt and lease separation

Workflow-facing attempt identity MUST be nodeVisitId plus stable attemptId plus
exact request. Resource leases MUST remain external attempt-scoped mutual
exclusion and MUST NOT become Workflow identity, graph, activation, or wait.

### CTR-ARCH-024 — Activation-driven bounded delivery

Committed Dispatch Intent activation MUST create or prove a durable bounded
delivery obligation without Workflow Instance/global/business-key discovery.
Delivery retry MUST preserve the same activation and nodeVisitId.

### CTR-ARCH-025 — Recovery-only periodic scans

Periodic scans MAY run only as Reconciler, Watchdog, or Repair, MUST detect
anomalies rather than ordinary work, MUST preserve Visit/activation identity,
MUST avoid business keys, and MAY invoke idempotent audited repair only for a
deterministically repairable anomaly; ambiguous/competing facts MUST be
contained and fail closed.

### CTR-ARCH-026 — Fact/Event integrity and rebuild

All workflow and activation facts, digests, references, sequences, semantic
models, command links, and cardinalities MUST validate before projection
publication. Rebuild MUST create/rewrite no fact and unknown/inconsistent
input MUST fail closed.

### CTR-ARCH-027 — Missing-activation repair

A missing activation MAY be repaired only under separate accepted authority
using the original Visit-entry activation timestamp, proving exact owner,
kind, Visit currentness, and absence of a competitor. Otherwise repair MUST
commit zero.

### CTR-ARCH-028 — One-way new-traffic barrier

The later cutover authority MUST apply one auditable immutable caller-atomic
barrier that cannot move or clear. Post-barrier new traffic MUST explicitly
create VISIT_ACTIVATION_V1 or fail closed. It MUST NOT create Legacy identity,
route/fallback to Legacy, silently fallback, reverse-route, or create permanent
dual authority.

### CTR-ARCH-029 — Bounded Legacy drain

Pre-barrier LEGACY_V1 Instances MAY append only necessary accepted Legacy
facts in bounded DRAIN. They MUST create no new Legacy Definition/Instance,
new-model activation, unrelated write, or historical rewrite.

### CTR-ARCH-030 — Exact one-time migration

ONE_TIME_MIGRATE MUST be plan-bound, separately authorized, idempotent, and
append-only. The plan MUST preassign the source expected version and exact
successor/Definition/Context/target nodeVisitId/owner identities. It MUST create
exactly one explicit new-model successor Instance/Visit/activation and
immutable source mapping without mutating Legacy identity/history; drift or
ambiguity MUST commit zero.

### CTR-ARCH-031 — Manual terminate, replay, and rollback

Legacy MANUALLY_TERMINATE MUST use accepted bounded governance.
HISTORICAL_REPLAY MUST write/schedule nothing. Rollback after new facts exist
MUST be containment and MUST NOT create Legacy fallback or delete/relabel
facts.

### CTR-ARCH-032 — Global Reader compatibility only

Current Global Reader/Coordinator route/role/wire/error/pagination meaning
MUST remain compatibility-only. It MUST NOT grant Dispatch Intent access,
Domain-admin/write, or serve as the normal Scheduler feed.

### CTR-ARCH-033 — Existing list/worklist/HTTP compatibility

Existing Domain/global lists, assigned-to-me, creator drafts, details,
timeline, Submission history, HTTP envelope, error codes, and cursor behavior
MUST remain stable until separately superseded. New-model dispatch MUST NOT
use them for ordinary discovery.

### CTR-ARCH-034 — Principal and self-projection relationship

Verified token.sub MUST remain actor. Accepted self-projection MUST create
only a bounded local identity projection and no owner/global authority.
New TASK owner resolution MUST use an existing enabled canonical Human/Agent.

### CTR-ARCH-035 — Successor and RETURN child boundaries

Accepted exact Principal successor and RETURN 422 Specs MUST retain their
bounded meanings and MUST NOT imply general reassignment, new-model authority,
DRAFT/NORMAL reuse, or changed Transition selection.

### CTR-ARCH-036 — Legacy contract reconciliation

Legacy Definition/Create/Transition/Query/Storage/Admin/Import/Auth/HTTP
contracts MUST remain historical/compatibility authority in their declared
scope. They MUST NOT authorize new-model code; a later implementation Spec
MUST explicitly map every changed and retained contract.

### CTR-ARCH-037 — External interoperability ownership

svc-workflow interoperability MUST require external periodic recovery to be
Reconciler-only and Scheduler management separate from normal dispatch. This
Architecture MUST define no dsh consumer design or external PR lifecycle
action.

### CTR-ARCH-038 — Authority and execution sequencing

Implementation MAY begin only from a base containing accepted V6, accepted
v0.4.0, and an independently accepted implementation Spec with contracts
authority. Architecture acceptance, code, schema, external readiness,
cutover, and production apply MUST remain distinct gates.

### CTR-ARCH-039 — Audit, security, and publication barriers

Successful and authenticated-denied protected activation/read/write/repair
operations MUST have durable non-sensitive audit. Protected read audit MUST
precede publication; protected write audit MUST be atomic; revoke/disable and
unavailable authorization/audit MUST fail closed. Required audit MUST be
retained for exactly 365 days. This Architecture authorizes no new audit-read
or external-export surface.

### CTR-ARCH-040 — No hidden expansion

No child Spec, API, schema, migration, code, test, runtime setting, or external
integration MAY add a node/wait/lease/product concept, cross-repository
permission, trust expansion, or production coordinate absent from V6 and this
Architecture without a lawful higher-authority change.

## 8. Acceptance

Every Acceptance below has exactly one owning Contract. Review evidence MAY be
collected by a fresh Architecture reviewer at this proposal Head; executable
evidence belongs to the later accepted implementation Spec and its candidate.
An Acceptance is not production authorization.

### ACC-ARCH-001 — Lifecycle and authority fields

- Contracts: CTR-ARCH-001
- Method: parse frontmatter and lifecycle statements at the exact proposal Head.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: proposed Architecture, whole supersession of v0.3.1, V6 parent, and both implementation and production authority set to none.
- Required evidence: parsed fields plus exact-path diff against the pinned base.
- Failure condition: any accepted claim, partial supersession, authority grant, or ancestor/map mutation.

### ACC-ARCH-002 — Semantic-model discriminator

- Contracts: CTR-ARCH-002
- Method: Architecture model review plus later persistence/constraint tests on DefinitionVersion and Instance.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: both carry explicit immutable LEGACY_V1 or VISIT_ACTIVATION_V1 and equality is enforced.
- Required evidence: model mapping, schema constraints, and negative mutation/mismatch cases.
- Failure condition: missing, mutable, mismatched, or inferred semantic identity.

### ACC-ARCH-003 — No silent Minimal reuse

- Contracts: CTR-ARCH-003
- Method: compare accepted authority with descriptive base source and later migration mapping.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: the current numeric Minimal value is inventoried and contained, never silently treated as VISIT_ACTIVATION_V1.
- Required evidence: source observation, data inventory plan, and negative aliasing test.
- Failure condition: numeric or behavioral coincidence is used as authority for new traffic.

### ACC-ARCH-004 — Product and Domain boundary

- Contracts: CTR-ARCH-004
- Method: Architecture dependency review and later Domain authorization tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: Workflow Product owns Domains; enabled Domain and role authorization are required; cross-Domain references fail; Scheduler-read and Domain-admin capabilities remain independent, bounded, and unmapped from legacy roles by default.
- Required evidence: authority/storage graph and allow/deny/cross-Domain/capability non-implication test matrix.
- Failure condition: orphan Domain, inactive-Domain execution, cross-Domain acceptance, non-PostgreSQL or external write authority, capability composition, or automatic legacy-role grant.

### ACC-ARCH-005 — Definition lifecycle

- Contracts: CTR-ARCH-005
- Method: lifecycle model inspection plus later publication and immutability tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: Definition-Version DRAFT is editable; PUBLISHED is immutable and may create Instances; DEPRECATED and REVOKED reject new creation; REVOKED blocks ordinary commands; new-model nodes never reuse Legacy DRAFT/NORMAL.
- Required evidence: DRAFT/PUBLISHED/DEPRECATED/REVOKED state table, digest proof, and positive/negative lifecycle cases.
- Failure condition: mutable published content, creation from DEPRECATED/REVOKED, ordinary REVOKED command, or Legacy node-lifecycle reuse for new traffic.

### ACC-ARCH-006 — Graph validity

- Contracts: CTR-ARCH-006
- Method: graph-validator review plus later invalid-graph fixtures.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: only TASK and TERMINAL, valid entry, one primary ADVANCE per TASK, optional RETURN, configured TERMINATE, and no wait node.
- Required evidence: validator rules and fixtures for every allowed and rejected edge shape.
- Failure condition: ambiguous ADVANCE, invalid RETURN, unconfigured TERMINATE, or added node concept.

### ACC-ARCH-007 — Owner and SERVICE rules

- Contracts: CTR-ARCH-007
- Method: definition publication review plus later principal-resolution authorization tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: the closed owner-reference set resolves to one enabled Human or Agent; SERVICE is rejected for work ownership and remains auth-only.
- Required evidence: resolution matrix covering enabled, disabled, missing, ambiguous, and SERVICE principals.
- Failure condition: unresolved/disabled owner proceeds, SERVICE owns work, or the owner-reference set expands.

### ACC-ARCH-008 — Context and Submission integrity

- Contracts: CTR-ARCH-008
- Method: command model review plus later mutation and reference-integrity tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: new Context revisions are immutable; only the exact managed-INTAKE gated-entry transition may append one, while the source Submission remains Visit- and old-Context-scoped and all references remain in one Instance.
- Required evidence: field immutability map; absent/null/object distinction; JCS preservation of all non-prerequisite members; event/receipt/version/reference tests; negative cross-Instance/mutation cases.
- Failure condition: arbitrary Context mutation, Submission reuse, mismatched previous/new Context EventData, or cross-Instance linkage succeeds.

### ACC-ARCH-009 — Instance and Visit immutability

- Contracts: CTR-ARCH-009
- Method: state-transition review plus later persistence invariant tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: Instance pins one ACTIVE DefinitionVersion and semantic model; each entry or re-entry creates a distinct immutable nodeVisitId.
- Required evidence: creation/re-entry traces and immutability constraint results.
- Failure condition: DefinitionVersion drift, Visit reuse, or current-node identity substitutes for nodeVisitId.

### ACC-ARCH-010 — Exactly-one activation

- Contracts: CTR-ARCH-010
- Method: activation invariant review plus later Human and Agent Visit transaction tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: each new-model Visit atomically creates exactly one HumanWorkItem or DispatchIntent and never starts execution in that transaction.
- Required evidence: mutually exclusive fixture results, uniqueness proof, and execution-start absence.
- Failure condition: zero, both, duplicate, post-commit fill, or direct start is observed.

### ACC-ARCH-011 — Activation lifecycle facts

- Contracts: CTR-ARCH-011
- Method: fact-model inspection plus later close and immutability tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: creation/closure/eligibility changes are immutable facts; active/closed and current eligibility are projections; closure is terminal.
- Required evidence: fact schemas, projector cases, and duplicate/reopen negative cases.
- Failure condition: in-place historical rewrite, second close, reopen, or mutable status becomes authority.

### ACC-ARCH-012 — Initial eligibility timestamp

- Contracts: CTR-ARCH-012
- Method: transaction-boundary review plus later create/transition transaction tracing.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: server authors activationAt and initial nextEligibleAt in the same activation transaction without requiring the physical commit instant.
- Required evidence: transaction trace and tests rejecting client or post-commit timestamp fill.
- Failure condition: client authority, null-then-fill, post-commit fill, or commit-instant dependency.

### ACC-ARCH-013 — Due predicate and allowlist

- Contracts: CTR-ARCH-013
- Method: query semantics review plus later candidate-selection tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: the raw time-due predicate is active Dispatch Intent and nextEligibleAt at or before now; only the separate Product V9 ready projection adds `readinessStatus: READY`, with no sensitive or business-key field.
- Required evidence: response-key/schema snapshot, sensitive-marker scan, and boundary-time/closed-activation cases.
- Failure condition: alternate due definition, closed work delivery, missing/extra record field, sensitive content, or business/node key appears.

### ACC-ARCH-014 — Create closure

- Contracts: CTR-ARCH-014
- Method: command-closure review plus later atomicity and failure-injection tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: one transaction creates Instance, entry Visit, owner, activation, initial Event, receipt, audit, and one version increment.
- Required evidence: committed row/fact set and rollback traces for each injected failure point.
- Failure condition: partial visibility, missing artifact, or version/Event mismatch.

### ACC-ARCH-015 — Transition closure

- Contracts: CTR-ARCH-015
- Method: transition model review plus later ADVANCE/RETURN/TERMINATE transaction tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: authorization and edge selection precede mutation; source activation closes and target Visit/activation is created when applicable in one transaction.
- Required evidence: success and rollback traces with Event, receipt, audit, and version outcomes.
- Failure condition: selection after mutation, partial close/create, or non-atomic evidence.

### ACC-ARCH-016 — RETURN re-entry

- Contracts: CTR-ARCH-016
- Method: graph/Visit review plus later multi-visit RETURN fixtures.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: RETURN follows the configured earlier reachable TASK target and creates a fresh Visit and activation.
- Required evidence: repeated-node history showing distinct nodeVisitId and target resolution.
- Failure condition: Visit reuse, wrong target, no target acceptance, or source activation remains active.

### ACC-ARCH-017 — Graph TERMINATE

- Contracts: CTR-ARCH-017
- Method: graph-validator and command review plus later configured/unconfigured TERMINATE tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: only configured TASK TERMINATE closes the source activation and Instance, creates exactly one terminal Visit, and creates no target activation.
- Required evidence: positive configured trace and negative absent-edge case.
- Failure condition: implicit TERMINATE, target activation creation, missing terminal Visit, or unclosed source activation.

### ACC-ARCH-018 — Cancel and Archive

- Contracts: CTR-ARCH-018
- Method: compare v0.3.2 semantics plus later cancel/archive transaction tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: Cancel stays on the current Visit, creates no Visit, atomically closes the current activation, increments version once, emits one Event, and Archive rejects active activation.
- Required evidence: v0.3.2 relation table and success/denial/rollback traces.
- Failure condition: Cancel moves Visits, leaves active work, or Archive accepts active work.

### ACC-ARCH-019 — Administrative commands

- Contracts: CTR-ARCH-019
- Method: Admin Recovery authority review plus later MOVE and MANUALLY_TERMINATE tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: reason and idempotency are required; MOVE closes source and creates target Visit/activation; terminate creates no target activation; both are atomic.
- Required evidence: authorized/unauthorized traces, reason audit, and rollback results.
- Failure condition: partial mutation, missing reason/audit, Visit reuse, or unauthorized recovery.

### ACC-ARCH-020 — Version and Event invariant

- Contracts: CTR-ARCH-020
- Method: state-command inventory plus later lock-order/concurrency/idempotency tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: each ordinary successful single-Instance command adds exactly one version and one Event; migration adds one source and one successor Event/version outcome; denies/no-ops add neither.
- Required evidence: lock trace plus command-by-command and migration source/successor version/Event matrix under success, retry, conflict, and denial.
- Failure condition: lock inversion, skipped/double per-Instance version, wrong per-Instance Event count, missing Receipt linkage, or denied mutation.

### ACC-ARCH-021 — Idempotency and unknown outcome

- Contracts: CTR-ARCH-021
- Method: retry protocol review plus later same-key/different-key and injected-outcome-unknown tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: one stable command identity returns the same terminal receipt; outcome_unknown is reconciled before any retry decision.
- Required evidence: durable receipt traces and duplicate/conflict/reconciliation cases.
- Failure condition: duplicate state change, regenerated key after ambiguity, or a guessed outcome.

### ACC-ARCH-022 — Wake and eligibility update

- Contracts: CTR-ARCH-022
- Method: eligibility command review plus later authorization-matrix wake/update tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: eligibility mutation requires command-specific authenticated authorization per §5.8 (external event, dependency completion, authorized manual action, or accepted attempt-bound Scheduler policy); it binds the exact current Visit/activation and sets server now, or an accepted bounded future time; the immutable eligibility fact and Event are committed atomically; wake is a hint.
- Required evidence: authorization matrix, fact/Event trace, and lost/duplicate wake cases.
- Failure condition: unauthorized actor update, arbitrary timestamp, mutation of node or owner, activation creation, or partial commit.

### ACC-ARCH-023 — Attempt and lease boundary

- Contracts: CTR-ARCH-023
- Method: interoperability review plus later attempt/lease concurrency tests in the external consumer boundary.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: stable attempt identity binds to one nodeVisitId; lease state is attempt-scoped outside workflow lifecycle authority.
- Required evidence: retry traces, uniqueness mapping, and lease-expiry cases preserving Visit identity.
- Failure condition: retry creates a Visit, attempt spans Visits, or lease state becomes workflow authority.

### ACC-ARCH-024 — Activation-driven delivery

- Contracts: CTR-ARCH-024
- Method: normal-path architecture review plus later bounded worker scheduling tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: normal Agent delivery is triggered only by committed active due Dispatch Intent facts via the bounded delivery obligation, with no Workflow Instance/global/business-key discovery scan.
- Required evidence: trigger trace and scan-source proof.
- Failure condition: table-wide, summary, or business-key scan drives normal delivery, or uncommitted intent is consumed.

### ACC-ARCH-025 — Recovery-only scans

- Contracts: CTR-ARCH-025
- Method: worker-role review plus later Reconciler/Watchdog/Repair fault-injection tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: scans only detect or deterministically repair missed/stuck/inconsistent facts, contain ambiguity, and preserve nodeVisitId and canonical activation identity.
- Required evidence: role-to-query map and lost-wake, stuck-attempt, and missing-projection repair traces.
- Failure condition: scan becomes normal feed, creates replacement Visit, or rewrites canonical facts.

### ACC-ARCH-026 — Fact and Event integrity

- Contracts: CTR-ARCH-026
- Method: replay model review plus later projection deletion and Event/fact corruption tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: projections rebuild deterministically from immutable canonical facts and Events; integrity violations fail closed and audit.
- Required evidence: clean rebuild equality, mismatch detection, and audited containment traces.
- Failure condition: mutable projection is authoritative, corruption is ignored, or rebuild changes facts.

### ACC-ARCH-027 — Missing-activation repair

- Contracts: CTR-ARCH-027
- Method: migration/repair proof review plus later fixture tests for provably absent historical activation.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: repair adds the one deterministically derived missing activation to the same Visit without rewriting history or creating a Visit.
- Required evidence: absence proof, deterministic derivation, idempotent repair receipt, and ambiguity rejection.
- Failure condition: ambiguous repair proceeds, Visit changes, duplicate activation appears, or historical facts are rewritten.

### ACC-ARCH-028 — One-way barrier

- Contracts: CTR-ARCH-028
- Method: barrier protocol review plus later pre/post-barrier creation tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: one immutable barrier exists; post-barrier new traffic requires VISIT_ACTIVATION_V1 and fails closed with no fallback or reverse routing.
- Required evidence: barrier record, boundary-time cases, and prohibited fallback/dual-write tests.
- Failure condition: barrier mutation, Legacy new creation after barrier, dual authority, or rollback across the barrier.

### ACC-ARCH-029 — Legacy drain

- Contracts: CTR-ARCH-029
- Method: Legacy compatibility review plus later pre-barrier drain command tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: only bounded DRAIN completes in-flight Legacy work while appending receipts, Events, audit, and version facts without changing Legacy business semantics.
- Required evidence: allowed-command inventory, append-only traces, and post-barrier new-Legacy rejection.
- Failure condition: Legacy mutation broadens, evidence is absent, or drain becomes new-traffic authority.

### ACC-ARCH-030 — One-time migration

- Contracts: CTR-ARCH-030
- Method: migration design review plus later dry-run and atomic failure-injection fixtures.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: explicit ONE_TIME_MIGRATE uses preassigned source/target identities, closes/marks complete source Legacy work, creates one pinned successor new-model Instance/Visit/activation and immutable mapping, and is idempotent.
- Required evidence: exact plan, eligibility proof, source/successor/mapping/Event/version trace, retry receipt, and rollback cases.
- Failure condition: source semantic identity mutates, migration is implicit, partial visibility occurs, or multiple successors appear.

### ACC-ARCH-031 — Manual terminate, replay, and rollback

- Contracts: CTR-ARCH-031
- Method: containment runbook review plus later MANUALLY_TERMINATE and HISTORICAL_REPLAY fixtures.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: terminate closes work with durable reason; replay is read-only; rollback uses containment and repair only and never reverses the barrier.
- Required evidence: command traces, replay no-write proof, and containment exercise.
- Failure condition: replay mutates, active work survives terminate, new Legacy traffic resumes, or reverse routing occurs.

### ACC-ARCH-032 — Global Reader compatibility

- Contracts: CTR-ARCH-032
- Method: accepted Global Reader relationship review plus later protected-route authorization/query tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: the role remains current route/role compatibility only and grants neither normal dispatch-feed authority nor work permission.
- Required evidence: route matrix and negative candidate/permission tests using only the role.
- Failure condition: role alone exposes dispatch candidates, permits work, or changes lifecycle.

### ACC-ARCH-033 — List, worklist, and HTTP compatibility

- Contracts: CTR-ARCH-033
- Method: interface inventory plus later compatibility endpoint tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: existing Instance/Visit/legacy worklist shapes remain bounded diagnostics or Legacy compatibility surfaces and never become canonical activation delivery.
- Required evidence: endpoint-to-authority map and negative normal-feed tests.
- Failure condition: a compatibility endpoint grants permission, defines due work, or replaces activation identity.

### ACC-ARCH-034 — Principal and self projection

- Contracts: CTR-ARCH-034
- Method: accepted Principal/self-projection authority review plus later authorization and projection tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: Principal identity supplies auth facts only; canonical role reads and same-Principal self filtering are preserved as projections; work eligibility still uses activation owner facts.
- Required evidence: identity/role/owner matrix and stale-projection denial cases.
- Failure condition: projection becomes ownership authority, SERVICE owns work, or self filter expands global access.

### ACC-ARCH-035 — Accepted child boundaries

- Contracts: CTR-ARCH-035
- Method: child-Spec relationship table review plus later regression cases.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: exact Principal successor and RETURN 422 behavior are preserved only in their accepted scopes and do not authorize DRAFT/NORMAL reuse or general reassignment.
- Required evidence: authority matrix and RETURN invalid-target plus successor migration cases.
- Failure condition: child authority is generalized or conflicts with new-model invariants.

### ACC-ARCH-036 — Legacy contract reconciliation

- Contracts: CTR-ARCH-036
- Method: later implementation-Spec contract-by-contract review against the enumerated accepted legacy set.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: every legacy contract is classified retained, compatibility-only, replaced, or inapplicable, with no silent authority carryover.
- Required evidence: complete reconciliation matrix with exact authority IDs and stable references.
- Failure condition: an affected legacy contract is omitted or directly treated as new-model implementation authority.

### ACC-ARCH-037 — External ownership boundary

- Contracts: CTR-ARCH-037
- Method: local interoperability acceptance review without changing an external repository.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: external periodic recovery is Reconciler-only, Scheduler management remains separate, and this Architecture contains no dsh consumer or external lifecycle design.
- Required evidence: local protocol acceptance matrix and explicit external-owner handoff boundary.
- Failure condition: normal polling is authorized, Scheduler and Reconciler collapse, or cross-repo lifecycle action appears.

### ACC-ARCH-038 — Authority sequencing

- Contracts: CTR-ARCH-038
- Method: governance check at Architecture review and again before any implementation work.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: accepted V6, accepted v0.4.0, and independently accepted implementation Spec all precede code; schema, external readiness, cutover, and production apply remain separate gates.
- Required evidence: exact authority heads and independent lifecycle records at each gate.
- Failure condition: proposal authorizes implementation, one gate implies another, or production coordinates appear.

### ACC-ARCH-039 — Audit and publication barriers

- Contracts: CTR-ARCH-039
- Method: security architecture review plus later allow/deny, audit-outage, disable/revoke, and protected-read publication tests.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: non-sensitive durable audit covers required operations for exactly 365 days; read audit precedes publication; write audit is atomic; unavailable auth/audit fails closed; no new read/export surface exists.
- Required evidence: retention configuration, redaction review, transaction traces, and outage/disable cases.
- Failure condition: unaudited publication/mutation, sensitive payload in audit, stale authorization success, retention not exactly 365 days, or a new read/export surface.

### ACC-ARCH-040 — No hidden expansion

- Contracts: CTR-ARCH-040
- Method: fresh Architecture and later implementation-diff review against V6 frozen points.
- Environment: exact proposal Head for Architecture review; later accepted implementation candidate for executable cases.
- Expected result: no new node, wait, lease, product, permission, trust boundary, external lifecycle action, or production coordinate is introduced.
- Required evidence: semantic diff checklist and explicit frozen-point scan.
- Failure condition: any hidden expansion appears without a lawful higher-authority change.

## 9. Alternatives and disposition

The following alternatives were considered and rejected:

- Infer new versus Legacy semantics from graph shape, metadata, node key, numeric
  coincidence, or a global cutover flag. Rejected because replay and migration
  would become nondeterministic and historical identity could drift.
- Mutate an existing Legacy Instance into the new semantic model. Rejected
  because the Instance semantic discriminator is immutable and Legacy history
  must remain truthful.
- Keep two active authorities and route opportunistically. Rejected because V6
  requires a one-way barrier, fail-closed post-barrier creation, and no fallback.
- Use Instance/current-node identity for delivery. Rejected because re-entry
  makes nodeVisitId the only unambiguous runtime work identity.
- Treat mutable status columns or queue messages as canonical activation facts.
  Rejected because reconstruction, repair, and atomic closure require immutable
  facts and deterministic projections.
- Make periodic scans the normal dispatch source. Rejected because normal
  delivery is activation-driven and scans are bounded recovery roles only.
- Use the Global Reader or existing list/worklist HTTP surface as a dispatch
  permission or feed. Rejected because those authorities are compatibility and
  diagnostics only.
- Put lease lifecycle into svc-workflow. Rejected because V6 freezes workflow
  lifecycle ownership locally and attempt-scoped leases externally.

## 10. Migration, compatibility, containment, and rollback

### 10.1 Pre-barrier proof

Before a production authority could select coordinates, a later accepted
implementation Spec MUST define inventory and dry-run evidence for:

1. every DefinitionVersion and Instance semantic-model classification;
2. every current descriptive numeric value and its non-alias mapping;
3. every active Legacy Instance eligible for DRAIN, ONE_TIME_MIGRATE, or
   MANUALLY_TERMINATE;
4. every new-model Visit and its exactly-one activation proof;
5. every Event/fact/projection consistency check;
6. all bounded worker and authorization readiness evidence; and
7. exact rollback-by-containment commands and observability.

This Architecture selects no production time, percentage, tenant, Domain,
Principal, concurrency value, feature flag, or deployment order.

### 10.2 Compatibility periods

Before the barrier, Legacy creation and execution remain governed by existing
accepted Legacy authorities. After the barrier, no new Legacy Instance may be
created. Pre-barrier Legacy Instances may only use the bounded modes in
CTR-ARCH-029 through CTR-ARCH-031. New-model instances never fall back to
Legacy and never use Legacy DRAFT/NORMAL lifecycle semantics.

Existing Global Reader, list, query, worklist, HTTP, Principal, and
self-projection surfaces remain only within their exact accepted compatibility
or diagnostic scope. Compatibility does not grant delivery, ownership, command,
or new-model lifecycle authority.

### 10.3 Containment and rollback

Containment MAY pause new-model creation or delivery, stop individual external
attempt acquisition, fail commands closed, repair deterministic projections,
or manually terminate explicitly selected work through an authorized command.
It MUST preserve canonical facts, nodeVisitId, immutable semantic identity,
receipts, Events, and audit.

Rollback MUST NOT move the barrier, resume post-barrier Legacy creation, reverse
route a new-model Instance, delete accepted evidence, or restore dual
authority. Recovery proceeds forward through replay, deterministic repair,
bounded retry with the same idempotency identity, or lawful superseding
authority.

### 10.4 Required later implementation sequencing

The next fresh author MAY create an implementation Spec only after v0.4.0 is
independently accepted. That Spec must name exact schema/API/command/worker/test
changes and reconcile all legacy contracts in CTR-ARCH-036. Code, schema
migration, external interoperability readiness, production cutover, and
production apply each require their own lawful authority and evidence.

## 11. Open questions and readiness

~~~text
OPEN_OWNER_DECISIONS = NONE
NORMATIVE_TBD = NONE
UNRESOLVED_AUTHORITY_CONFLICT = NONE
PARTIAL_SUPERSESSION = NONE
BLOCKED_DESIGN = NONE
CONTRACT_COUNT = 40
CONTRACTS_WITH_ACCEPTANCE = 40
ACCEPTANCE_COUNT = 40
SEMANTIC_REVIEW_RESULT = ACCEPT
IMPLEMENTATION_READY = NO
PRODUCTION_READY = NO
~~~

The absence of an Architecture-level open decision does not grant
implementation authority. Implementation remains blocked on independent
acceptance of this Architecture and a later independently accepted
implementation Spec.

## 12. AUTHOR output

~~~text
SPEC_GOVERNANCE_MODE = AUTHOR
SPEC_ID = SVC_WORKFLOW_ARCHITECTURE_V0_4_0
AUTHORITY_ID = SVC_WORKFLOW_ARCHITECTURE_V0_4_0
SPEC_KIND = invariant
STATUS = accepted
AUTHORITY_LEVEL = architecture
IMPLEMENTATION_AUTHORITY = none
PRODUCTION_APPLY_AUTHORITY = none
PRIMARY_PARENT_AUTHORITY = SVC_WORKFLOW_PRODUCT_BOUNDARY_V6
EXTERNAL_AUTHORITIES = NONE (local interoperability acceptance only)
WHOLE_SUPERSEDES = SVC_WORKFLOW_ARCHITECTURE_V0_3_1
OPEN_OWNER_DECISIONS = NONE
NORMATIVE_TBD = NONE
PARTIAL_SUPERSESSION = NONE
CONTRACT_COUNT = 40
CONTRACTS_WITH_ACCEPTANCE = 40
ACCEPTANCE_COUNT = 40
SEMANTIC_REVIEW_RESULT = ACCEPT
~~~

The reviewed semantic Head `2a91d0c762a5910710c87a11e592d07b2a78e565`
received a fresh independent fixed-head `ACCEPT` review under the Owner
ruling `KEEP_ACCEPTED_V6`; the resulting lifecycle-only final accepted
candidate Head still requires a fresh independent final-head recheck before
merge. The author of this proposal did not perform that acceptance.
