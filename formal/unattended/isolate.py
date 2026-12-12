"""Run a compiled Svc test binary in a disposable PG16, never a configured DSN (macOS)."""
import contextlib
import gzip
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import shlex
import socket
import subprocess as sp
import sys
import tempfile
import time
from urllib.parse import quote

ROOT = Path(__file__).resolve().parents[2]
WORK = ROOT / "target"
PG = Path("/opt/homebrew/opt/postgresql@16/bin")
PORT = "55439"
ROLE = "unattended_fixture"
DB = "svc_prereq_20261029_impl_unattended"
# Only these four original corruption fixtures deliberately create invalid data.
# Each group has a separate disposable cluster. Never change the main suite role.
CORRUPTION_TESTS = {
    "17_workflow_runtime": (
        "query_defensive::corrupt_historical_facts_neither_grant_visibility_nor_escape_global_guards",
        "query_guards::state_and_visit_definition_corruption_fail_before_partial_dto",
    ),
    "67_authorized_actions_r4": (
        "coverage::draft_definition_defensive_detail_omits_transition_and_writer_still_refuses",
        "faults::missing_activation_is_consistency_error_even_without_execute_scope",
    ),
}


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


@contextlib.contextmanager
def database(temp, name=DB, *, corruption=False):
    require(name in {DB, "svc_prereq_20261029_impl"}, "expected private test database")
    data = temp / "pg"
    sock = temp / (".s.PGSQL." + PORT)
    require(len(os.fsencode(sock)) < 104, "shorten the checkout path for local Unix sockets")
    admin = pwd.getpwuid(os.getuid()).pw_name
    env = dict(HOME=str(temp), PATH="/bin:/usr/bin", LC_ALL="C", TMPDIR=str(temp),
               PGHOST=str(temp), PGPORT=PORT, PGSSLMODE="disable", PGCONNECT_TIMEOUT="3")

    def pg(cmd, *args, check=True):
        return sp.run([PG / cmd, *args], cwd=temp, env=env, capture_output=True, text=True,
                      timeout=45, check=check)

    def sql(statement, user=admin, db="postgres", check=True):
        return pg("psql", "-XAt", "-v", "ON_ERROR_STOP=1", "-U", user, "-d", db,
                  "-c", statement, check=check)

    pg("initdb", "-D", data, "-U", admin, "--auth-local=peer", "--auth-host=reject",
       "--no-locale", "-E", "UTF8")
    try:
        pg("pg_ctl", "-D", data, "-w", "-o",
           f"-h '' -k {shlex.quote(str(temp))} -p {PORT} -c unix_socket_permissions=0700",
           "-l", temp / "server.log", "start")
        require(sock.is_socket() and sock.stat().st_uid == os.getuid(), "bad private socket")
        actual = sql("SELECT current_setting('data_directory'),current_setting('unix_socket_directories'),"
                     "current_setting('port'),current_setting('listen_addresses'),inet_server_addr() IS NULL")
        require(actual.stdout.strip() == f"{data}|{temp}|{PORT}||t", "PG identity mismatch")
        sql(f"CREATE ROLE {ROLE} LOGIN CREATEDB NOSUPERUSER NOCREATEROLE")
        sql(f"CREATE DATABASE {name} OWNER {ROLE}")
        if corruption:
            sql(f"GRANT SET ON PARAMETER session_replication_role TO {ROLE}")
        (data / "pg_ident.conf").write_text(f"fixture {admin} {ROLE}\n")
        (data / "pg_hba.conf").write_text(f"local all {ROLE} peer map=fixture\nlocal all all reject\n")
        pg("pg_ctl", "-D", data, "reload")
        for _ in range(40):
            info = sql("SELECT current_user,current_setting('is_superuser'),inet_server_addr() IS NULL,"
                       "current_setting('server_version_num')", ROLE, name, check=False)
            if info.returncode == 0:
                break
            time.sleep(.05)
        require(info.stdout.startswith(f"{ROLE}|off|t|16") and
                sql("SELECT 1", check=False).returncode != 0, "private PG16 role mismatch")
        url = f"postgres://{ROLE}@{quote(str(temp), safe='')}:{PORT}/{name}"
        yield sock, dict(env, PGUSER=ROLE, PGDATABASE=name,
                         TEST_DATABASE_URL=url, DATABASE_URL=url), info.stdout.strip().split("|")[-1]
    finally:
        if (data / "postmaster.pid").exists():
            pg("pg_ctl", "-D", data, "-m", "fast", "-w", "stop")
        require(not sock.exists(), "PG still running")


