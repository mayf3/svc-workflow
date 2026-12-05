---
spec_id: SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1
title: 原求助工单的指定真人决定、可信收件与解案凭证
status: accepted
accepted_by: mayf3
accepted_at: 2026-12-05
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
repo: mayf3/svc-workflow
candidate_base: ad24b568503c03266abdca9383be2a81b4661281
scope:
  - source-assistance-case-decision-handoff
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V13
  - SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
external_authorities:
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_HUMAN_GATE_PROTOCOL_V1
    revision: 372d5896d130812ec265e7097b62c63f55d4c536
    relation: interoperates_with
supersedes: []
superseded_by: null
owners:
  - mayf3
---

# 原求助工单的指定真人决定、可信收件与解案凭证

**提交独立评审的 Svc 草案。** 从新生原案的 OWNER_PENDING 阶段登记处置责任。只有实证支持的新授权、新取舍或指定本人独知事实，才允许在受管范围建立 HUMAN_REQUIRED、群通知与本人的可办理问题。本人答复可在原案查到，解案依然由合法业务命令作出。

## 1. 目标

A 遇到例行故障时，原责任人能继续修复。B 确实需要本人许可时，工作台和既有 HUMAN_GATE 渠道引用同一问题。同一次升级、同一修订可以答复一次。本人能区分已记录答复、Svc 已收、原案已解、Core 已接纳恢复和业务已验收。

## 2. 范围

Svc 拥有原 Case、显式升级、问题版本、收件验证、与实际解案的关联，以及未解案的期限与后继。Personal 拥有可信本地登录、界面、私有待交付事务与展示。渠道/身份系统拥有真实性、外部身份绑定和撤销事实。Core 拥有执行账本与单次恢复。升级前的分类适用于显式启用、在边界生效后新建的原案。已经存在的升级走原有期限与既有通知。原案收件适用于合法登记的渠道，旧案回溯、角色变更、扩展全域权限、自动替本人解案、迁移 60 个历史实例及生产写入均不在本合同内。

## 3. 权威和依赖

源问题、责任与收件路由为 NEW、EXEC_PLAN、CONTROLLED、docs-first。受管 cohort 的升级前置 guard 改变一部分 Owner escalation 可接受输入，须依 §13 完成 owning authority 的配对 SUPERSEDE/正式兼容裁定后才能接受和启用这一变化。基底及本仓权威见 frontmatter。Product V13 与 Architecture V0.4.7 的本地权威索引所指原文在该基底缺失，已在恢复候选 `17c47b544b976f05be051224370c60816e25cf9b` 对照。接受前须在实际 authority branch 确认父链。Storage V0.3 的业务 Event、命令 receipt 基数及 Owner 风险边界继续生效。本提案新增可选原案问题与运输侧记录。已有升级与解案命令的合法身份、状态/CAS、managed effect、借助 Svc 真实证据单次恢复等规则全部承接。

Core 的 `AGENT_CORE_WORKFLOW_HUMAN_GATE_PROTOCOL_V1#CTR-HG-001..008` 是对方接受的消费合同。Personal 固定输入是 Git 远端 `mayf3/personal-agent@06b9659a390fafc99f28c719a31389c368657ac1:docs/workflow-decision-integration.md`，blob `4f7498ecbc17cfff87baba3248ebf5fba6a5438a`。初稿坐标为 `4e55dd58e70bb858fc7194988d89cc14b9f88a92`，文中自称 `mayf3/personal`。该文件是接入提案。身份映射、渠道验真、指定关系与双方的有效授权须各由所属方固定来源和版本。未接受、撤销、无法读回或矛盾时，相应操作 fail closed。

## 4. 当前状态

`STATE-ADH-001` — 2026-12-02 检查上述本地 Git 坐标，Svc 的普通原案支持请求、显式升级、Domain Owner 解案和域内 owner-inbox；Core 定义了三种事实投影；Personal 提出独立工作台收件。本仓所查入口没有下面的定向问题、跨渠道收件唯一性和原键查询。依据为 `OBS-ADH-001..003`。这是源码状态，生产行为另需证据。

## 5. 观察

| ID | 来源与核对方法 | 所见 |
|---|---|---|
| OBS-ADH-001 | Svc 基底 `src/http/mod.rs`、`src/http/handlers/assistance.rs`、`src/store/postgres/workflow_instance_repository/assistance_transaction/{checks,write,query}.rs` 和 migrations 0021/0022 | 已存在的 Owner 操作核验 actor、Domain、Case、当前 Visit 及版本并产生真实 Case/Event。managed 写路径还先检查 effect。 |
| OBS-ADH-002 | 读取固定 Core HUMAN_GATE §§9–10 的三项封闭投影与反例 | reply、渠道 ACK、Owner resolve、恢复和业务满足各有各的证据。24 小时从原显式升级起算。 |
| OBS-ADH-003 | 读取固定 Personal 提案的决定键、交付与回读段 | 本地事务负责原 request ID 和待交付记录，收件方须串行决定源修订的有效答复。 |

