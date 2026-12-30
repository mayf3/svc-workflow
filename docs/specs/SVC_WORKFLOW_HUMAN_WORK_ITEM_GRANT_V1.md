---
spec_id: SVC_WORKFLOW_HUMAN_WORK_ITEM_GRANT_V1
title: 已有真人主体的专用办理资格
status: accepted
accepted_by: "Codex Root under owner delegation limited to the dedicated human work item protocol and restricted client pairing"
accepted_date: "2026-12-31"
accepted_at: "2026-12-30T22:09:31+00:00"
accepted_proposal_head: 81645f04722daf0be82014d50a1e262e5ec528a1
accepted_proposal_spec_sha256: 927ba1ea6c10cf0909bb0d1fddb5a4e6ec1587550135e5a03e1fe1ce2c068dcc
integration_base: de4cff5d95c4dffdb088948777b52d271f8588e5
acceptance_scope: "Effective only on main after independent final-head review and passing checks. No production migration, grants, deployment or human decision."
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: de4cff5d95c4dffdb088948777b52d271f8588e5
scope: [dedicated-work-item-grant, issuer-bound-grant-evidence]
governed_by: [SVC_WORKFLOW_PRODUCT_BOUNDARY_V18, SVC_WORKFLOW_HUMAN_WORK_ITEM_RECEIPTS_V1]
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_12
external_authorities: []
supersedes: []
superseded_by: null
owners: [mayf3]
---

# 已有真人主体的专用办理资格

## 1. 目标

让已配对客户仅为本人办理当前受派的真人任务、凭原键核对本人回执。登记前后普通域成员、执行、创建、治理及读取权限必须相同。

## 2. 范围与非目标

只管本服务的专用资格登记、撤销、验权与受信签发方只读核验。不得开通身份、代签、改派、转写旧单、借用普通角色、改变通用认证或另建任务队列。不授予任何生产操作。

## 3. 权威和依赖

NEW / EXEC_PLAN / CONTROLLED。细化 CTR-HWI-001..005 的有效授权来源，不改变专证、原题、原件锁、回执、原子迁移及求助边界。遵守 CTR-ARCH-020/021、存储 V0.4 和既有发布锁序。IDENTITY_PROVISIONING_API_V0 §5 的角色白名单不变。只约束本仓，配对方另验。

## 4. 当前状态

STATE-HWG-001。OBS-HWG-001 的基线仅有验权侧对角色的解释，无独立登记入口。

## 5. 观察

OBS-HWG-001。2026-12-31，在页首基线静态核对 `human_work_items/mod.rs` 的 authorize、`validation_helpers.rs` 的 validate_domain_membership 和 `handlers/provisioning/role_bindings.rs`。前者引用两种专用角色，中者接受任意启用域绑定，后者只接纳域主和管理员。

## 6. 主张和前提

CLM-HWG-001（SUPPORTED）。把专用资格写入域角色会改变普通成员判定。前提为各端共享相同的域绑定表。

## 7. 证据关系

EVD-HWG-001。OBS-HWG-001 支持 CLM-HWG-001。代码观察不证明任何生产授权或实际签收。

## 8. 决定

DEC-HWG-001。资格独立按既有主体、域和固定客户授予。专用资格不能推导普通成员。获准的提交集合等于有效资格、本人当前受派激活、原生许可选项及当次本人确认的交集。

## 9. 契约

### CTR-HWG-001　受控登记与撤销

仅提供受控本机运维 CLI。经受保护的批准输入核对完整原始请求摘要、目标主库和执行者，缺失、错库、角色切换、未知字段、超界值或无独立批准均拒绝。无公网或普通管理 API。原子登记一个精确的非零主体、域、客户组合，限定只读或读加提交及明确截止。只接纳已启用、无后继替代的规范 HUMAN 和有效域。资格表独立，不读写通用角色作为授权，不创建任何任务或通用许可。

