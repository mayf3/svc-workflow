"""Offline inventory gate. Never run migrations or connect to a service.

Source-level checks prompt review. The private PG16 job separately asks the
catalog about real tables, effective role grants, trigger definitions and rows.
"""
from collections import Counter
from hashlib import sha256, sha384
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]
DIRECTORY = Path(__file__).resolve().parent
WTI = ROOT / "src/wti"
CREDIT = "workflow_custody_credit"
MIGRATION = "0053_custody_delivery.sql"
FILES = ["schema.sql", "ledger.sql", "storage.sql", "storage.json",
         "storage.rs", "database.rs", "verify.rs", "facts.rs", "mod.rs", "serial.rs"]


class Drift(Exception):
    pass


def require(value, reason):
    if not value:
        raise Drift(reason)


def writer_inventory():
    # A conservative review alarm on static SQL sites. It cannot determine
    # reachability or find all generated SQL. Never use it as a runtime grant.
    pattern = re.compile(
        r"\b(insert\s+into|update|delete\s+from)\s+(?:public\.)?"
        r"([a-z][a-z0-9_]+)\s*(?:\w+\s+)?(?:set\b|\(|where\b|values\b)",
        re.I,
    )
    observed = Counter()
    for file in (ROOT / "src").rglob("*.rs"):
        if WTI in file.parents:
            continue
        text = re.sub(r"(?m)^\s*//[^\n]*", "", file.read_text(encoding="utf8"))
        for op, table in pattern.findall(text):
            observed[f"{table.lower()} {op.split()[0].upper()}"] += 1
    return dict(sorted(observed.items()))


def read_sources():
    files = {name: (WTI / name).read_bytes() for name in FILES}
    files["pg16.py"] = (ROOT / "tests/fixtures/wti-pg16/pg16.py").read_bytes()
    files["http"] = (ROOT / "src/http/mod.rs").read_bytes()
    return files


def inspect(files, migrations, expected):
    inventory = json.loads(files["storage.json"])
    versions = re.findall(rb"pub const EXPECTED_MIGRATION_VERSION: i64 = (\d+);", files["http"])
    require(versions == [b"53"], "unreviewed readiness version")
    require(sorted(migrations) == sorted(inventory["migrations"]),
            "migration directory changed")
    tables = {"_sqlx_migrations"}
    for i, name in enumerate(sorted(migrations), 1):
        require(name.startswith(f"{i:04d}_"), "migration gap")
        require(sha384(migrations[name]).hexdigest() == inventory["migrations"][name],
                "migration bytes changed")
        ddl = migrations[name].decode()
        tables.update(re.findall(
            r"(?im)^\s*CREATE TABLE (?:IF NOT EXISTS )?(\w+)", ddl))
    require(len(migrations) == int(versions[0]), "migration count")
    captured, fenced = inventory["capture"], inventory["fenced"]
    require(len(fenced) == len(set(fenced)) and not set(fenced).intersection(captured)
            and tables == set(captured).union(fenced), "storage partition")
    require(captured.get(CREDIT) == "workflow_instance_id"
            and {"workflow_human_work_item_commands", "workflow_human_work_item_grants",
                 "workflow_acceptances"}.issubset(fenced), "custody scope")
    rules = re.findall(r"WHEN '(\w+)' THEN '(\w+)'", files["schema.sql"].decode())
    require(sorted(rules) == sorted(captured.items()), "capture table or key")
    actual = re.findall(
        r"SELECT '(\w+)'(?:::name)?,(\w+),wti\.fingerprint\(to_jsonb\(\w+\)\) FROM (\w+) ",
        files["ledger.sql"].decode(),
    )
    require(sorted(actual) == sorted((table, key, table) for table, key in captured.items()),
            "ledger denominator")
    require(b'const SOURCE_VERSION: &str = "2";' in files["storage.rs"]
            and b'"sourceVersion":storage::SOURCE_VERSION' in files["database.rs"]
            and b'catalog["sourceVersion"] == storage::SOURCE_VERSION' in files["verify.rs"],
            "source version")
    require(b'obj("CUSTODY_BIRTH"' in files["facts.rs"]
            and b'only(event, "CUSTODY_BIRTH", row)' in files["verify.rs"],
            "birth evidence")
    require(b'ready["definitionKey"] = json!(self.db.definition_key);' in files["mod.rs"]
            and b"serial::published_key(&mut tx" in files["database.rs"]
            and b"SELECT d.definition_key FROM workflow_definitions" in files["serial.rs"]
            and b"published_key(tx, self.db.domain" in files["serial.rs"],
            "published key binding")
    for name in FILES + ["pg16.py"]:
        require(sha256(files[name]).hexdigest() == expected["reviewed"][name],
                f"unreviewed {name}")
    return len(tables), len(captured)


def negative_cases(files, migrations, expected):
    cases = [
        ("http", b"i64 = 53;", b"i64 = 50;", "unreviewed readiness version"),
        ("storage.rs", b'str = "2";', b'str = "1";', "source version"),
        ("schema.sql", b"WHEN 'workflow_custody_credit'", b"WHEN 'unknown'", "capture table or key"),
        ("schema.sql", b"GRANT INSERT ON public.", b"GRANT DELETE ON public.", "unreviewed schema.sql"),
        ("schema.sql", b"TRIGGER wti_capture", b"TRIGGER changed", "unreviewed schema.sql"),
        ("ledger.sql", b"FROM workflow_custody_credit t", b"FROM workflow_events t",
         "ledger denominator"),
        ("facts.rs", b'obj("CUSTODY_BIRTH"', b'obj("UNBOUND"', "birth evidence"),
        ("verify.rs", b'only(event, "CUSTODY_BIRTH"', b'only(event, "UNBOUND"', "birth evidence"),
        ("serial.rs", b"SELECT d.definition_key", b"SELECT d.display_name", "published key binding"),
        (MIGRATION, b"custody_on_birth", b"inactive", "migration bytes changed"),
        ("0054_unreviewed.sql", b"", b"CREATE TABLE other(k int)", "migration directory changed"),
    ]
    for name, old, new, reason in cases:
        source, db = files.copy(), migrations.copy()
        target = db if name in migrations or name.startswith("0054") else source
        original = target.get(name, b"")
        require(old in original, f"stale negative case for {name}")
        target[name] = original.replace(old, new, 1)
        try:
            inspect(source, db, expected)
        except Drift as caught:
            require(str(caught) == reason, f"wrong refusal for {name}: {caught}")
        else:
            raise Drift(f"accepted negative case for {name}")
    return len(cases)


def main():
    expected = json.loads((DIRECTORY / "reviewed.json").read_bytes())
    migrations = {p.name: p.read_bytes() for p in (ROOT / "migrations").glob("*.sql")}
    files = read_sources()
    tables, active = inspect(files, migrations, expected)
    writers = writer_inventory()
    require(writers == expected["static_writers"], "native SQL writer inventory changed")
    n = negative_cases(files, migrations, expected)
    print(f"WTI source v2: {len(migrations)} migrations, {tables} tables, "
          f"{active} captured, {tables-active} fenced, {n} negative controls refused")


if __name__ == "__main__":
    main()