## 6. 主张

`CLM-ADH-001`（SUPPORTED）— Svc 能判断谁在本域有权显式解案。仅凭该合法路径无法证明另一渠道的消息是指定本人的有效答案。三个来源各能证明其所拥有的事实，工作台的一次点击无法推导整条链已完成。

## 7. 证据关系

`EVD-ADH-001` 以 `OBS-ADH-001..003` SUPPORTS `STATE-ADH-001` 和 `CLM-ADH-001`，日期、版本与方法见 §§3–5。结论限于合同比对和源码定位。后述三仓实测方能说明收件、解案、恢复的真实接通情况。

## 8. 决策

`DEC-ADH-001`（拟议，owner mayf3）— 新生受管 Case 先持有分类责任；仅当前受权真人的实质问题可以经原 Owner 命令产生升级 Event。每一显式升至 HUMAN_REQUIRED 的 Event 最多拥有一个源问题。文字、卡片、设备、所属渠道、提醒次数都不参与身份。让有权读者知道原任务正在等什么，仅把经核实必须由该指定人回答的问题放入可办面。

`DEC-ADH-002`（拟议，owner mayf3）— Svc 原案保存每修订的唯一有效答复和 verifiable receipt。本人确认产生的是该次答复。保持 Domain Owner 命令、managed REVIEW、Core 恢复消费各自的原围栏。新界面和机器收件角色均不获得业务授权。

## 9. 合同

### CTR-ADH-001 — 原问题、合法生产者与必要性

问题身份 Q 是 `(domainId,workflowInstanceId,nodeVisitId,assistanceCaseId,escalationEventId)`，构件均为原事实 UUID。`questionId=escalationEventId`。Svc MUST 从真实的显式 Owner 升级命令、原 `ASSISTANCE_ESCALATED_TO_HUMAN` Event 及当前 Case 交叉取值。人工安排、系统重试或模型生成的 escalation 标签不能生成 Q。对于 CTR-ADH-007 的新生受管 Case，该 sidecar 必须在受权升级事务一次建立，绑定原分类修订，维持原业务 Event 数和 CAS。单独的 Q 维护不得为未通过源端 guard 的新生 Case 事后补登。原合法升级沿用原链路，历史记录不自动生成新卡。

问题生产者 MUST 保存原验收引用、已尝试措施与可回查结果、负责人、下一步，以及一项明确结构化分类。引用须有相同业务范围、获准可读、实际可取证的源记录；普遍规则、文本印象、重试次数、最后更新时间均不足证。给已获权的域内进度读者的结论如下：

| 分类 | 须能复核的事实 | 责任与可办理性 |
|---|---|---|
| TECHNICAL | 原技术条件、权限内可执行动作、承担者或修复工单 | 原角色修复并回测原验收，无本人卡。 |
| EFFECT_UNKNOWN | 原操作键或受托尝试、权威结果读取面及不确定项 | 原责任人按原键对账，证据未明不再次启动副作用，无本人卡。 |
| THIRD_PARTY_WAIT | 真实外部依赖、负责跟进的角色及解除条件 | 原责任人跟进。等待他人不等于等待本人。 |
| EXISTING_DECISION | 旧决定的验证凭证、授权主体、范围、期限、未撤销依据与对当前请求的覆盖关系 | 有权的原角色复用仍有效决定。范围或时效无法证实时继续核实。 |
| PERSONAL_DECISION | 新许可、新取舍或本人独知事实的类别、原验收、已做措施、明确待决定的命题、各允许选项及后果、旧决定不覆盖的依据、受权指定凭证 | 仅当前获指定且身份已验证的本人能收到这项可办问题。 |
| UNCLASSIFIED | 任一必要事实未核得或多证据矛盾 | 原 Owner 继续收证，保持已有 Case/期限，禁止产生可办卡。 |

分类发生在新生受管 Case 的真实升级之前，见 CTR-ADH-007。各非本人类均保持 OWNER_PENDING，原角色回执或有责任人的等待事实在源端可查。合法升级后仍按 Core HUMAN_GATE 合同通知、核实和计时。

### CTR-ADH-002 — 维护、授权读取和修订

