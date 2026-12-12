"""Read-only check for a completed archive, without rerunning PostgreSQL or Lean."""
import hashlib
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import differential
from build_local import ADH, BASE, T7_PROBE
from exercise import encoded
from isolate import require

FILES = {"source", "original_proof", "proof", "controls", "baseline", "native", "comparison",
         "oracle", "compatibility", "history", "independent", "provenance_controls", "mission"}


def inspect(folder, expected_index, *, pending=False):
    index = (folder / ("index.pending" if pending else "index.json")).read_bytes()
    require(hashlib.sha256(index).hexdigest() == expected_index, "unrecognized evidence index")
    manifest = json.loads(index)
    require(set(manifest["sha256"]) == {k + ".json" for k in FILES}, "incomplete archive")
    require(manifest["isolated"] == "PASS" and manifest["production"] == "NOT_RUN" and
            manifest["external_delivery"] == "NOT_RUN" and manifest["business_acceptance"] == "UNKNOWN",
            "scope mismatch")
    data = {}
    for name in FILES:
        path = folder / f"{name}.json"
        require(path.is_file() and not path.is_symlink(), f"file missing: {name}")
        part = path.read_bytes()
        require(hashlib.sha256(part).hexdigest() == manifest["sha256"][path.name], f"changed {name}")
        data[name] = json.loads(part)

    source, mission, native = data["source"], data["mission"], data["native"]
    require(source["commit"] == manifest["source_commit"] == data["history"]["source"] and
            source["base"] == BASE == mission["predecessor"], "wrong commit")
    cases = data["history"]["checks"]
    require(len(cases) == len({(x["suite"], x["name"]) for x in cases}) == 22 and
            all(x["after"] == "PASSED" for x in cases), "incomplete name coverage")
    # Exact older archives retain their original gates. New runs always
    # require all four independent rollout checks and both proof revisions.
    count, proof_count = {
        ("d7a052b116635cfa75d818cc0addd5ad25141000",
         "11586f30cbd5da2f41e1ba90e607cf3b5dbb4a71547cdd8bfde3d37f6fc5518e"): (0, 58),
        ("704308243a9437425aa27dccfc0fb8cf8b203ccd",
         "f1dcd941e8a94967429a0b945727011817137400dcab7d15b0f64b4c01187c75"): (3, 66),
    }.get((source["commit"], expected_index), (4, 68))
    if count:
        release = native["partitions"]["handoff_rollout"]
        observations = [
            dict(phase="legacy_changed_publisher", exact=None, list=None),
            dict(phase="new_attested_publisher", exact=3, list=3),
        ]
        if count == 4:
            observations.insert(0, dict(phase="live_replay", proof=409, disabled_read=404,
                                         disabled_replay=404, proofs=2, receipts=1, requests=2))
        require(release["suite"] == ADH and release["filters"] == ["custody::rollout::"] and
                release["binary_sha256"] == native["partitions"][ADH]["binary_sha256"] and
                release["passed"] == count and release["observations"] == observations,
                "rollout controls missing")
    for suite, expected in [(native, 451 + count), (data["compatibility"]["new"], 73)]:
        rows = list(suite["partitions"].values())
        require(suite["passed"] == sum(row["passed"] for row in rows) == expected and
                all(not row["failed"] and not row["ignored"] and not row["exit"] for row in rows),
                "incomplete native result")
    require(data["compatibility"]["same_v43_snapshot"]["identical"], "shared response change")
    probe = data["oracle"][T7_PROBE]
    sample = probe["observations"][0]
    require(probe["exit"] == 0 and sample["timeout_ms"] == 500 and sample["delayed"]["result"] == "timeout"
            and len(sample["pairs"]) == 24 and all(x["fixed"]["result"] != "timeout" for x in sample["pairs"])
            and len(native["partitions"]["m5_assistance"]["gate_replays"]) == 14, "T7 comparison incomplete")
    proof, prior = data["proof"], data["original_proof"]
    require(proof["sha256_of_canonical_rows"] == prior["sha256_of_canonical_rows"] and
            proof["counts"] == prior["counts"] and sum(proof["counts"].values()) == 563 and
            len(proof["theorem_audit"]) == proof_count and
            len(prior["theorem_audit"]) == proof_count - 8,
            "proof summary changed")
    require(data["independent"] == mission["independent"], "post-exit readback changed")
    controls = differential.ablation()
    require(encoded(controls) == encoded(data["controls"]), "different ablation results")
    rejected = differential.compare_exercise(mission, controls, native["partitions"][ADH]["binary_sha256"],
                                              data["baseline"][ADH]["binary_sha256"])
    require(rejected == data["provenance_controls"]["rejected"] and len(set(rejected)) == 14,
            "failed negative control replay")
    return dict(archived_integrity=True, commit=source["commit"], old_failures_checked=len(cases),
                rejected=len(rejected), root=mission["original"]["root_sha256"],
                delivery=mission["original"]["delivery_sha256"], production=manifest["production"])


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("usage: inspect_evidence.py ARCHIVE_DIR EXPECTED_INDEX_SHA256")
    print(json.dumps(inspect(Path(sys.argv[1]), sys.argv[2]), sort_keys=True))
