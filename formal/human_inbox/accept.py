"""Run the seven HTTP regressions in a fresh PostgreSQL 16 cluster."""
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def verify(root):
    root = root.resolve()
    home, data = root / "home", root / "pgdata"
    home.mkdir(mode=0o700)
    env = {key: os.environ[key] for key in (
        "PATH", "CARGO_HOME", "CARGO_TARGET_DIR", "CARGO_PROFILE_DEV_DEBUG",
        "CARGO_PROFILE_TEST_DEBUG", "LIBRARY_PATH", "DYLD_FALLBACK_LIBRARY_PATH",
    ) if key in os.environ}
    env.update(HOME=str(home), TMPDIR=str(root), LANG="C", LC_ALL="C", CARGO_NET_OFFLINE="true")

    def run(*args, timeout=90):
        return subprocess.run(args, env=env, check=True, text=True, timeout=timeout,
                              capture_output=True).stdout.strip()

    version = run("pg_ctl", "--version")
    require(" 16." in version, "Expected PostgreSQL 16")
    target = ["cargo", "test", "--offline", "--locked", "--test", "68_p0_human_inbox"]
    run(*target, "--no-run", timeout=900)
    user = "hia_test"
    secret = secrets.token_hex(32)
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
        require(port >= 1024 and port != 5432, "Unexpected test port")
        pw = root / "initpw"
        pw.write_text(secret + "\n")
        pw.chmod(0o600)
        run("initdb", "-D", data, "-U", user, "--locale=C", "--encoding=UTF8",
            "--auth=scram-sha-256", "--no-sync", "--pwfile=" + str(pw))
        pw.unlink()
    pg = ["pg_ctl", "-D", data, "-w", "-t", "30"]
    try:
        run(*pg, "-l", root / "server.log", "-o",
            f"-h 127.0.0.1 -p {port} -k {root} -F -c max_connections=32", "start")
        pid = (data / "postmaster.pid").read_text().splitlines()
        require(pid[1] == str(data) and pid[3] == str(port) and pid[5] == "127.0.0.1", "Wrong cluster")
        env["PGPASSWORD"] = secret
        location = run("psql", "-XAtw", "-h", "127.0.0.1", "-p", str(port), "-U", user, "-d", "postgres",
                       "-c", "select current_setting('data_directory'),inet_server_port(),current_user;")
        del env["PGPASSWORD"]
        require(location == f"{data}|{port}|{user}", "Wrong database")
        env.update(HIA_PRIVATE_PGDATA=str(data), HIA_PORT=str(port), HIA_TEMP_PASSWORD=secret,
                   TEST_DATABASE_URL=f"postgres://{user}:{secret}@127.0.0.1:{port}/postgres")
        report = run(*target, "--", "--ignored", "--test-threads=1", timeout=360)
        require("test result: ok. 7 passed; 0 failed" in report, "Expected all seven cases")
        print(json.dumps({"postgres": version, "tests": report.splitlines()}))
    finally:
        if (data / "postmaster.pid").exists():
            run(*pg, "stop", "-m", "immediate")


if __name__ == "__main__":
    os.umask(0o077)
    require(Path("tests/68_p0_human_inbox.rs").is_file(), "Start from the repository root")
    with tempfile.TemporaryDirectory(prefix="inbox-", dir="/tmp") as tmp:
        verify(Path(tmp))