定义前缀 `/internal/v1/assistance-cases/{assistanceCaseId}/decision-questions/{questionId}`，下文简称 Q 路径。源端维护为 `PUT <Q>`，必须由真实当前 Domain Owner 经现有 `workflow.execute`、canary guard、实例/Case/Visit/Owner 锁及 CAS 执行；请求精确绑定 `expectedWorkflowStateVersion,expectedSourceRevision,classification,evidenceRefs,recipientDesignationRef,prompt,options` 和原 Idempotency-Key。新生受管问题由合法升级事务创建 revision 1，独立 PUT 不得抢建或绕过该事务；其后对现有 Q 要求当前的正整数 revision。后续原子递增。非本人类的 prompt/options/recipientDesignationRef 使用 null；本人类要求完整。选项固定为 `optionId,label,consequence`。保留 optionId=DECLINE 表示允许拒绝，其他标识表示可选的决定。问题语境含可读的原目标、依据及风险。每个证据引用至少有已登记的来源类型、不可变记录 ID/版本及适用范围；原始业务内容只在已有权限内按需读取。源端核实所需证据类别和状态后才能发布。具体证据可用性由所属方承担；任一未知归为 UNCLASSIFIED。变更选项、依据、目标或应答人须对未答修订序列化换版，旧修订退出可办。已答修订的答案不可改写；若必须重问，Owner 提供新的实质决定依据，显式建立后继修订，保留历史、关联和原截止时刻。

定向读 `GET <Q>` 和域限定列表 `GET /internal/v1/assistance-cases/decision-questions?domainId=<uuid>&limit=N[&afterQuestionId=<uuid>]` 只返回对真实相关 HUMAN 已授权、且仍符合上述条件的个人问题。分页按 questionId UUID 正序，N 在 1..100；以返回的最后一项为下一页游标，每页重验授权，重复读取按 Q 去重。授权由服务端的可信认证上下文、真实受权代表关系、本人当前启用的 canonical HUMAN、受核验的该域指定关系及原案可见性共同决定。列表不接受 `humanPrincipalId` 切换身份。服务身份、global scheduler role、群成员、缓存或 Home 登录不提供新的 Case 读权。无此授权的个人返回不披露内容的拒绝；已认证且不属于其可见范围的精确键与不存在相同。已有 coordinator 列表不可作为默认个人发现入口。

已授权读返回闭合外壳 `{questionId,sourceRevision,humanGateEscalation,classification,prompt,options,evidenceSummary,verifiedAt}`，时间为 RFC3339。嵌套 `humanGateEscalation` 严格复用 Core CTR-HG-005 原封闭字段。只投影该读者获准的最低限度摘要、选项、后果与核实时间，不发送原消息历史、凭据或跨域证据。撤权、换 Owner、取消/归档/VOID、Visit 迁移、换版、已答均撤下可办项。离线状态为 UNKNOWN。

### CTR-ADH-003 — 接受答复与身份验证

拟议收件 `POST <Q>/answers`，仅允许协议登记的服务端可信渠道，在 Svc 的既有认证、来源机器授权及实际 HUMAN 的可撤销认证证明下调用。不能以机器令牌代替本人的明确决定。闭合请求如下。五个业务 UUID 包含于路径或原 Escalation 关系；校验路径、正文和权威原坐标完全一致。

```json
{"domainId":"<uuid>","workflowInstanceId":"<uuid>","nodeVisitId":"<uuid>",
 "sourceRevision":1,"requestId":"<uuid>","action":"CHOOSE","optionId":"<id>",
 "answerText":"","sourceMessageId":"<opaque>","channel":"<registered channel>",
 "verifierAuthorityRef":"<registered verifier proof reference>"}
```

`action` 取 CHOOSE 或 DECLINE。CHOOSE 需要该修订确实列出的非保留 optionId。DECLINE 要求 optionId=null，且该修订列有 DECLINE 选项。answerText 为零到 4096 个 UTF-8 字节的字符串。封闭字段、类型、重复键、长度及格式须严格检查。请求中的来源名、messageId 或 verifierAuthorityRef 本身不证明身份。可信边界必须核验实际渠道签名/受信认证、消息防重放、新鲜度、收到时间、经可撤销外部映射指向的 enabled HUMAN、Owner 对该人的真实指定、精确 Q 与当前状态。采用已登记来源的固定适配器和信任根，只接受引用的受权签发方，不按自由 URL 抓取。Owner 可读不蕴含 Owner 能冒代本人答复，答复人也不因被指定而取得 resolve 权限。原消息标识按渠道、验证方作用域去重。真实来源绑定缺失或失效时，收件必须失败关闭且业务零推进。

