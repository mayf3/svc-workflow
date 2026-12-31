---
authority_id: SVC_WORKFLOW_ARCHITECTURE_V0_4_13
status: accepted
accepted_by: mayf3
accepted_date: "2026-12-31"
accepted_at: "2026-12-31T06:47:57+00:00"
accepted_proposal_head: d2f21c8cacafaeb4d2211b9eb2ce64e1f314a143
accepted_proposal_spec_sha256: da303d6652543450cfd87d8f3504c332c79b2ce96798b8b3020807c68165fb7f
integration_base: 27c87489ab5afdd0cc40dbf67828e9874494f0e8
acceptance_scope: "Effective on main after independent final review and passing checks. No production switch, enrollment, database migration, historical repair or release."
authority_kind: architecture
owning_repository: mayf3/svc-workflow
implementation_authority: none
production_apply_authority: none
authority_action: SUPERSEDE
governed_by: [SVC_WORKFLOW_PRODUCT_BOUNDARY_V19]
supersedes: [SVC_WORKFLOW_ARCHITECTURE_V0_4_12]
superseded_by: null
owners: [mayf3]
date: "2026-12-31"
revision: proposal-1
candidate_base: 27c87489ab5afdd0cc40dbf67828e9874494f0e8
predecessor_sha256: c6e5617fa83661b410e754cac78d1d0b81f47f43c58aa5b80970c247374687a1
---

# Architecture v0.4.13 · 已封存交付的单域交接

## 决定与适用范围

**DEC-A413-001**　依 CTR-P19-001 和 CTR-ARCH-040，仅允许交付事务产生订阅义务，由现有 outbox 及对账循环在另一事务履行。范围只涵盖显式启用的本库业务版本，非周期扫描普通实例。

## 契约

**CTR-A413-001**　上游只提交自己的原命令和事件。精确订阅、来源和 outbox 原子配对。在独立的串行化事务内，以创建订阅的真实授权者和固定命令键先获回执身份，再锁定原生事实，复查权力代次、有效边和目标准入。使用普通创建路径，子实例只产生自己的初始事件。在原有按类隔离的 outbox 批次以外，仅允许专用的同域建单批次处理正式代次，影子批次永不建单。已建实例的访问、激活和业务效果不可借交接改写。失败租约仅界定核账期限，禁止作为执行身份。仍受 CTR-ARCH-020..027、039、CTR-CD-001..004 的身份、审计、恢复、证据和投递约束。

## 验收

**ACC-A413-001**　覆盖 CTR-A413-001。在隔离主库并发切换订阅和封存、两工人抢占、撤权及在各写边界断连，回查所有已提交事件、回执、账本和 outbox。无未配对事实、跨实例共用命令、重复创建、静默丢失或越权执行方可通过。

## 全文继承与生效

本版整体取代 SVC_WORKFLOW_ARCHITECTURE_V0_4_12。以固定 Git 对象 `27c87489ab5afdd0cc40dbf67828e9874494f0e8:docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_12.md` 的完整正文为本版的组成部分，原文件 SHA-256 见页首。除上述明确增量外，全部既有规则及验收逐项保留。无法核对原文时停止使用。旧接受记录仅适用于旧版。与前任回链、权威表和配套实现契约一并生效。须经独立复核、仓主接受和合入主干，不授权任何生产操作。
