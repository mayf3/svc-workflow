#!/usr/bin/env python3
"""Forward-only deterministic governance gate for mayf3/svc-workflow.

Checks:
1. Vendored governance distribution integrity (.agents/tools/verify_governance.py).
2. Every docs/specs/*.md (excluding README.md):
   - Historical accepted/superseded files pinned in LEGACY_FROZEN_HISTORICAL_SPECS
     must retain their exact frontmatter SHA-256 (NO_BULK_HISTORY_REWRITE = YES).
   - Every proposed Spec, newly added Spec, and modified Spec must parse cleanly
     as YAML, satisfy .agents/schemas/spec-frontmatter.schema.json, and pass
     .agents/tools/validate_spec_transition.validate_metadata.
3. Whole-authority lifecycle transition check via validate_spec_transition between
   --base-ref (default 9a2c191fc52c48ae8700fdf4251ea286c96b7b49) and the working tree.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

import jsonschema
import yaml

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / ".agents" / "tools"))
import validate_spec_transition as vst  # noqa: E402

FRONTMATTER_RE = re.compile(r"^---\n(.*?)\n---", re.S)

# Exact raw frontmatter SHA-256 pins at base 9a2c191fc52c48ae8700fdf4251ea286c96b7b49.
# Only pre-existing accepted/superseded historical Specs are grandfathered here.
# All proposed, new, or edited Specs MUST pass full schema + metadata validation.
LEGACY_FROZEN_HISTORICAL_SPECS: dict[str, str] = {
    "docs/specs/SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V2.md": "dd4461426fb687b417ad05ac1cf1c349895e1fb6041189bb039a8253499d52b7",
    "docs/specs/SVC_WORKFLOW_CANONICAL_IDENTITY_RECONCILIATION_V1.md": "c423a4857d1948a91b701d4e5380165915294d5caa053919f468d1a395022bc6",
    "docs/specs/SVC_WORKFLOW_CANONICAL_IDENTITY_RECONCILIATION_V2.md": "150d637eefbb9bfda4c91aebbe12016c21916412dc4b28797b6c1b87dced128d",
    "docs/specs/SVC_WORKFLOW_COORDINATOR_CONTROL_PLANE_V1.md": "3d4a5bf772fc82a7c2fd886a4cf0b9311a9c020ddbcc1b84c125d055b65bd07c",
    "docs/specs/SVC_WORKFLOW_DEFINITION_GRAPH_DIAGNOSTICS_V1.md": "35812199327ba4580b5040d45a34785a9bb5cd218b4e1413a71ac3480e8feb7b",
    "docs/specs/SVC_WORKFLOW_DEFINITION_INPUT_CONTRACT_MEMBER_READ_V1.md": "eadfed812a068229bdd62feb06ee499d0f6bbd964d3b73134dc352d84df7b16f",
    "docs/specs/SVC_WORKFLOW_DISPATCH_INTENT_KEYSET_CONTINUATION_V1.md": "2c84919d3620e4285ff8b08dbbe2b1d513f4daa4c910197b7235a44d85e8c85c",
    "docs/specs/SVC_WORKFLOW_GLOBAL_WORKFLOW_READER_V1.md": "6c537263bacd84ef452b46342cf03b05a6f93c142fb29b6f619121a2ddd605df",
    "docs/specs/SVC_WORKFLOW_HUMAN_EXECUTOR_NORMALIZATION_V0.md": "b034ec203dd6786799f4a4dc923674bea3a83e0712e590112b0e0bce5e677629",
    "docs/specs/SVC_WORKFLOW_HUMAN_EXECUTOR_NORMALIZATION_V1.md": "078762f2ddddbadd1bd86b4622968d512e3e3bdc6c17ca5ab8ce086c1b1ffd3c",
    "docs/specs/SVC_WORKFLOW_HUMAN_EXECUTOR_NORMALIZATION_V2.md": "a1a17f2c555ba095f1db74ad7745c983e5cf9a7313f331497ece382e8defff49",
    "docs/specs/SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2.md": "8965601c2e70a3b80e0be7dc5ba2048dff91f49c5077e0112bc743db266cfe5d",
    "docs/specs/SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V3.md": "c1171d12c9a64a7c0ffeb7986792250a2d18954b8c635f464545d16c44a067c2",
    "docs/specs/SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V1.md": "ccbb467e18f4fee28ecf55e2e390eebb4b277f1648f4325ba4e4488c03bc1fe8",
    "docs/specs/SVC_WORKFLOW_WORK_ELIGIBILITY_PROJECTION_V1.md": "68a560750719c27ba82ed5e88179ec584c88127aa5e2fcbbca6af5222e85948e",
    "docs/specs/SVC_WORKFLOW_WORK_EXECUTION_CLASS_V1.md": "caf18aee88920e33b27a12ea41bdcfe0a98ae0681761adbb69d0f87e4e95eac7",
    "docs/specs/WORKFLOW_INSTANCE_AUTHORIZED_ACTIONS_V1.md": "05fe4042ab4568c67cc651bc49b6bbe7c19eaa76b5aaededc2e1faf9e785be20",
    "docs/specs/WORKFLOW_WRITE_PATH_ENABLED_ENFORCEMENT_V1.md": "f3ad927c4d091cea93b386f16a89f6eb9bf074dc96543e27b9b98e2abaa47119",
}


def extract_frontmatter(text: str) -> str | None:
    match = FRONTMATTER_RE.match(text)
    return match.group(1) if match else None


def sha256_text(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def parse_git_records(base_ref: str) -> list[dict]:
    out = subprocess.check_output(
        ["git", "ls-tree", "-r", "--name-only", base_ref, "docs/specs"],
        cwd=ROOT,
    ).decode("utf-8")
    records: list[dict] = []
    for rel in sorted(out.splitlines()):
        if not rel.endswith(".md") or rel.endswith("README.md"):
            continue
        raw = subprocess.check_output(["git", "show", f"{base_ref}:{rel}"], cwd=ROOT).decode(
            "utf-8", "replace"
        )
        fm_raw = extract_frontmatter(raw)
        if not fm_raw:
            continue
        try:
            fm = yaml.safe_load(fm_raw)
        except yaml.YAMLError:
            continue
        if isinstance(fm, dict) and isinstance(fm.get("spec_id"), str):
            records.append(fm)
    return records


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--base-ref",
        default="9a2c191fc52c48ae8700fdf4251ea286c96b7b49",
        help="Git ref to compare lifecycle transitions against",
    )
    args = parser.parse_args()

    # 1. Verify vendored governance distribution integrity
    res = subprocess.run(
        [sys.executable, str(ROOT / ".agents" / "tools" / "verify_governance.py"), "--target", str(ROOT), "--require-accepted"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if res.returncode != 0:
        print(f"FAIL: verify_governance.py failed:\n{res.stdout}\n{res.stderr}", file=sys.stderr)
        return 1
    print(f"OK: {res.stdout.strip()}")

    schema = json.loads((ROOT / ".agents" / "schemas" / "spec-frontmatter.schema.json").read_text("utf-8"))
    validator = jsonschema.Draft202012Validator(schema)

    errors: list[str] = []
    frozen_ok = 0
    strict_ok = 0
    candidate_records: list[dict] = []

    spec_paths = sorted(
        p for p in (ROOT / "docs" / "specs").glob("*.md") if p.name != "README.md"
    )
    for path in spec_paths:
        rel = path.relative_to(ROOT).as_posix()
        text = path.read_text("utf-8")
        fm_raw = extract_frontmatter(text)
        if fm_raw is None:
            errors.append(f"{rel}: missing YAML frontmatter")
            continue

        fm_sha = sha256_text(fm_raw)
        pinned_sha = LEGACY_FROZEN_HISTORICAL_SPECS.get(rel)
        if pinned_sha is not None and fm_sha == pinned_sha:
            frozen_ok += 1
            try:
                fm = yaml.safe_load(fm_raw)
                if isinstance(fm, dict) and isinstance(fm.get("spec_id"), str):
                    candidate_records.append(fm)
            except yaml.YAMLError:
                pass
            continue

        try:
            fm = yaml.safe_load(fm_raw)
        except yaml.YAMLError as exc:
            errors.append(f"{rel}: YAML parse error: {exc}")
            continue
        if not isinstance(fm, dict):
            errors.append(f"{rel}: frontmatter must be a YAML mapping")
            continue

        schema_errs = [e.message for e in validator.iter_errors(fm)]
        meta_errs = vst.validate_metadata(fm, rel)
        if schema_errs:
            errors.append(f"{rel}: schema errors: {schema_errs}")
        if meta_errs:
            errors.append(f"{rel}: metadata errors: {meta_errs}")
        if not schema_errs and not meta_errs:
            strict_ok += 1
        candidate_records.append(fm)

    # 3. Check lifecycle immutability and transitions on strict/parseable specs
    base_records = parse_git_records(args.base_ref)
    base_map = {r["spec_id"]: r for r in base_records}
    cand_map = {r["spec_id"]: r for r in candidate_records}

    transition_errs: list[str] = []
    for spec_id, base_rec in sorted(base_map.items()):
        cand_rec = cand_map.get(spec_id)
        if cand_rec is None:
            transition_errs.append(f"candidate omits base authority: {spec_id}")
            continue
        old_status = base_rec.get("status")
        new_status = cand_rec.get("status")
        if old_status in {"accepted", "superseded"}:
            for field in vst.IMMUTABLE_AUTHORITY_FIELDS:
                if cand_rec.get(field) != base_rec.get(field):
                    transition_errs.append(f"{spec_id} mutates accepted authority field: {field}")
        allowed = {
            "proposed": {"proposed", "accepted"},
            "accepted": {"accepted", "superseded"},
            "superseded": {"superseded"},
        }.get(old_status, set())
        if new_status not in allowed:
            transition_errs.append(f"{spec_id} forbidden lifecycle transition: {old_status} -> {new_status}")

    errors.extend(transition_errs)

    print(
        f"SUMMARY: total={len(spec_paths)} strict_ok={strict_ok} "
        f"legacy_frozen_ok={frozen_ok} errors={len(errors)}"
    )
    if errors:
        for err in errors:
            print(f"FAIL: {err}", file=sys.stderr)
        return 1
    print("GOVERNANCE_SPECS_GATE=PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
