# 原案技术接单与截止核账

TASK_ID = technical-handoff-1229
TARGET_REPOSITORY = mayf3/svc-workflow
BASE_HEAD = ec66cf86139e31a797c971cb8fa44440e313f5a7
ROUTE_STAGE = IMPLEMENTATION
AUTHORITY_ACCEPTED_IN_BASE = YES
AUTHORITY_ACTION = REUSE
PRIMARY_AUTHORITY = SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1 CTR-ADH-007
RELATED_AUTHORITIES = SVC_WORKFLOW_OWNER_FOLLOWUP_V1 CTR-OF-001,002,005,006 与 CTR-HIA-002
ATOMIC_SPEC_IMPLEMENTATION_PERMITTED = NO
PLAN_LEVEL = BRIEF
ASSURANCE_LEVEL = CONTROLLED

## 范围和停止条件

旧反例有两个。技术观察缺少领办人和原命令，实际本人接单失败。即使正确提议，签收与同版改派都可返回成功，使已接单者不再可见。只复用现有原案、角色、分类、收据、治理和操作效果账，校正未证转手和旧授权复活。禁止增加角色、跨域授权、签后转派协议、跟进轮、自动重放或变更业务状态。签后没有可靠退出证据时保留有责待核。仅在隔离库验证，禁止生产迁移、签收、开关和外部执行。

## 对象、约束和实现

沿用 mayf3/primitives@4cadaea0d06d7fcbed7e49d770f228a3533f34f6 的 domains/agent-workflow/ORIGINAL_OBLIGATION_ALIGNMENT_20261127.md R1–R4。原交付义务与技术修复分别记账。固定原案 R 和求助命令 K、当前 Visit、分类修订 r、主体资格代次 e。发布 P(r) 只可追加提议。A(r,k) 是具备权限的被指名者在同一修订上的持久签收。既有模型 TechnicalCustody 只证明单修订内性质。跨修订与 PG 的对应由实际并发反例和回归验证，本次不新增形式文件。

在已有发布屏障和原案锁内，A 先提交时，后到的技术改派 P 不能清空已接事实。P 先提交时，A 因旧修订失效。原键同体查回先于新增写检查，不用旧键代替新动作。代次取自 M5，撤权再恢复不复活旧授权。未决受管效果只查回。禁止事后填造历史代次和请求号。受管专用入口、已签后的原角色排障与效果核账、旧案原授权、分类变化及历史回执均保留。新的授权接管协议若有需要另走规范。

复核需要包含两种顺序、并发、撤权恢复、丢响应、已接与未接、未决效果、截止不续期、旁案零变更。验收分开核原人原 Visit 的提交与后继，截止、解案或后继本身不能充当业务签收。回退停写，保留所有代次、原键、收据和未决证据，保留只读核账。禁止回退到可绕开围栏的写路径。

0049 未签旧提议不补代次。原案仍待接且无未决效果时，当前域主可按最新修订明确指名自己提交新提议。服务在同事务内查域、身份、原求助和当前代次，必须对新修订单独签收。0043 老回执仅允许同一责任人沿原有规则续接。不得从旧版直接改派他人。