定义 `answerDigest` 为 RFC 8785 JCS 对象的 UTF-8 SHA-256 小写十六进制。对象成员为 `domainId,workflowInstanceId,nodeVisitId,assistanceCaseId,questionId,sourceRevision,humanPrincipalId,action,optionId,answerText`；UUID 统一为小写带连字符形式，humanPrincipalId 来自验真。可信来源对验真的确认必须绑定同一 Q、源修订、真人、被确认的决定摘要、稳定消息标识、受众与有效期；仅证明该人登录过，不能证明其确认此答案。验证方的返回经固定签发者及服务身份验证，服务器读取来源，不能把客户端自签材料当真。消息与渠道独立绑定为审计来源。相同 requestId 更换来源证明、消息、渠道或语义不得视为原样重放。读回的 digest 和原关联必须匹配本地意向。正文只留在受权原案范围，审计日志不得含答复内容和鉴权材料。

### CTR-ADH-004 — 原子收件、并发渠道与原键回读

先核验调用方的当前原案可见性，再查该原 requestId 的持久回执；已收的同键同内容返回原 receipt 即使问题已退出可办。权限已撤销则不向旧收到者返回数据。新收件在一个 PG 事务锁定 Q/修订和当前授权、Case、Visit、Owner，由实际可信验证材料判定。提交时重验未解 HUMAN_REQUIRED、此修订仍有效、原问题当前可办及本人的指定。持久化真实 `verifiedHumanAnswer`、原请求幂等映射、(Q,revision) 唯一胜出答案、合法 Owner 处置的持久责任后才回 ACK。原 Case 和业务版本不会由收件改变。所有已启用渠道共用此路径/约束。并发同语义的不同 requestId 仅可在双方各已验真且决定内容完全相同时绑定原胜出验证回执，否则返回 409；两个相反答案无论换哪个渠道或 requestId，只能有一个胜出。拒绝与正向选择同样占用该修订，不能将拒绝转成默许。

成功收件/原键重放均为 HTTP 200 `{status:"VERIFIED",questionId,sourceRevision,requestId,answerDigest,verifiedHumanAnswer}`。`verifiedHumanAnswer` 是 Core CTR-HG-005 原封闭对象，其 receipt/message/channel 为真实胜出答复的证据。服务端核实相同语义的重复来源时保留单独原请求到首 receipt 的关联，严禁伪造第二份验真。收件 ACK 仅证明源端已收。协议格式错误返回 400，无法认证返回 401，来源无权返回 403，非可见/不存在的 Q 返回同一 404，已失效或键/修订/答案冲突返回 409，合法格式但不可用的选项返回 422。验真来源/数据库不可用返回 503，结果待原键回读。各拒绝不产生本人答案或业务 Event。

原键查询 `GET <Q>/answers/{requestId}` 只允许受权原发送者或对原案具有明确凭证读取授权的主体。已收返回相同成功外壳；已有可证实的修订拒绝或互斥冲突返回原持久结果。待核返回 202 `{status:"UNKNOWN",requestId}`。仅在可证实原消息从未进入收件、旧在途写已安全排除且原键可重新受理时，可回 200 `{status:"NEVER_ACCEPTED",requestId,questionId,sourceRevision}`。普通 404、超时、重启、无查询结果、5xx 不构成这种证明。可用的证据须将已封存的原提交与接收端同键事务/序列化边界关联；没有这种已存在的证明就一直返回 UNKNOWN。GET 不产生收件或解案副作用。UNKNOWN 期间 Personal 只查原键；仅 NEVER_ACCEPTED 加当前资格复核后，才可用原键原内容交付。Svc 可查回 ACK 而未能获得伙伴新鲜权限时继续持有本地责任。

### CTR-ADH-005 — 解案、拒绝、撤回与恢复

经验证答复必须进入当前受权 Domain Owner 的持久处置入口。收件本人、验证者、通知收件人和实际 resolver 分别留痕。普通 Case 只有现行 `RESOLVE_WORKFLOW_ASSISTANCE` 的真实调用者、同域 Owner、相同原 Case/Visit、预期版本 CAS 与合法成功 receipt/Event 才能标已解。为显式关联答复，拟议 `POST <Q>/answers/{requestId}/resolve` 接收现有 `expectedWorkflowStateVersion,resolution` 及 `verificationReceiptId` 和稳定 Idempotency-Key，以相同实际 Owner 身份走原 owner_action 事务与 canary 保护，规范请求摘要须绑定该验证凭证。同一事务写相同原业务 Command/Event 及唯一 `humanGateResolutionLink`，校验验证凭证、原 Q、域、实际合法命令和真实处理结果。重放返回原对照。没有原命令成功不得单独制作 link。原通用 resolve 的请求/响应和权限保持；合法但不带此答复关联的独立解案可如实显示原案已解，不能补造此人答复导致解案的证明。