def run(binary, filters=(), *, timeout=360, transport=False, exercise=False, source=ROOT,
        export_history=False, unavailable=False, prior_read=None):
    os.umask(0o077)
    binary = Path(binary).resolve(strict=True)
    require(binary.is_relative_to(WORK) and (ROOT / "migrations").is_dir(), "project binary required")
    require(not WORK.is_symlink(), "target must be local")
    require(source == ROOT or source.resolve().is_relative_to(WORK), "untrusted test source")
    with tempfile.TemporaryDirectory(dir=WORK, prefix="p") as td:
        temp = Path(td)
        home = temp / "test"
        home.mkdir(mode=0o700)
        db_name = "svc_prereq_20261029_impl" if binary.name.endswith("45_workflow_prerequisites") else DB
        corruption = any(binary.name.endswith("_" + suite) and tuple(filters) == ("--exact", *cases)
                         for suite, cases in CORRUPTION_TESTS.items())
        with database(temp, db_name, corruption=corruption) as (sock, env, pg_version):
            env.update(HOME=str(home), TMPDIR=str(home), CARGO_TARGET_DIR=str(home), AA_RESULT_DIR=str(home))
            if any(x.startswith("ledger::") for x in filters):
                archive = (ROOT / "formal/unattended/fixtures/fixed.tsv.gz").read_bytes()
                require(hashlib.sha256(archive).hexdigest() ==
                        "5e4a5281e3dc3e8030691d8e22b602f7c7e290f6c7602419b323aa6198c2098c",
                        "changed compressed ledger input")
                vector = gzip.decompress(archive)
                require(hashlib.sha256(vector).hexdigest() ==
                        "686c2f2b29127d5208e02bb0c28ff9d878d894ee1348cbed73c06282019311da",
                        "frozen ledger oracle changed")
                (home / "fixed.tsv").write_bytes(vector)
                env["M5_VECTORS"] = str(home / "fixed.tsv")
            if unavailable:
                require(not exercise and not export_history and filters, "narrow T7 control only")
                marker, oracle = home / "t7.calls", home / "unavailable"
                # Use an explicit non-protocol exit. The real subprocess
                # adapter classifies this as unavailable without any timing race.
                oracle.write_text('#!/bin/sh\nprintf x >> "$HOME/t7.calls"\nexit 3\n')
                oracle.chmod(0o700)
                env["T7_ORACLE_BIN"] = str(oracle)
            if transport:
                tls = home / "tls"
                fixture = ROOT / "tests/m5_delegation_transport/fixtures.py"
                script = "import runpy,sys,pathlib;runpy.run_path(sys.argv[1])['certificates'](pathlib.Path(sys.argv[2]))"
                sp.run(["/usr/bin/sandbox-exec", "-p", '(version 1)(allow default)(deny network*)',
                        sys.executable, "-ISB", "-c", script, fixture, tls], cwd=home, check=True,
                       env=dict(env, PATH="/opt/homebrew/opt/openssl@3/bin:/usr/bin:/bin"),
                       timeout=45, capture_output=True, text=True)
                require(len(list(tls.iterdir())) == 7, "expected local TLS fixtures")
                env.update(M503B_TLS_DIR=str(tls), M503B_STUB_HOST="127.0.0.1", M503B_STUB_COUNT="4")
            policy = """(version 1)
(allow default)
(deny network*)
(deny file-write*)
(allow file-write* (subpath (param "HOME")) (literal "/dev/null"))
(deny file-read* (subpath (param "DATA")))
(allow network-outbound (literal (param "UDS")))
"""
            with contextlib.ExitStack() as leases:
                for i in (range(1, 5) if transport else [2, 3]):
                    lease = leases.enter_context(socket.socket())
                    lease.bind(("127.0.0.1", 0))
                    port = lease.getsockname()[1]
                    require(port >= 49152 and port != int(PORT), "need ephemeral fixture port")
                    env[f"M503B_STUB_PORT_{i}"] = str(port)
                    policy += f'(allow network-bind network-inbound (local tcp "localhost:{port}"))\n'
                    policy += f'(allow network-outbound (remote tcp "localhost:{port}"))\n'
            # These two audited unit-test modules bind 127.0.0.1:0 directly.
            # Only this strictly filtered command needs ephemeral loopback access.
            if tuple(filters) == ("auth::admission::tests::", "forum_sync::owner_assistance_wake_tests::", "--include-ignored"):
                env["OWNER_WAKE_TEST_DATABASE_URL"] = env["TEST_DATABASE_URL"]
                policy += '(allow network-bind network-inbound (local tcp "localhost:*"))\n'
                policy += '(allow network-outbound (remote tcp "localhost:*"))\n'
                for p in (5432, 55432, int(PORT)):
                    policy += f'(deny network-outbound (remote tcp "localhost:{p}"))\n'
            cmd = ["/usr/bin/sandbox-exec", "-D", f"UDS={sock}", "-D", f"DATA={temp/'pg'}",
                   "-D", f"HOME={home}", "-p", policy, binary, "--test-threads=1", "--nocapture", *filters]
            if prior_read is not None:
                require(not (exercise or unavailable or export_history or corruption)
                        and tuple(filters) == ("--exact", "preservation::exact_fixture_shared_reads_and_cti_bytes_remain_unchanged")
                        and binary.name.endswith("_67_authorized_actions_r4"), "narrow read comparison")
                old_bin, old_source = prior_read
                old_bin = Path(old_bin).resolve(strict=True)
                require(old_bin.is_relative_to(WORK) and old_bin != binary and
                        old_bin.name.endswith("_67_authorized_actions_r4"), "invalid old reader")
                old_cmd = [old_bin if arg == binary else arg for arg in cmd]
                first = sp.run(old_cmd, cwd=old_source, env=env, capture_output=True, text=True, timeout=timeout)
                require(first.returncode == 0 and "1 passed; 0 failed" in first.stdout,
                        f"shared reader control failed {first.stderr[-300:]}")
                snapshot = home / "shared-read-record.json"
                frozen = home / "old-reader.json"
                snapshot.rename(frozen)
                prior = json.loads(frozen.read_bytes())
                require(prior["dsn"].startswith(env["TEST_DATABASE_URL"].rsplit("/", 1)[0] + "/aa_r4_shared_"),
                        "old reader did not use the private PG")
                env["AA_SHARED_BASELINE"] = str(frozen)
            if unavailable:
                probe = sp.run(cmd[:cmd.index(binary)] + [oracle], cwd=source, env=env,
                               capture_output=True, text=True, timeout=15)
                require(probe.returncode == 3 and marker.read_bytes() == b"x",
                        "failed to execute isolated oracle fixture")
                marker.unlink()
            if exercise:
                require(not filters and not transport, "the exercise uses a separate local sandbox")
                # Execute the actual predecessor against its own migrations,
                # on this same private UDS. Its source tree is read-only.
                sys.path.insert(0, str(Path(__file__).resolve().parent))
                from build_local import ADH, BASE, archive as unpack
                prior = temp / "prior"
                prior.mkdir()
                unpack(BASE, prior)
                previous = (WORK / "bin" / f"base_{ADH}").resolve(strict=True)
                require(previous.is_relative_to(WORK), "earlier Svc binary required")
                # Assign a fresh held-out workload before the supervisor starts.
                seed = int.from_bytes(os.urandom(4), "big")
                env.update(UNATTENDED_LOCAL_DIR=str(home / "exercise"), UNATTENDED_SEED=str(seed),
                           UNATTENDED_PREVIOUS=str(previous), UNATTENDED_PRIOR=str(prior))
                cmd = cmd[:-3] + [sys.executable, "-ISB", Path(__file__).with_name("exercise.py"), binary]
            result = sp.run(cmd, cwd=source, env=env, capture_output=True, text=True, timeout=timeout)
            if export_history and not result.returncode:
                require(source != ROOT and (home / "history.json").is_file(), "predecessor export")
                data = json.loads((home / "history.json").read_bytes())
                require(export_history in ("v29", "v30"), "unknown historical schema")
                (WORK / "log" / f"history-{export_history}.json").write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n")
            logs = result.stdout + "\n" + result.stderr
            if exercise:
                if result.returncode:
                    raise RuntimeError(f"exercise rc={result.returncode}: {logs[-1600:]}")
                from witness import post_exit
                report = json.loads(result.stdout)
                witness = post_exit(PG, sock, ROLE, db_name, PORT, home, seed)
                report.update(independent=witness, binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                              predecessor=BASE, predecessor_sha256=hashlib.sha256(previous.read_bytes()).hexdigest(),
                              postgres=pg_version, exit=result.returncode)
                return report, logs
            summary = re.search(r"test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored", logs)
            require(summary and sum(map(int, summary.group(2, 3))) > 0,
                    f"test harness failed or empty (rc={result.returncode}): {logs[:200]}")
            record = dict(binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                          exit=result.returncode, postgres=pg_version, passed=int(summary[2]),
                          failed=int(summary[3]), ignored=int(summary[4]),
                          observations=[json.loads(x) for x in re.findall(r"OBSERVE (\{[^\n]+\})", logs)],
                          failures=re.findall(r"^thread '([\w:]+)' .*panicked at", logs, re.MULTILINE))
            if prior_read is not None:
                require(not record["exit"] and record["passed"] == 1, f"candidate shared reader failed {logs[-420:]}")
                after = json.loads(snapshot.read_bytes())
                require(after == prior and len(prior["shared"]) == 7,
                        "readback body, assignment, visible history or durable facts changed")
                def canonical(v):
                    return hashlib.sha256(json.dumps(v, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
                record.update(previous_binary_sha256=hashlib.sha256(old_bin.read_bytes()).hexdigest(),
                              bodies_sha256={k: canonical(v) for k, v in after["shared"].items()},
                              facts_sha256=canonical(after["facts"]), identical=True)
            if corruption:
                record["disposable_fault_injection_only"] = True
            if unavailable:
                record["oracle_unavailable_calls"] = marker.stat().st_size if marker.exists() else 0
    return record, logs


if __name__ == "__main__":
    args = sys.argv[2:]
    report, raw = run(sys.argv[1], [s for s in args if s not in {"--transport", "--exercise"}],
                      transport="--transport" in args, exercise="--exercise" in args)
    print(json.dumps(report, ensure_ascii=False))
    if report["exit"]:
        print(raw, file=sys.stderr)
    sys.exit(report["exit"])
