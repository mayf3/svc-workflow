# 在本仓重放无人值守实验

[实施范围与依据](PLAN.md) · [数学前提和反例](FOUNDATION_LIMITS.md) · [版本验收报告](../../docs/reports/M5_UNATTENDED_20261212.md)

入口只运行离线编译、合成身份、一次性 PG 和本机测试服务。不要给脚本提供线上 DSN、真实账户、消息或发布权限。工作台、基建适配、业务流程、流程优化器是四个受限的本地程序。Svc 使用项目的 Rust 服务、路由、迁移和 PG 事务。没有实际更新其他仓库、调用大模型或触达用户。

## 必需的本地输入

- 干净的 svc-workflow 工作树，保留对照版本的主干历史。`906e4e99a471b1241ba7c21e1b3cb41cf2c4551b` 为 v43 对照，`a41d5e8f50d15e00152b54d5f107ae145a39160a` 提供旧测试的私库和回环适配，`46da7fb159605b214252098efc03378c8d18fb28` 提供之前固定的同仓台账向量与旧测试清单。后三份输入以校验过的[副本和适配补丁](fixtures/)随源码提供，无需取得这两个实验分支。不得在缺少这些输入时改用当前实现生成预期答案。
- 本机只读的 `LEAN_FOUNDATION` 仓库，默认为本仓旁的 `../lean`（工作树环境请显式设置 `LEAN_FOUNDATION`）。须有 [记录](FOUNDATION_LIMITS.md) 中两次提交。`LEAN_BIN` 指向现成的 Lean 4.19.0。每次由 Git 读出固定源码并在本工作树的临时目录编译。
- 本次使用 Apple Silicon macOS、`sandbox-exec`、Homebrew PostgreSQL 16、OpenSSL 3、Python 3.15、rustup 的 Rust 1.98。测试端 socket 完整路径必须少于 104 字节。脚本不下载工具链、依赖或证书。`target/cargo/registry` 需有已缓存的 Cargo.lock 所用依赖。若要初始化，可在本工作树且目标不存在时使用下方命令。只复制公开依赖缓存，不复制账户或配置。

```sh
umask 077
mkdir -p target/cargo
test -d target/cargo/registry || cp -R "$HOME/.cargo/registry" target/cargo/registry
```

## 运行与核对

```sh
umask 077
python3 -IB .agents/tools/verify_governance.py --target "$PWD" --require-accepted
python3 -IB formal/unattended/verify.py </dev/null
```

- 首行是独立结果目录。只接受退出码为 0 且有完整 `index.json` 的运行。该索引在校验源码未变、所有收据摘要、前后版本、反例和原任务结果后生成。`target/log` 为本机辅助诊断，可能包含一次性数据，不能当作可发布的原始材料。
- [verify.py](verify.py) 先比较两次 Lean 底座及有限向量，再编译前后版本，验证原先失败的对照、455 个主测试（原 451 项加 4 项发布复核）与 73 个历史回归用例。11 个交接用例使用相同检查对比，另有升级专用测试。补充回归允许更正测试输入，不得用其通过率声称产品净收益。三个环节另测预言机不可用、跨版本共读、自动任务。
- [isolate.py](isolate.py) 创建独占的 UDS 数据库，建立普通测试角色并检查服务身份。四个既有的异常数据构造用例另起两套独立的临时集群，仅为确切用例开放测试所需参数。正常测试、原单演练都没有该权限。隔离服务退出后移除临时实例。两组单元测试原有动态回环端口，其他仅用预分配回环端口及独占 UDS。
- [exercise.py](exercise.py) 由一个入口重启有限的本地工作进程，使用 [测试桥](../../tests/decision_handoff/mission.rs) 校验原单。固定故障注入覆盖迁移、接单、游标、安装、交付、解案和提交。禁止从中途改选项、补文件、重发、换任务或操作数据库后接回同一条验收记录。失败留存，改变输入要新开一次。
- 可单独运行 `python3 -IB formal/unattended/check_lean.py`。需要重新取得同仓合成历史数据时，运行 `python3 -IB formal/unattended/predecessor.py v29` 或 `v30`，使用的 Git 版本及入口分别见 [生成器](predecessor.py) 和 [构建脚本](build_local.py)。新 UUID 和时间戳必然不同。输出在 `target/log`，不会更新固定的版本夹具。

原归档的 `d7a052b` 是公开发布前的本地开发提交。公开版本单独固定工作树、证据清单与测试计数。新增的 [Readback.lean](model/Readback.lean) 给出十个可核命题，对应发布者、原接收者、已有决定和原键重放的四组 PostgreSQL 回归。旧索引仍按旧计数独立复核。

## 读数限制

证明只对已定义的状态和前提生效。局部真值表、行为配对、数据库故障重启和同源进程轨迹各自覆盖不同事实。测试仅对人工准备的有限程序目录、身份、服务和任务成立。没有对整机操作做独立签名或证明外部控制器不存在。测试通过不授予合并、发布、停旧版、写远端或新建人类消息的权限。

## 在不重跑实验的情况下复核

```sh
python3 -IB formal/unattended/inspect_evidence.py formal/unattended/evidence "$INDEX_SHA256"
```

用[报告](../../docs/reports/M5_UNATTENDED_20261212.md)中单独记录的索引摘要作为 `INDEX_SHA256`。复核读取 13 个受索引约束的 JSON 文件，重演有限目录、检查点、64 组留出输入和 14 个负例。它不会重新证明 Lean 定理、启动数据库或认证操作者。外部固定摘要的真实性仍是前提。

[首轮档案](evidence/first/limitations.json) 早于独立停机核验，不能通过新入口。当前入口由外层指定种子，监督进程退出后用 [witness.py](witness.py) 另开只读 PG 连接读回原事实。先保存 `index.pending`，完成复核及最后一次输入检查后才原子发布 `index.json`。没有最终索引、进程未成功退出或输入发生变化时均不得计为通过。

## T7 裁判的本地对照

原 14 个业务向量先跑，不能用定时探测预热失败路径。测试读取仓内固定的 `tests/m5_assistance/t7_fixture.sh`，执行位和内容摘要都要匹配。文件与 `3b69b13` 内原有脚本逐字节相同，超时仍为 500 毫秒。在独立的后续实验中，真实 Rust 适配器对 24 组相同内容分别测首次新建、立即再次调用及固定路径，交替顺序。超时次数和耗时保留在 `oracle.json`，耗时以微秒计。刻意延迟的程序只在自有临时目录内留标记。只证明该测试程序在相应环境中的行为，没有测真实生产裁判。