Managed Case 禁止经这条普通 ingress 取得成功；只允许已有 `require_effect`、真实 STARTED REVIEW effect、既有命令身份与 STOP、Owner、review、CAS guard 均成立的原政策事务。只有真实可达的政策办理路径显式选中相同 verificationReceiptId 且按同样原子规则写出关联，才可公布该 link。缺后继则持久待处置，不能以人工代签、后台代理或新建 REVIEW 绕过。拒绝可要求保留等待，或由有权人另行合法取消；回复本身不触发任何默认解案或取消。稍后/阅读不是提交。明确未发送前的本地撤回归 Personal；已开始投递/已验证后保留答复，修订或撤销意向需按受权源端的新版本处置。过期、旧修订或指定人更换先拒绝新的提交，不抹掉先前已验证凭证。

授权的 `GET <Q>/answers/{requestId}/resolution` 返回 `{status:"RESOLVED",humanGateResolutionLink}` 的条件是实际同源合法关联存在，否则返回 `{status:"AWAITING_RESOLUTION"}`，失权/查证失败仍走相应拒绝/5xx。无关联而由独立路径已解的原案，其状态以原 Case 读面为准。Core 如需恢复必须再核 WEC008 的原始 evidence、原 Visit/attempt 和 §CTR-HG-006/007 已接受的全部围栏。一次合法 resolve 最多支持按原账本一次消费。Svc 不签发第三种 resume permit。

### CTR-ADH-006 — 原 24 小时责任、重启和退出

原 `resolutionDueAt=escalationAt+24h`。迟答可在 Case 仍有效且重验所有条件后被受理。已读、稍后、拒绝、已验真、换修订、提醒失败、Core/Personal/Svc 重启均不能取消或重置原期限。原案尚未合法解决且到期，Svc 必须通过原责任/通知体系持久记录这个原升级的唯一到期处置、收件方和下一步，并可重试同一提醒与查回发送结果。它沿用 Q，不能额外生一个问题或新任务。发送不明须读回原结果，不能称已送达。Void、合法取消或实质关闭须由原案权威给出可重读依据并保留历史，不能称业务已验收。

该适配默认关闭。真实身份/渠道绑定、脱敏可读面、同问唯一约束、域内恢复与监督齐备后才能分范围启用。停新问题与未结责任的排空要分开；保留可读回既有问题/答复、期限、Owner 后继、回执，直到责任由可读的原权威处置。数据库丢失、未适配的旧渠道、升级通知丢失或混合版本无法保证同题串行时，不对相应范围启用可办入口。禁止将旧本地卡片、历史升级或队列自动批量转换成新工作。

### CTR-ADH-007 — 在 OWNER_PENDING 时分流，对真实升级施加原子围栏

**登记与提前分类。** 显式选择参与的新生 BUSINESS Case，在普通 request 或 `SYSTEM_EXECUTION_ESCALATION` 真正创建 OWNER_PENDING 的同一事务保存不可变 cohort/来源、原 Case/Visit 和初始持有人、可重发现的分类责任。键 `R=(domainId,workflowInstanceId,nodeVisitId,assistanceCaseId)` 使用源端生成的 ID；此时没有 escalationEventId、问题或 24h 人工时钟。已存在 Case 的请求重放不得改变 cohort。未分类先由原有权 Domain Owner/原 managed INTAKE 继续承担，不能新开平行流程或虚报已经转交。受管入口上线前必须覆盖这两种原 Case 出生路径，保留当前业务 Event 和 receipt 基数。

受权 Domain Owner 管理 `PUT /internal/v1/assistance-cases/{assistanceCaseId}/decision-routing`，body 为 `{expectedWorkflowStateVersion,expectedDecisionRevision,classification,evidenceRefs,disposition,questionDraft}`。稳定 Idempotency-Key 绑定原请求。事务内校验启用 actor、Domain Owner、当前 Case/Visit、OWNER_PENDING、版本/分类版本及现有 managed 围栏。初次 revision 从 0 校验，成功生成 1，以后递增且保留旧版。按 CTR-ADH-001 验证来源。正类的 questionDraft 持有待升级的命题、受限选项/后果与可撤销的真人指定引用，其他分类不得带问题。questionDraft 固定为 `{prompt,options,recipientDesignationRef}`，使用 CTR-ADH-002 的问题/选项字段和稳定 ID。`questionDraftDigest` 是该对象以 RFC 8785 JCS 编码后所得 UTF-8 字节的 SHA-256 小写十六进制；分类与证据的任何改变都必须追加新的 decisionRevision。独立的 decisionRevision 与生成 Q 后的 sourceRevision 都持久留痕，前者不可用虚拟 Event 代替。源端受权 `GET .../decision-routing` 只返回当前 R、decisionRevision、分类、可读证据引用和责任状态；不扩全域权限。