沿用 CTR-ARCH-020/021，身份为受信安装方将已认证操作者绑定的办理主体与幂等键，禁止从请求体自报操作者。以完整请求 JCS SHA-256 绑定作用域、目标、操作者、预期上代、模式和期限。先占原生命令回执再取域锁，同键同请求只查回原结果，不代表当前仍有效。异值、首次非空前态、引用非最新代次及并发输家均拒绝。换代或撤销另用新键并精确引用最新代次。最新代次即使已到期、失效或撤销，仍是独立批准换代的比较依据，不恢复旧证。撤销不依赖主体或域仍启用。生成严格递增、不可回卷的正安全整数代次，追加最小操作审计，禁止覆盖或删除。未明只核原键，禁换号补发。

### CTR-HWG-002　唯一生效来源

仅最新且未撤销、未过期、符合当前主体、域、客户、代次和用途的资格有效。登记时钉住主库资格世代，世代变化令旧授权失效，恢复须重新批准。登记不改变其他资格世代。未知、失配、停用、替代、到期均拒绝。旧专用角色、普通角色和旧证不得兜底。所有变更与签收在域发布锁内串行，读者在取得稳定权限后建立业务视图。新写沿用先占本人原键、再持域锁重验授权和任务的顺序。见证不得晚于资格截止。

读限本人当前受派的同域激活。提交另需提交资格，只能对同一当前激活消费一次明确选择，沿用原确认防重和同事务后继。读权仍有效时允许凭本人原键核已关闭任务，不能查他人或跨域结果。降为只读使旧证失效，须换取新代专证。全撤后连查回也拒绝。

### CTR-HWG-003　签发方核验

默认关闭。仅独立、安装方固定的本机私有通道供唯一受信签发进程使用，验明对端身份，绑定唯一域和客户，限长、限时、限并发。拒绝普通客户、无效挑战、错域错客、混用和未知字段。只回同一挑战、登录关联、本人、域、客户、用途、当前授权代次及截止。写用途必须具体到激活和出边，复用正常投影核对当前受派、准入、状态、原件和选项。额外只回该项重算确认所需定位、版本、效果、原件指针、提交摘要和原题摘要。原题摘要为正常单项 JSON 对象的 JCS SHA-256。禁止列表、正文、凭据、签名、普通角色或任意数据库查询。

核验与撤销使用同一发布屏障，完成前持有保护。配对方必须在签发事务完成后结束本次核验并确认最终回执，超时、断连或提交结果不明不得发布凭据或自动重签。撤权先阻断新签发，核清在途，资源侧撤销后验旧证失效才可确认完成。失联可紧急停用，但不得宣称已完成跨端撤销。签发事实不能替代消费时重验。

## 10. 验收

|ID|Contracts|Method|Environment|Required evidence|Expected result|Failure condition|
|---|---|---|---|---|---|---|
|ACC-HWG-001|CTR-HWG-001,002|无成员本人登记、重放、错库、错批、异值、旧代并发、到期及撤销后分别重授|正式 CLI 和隔离主库|审计、世代、普通角色及成员资格前后值|一次生效，普通资格不变，旧证失效|多写、错人、增权或重放复活|
|ACC-HWG-002|CTR-HWG-002|当前与他人任务、旧角色、撤权竞争、重复提交、关闭后读回|实路由和隔离主库|命令、事件、后继、回执及拒绝结果|至多一次，降权保留本人查回，全撤拒绝|跨权、丢原单或重复流转|
|ACC-HWG-003|CTR-HWG-003|真通道正反例、错端、断连、错选项、撤销竞态|隔离进程及主库|脱敏回执、原题摘要和锁顺序|仅本次最小核验，异常停发|越界、提前确认或核验触发写入|

## 11. 替代方案

扩大域角色白名单会影响成员资格，排除。仅按证书放行无法表达本人、单域和撤权，排除。

## 12. 迁移与回退

只做加法迁移，不回填。先核查没有遗留专用域角色、配对方具备停发与核账能力。先停分配和新签收，保留读回路径，核清未决项后才可撤销或回到停用的旧入口。保留授权审计、原任务和已提交事实，禁止降级后重启角色兜底。审批、备份和回退独立于代码合入。

## 13. 开放问题

本仓无未决语义。生产仍须独审、签发及调用方联验与批准。
