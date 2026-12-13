"""Assemble only a test crate. Svc code, its native test gate and all migrations stay pinned."""
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

HERE = Path(__file__).resolve().parent
METHOD = HERE.parents[1] / "unattended"
OLD = METHOD / "commitments"
PRIOR = "bec3aebe5f11aa6545ab957b554791a8adabc291"
BASE = "bac87deb34f6a3c2ba800cdf750134c46d5fa3d0"
# SHA-256 of the sorted file/digest manifest of Cargo inputs, build.rs,
# src and migrations from each fixed Git archive (excluding test helpers).
PRODUCT = {
    PRIOR: "40ecf30c75b80a27b6f77c3f4b3cd474784bd476bc532d7e81a3efc97c2cb3ce",
    BASE: "db4ea57bc612647a6a8df1102edf2c50028a43ab663d6842ac62bf4d0eadb6ee",
}
INPUT = "f849d42d59f2975f1563db28da28da7399fc86115392c20b9620beb018cdfae8"
PINS = {
    "graphs.json": "c13a381ef26321b8156fc23209268acd84700cd971f405cd1867c9fef8ab6349",
    "definitions.json": "f3c630fc845226b77d064cf34af53985110064fbdb84197bc858fa5835678fef",
    "cohort_input.py": "10efd26f9457dd008100a17fdaaee9c9943ed65a2667b2a33fa6a96641da5dda",
    "routes.py": "385f7cb91ca7b90695c019269d30ad9dcad3495ce01d0cd032fb55c888f2e0c5",
    "material.py": "d86d2e4c5d99211f49afb7e495bd7709872a79bfb5fe301a4f8ffe44d9c9666f",
    "paths.rs": "4bf83742fb3f4010f94fe9e23edfae9fe3bbd06c26445249c0e6dbe503577738",
    "resume.rs": "692379f6bef50d4a747e44e6a21771553b2d8f2ae1faebddeac01f45eb5d7271",
    "duplicates.rs": "bc41368306fd00da7c3f6615837cc2131e016f16de278f7dfe4da1bad4b22271",
}
BUILD = "37eecbdeec24c22a6a61f50a66215a8b013e1ba1d385396e21f41eac15d0fb5e"
ISOLATE = "fa6fdd0c7f98853d031852299f5bd7e5d11bf2d02e571949336d7c2102bc312b"


def digest(path):
    if path.is_symlink() or not path.is_file():
        raise RuntimeError("missing regular source")
    return sha256(path.read_bytes()).hexdigest()


def crate(prior=False):
    # Include the original graph creation and runner methods, omitting the
    # former suite's drivers. Reuse a Domain/Owner binding within each group.
    seed = (OLD / "paths.rs").read_text().split("async fn demonstrate(", 1)[0]
    seed = seed.replace("g: Value, version: i32) -> Task",
                        "g: Value, version: i32, scope: Option<(Uuid, Uuid)>) -> Task")
    start = seed.index("    let owner = fixture::seed_agent")
    end = seed.index("    let count =")
    seed = seed[:start] + "    let (domain, owner) = match scope {Some(s) => s, None => {\n" + (
        seed[start:end] + "    (domain, owner) }};\n" + seed[end:])
    seed = seed.replace("chain([&owner])", "chain(scope.is_none().then_some(&owner))")
    seed += """
async fn seed(pool: &PgPool, graph: Value, version: i32) -> Task {
    seed_local(pool, graph, version, None).await
}
"""
    seed = seed.replace("async fn seed(", "async fn seed_local(", 1)
    # Use the pinned template's setup only. The v10 canary must start with
    # no instances, so the v9 create command is deliberately excluded.
    start = seed.index("async fn seed_local(")
    end = seed.index('    let mut ctx = g["fixtureContext"]', start)
    blueprint = seed[start:end].replace("seed_local(", "seed_blueprint(").replace(
        "-> Task {", "-> (Uuid, Uuid, Uuid) {")
    seed += blueprint + "    (owner, def, dv)\n}\n"
    reads = (OLD / "resume.rs").read_text().split("async fn capture(", 1)[0]
    # The historical projection fork is run only as a separate private
    # control on its own PG. It never sees the enrolled cohort.
    fork = (OLD / "duplicates.rs").read_text().replace(
        'include_str!("all.json")', 'include_str!("fixture/all.json")').replace(
        "common::create_pool().await", 'connect_private("fork").await')
    # The 35-migration service lacks the HUMAN census method and birth types.
    # Only its private test entry points differ. Never rewrite application code.
    probes = ("prior.rs",) if prior else ("controls.rs", "history.rs", "reentry.rs")
    parts = ("driver.rs", *probes, "upgrade.rs", "canary.rs")
    return seed + reads + fork + "".join((HERE / f).read_text() for f in parts)