**原责任可证明。** disposition 包含 `kind,responsiblePrincipalId,sourceAuthorityRef,originalOperationRef,releaseConditionRef`，可空字段按分类验证。TECHNICAL 对应已有权限内的修复与原验收复测；EFFECT_UNKNOWN 对应原操作键的只读对账，原效果未明不得再执行；EXISTING_DECISION 对应仍有效的原决定/范围与有权原角色；THIRD_PARTY_WAIT 对应真实依赖、解除条件与本方跟进人；UNCLASSIFIED 对应原持有人和具体待补证项。未取得交付事实前源持有人保有 PENDING_HANDOFF。可由原具备业务权限的接手者在同一 R/decisionRevision 下，以 `PUT .../decision-routing/{decisionRevision}/custody/{requestId}` 确认自身责任，或核验其已有可持久读回的权威原工单接纳 receipt。提交时重验身份、责任类型、原操作与权限，CAS 串行同 K，持久保存 `ACCEPTED(responsiblePrincipalId,receiptRef)`；网络 2xx、Agent 文本或原 Owner 自报他人接单均不成立。原持有人自己承办时也须存相同身份的承担事实。已登记的等待为 `WAITING(responsiblePrincipalId,releaseConditionRef,sourceAuthorityRef)`，需要原责任人与可重读条件/待查项。不能证明交付或等待时继续持有并从原键恢复，无人接单绝不改走 HUMAN_REQUIRED。修复/对账走原角色现有授权的诊断、运维或业务办理入口，有开放 Case 时继续遵从原 Visit 的执行围栏。恢复原任务还需原 Case 的合法处置和实际恢复回执。

**真实写点。** 对任何已入 cohort 的 R，普通 `/escalate-to-human`、managed REVIEW effect 以及任何直接、定时或修复入口必须经过 `assistance_transaction/write.rs::owner_action_on_tx` 的同一升级 guard。域内可操作投影也须与实际 guard 一致。调用者须通过现有 Owner/managed effect、状态与 CAS 条件，并绑定显式选定的当前 decisionRevision 和结构化命题的规范摘要。普通命令使用 `escalation.supportingPayload.decisionRouting={decisionRevision,questionDraftDigest}` 绑定现有 command request hash；managed 必须在真实 STARTED REVIEW escalation 操作的原 arguments/command 哈希中承载同一绑定，并保持原 effect 身份、准许操作和 receipt。已有合同不能容纳绑定时该 cohort 待上层授权，绝不静默删除该检查。Svc 在同一写事务锁定 R/Case/Owner/当前 Visit，重新读取 PERSONAL_DECISION 的证明、授权领域与有效指定，复核 request 中的严格版本和摘要。任一条件不成立，拒绝/记录原错误，零 HUMAN_REQUIRED 变更、零升级 Event、零 HUMAN_GATE 通知责任、零可办 Q。并发换修订/换 Owner 只有一个合法结果，旧决策重放不得触发新升级。

仅全部通过才在原有一次 Owner escalation 事务写 Case 状态、唯一原 Event/命令 receipt、源 decisionRevision→Q 的绑定、Q revision 1、原 24h 责任和同一 Q 的持久可重发现通知责任。回滚不能留下半笔；相同命令重放不得复制 Q 或通知责任。HUMAN_GATE 群与 Personal 只从提交后的该事实消费。原 OWNER_PENDING 创建所需的 Domain Owner 内部通知/论坛投影仍可存在，它不能冒充真人群通知。升级前的计时、无应答、重试上限和分类失联均不是升级证据。既有合法 HUMAN_REQUIRED 的 24 小时未解案提醒则沿用原时刻和责任。

## 10. 验收

以下均为验收定义。实际执行时记录各仓源码、schema、鉴权绑定版本、数据范围、命令、时钟和脱敏 receipt。区别单库反例、三仓接口验收及真正业务效果。

