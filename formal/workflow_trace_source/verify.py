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
ADMISSION = ROOT / "src/application/trace_admission"
FIXTURES = ROOT / "tests/fixtures/wti-pg16"
SEAMS = ("Cargo.toml", "src/wti_isolated.rs", "src/http/mod.rs", "src/lib.rs", "src/application/mod.rs",
         "src/application/trace_admission.rs", "src/auth/admission.rs", "src/forum_sync.rs")
AUTH_CALL = b".authorize_create(&mut tx, call, &packet, &binding, token_until)"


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
        r"((?:wti\.)?[a-z][a-z0-9_]+)\s*(?:\w+\s+)?(?:set\b|\(|where\b|values\b)",
        re.I,
    )
    observed = Counter()
    for file in (ROOT / "src").rglob("*.rs"):
        scope = "isolated " if WTI in file.parents else ""
        text = re.sub(r"(?m)^\s*//[^\n]*", "", file.read_text(encoding="utf8"))
        for op, table in pattern.findall(text):
            observed[f"{scope}{table.lower()} {op.split()[0].upper()}"] += 1
    return dict(sorted(observed.items()))


def read_sources():
    # Use the filesystem as an independent set, never a list derived from
    # reviewed.json. A new file or module reference requires a disposition.
    paths = {ROOT / name for name in SEAMS}
    for directory in (WTI, ADMISSION, FIXTURES):
        require(directory.is_dir() and not directory.is_symlink(), "missing managed directory")
        for path in directory.rglob("*"):
            require(not path.is_symlink(), "symlink in WTI inventory")
            if path.is_file():
                paths.add(path)
    for file in (ROOT / "src").rglob("*.rs"):
        if re.search(rb"wti-isolated|::wti\b|trace_admission|authorize_create|wti_isolated",
                     file.read_bytes()):
            paths.add(file)
    require(all(p.is_file() and not p.is_symlink() for p in paths), "missing managed file")
    return {p.relative_to(ROOT).as_posix(): p.read_bytes() for p in sorted(paths)}


def check_admission(source):
    # Ordered call checks complement the exact file hashes. A change
    # to a call cannot pass simply by recording the new file digest.
    def ordered(path, *steps):
        code = re.sub(rb"(?m)^\s*//[^\n]*", b"", source[path])
        code = re.sub(rb"\s+", b"", code)
        offset = 0
        for step in steps:
            token = re.sub(rb"\s+", b"", step)
            require(code.count(token) == 1 and code.find(token) >= offset,
                    f"admission chain {path}")
            offset = code.index(token) + len(token)

    ordered("src/wti/ipc.rs", b'svc.pin_creation(&c)', b'svc.business(&msg).await')
    ordered("src/wti/ingress.rs",
            b"let create = route == CREATE;",
            b'core_keys["HANDOFF"].verify("HANDOFF", &packet)?',
            b"let token_until = authenticate(",
            b"if self.cfg.serial() && create { match self" + AUTH_CALL + b".await {",
            b"Ok(false) => {} Ok(true) => {",
            b"Err(e) => return Err(e),",
            b"INSERT INTO wti.entry(",
            b"!classify::input(",
            b"INSERT INTO wti.payload(",
            b".oneshot(req.body(")
    ordered("src/wti/serial.rs",
            b"async fn authorize_create(",
            b'let approved = self.pin.get().context("not pinned")?;',
            b"NativeBinding::capture(",
            b"NativeBinding::isolated_commitment(",
            b"let result = decide(Policy::Single(&pin), Some(actual),"
            b"Ingress::Verified(&proof), Authority::Current(&pin), reservation,",
            b"(false,Decision::RequireReservation)|(true,Decision::ReconcileOnly)",
            b"Ok(occupied)")


def inspect(source, migrations, expected):
    require(set(source) == set(expected["reviewed"]), "managed source set changed")
    check_admission(source)
    files = {name[len("src/wti/"):]: data for name, data in source.items()
             if name.startswith("src/wti/")}
    files["http"] = source["src/http/mod.rs"]
    inventory = json.loads(files["storage.json"])
    versions = re.findall(rb"pub const EXPECTED_MIGRATION_VERSION: i64 = (\d+);", files["http"])
    require(versions == [b"54"], "unreviewed readiness version")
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
                 "workflow_acceptances", "workflow_subscriptions", "workflow_wake_ledger",
                 "workflow_wake_admission_holds"}.issubset(fenced), "custody scope")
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
    for name, data in source.items():
        require(sha256(data).hexdigest() == expected["reviewed"][name],
                f"unreviewed {name}")
    return len(tables), len(captured)


def negative_cases(files, migrations, expected):
    code = files["src/wti/ingress.rs"]
    guard = code[code.index(b"if self.cfg.serial() && create {"):code.index(b"let inserted=sqlx::query")]
    require(AUTH_CALL in guard, "stale creation guard")
    cases = [
        ("src/wti/ingress.rs", guard, b"", "admission chain src/wti/ingress.rs"),
        ("src/wti/ingress.rs", AUTH_CALL, b"", "admission chain src/wti/ingress.rs"),
        ("src/wti/ingress.rs", b"self.cfg.serial() && create", b"false",
         "admission chain src/wti/ingress.rs"),
        ("src/wti/serial.rs", b"Authority::Current(&pin)", b"Authority::NotRequested",
         "admission chain src/wti/serial.rs"),
        ("src/wti/ipc.rs", b"svc.pin_creation(&c)", b"Ok(())", "admission chain src/wti/ipc.rs"),
        ("src/wti/new_writer.rs", b"", b"// new writer", "managed source set changed"),
        ("src/application/trace_admission.rs", b"return Stop;", b"return ContinueNativeChecks;",
         "unreviewed src/application/trace_admission.rs"),
        ("src/http/mod.rs", b"i64 = 54;", b"i64 = 53;", "unreviewed readiness version"),
        ("src/wti/storage.rs", b'str = "2";', b'str = "1";', "source version"),
        ("src/wti/schema.sql", b"WHEN 'workflow_custody_credit'", b"WHEN 'unknown'", "capture table or key"),
        ("src/wti/schema.sql", b"GRANT INSERT ON public.", b"GRANT DELETE ON public.", "unreviewed src/wti/schema.sql"),
        ("src/wti/schema.sql", b"TRIGGER wti_capture", b"TRIGGER changed", "unreviewed src/wti/schema.sql"),
        ("src/wti/ledger.sql", b"FROM workflow_custody_credit t", b"FROM workflow_events t",
         "ledger denominator"),
        ("src/wti/facts.rs", b'obj("CUSTODY_BIRTH"', b'obj("UNBOUND"', "birth evidence"),
        ("src/wti/verify.rs", b'only(event, "CUSTODY_BIRTH"', b'only(event, "UNBOUND"', "birth evidence"),
        ("src/wti/serial.rs", b"SELECT d.definition_key", b"SELECT d.display_name", "published key binding"),
        (MIGRATION, b"custody_on_birth", b"inactive", "migration bytes changed"),
        ("0054_sealed_wake.sql", b"wf_wake_pair()", b"unpaired()", "migration bytes changed"),
        ("0055_unreviewed.sql", b"", b"CREATE TABLE other(k int)", "migration directory changed"),
    ]
    for name, old, new, reason in cases:
        source, db = files.copy(), migrations.copy()
        target = db if name in migrations or name.startswith("0055") else source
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
    print(f"WTI source v2: {len(files)} files, {len(migrations)} migrations, {tables} tables, "
          f"{active} captured, {tables-active} fenced, {n} negative controls refused")


if __name__ == "__main__":
    main()
