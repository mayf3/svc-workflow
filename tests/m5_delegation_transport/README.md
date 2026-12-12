# M5-03B 隔离集成测试

这组测试覆盖 [CTR-M5B-001 至 008](../../docs/specs/SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1.md)。从 `svc-workflow` 仓库根目录执行，记录候选提交、锁文件、工具版本和每个目标的退出状态。请在**独占、断开外网、无凭据的临时 Unix 执行环境**中使用非特权用户。环境内只保留回环接口，不挂载宿主数据库、套接字、用户目录或其他服务。禁止使用真实 PG、认证库、外部身份服务或生产证书。下方命令不负责建立操作系统级隔离。

预装 PostgreSQL 16、OpenSSL 3、Bash、Python 3.10+、Rust/Cargo 和本仓 `Cargo.lock` 所需离线依赖。工具路径、缓存和可执行临时目录均由此运行器独占。测试会创建并修改自己的数据库、应用迁移、生成临时密钥和执行受控的 T7 替身。任何环境条件不满足都应停止，不要回退到默认连接。不要在此环境无筛选运行 `cargo test`。

## 1. 固定 Lean 输入

使用已校验的 [primitives 固定版本](https://github.com/mayf3/primitives/tree/5a389dc9aa233e8014522565d68321c200d87240/domains/agent-workflow/lean)，在独立、干净的临时检出中按其 `lean-toolchain` 准备离线 Lean 与 Lake。可以把该步骤的原始导出作为 CI 工件传入下一步。

```bash
set -eu
: "${PRIMITIVES:?disposable primitives checkout}" "${TMPDIR:?private absolute scratch path}"
test "$(git -C "$PRIMITIVES" rev-parse HEAD)" = 5a389dc9aa233e8014522565d68321c200d87240
test -z "$(git -C "$PRIMITIVES" status --porcelain)"
export_dir=$(mktemp -d "$TMPDIR/oracle.XXXXXXXX")
export M5_TSV="$export_dir/vectors.tsv"
cat >"$export_dir/Export.lean" <<'LEAN'
import AgentWorkflow.M5DistributedOracle
def main : IO Unit := AgentWorkflow.M5DistributedOracle.emit
LEAN
(
  cd "$PRIMITIVES/domains/agent-workflow/lean"
  lake build AgentWorkflow.M5DistributedOracle
  lake env lean --run "$export_dir/Export.lean" >"$M5_TSV"
)
python3 -I -S -B tests/m5_delegation_transport/fixtures.py "$M5_TSV"
```

只取 `emit` 的标准输出，保留原始字节、换行、顺序和制表符。完整导出 SHA-256 为 `686c2f2b29127d5208e02bb0c28ff9d878d894ee1348cbed73c06282019311da`。助手先校验总摘要，再按行前缀抽取并逐字节比对，拒绝缺行和重复坐标。失败时核查输入和版本，勿按实现结果重写期望值。

| 输入 | 组数 × 每组字段 | SHA-256 |
| --- | --- | --- |
| [core.*](../m5_delegation/core-vectors.tsv) | 16 × 1 | `da2bcb8b791e49c7d2c6ac01b24349353d96b5ca4a6a087826d5b79376103948` |
| [gate.*](../m5_assistance/gate.tsv) | 14 × 18 | `37c7d5d23e2d1b186c3f1d222b4f4cd2ab212bdf90985385de1da2426d1b01a1` |

## 2. 每个目标单独运行

每次使用新的数据库集群和独立证书。提供仅含离线工具绝对路径的 `M5_TOOL_PATH`、预装依赖的独立 `M5_CARGO_HOME`、`M5_RUSTUP_HOME`、短且绝对的私有 `TMPDIR` 以及上一步的 `M5_TSV` 绝对路径。下面示例清空继承环境并为测试创建空的 HOME。预留四个互异、空闲的回环高端口，仅供本次测试使用。端口冲突时停止并重新分配。

```bash
env -i PATH="${M5_TOOL_PATH:?}" TMPDIR="${TMPDIR:?}" \
  CARGO_HOME="${M5_CARGO_HOME:?}" RUSTUP_HOME="${M5_RUSTUP_HOME:?}" \
  M5_TSV="${M5_TSV:?}" LC_ALL=C bash --noprofile --norc <<'RUN'
set -euo pipefail
umask 077
test "$(id -u)" != 0
admin=$(id -un)
[[ "$admin" =~ ^[a-zA-Z0-9_]+$ && "$admin" != m5_fixture ]]
bin=$(pg_config --bindir)
[[ "$("$bin/postgres" --version)" == *" 16."* ]]
scratch=$(cd "$TMPDIR" && pwd -P)
[[ "$scratch" =~ ^/[a-zA-Z0-9_./-]+$ && ${#scratch} -lt 56 ]]
build=$(mktemp -d "$scratch/build.XXXXXXXX")
trap 'rm -rf -- "$build"' EXIT
export HOME="$build/home" CARGO_TARGET_DIR="$build/target"
mkdir "$HOME" "$CARGO_TARGET_DIR"
export CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 GIT_OPTIONAL_LOCKS=0
export M503B_STUB_HOST=127.0.0.1
export M503B_STUB_PORT_1=61221 M503B_STUB_PORT_2=61222 M503B_STUB_PORT_3=61223 M503B_STUB_PORT_4=61225

run_one() (
  root=$(mktemp -d "$scratch/m5.XXXXXXXX")
  data="$root/db"
  export PGHOST="$root/s" PGPORT=61224 PGUSER=m5_fixture PGDATABASE=m5_test
  export M503B_TLS_DIR="$root/tls"
  mkdir "$PGHOST"
  cleanup() {
    if [[ -f "$data/postmaster.pid" ]]; then
      test "$(sed -n '2p' "$data/postmaster.pid")" = "$data" || exit 1
      "$bin/pg_ctl" -D "$data" -m fast -w stop || exit 1
    fi
    rm -rf -- "$root"
  }
  trap cleanup EXIT
  trap 'exit 1' HUP INT TERM
  python3 -I -S -B tests/m5_delegation_transport/fixtures.py "$M5_TSV" --tls-dir "$M503B_TLS_DIR"
  "$bin/initdb" -D "$data" -U "$admin" --no-locale -E UTF8 --auth-local=peer --auth-host=reject
  "$bin/pg_ctl" -D "$data" -l "$root/server.log" -w \
    -o "-h '' -p $PGPORT -k $PGHOST -c unix_socket_permissions=0700" start
  pg=("$bin/psql" -X -w -qAt -v ON_ERROR_STOP=1 -h "$PGHOST" -p "$PGPORT")
  owner=("${pg[@]}" -U "$admin" -d postgres)
  checked=$("${owner[@]}" -c "BEGIN READ ONLY;
    SELECT current_setting('data_directory'), current_setting('unix_socket_directories'),
           current_setting('port'), current_setting('listen_addresses'), inet_server_addr() IS NULL;
    COMMIT;")
  test "$checked" = "$data|$PGHOST|$PGPORT||t"
  "${owner[@]}" -c 'CREATE ROLE m5_fixture LOGIN CREATEDB NOSUPERUSER NOCREATEROLE'
  "${owner[@]}" -c 'CREATE DATABASE m5_test OWNER m5_fixture'
  printf 'fixture %s m5_fixture\n' "$admin" >"$data/pg_ident.conf"
  printf 'local all m5_fixture peer map=fixture\nlocal all all reject\n' >"$data/pg_hba.conf"
  "$bin/pg_ctl" -D "$data" reload
  for _ in {1..40}; do
    if "${pg[@]}" -U "$PGUSER" -d "$PGDATABASE" -c 'SELECT 1' >/dev/null 2>&1; then break; fi
    sleep 0.05
  done
  test "$("${pg[@]}" -U "$PGUSER" -d "$PGDATABASE" -c 'SHOW is_superuser')" = off
  if "${owner[@]}" -c 'SELECT 1' >/dev/null 2>&1; then exit 1; fi
  host=$(python3 -I -S -B -c 'import sys, urllib.parse; print(urllib.parse.quote(sys.argv[1], safe=""))' "$PGHOST")
  export TEST_DATABASE_URL="postgres://$PGUSER@$host:$PGPORT/$PGDATABASE"
  export DATABASE_URL="$TEST_DATABASE_URL"
  cargo test --locked --offline "$@" -- --test-threads=1 --nocapture
)
run_one --test m5_publication
run_one --test m5_delegation
run_one --test m5_assistance
run_one --test 49_assistance_decision_handoff_v1
run_one --lib m5
RUN
```

每次都用全新的 Unix 套接字目录。SQLx 将百分号编码的绝对主机路径解析为套接字目录。共用助手会按最后一个斜杠替换数据库名，不能改用把 socket 路径附在数据库名后的写法。PG 不监听 TCP。测试用户只有临时集群内建库和自有对象权限，无超级用户身份。不得复用此角色或目录。若运行器中断，直接销毁该临时执行环境。

## 3. 核验输出与边界

- `M503B_STUB_PORT_1` 和 `M503B_STUB_PORT_4` 分别承载 Svc 副本 A 和 B 的 HTTP/1.1 双向 TLS，`_2` 仅供随机测试密钥对应的 JWKS，`_3` 仅供本地身份准入替身。测试不应从外部取令牌或信任系统 CA。助手按次生成一日有效 P-256 CA 和 `server`、`client`、`other` 三对独立的 PEM 证书与 PKCS#8 私钥。仅 `server` 含 serverAuth 和 localhost、127.0.0.1 SAN。两个 clientAuth 叶证书的 DER SHA-256 是不同通道。签发后销毁 CA 私钥。仅向测试提供临时目录中的七个文件，不归档凭据。
- [ACC-M5B-002 双副本用例](../m5_delegation/replicas.rs) 在 `m5_delegation` 内运行。两个副本位于同一测试进程，各有独立监听器、Router、认证状态和连接池，共享同一临时 PostgreSQL 主库。A、B 互相消费对方签发的快照。测试暂停审计插入，通过 `pg_locks` 与 `pg_blocking_pids` 观察 `m5-svc-a`、`m5-svc-b` 同时等待审计且共同阻塞撤销写。释放后两次授权须分别关联原签发审计。撤销持锁时两端应返回 503，提交后 epoch 递增，旧快照在两端均被拒绝。新授权下双端并发提交同一关联号只允许一次成功。保留 `ACC-M5B-002 two pools` 开头的通过记录。这一用例没有启动两个操作系统进程，不能单独证明跨进程故障恢复。
- `m5_publication` 验证并发发布屏障与 epoch。`m5_delegation` 逐组打印 `workspace`、`svc` 和 `accepted`。16 组要比较的是独立 Workspace 条件与 Svc 判定的合取，不能把 Svc 单独放行记作组合成功。
- `m5_assistance` 按组核对 11 个输入和 7 个输出，共 252 个字段，另验 HTTP、重放、时间和历史边界。其进程内 T7 替身只控制既有政策输入，不能证明原生 T7 程序已执行。`49_assistance_decision_handoff_v1` 是历史回归，库测试只选 `m5`。
- 逐项保留测试名、非零用例计数、退出码和脱敏差分结果。零用例、失败、缺失或跳过不可记为通过。只有 16 + 14 组全部字段一致才能对该差分范围标记 `IMPLEMENTATION_CONFORMANT`。这些离线结果不提供部署、生产授权或业务验收证据。