| ID | Contracts | 方法与环境 | 必需证据 | 预期结果 | 失败条件 |
|---|---|---|---|---|---|
| ACC-ADH-001 | CTR-ADH-001, CTR-ADH-002 | 隔离 Svc/PG 用真实 Owner 建六类原案，含有效旧决定、失效旧决定、原效果未知、伪造 escalation、无依据的本人指定。 | 原升级命令/Event、结构化来源、责任人、原期限和域内查询。 | 仅有充分证据的新取舍/许可/本人事实形成指定个人卡，其他原角色继续办理。 | 仅因 HUMAN_REQUIRED 字样制卡；从旧清册批量发问；隐去未查明项。 |
| ACC-ADH-002 | CTR-ADH-002, CTR-ADH-003 | 两域两人两渠道，改人/角色/Owner、吊销代表关系及旧缓存、伪造签名/源消息、错误 Q、两种渠道读同题。 | 实际 HTTP、认证来源、撤权前后投影/脱敏日志和数据库。 | 仅合法目标可读可答，错误匹配无泄露，提醒/设备不改变 Q 和 revision。 | 错域枚举、以 body ID/群成员/服务 token 自授身份、泄露原文或旧缓存可读。 |
| ACC-ADH-003 | CTR-ADH-002, CTR-ADH-003, CTR-ADH-004 | 两个真实接入适配器同时选相反答案，另测重复同键、换正文、同意与拒绝并发、两种修订和崩溃前后。 | PG 唯一约束、实际胜出 receipt、请求哈希/消息关联、拒绝、原业务 Event 计数。 | 每修订最多一有效语义，原键回原 receipt，源端无隐式 resolve。 | 只在 UI 去重、第二相反答案胜出、同键换语义覆盖、过期重放引发新写。 |
| ACC-ADH-004 | CTR-ADH-003, CTR-ADH-004, CTR-ADH-006 | 用隔离 Personal 私有数据库与真实 Svc；分别在本地保存前后、开始外发、Svc 真提交后 ACK 丢失和外发后崩溃注故障。 | 原 requestId、摘要、Svc 可查回 ACK/UNKNOWN/有据 NEVER_ACCEPTED、实际外发次数和原 Case。 | 明确未外发可撤回，结果未知只读原键，旧 ACK 可恢复，个人状态与真实责任分别持久。 | 404 后盲发、换 key、新发结果覆盖第一决定、开始投递后删除原答复。 |
| ACC-ADH-005 | CTR-ADH-005 | 隔离 Svc+PG/Core，以真实 Owner 走普通案例与直接 resolve 拒绝的 managed 案；对照真实 STARTED REVIEW 与伪 effect、CAS/Owner 漂移、独立解案、重复恢复。 | 原 resolve 命令/receipt/Event、verificationReceiptId、真实 link、真实 WEC008、前驱 attempt/单次消费与业务验收分别记录。 | 仅合法关联能进入恢复证明；缺 managed 合法后继保留待处置；拒绝/回执/已解案不自行表示已启动。 | 虚构 link、借用 Owner 凭据、普通路径外推、二次恢复、把接收称作原业务完成。 |
| ACC-ADH-006 | CTR-ADH-004, CTR-ADH-005, CTR-ADH-006 | 可控时钟，1h 时已答未解；推进至原 24h、重启、断通知、丢消息、晚答、关闭新接入，读回原责任。 | 原到期时间、唯一持久提醒、发送/失败回执、当前原案和源凭证，旧数据前后计数。 | 到期保持原 Owner 后继，失败能重发现；不重置期限、不创建第二问；旧责任仍可读。 | 仅日志/过期徽标、答复即撤销期限、到期默认同意、旧工作丢失。 |
| ACC-ADH-007 | CTR-ADH-001, CTR-ADH-006, CTR-ADH-007 | 在隔离 Svc/PG、真实启用的 HUMAN_GATE 通知消费者和 Personal 投影中，同时由普通 HTTP、真实 managed REVIEW 及可用的定时/重试入口注入五类非本人情形；交错变更分类、Owner、Visit；让技术接手 ACK 丢失，再读回。另用同 cohort 同入口的真实本人新许可作正控制，注入升级事务失败及并发重放。 | 一份按 R/decisionRevision 对账的原 Case、接手 receipt 或有责任人的 WAITING/PENDING_HANDOFF、PG 原业务事件、HUMAN_GATE 入队与实际渠道发送、Personal 可办卡、原任务未丢失的读回；正例完整升级/通知/24h 路径。 | 每类非本人均为新增 HUMAN_REQUIRED Case=0、升级 Event=0、真人群通知责任与实际发送=0、个人首页可办卡=0；可核实原角色执行/对账/复用已有决定或持久等待。无接单或证据时原 Owner 承担并可重发现。正例正好一次合法升级、一次同 Q 通知责任、一项可办 Q，原 24h 生效。 | 只隐藏工作台卡而 PG/群实际升级；非本人转给无人负责的队列；所有消费者关闭制造零值；旁路 managed/定时升级；正例凭空产生或少存一个责任。 |

令 B(R,v) 为受管分类适用于当前 Case 的核验结果。受管原案每个新的 HUMAN_REQUIRED Event 必须对应正类 B(R,v)、仍受权的显式 Owner 命令及该 Event 的唯一 Q。五类非本人输入的三个观测面分别为零：原升级事件、群通知和可办卡，原责任仍可重读。令 W(Q,v) 为所有有效答复所代表的不同语义集合。唯一性要求 |W(Q,v)| ≤ 1；每个 VERIFIED 原键必须指向这个集合中的真实验证记录。与答复相关的 RESOLVED 必须有真实解案 Event/receipt 和其到 Q 的关联；显示已接纳恢复另需 Core 原账本证据。可用性依赖有权接手人、可信身份和消息可达，不由唯一性推出。

## 11. 备选及处置

