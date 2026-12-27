#!/usr/bin/env python3
"""Admit a pinned primitives verification receipt under the governance V1 profile."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

FORMAT = "verification-evidence/v1"
AXIOMS = {"Classical.choice", "Quot.sound", "propext"}
SEARCH = {"RANDOM_PROPERTY_TEST", "BOUNDED_ENUMERATION", "DIFFERENTIAL_TEST"}
SUCCESS = {
    "KERNEL_PROOF": {"PROOF_ESTABLISHED"},
    "NEGATIVE_CONTROL": {
        "EXPECTED_REJECTION", "COUNTEREXAMPLE_FOUND", "NO_PREMISE_HIT_IN_SAMPLES",
        "WITNESS_CONFIRMED", "DIFFERENTIAL_MISMATCH",
    },
    "RANDOM_PROPERTY_TEST": {"NO_COUNTEREXAMPLE_WITHIN_BOUND"},
    "BOUNDED_ENUMERATION": {"NO_COUNTEREXAMPLE_WITHIN_BOUND", "WITNESS_CONFIRMED"},
    "DIFFERENTIAL_TEST": {"NO_COUNTEREXAMPLE_WITHIN_BOUND"},
}


class AdmissionError(ValueError):
    """Evidence cannot satisfy the requested gate."""


def unique_object(pairs: list[tuple[str, object]]) -> dict:
    result = {}
    for key, value in pairs:
        if key in result:
            raise AdmissionError(f"duplicate JSON member: {key}")
        result[key] = value
    return result


def admit(data: bytes, revision: str, receipt_sha256: str, required_proofs=(),
          expected_producer: str = "mayf3/primitives") -> set[str]:
    """Return the admitted model-proof IDs for these exact, externally pinned bytes."""
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise AdmissionError("expected a full lowercase producer commit")
    if hashlib.sha256(data).hexdigest() != receipt_sha256:
        raise AdmissionError("receipt SHA-256 differs from independent expectation")

    receipt = json.loads(data, object_pairs_hook=unique_object)
    if not isinstance(receipt, dict) or receipt.get("schemaVersion") != FORMAT:
        raise AdmissionError("unsupported receipt format")
    if set(receipt) != {"schemaVersion", "producer", "checks"}:
        raise AdmissionError("unexpected top-level receipt fields")
    producer = receipt.get("producer")
    if (not isinstance(producer, dict) or set(producer) != {"repo", "revision"}
            or not expected_producer.strip() or producer.get("repo") != expected_producer
            or producer.get("revision") != revision):
        raise AdmissionError("producer repository/revision differs from expected subject")
    checks = receipt.get("checks")
    if not isinstance(checks, list) or not checks:
        raise AdmissionError("receipt has no checks")

    proven = set()
    seen = set()
    for index, check in enumerate(checks):
        if not isinstance(check, dict):
            raise AdmissionError(f"check {index} is not an object")
        if set(check) != {"claimId", "evidenceClass", "subjectOutcome", "expectedOutcome", "gateVerdict", "details"}:
            raise AdmissionError(f"check {index} has missing or unsupported fields")
        claim = check.get("claimId")
        if not isinstance(claim, str) or not claim.strip():
            raise AdmissionError(f"check {index} has no claimId")
        kind = check.get("evidenceClass")
        actual = check.get("subjectOutcome")
        if not isinstance(kind, str) or kind not in SUCCESS:
            raise AdmissionError(f"{claim}: unsupported evidence class")
        key = (claim, kind)
        if key in seen:
            raise AdmissionError(f"{claim}: duplicate evidence for {kind}")
        seen.add(key)
        if not isinstance(actual, str) or actual not in SUCCESS[kind]:
            raise AdmissionError(f"{claim}: {kind} cannot pass with {actual!r}")
        if check.get("expectedOutcome") != actual or check.get("gateVerdict") != "PASS":
            raise AdmissionError(f"{claim}: expected, observed and gate verdict disagree")
        details = check.get("details")
        if not isinstance(details, dict):
            raise AdmissionError(f"{claim}: missing check details")
        if kind in SEARCH and actual == "NO_COUNTEREXAMPLE_WITHIN_BOUND":
            hits = details.get("premiseSatisfied")
            if type(hits) is not int or hits < 1:
                raise AdmissionError(f"{claim}: no positively counted eligible cases")
        if actual == "NO_PREMISE_HIT_IN_SAMPLES":
            hits = details.get("premiseSatisfied")
            if type(hits) is not int or hits != 0:
                raise AdmissionError(f"{claim}: zero-hit control needs an exact zero count")
        if kind == "KERNEL_PROOF":
            theorem = details.get("theorem")
            axioms = details.get("axioms")
            if (details.get("bindingChecked") is not True or details.get("axiomAuditPassed") is not True
                    or not isinstance(theorem, str) or not theorem.strip() or not isinstance(axioms, list)
                    or not all(isinstance(a, str) and a in AXIOMS for a in axioms)):
                raise AdmissionError(f"{claim}: missing exact theorem binding or inadmissible axiom audit")
            proven.add(claim)

    missing = set(required_proofs) - proven
    if missing:
        raise AdmissionError("missing kernel proof for: " + ", ".join(sorted(missing)))
    return proven


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", type=Path)
    parser.add_argument("--producer", default="mayf3/primitives", help="independent producer repository identity")
    parser.add_argument("--revision", required=True, help="expected full primitives commit from the verifier job")
    parser.add_argument("--receipt-sha256", required=True, help="expected digest from a trusted verifier artifact")
    parser.add_argument("--require-model-proof", action="append", default=[], metavar="CLAIM",
                        help="require this frozen claim to have an exact audited kernel proof (repeatable)")
    args = parser.parse_args(argv)
    try:
        proven = admit(args.receipt.read_bytes(), args.revision, args.receipt_sha256,
                       args.require_model_proof, args.producer)
    except (OSError, ValueError, UnicodeError) as exc:
        print(f"verification receipt rejected: {exc}", file=sys.stderr)
        return 1
    print(f"verification receipt admitted for {args.revision}; kernel claims: {', '.join(sorted(proven)) or '(none)'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
