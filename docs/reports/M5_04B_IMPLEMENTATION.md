# M5-04B 实施与隔离核验

## 开工裁定

```text
REPOSITORY = mayf3/svc-workflow
REVIEW_TARGET_HEAD = BASE_HEAD = CURRENT_BASE_HEAD = 9d1ca4fa8ba81909c2b2e1cd01d0f4341adf3882
SPEC_GOVERNANCE_MODE = PREFLIGHT
AUTHORITY_ACTION = REUSE
PLAN_LEVEL = EXEC_PLAN
ASSURANCE_LEVEL = CONTROLLED
AUTHORITY_ACCEPTED_IN_BASE = YES
EXECUTION_MANDATE = VALID (M5-04B source, isolated evidence and PR only)
CONTROLLED_RUNBOOK_REQUIRED = YES
SPEC_GAP = NONE
LIVE_AUTHORITY = NONE
IMPLEMENTATION_READY = YES
```

依据已生效的仓内治理 1.1.0、[产品 V15](../product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V15.md)、[架构 v0.4.9](../architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_9.md) 与 [接替和交付规格](../specs/SVC_WORKFLOW_ANCHORED_SUCCESSION_AND_DELIVERY_V1.md) CTR-M504B-001..012，基线已有原生事务和受信通道，缺少原义务级防重、共同预算和远端效果账。用户授权在独立工作树实施、隔离验证及提审，作者不得合并。独立审查须绑定最终提交及其实施基线。主干变化、语义空缺或外部依赖越界须重新裁定。

1. 保留原命令、历史键、0036、0037、原生读写权限及审计。新增默认关闭的独立登记与全局停写闸，先在独立 PG 验证迁移和倒序竞争。
2. 以不可变原义务收敛各来源，接入实际创建和接替，分开提交预留与业务效果，验证崩溃、迟到和恢复。原生普通入口不得替代票据。
3. 按固定计划复核双单与双仓。用真实 ADG 与隔离 Git 对照，逐仓记录唯一承诺和真实效果。旧脚本须在接管前退出发送，不导入旧成功声明。保留兼容发现字段直至外部传感器完成切换。
4. 逐项记录 ACC-M504B-001..012 和指定差分。测试须隔离网络、数据库、授权与环境变量，使用合成身份和临时目录。任何非预期外联、写越界、无法核实效果、缺失证据或不符项都停止该路径。只清理由本次建立的测试资源，不清空业务数据。保持生产关闭，切换另需执行授权、独立清点和窗口。