用工作台本地批阅或聊天作源确认无法在不同渠道间互斥；由 Agent 代持 Owner 凭据会越过域权限；以超过时限代替本人许可会改变原决定。本提案选择原 Case 串行收件和明确的权限分界。

## 12. 迁移、兼容与代码归属

| 本仓已有位置 | 后续接受后的拟实施点 |
|---|---|
| `src/http/mod.rs` 与 `src/http/handlers/assistance.rs` | 注册域限定读取、Q 维护、收件、原键回读和显式普通解案适配；复用既有认证与 mutation guard。 |
| `src/application/workflow_instance/assistance.rs`、`src/domain/workflow_instance/assistance.rs` | 闭合 DTO、Q/修订、JCS 摘要、必要性证据与来源分类。 |
| `src/store/postgres/workflow_instance_repository/assistance_transaction/{checks,write,query}.rs`，`owner_obligation/intents.rs` 和 `assistance_transaction/governance_child/` | 复用现有 Owner/Case/Visit/版本/managed 检查。事务保证每个 Q 一活跃修订、一胜出答案，每个 (issuer,channel,sourceMessageId) 一绑定，每个逻辑 requestId 一原始摘要，一次真解案才能得一个 link。 |
| `migrations/`、`src/store/postgres/outbox.rs` 和 Svc 责任/通知 worker | 增量 sidecar、作用域索引、原键读回、唯一期限 responsibility 与持久发送回执。原 assistance 表、已有 Event 数、旧 DTO 与旧凭证不回填。 |

受管分类另接入 `assistance_transaction/write.rs` 普通 request 与共享 escalation 事务、`execution_escalation.rs` 的策略开案路径、`owner_obligation/effects.rs` 的 managed effect、caller-scoped authorized-actions 和相应受限责任/通知适配器。候选协议只定义字段/约束，未对现有前任追加实现权。

首次投产及任何生产 credential、Grant、Schema 或历史数据变更须另有 mandate。协议版本不兼容时停新接入，已知/未知责任保持可查询并由已有权人接手。只有存在真实闭环凭证的阶段才能作为业务对外状态。

## 13. 已接受的依赖与 Owner 裁定（2026-12-05）

2026-12-05 Owner（`mayf3`）正式接受本 Spec（`status: accepted`，`implementation_authority: contracts`，`production_apply_authority: none`），并就相交契约与跨仓信任边界作出配对裁定：

1. **认证与确认凭据**：`personal`（`mayf3/personal-agent`）接入 `auth-service` OAuth 2.0 PKCE 人类身份认证，换取受限 `token_use=workflow_decision_human`（`principal_type=human`）令牌访问 `/internal/v1/assistance-cases/decision-questions*` 与 `/answers*`；每次 `POST <Q>/answers` 须携带 `auth-service` 以同一受信任 JWKS 签发的短时 `token_use=decision_confirmation` 签名凭据（绑定 `Q, sourceRevision, humanPrincipalId, answerDigest, requestId, sourceMessageId, channel`）。既有 Agent/Owner 路由保持严格 `principal_type=agent` 不变。
2. **Opt-in 灰度与 T7 组合围栏（§13 配对裁定）**：对显式加入 `workflow_decision_cohorts` 的新域/新案启用 CTR-ADH-007 六分类升级围栏；未入 cohort 的旧域保持 `SVC_WORKFLOW_EXECUTION_CONTROL_V3`、`SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3` 与 `WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1` 原语义不变。在受管 cohort 内，由 `formal/handoff/T7ClassificationComposition.lean` 形式化证明的组合围栏生效：`rounds >= kMax` 与 oracle 不可用均不再放行无证 `HUMAN_REQUIRED`，保持 `OWNER_PENDING` 托管；经核验的 `PERSONAL_DECISION` 立即生成个人助理工作台决定卡，无需等待满轮重试。
3. **首批卡片触达面**：Personal Web 工作台（Workbench「现在」决定卡）；飞书卡片与移动端 App 后续复用同一 `Q` 与 `answers` 串行收件面。
4. **形式化验证基线**：`svc-workflow` `formal/handoff/{DirectedHandoff,DecisionEligibility,TechnicalCustody,QuestionRevision,DecisionAuthority,T7ClassificationComposition}.lean`（75 条定理，0 `sorryAx`）与 `personal` `formal/TaskCommitment/{WorkflowDecisionOutbox,WorkflowDecisionProjection}.lean`（24 条定理，0 `sorryAx`）作为实施与验收不变量基准。

独立审查与首次生产投产仍须另行签发 `production_apply_authority` 与生产 Grant/Schema 变更授权；所有非本人类零发卡、同问唯一、五阶段诚实投影及 24h 原期限不重置均须经隔离联调验收（`ACC-ADH-001..007`）。
