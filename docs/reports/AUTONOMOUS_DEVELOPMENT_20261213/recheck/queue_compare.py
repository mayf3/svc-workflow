"""Run the extracted pending-batch query in a private PG16. No production input.

This optional replay needs macOS PG16 and a short, private project path.
Run with -ISB from a fresh copy. Only the selected columns are represented.
"""

import hashlib
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(HERE))
from verify import reference, target, packed  # noqa: E402

sys.path.insert(0, str(ROOT / "formal/unattended"))
import isolate as pg  # noqa: E402


def prepared():
    body = (ROOT / "src/store/postgres/outbox.rs").read_text()
    fn = body.split("pub(crate) async fn next_pending_batch(", 1)[1].split(
        "pub(crate) async fn claim_row(", 1
    )[0]
    (query,) = re.findall(r'"(SELECT o\.outbox_id,.*?LIMIT \$2)"', fn, re.S)
    return query


def sha(b):
    return hashlib.sha256(b).hexdigest()


def run():
    pg.require(
        sys.flags.isolated
        and sys.flags.no_site
        and sys.dont_write_bytecode
        and __debug__,
        "use -ISB",
    )
    pg.require(pg.WORK == target(), "scratch workspace")
    os.umask(0o077)
    query = prepared()
    schema = """BEGIN;
CREATE TEMP TABLE workflow_outbox (
 outbox_id uuid PRIMARY KEY, workflow_instance_id uuid NOT NULL,
 outbox_kind text NOT NULL, event_key text NOT NULL, payload jsonb NOT NULL,
 attempt_count int NOT NULL DEFAULT 0, created_at timestamptz NOT NULL,
 delivered_at timestamptz, next_attempt_at timestamptz NOT NULL, dead_lettered_at timestamptz
);
INSERT INTO workflow_outbox
 (outbox_id,workflow_instance_id,outbox_kind,event_key,payload,created_at,delivered_at,next_attempt_at)
SELECT lpad(to_hex(3*i+2),32,'0')::uuid,lpad(to_hex(1+i),32,'0')::uuid,
 (CASE WHEN i&1=1 THEN 'FORUM_EVENT' ELSE 'OWNER_ASSISTANCE_WAKE' END),
 'target:'||i,'{}',now(),(CASE WHEN i&4=4 THEN now() END),
 (CASE WHEN i&8=8 THEN now() ELSE now()+interval '1 hour' END)
FROM generate_series(0,511) AS g(i);
INSERT INTO workflow_outbox
 (outbox_id,workflow_instance_id,outbox_kind,event_key,payload,created_at,delivered_at,next_attempt_at)
SELECT lpad(to_hex(3*i+(CASE WHEN i&128=128 THEN 1 ELSE 3 END)),32,'0')::uuid,
 lpad(to_hex(i+(CASE WHEN i&16=16 THEN 1 ELSE 1001 END)),32,'0')::uuid,
 (CASE WHEN i&32=32 THEN 'FORUM_EVENT' ELSE 'OWNER_ASSISTANCE_WAKE' END),
 'peer:'||i,'{}',now(),(CASE WHEN i&64=64 THEN NULL ELSE now() END),
 (CASE WHEN i&256=256 THEN now() ELSE now()+interval '1 hour' END)
FROM generate_series(0,511) AS g(i);
"""
    # Same transaction clock, varying UUID order. No dead letters for correctness channels.
    sql = (
        schema
        + "PREPARE pending(text,bigint) AS "
        + query
        + ";\n"
        + "SELECT 'FORUM_EVENT';\nEXECUTE pending('FORUM_EVENT',2048);\n"
        + "SELECT 'OWNER_ASSISTANCE_WAKE';\nEXECUTE pending('OWNER_ASSISTANCE_WAKE',2048);\nROLLBACK;\n"
    )
    with tempfile.TemporaryDirectory(dir=pg.WORK, prefix="p") as folder:
        with pg.database(Path(folder)) as (sock, environment, version):
            pg.require(
                sock.is_socket() and environment["PGHOST"] == folder, "private DB"
            )
            process = subprocess.run(
                [pg.PG / "psql", "-XqAt", "-v", "ON_ERROR_STOP=1"],
                input=sql.encode(),
                cwd=folder,
                env=environment,
                capture_output=True,
                timeout=40,
                check=True,
            )
            pg.require(not process.stderr, "psql diagnostic")
        pg.require(not sock.exists(), "leftover listener")
    rows = process.stdout.decode().splitlines()
    seen = set()
    result = [0] * 512
    markers = []
    for row in rows:
        if row in ("FORUM_EVENT", "OWNER_ASSISTANCE_WAKE"):
            markers.append(row)
            continue
        uid, instance, channel, key, payload, n = row.split("|")
        pg.require(markers and markers[-1] == channel, "wrong batch")
        pg.require(
            uid not in seen and channel in ["FORUM_EVENT", "OWNER_ASSISTANCE_WAKE"],
            "duplicate",
        )
        seen.add(uid)
        kind, index = key.split(":")
        i = int(index)
        pg.require(0 <= i < 512 and kind in ("peer", "target"), "index")
        if kind == "target":
            pg.require(
                int(uid.replace("-", ""), 16) == 3 * i + 2
                and int(instance.replace("-", ""), 16) == i + 1,
                "identity",
            )
            pg.require((channel == "FORUM_EVENT") == bool(i & 1), "kind")
            result[i] = int(bool(i & 2) == (channel == "FORUM_EVENT"))
    pg.require(markers == ["FORUM_EVENT", "OWNER_ASSISTANCE_WAKE"], "missing marker")
    return {
        "postgres": version,
        "sql": sha(query.encode()),
        "fixture": sha(sql.encode()),
        "raw": sha(process.stdout),
        "rows": len(seen),
        "decision": result,
    }


if __name__ == "__main__":
    ref = reference()["queue"]
    report = run()
    pg.require(packed(report) == packed(ref), "query drift")
    print(
        "Matched",
        len(report["decision"]),
        "decisions on PostgreSQL",
        report["postgres"],
    )