def product(source):
    keys = [source / name for name in ("Cargo.toml", "Cargo.lock", "build.rs")]
    for folder in ("src", "migrations"):
        keys.extend((source / folder).rglob("*"))
    files = {str(p.relative_to(source)): digest(p) for p in keys if p.is_file()}
    return sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()


def main():
    if (digest(METHOD / "build_local.py") != BUILD or
            any(digest(OLD / name) != expected for name, expected in PINS.items())):
        raise RuntimeError("fixture source mismatch")
    sys.path[:0] = [str(METHOD), str(OLD)]
    import build_local as b
    from cohort_input import compiled, sign

    os.environ.pop("SVC_TEST_CARGO_CACHE", None)
    b.setup()
    graphs = compiled()
    if sign(graphs) != INPUT:
        raise RuntimeError("changed compiled graph")
    if sys.argv[1:] not in ([], ["prior"]):
        raise RuntimeError("unexpected test build")
    prior = bool(sys.argv[1:])
    revision, label = (PRIOR, "prior35") if prior else (BASE, "oc_native")
    with tempfile.TemporaryDirectory(dir=b.WORK, prefix="oc-native-") as tmp:
        source = Path(tmp)
        b.archive(revision, source)
        frozen = product(source)
        # The private UDS admission stub was added after the old release.
        helpers = ("tests/common/mod.rs", "tests/common/admission.rs")
        if prior:
            for name in helpers:
                (source / name).write_bytes(b.git("show", BASE + ":" + name))
        support = source / "tests/fixture"
        support.mkdir()
        shutil.copyfile(source / "tests/25_workflow_assistance/helpers.rs", support / "mod.rs")
        test = source / "tests/oc_native.rs"
        test.write_text(crate(prior))
        (support / "all.json").write_text(json.dumps(graphs, ensure_ascii=False, sort_keys=True))
        binary = b.build(source, label, ["oc_native"])["oc_native"]
        if product(source) != frozen or frozen != PRODUCT[revision]:
            raise RuntimeError("Svc source changed")
        proof = dict(svc=revision, binary_sha256=binary, graph_sha256=INPUT,
                     fixture_sha256=PINS["definitions.json"], crate_sha256=digest(test),
                     driver_sha256=digest(HERE / "driver.rs"),
                     upgrade_sha256=digest(HERE / "upgrade.rs"), canary_sha256=digest(HERE / "canary.rs"),
                     product_sha256=frozen, build_sha256=digest(HERE / "build.py"),
                     support={name: digest(source / name) for name in (*helpers, "tests/fixture/mod.rs")},
                     migrations={p.name: digest(p) for p in sorted((source / "migrations").glob("*.sql"))})
        if prior:
            proof["prior_sha256"] = digest(HERE / "prior.rs")
        else:
            proof.update(controls_sha256=digest(HERE / "controls.rs"), history_sha256=digest(HERE / "history.rs"),
                         reentry_sha256=digest(HERE / "reentry.rs"))
        print(json.dumps(proof))


if __name__ == "__main__":
    main()
