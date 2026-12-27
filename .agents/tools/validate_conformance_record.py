#!/usr/bin/env python3
"""Machine validator for Model-Code Conformance receipts (Conformance Pilot v1).

Enforces strict separation between tool observation, fixture expectation, and
governance verdict, compiled specification proposition bindings, non-vacuous
antecedent coverage, Plausible non-proof discipline, side-effect differential
matching, and exact coordinate revision matching (rejecting stale receipts).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import runpy
import sys
from pathlib import Path
from typing import Any

ALLOWED_LEAN_AXIOMS = {"propext", "Quot.sound", "Classical.choice"}
POSITIVE_VERDICTS = {"MODEL_PROVEN", "IMPLEMENTATION_CONFORMANT", "VERIFIED"}
ALLOWED_WITNESS_KINDS = {"PARAMETRIZED_INFINITE", "FINITE_EXHAUSTIVE", "BOUNDED_PBT"}
ALLOWED_OBSERVATIONS = {
    "PROVEN",
    "SUCCESS_NO_PROOF",
    "COUNTEREXAMPLE_FOUND",
    "GAVE_UP",
    "DIFFERENTIAL_MATCH",
    "DIFFERENTIAL_MISMATCH",
}
ALLOWED_EXPECTATIONS = {
    "EXPECTED_PASS",
    "EXPECTED_COUNTEREXAMPLE",
    "EXPECTED_VACUOUS",
    "EXPECTED_REJECT",
}
ALLOWED_VERDICTS = {
    "MODEL_PROVEN",
    "IMPLEMENTATION_CONFORMANT",
    "VERIFIED",
    "DRIFTED",
    "UNKNOWN",
    "STALE",
    "INSUFFICIENT_COVERAGE_VACUOUS",
    "NEGATIVE_CONTROL_PASSED",
}


def _nonempty_str(val: Any) -> bool:
    return isinstance(val, str) and bool(val.strip())


def _admitted_rows(data: bytes, producer: str, revision: str, digest: str, kind: str) -> dict:
    tools = runpy.run_path(str(Path(__file__).with_name("validate_verification_evidence.py")))
    tools["admit"](data, revision, digest, expected_producer=producer)
    return {row["claimId"]: row["details"] for row in json.loads(data)["checks"]
            if row["evidenceClass"] == kind}


def _claim_digest(statement) -> str | None:
    return hashlib.sha256(statement.encode()).hexdigest() if _nonempty_str(statement) else None


def validate_conformance_receipt(
    receipt: Any,
    *,
    expected_model_revision: str | None = None,
    expected_implementation_revision: str | None = None,
    expected_spec_revision: str | None = None,
    expected_mapping_revision: str | None = None,
    expected_verifier_revision: str | None = None,
    kernel_receipt: bytes | None = None,
    kernel_receipt_sha256: str | None = None,
    kernel_producer: str = "mayf3/primitives",
    adapter_receipt: bytes | None = None,
    adapter_receipt_sha256: str | None = None,
    adapter_producer: str = "",
    adapter_revision: str = "",
    expected_claim_sha256: dict[str, str] | None = None,
    required_differential: tuple[str, ...] = (),
    required_claims: tuple[str, ...] = (),
    required_model_proofs: tuple[str, ...] = (),
) -> dict[str, Any]:
    errors: list[str] = []
    if not isinstance(receipt, dict):
        return {
            "valid": False,
            "effective_verdict": "UNKNOWN",
            "errors": ["receipt must be a JSON object"],
        }

    if type(receipt.get("schema_version")) is not int or receipt.get("schema_version") != 1:
        errors.append("schema_version must be 1")

    for field in (
        "pilot_id",
        "spec_revision",
        "model_revision",
        "implementation_revision",
        "mapping_revision",
        "verifier_revision",
    ):
        if not _nonempty_str(receipt.get(field)):
            errors.append(f"missing or empty top-level field: {field}")

    toolchain = receipt.get("toolchain")
    if not isinstance(toolchain, dict):
        errors.append("toolchain must be an object")
    else:
        for tf in ("lean_version", "plausible_commit"):
            if not _nonempty_str(toolchain.get(tf)):
                errors.append(f"toolchain.{tf} must be non-empty")

    # Negative Control D / Evidence Invalidation: check top-level coordinates first.
    stale_errors: list[str] = []
    coordinates = {
        "model_revision": expected_model_revision,
        "implementation_revision": expected_implementation_revision,
        "spec_revision": expected_spec_revision,
        "mapping_revision": expected_mapping_revision,
        "verifier_revision": expected_verifier_revision,
    }
    for field, expected in coordinates.items():
        if expected is not None and receipt.get(field) != expected:
            stale_errors.append(f"STALE_COORDINATE: {field} {receipt.get(field)!r} differs from {expected!r}")
    errors.extend(stale_errors)
    proofs = {}
    if kernel_receipt is not None:
        try:
            proofs = _admitted_rows(kernel_receipt, kernel_producer, expected_model_revision or "",
                                    kernel_receipt_sha256 or "", "KERNEL_PROOF")
        except (ValueError, UnicodeError) as exc:
            errors.append(f"KERNEL_EVIDENCE: {exc}")

    adapters = {}
    if adapter_receipt is not None:
        try:
            adapters = _admitted_rows(adapter_receipt, adapter_producer, adapter_revision,
                                      adapter_receipt_sha256 or "", "DIFFERENTIAL_TEST")
        except (ValueError, UnicodeError) as exc:
            errors.append(f"ADAPTER_EVIDENCE: {exc}")
    expected_claim_sha256 = expected_claim_sha256 or {}
    claims = receipt.get("claims")
    if not isinstance(claims, list) or not claims:
        errors.append("claims must be a non-empty array")
        claims = []

    evidence_for_claim: dict[str, dict[str, str | None]] = {}
    positive_ids: set[str] = set()
    model_claims: set[str] = set()
    differential_claims: set[str] = set()
    controls_verified = True
    computed_positive_verified = 0
    computed_positive_total = 0
    computed_negative_passed = 0
    has_drifted = False
    has_vacuous = False

    for idx, claim in enumerate(claims):
        prefix = f"claims[{idx}]"
        if not isinstance(claim, dict):
            errors.append(f"{prefix} must be an object")
            continue

        claim_id = claim.get("claim_id")
        if not _nonempty_str(claim_id):
            errors.append(f"{prefix}.claim_id must be non-empty")
            claim_id = prefix
        prefix = f"claims[{claim_id}]"

        for field in ("pilot", "tool_name", "witness_kind", "tool_observation", "fixture_expectation", "governance_verdict"):
            if not _nonempty_str(claim.get(field)):
                errors.append(f"{prefix}.{field} must be a nonempty string")
        if any(not isinstance(claim.get(k), str) for k in ("witness_kind", "tool_observation", "fixture_expectation", "governance_verdict")):
            continue

        witness_kind = claim.get("witness_kind")
        if witness_kind not in ALLOWED_WITNESS_KINDS:
            errors.append(f"{prefix}.witness_kind invalid: {witness_kind!r}")

        obs = claim.get("tool_observation")
        if obs not in ALLOWED_OBSERVATIONS:
            errors.append(f"{prefix}.tool_observation invalid: {obs!r}")

        exp = claim.get("fixture_expectation")
        if exp not in ALLOWED_EXPECTATIONS:
            errors.append(f"{prefix}.fixture_expectation invalid: {exp!r}")

        verdict = claim.get("governance_verdict")
        if verdict not in ALLOWED_VERDICTS:
            errors.append(f"{prefix}.governance_verdict invalid: {verdict!r}")

        samples_run = claim.get("samples_run")
        antecedent_hits = claim.get("antecedent_hits")
        if not isinstance(samples_run, int) or isinstance(samples_run, bool) or samples_run < 0:
            errors.append(f"{prefix}.samples_run must be int >= 0")
            samples_run = -1
        if not isinstance(antecedent_hits, int) or isinstance(antecedent_hits, bool) or antecedent_hits < 0:
            errors.append(f"{prefix}.antecedent_hits must be int >= 0")
            antecedent_hits = -1

        if antecedent_hits > samples_run:
            errors.append(f"{prefix}.antecedent_hits exceeds samples_run")

        binding = claim.get("proposition_binding")
        if not isinstance(binding, dict):
            errors.append(f"{prefix}.proposition_binding must be an object")
            binding = {}
        expected_claim = binding.get("expected_claim")
        submitted_theorem = binding.get("submitted_theorem")
        claim_digest = _claim_digest(expected_claim)
        kind = {"MODEL_PROVEN": "proof", "IMPLEMENTATION_CONFORMANT": "implementation",
                "VERIFIED": "implementation"}.get(verdict, "other")
        previous = evidence_for_claim.setdefault(claim_id, {})
        if previous and (kind in previous or set(previous) | {kind} != {"proof", "implementation"}):
            errors.append(f"duplicate claim and evidence class: {claim_id} {kind}")
        if previous and (not claim_digest or claim_digest not in previous.values()):
            errors.append(f"PROPOSITION_BINDING_MISMATCH: evidence for {claim_id} must target one statement")
        previous[kind] = claim_digest
        if claim_id in expected_claim_sha256 and claim_digest != expected_claim_sha256[claim_id]:
            errors.append(f"PROPOSITION_BINDING_MISMATCH: {prefix} differs from the independently frozen statement")
        claim_relation = binding.get("claim_relation")
        axioms = binding.get("axioms")
        sorry_free = binding.get("sorry_free")

        side_fx = claim.get("side_effects_compared")
        if not isinstance(side_fx, dict):
            errors.append(f"{prefix}.side_effects_compared must be an object")
            side_fx = {}

        coords = claim.get("coordinates")
        if not isinstance(coords, dict):
            errors.append(f"{prefix}.coordinates must be an object")
            coords = {}
        else:
            for field in ("model_revision", "implementation_revision"):
                value = coords.get(field)
                if not _nonempty_str(value) or value != receipt.get(field):
                    message = f"STALE_COORDINATE: {prefix}.coordinates.{field} must match the aggregate"
                    stale_errors.append(message)
                    errors.append(message)

        tool_name = str(claim.get("tool_name") or "")

        # --- Gate 1 (Negative Control A): Plausible / PBT / SUCCESS_NO_PROOF cannot claim MODEL_PROVEN ---
        if verdict == "MODEL_PROVEN":
            model_claims.add(claim_id)
            if "plausible" in tool_name.lower() or witness_kind == "BOUNDED_PBT":
                errors.append(
                    f"INVALID_PROMOTION: {prefix} uses finite/sampling tool {tool_name!r} ({witness_kind}) to claim MODEL_PROVEN"
                )
            if obs != "PROVEN":
                errors.append(
                    f"INVALID_PROMOTION: {prefix} has tool_observation={obs!r} (not PROVEN), cannot claim MODEL_PROVEN"
                )
            if sorry_free is not True:
                errors.append(f"UNSOUND_PROOF: {prefix} claims MODEL_PROVEN without sorry_free=true")
            certified = proofs.get(claim_id)
            if (certified is None or not claim_digest or certified.get("claimSha256") != claim_digest
                    or submitted_theorem != certified["theorem"]
                    or not isinstance(axioms, list) or not all(isinstance(a, str) for a in axioms)
                    or sorted(axioms) != sorted(certified["axioms"])):
                errors.append(f"KERNEL_EVIDENCE: {prefix} needs its exact admitted theorem and axiom audit")
            if not isinstance(axioms, list) or not all(isinstance(a, str) and a in ALLOWED_LEAN_AXIOMS for a in axioms):
                errors.append(f"DISALLOWED_AXIOMS: {prefix}.axioms={axioms!r} exceeds {sorted(ALLOWED_LEAN_AXIOMS)}")

        # --- Gate 2 (Negative Control B): Substituted `True`, `¬P`, or weakened proposition rejected ---
        if verdict == "MODEL_PROVEN":
            if claim_relation != "EXACT_MATCH":
                errors.append(
                    f"PROPOSITION_BINDING_MISMATCH: {prefix} has claim_relation={claim_relation!r} with positive verdict {verdict!r}"
                )
            if not _nonempty_str(expected_claim) or not _nonempty_str(submitted_theorem) or submitted_theorem == "NONE":
                errors.append(f"PROPOSITION_BINDING_MISMATCH: {prefix} missing expected_claim or valid submitted_theorem")

        # --- Gate 3 (Negative Control C): Zero antecedent hits or GAVE_UP cannot pass ---
        if verdict in {"IMPLEMENTATION_CONFORMANT", "VERIFIED"}:
            if antecedent_hits <= 0 or samples_run <= 0 or obs == "GAVE_UP":
                errors.append(
                    f"VACUOUS_COVERAGE: {prefix} claims {verdict} with samples_run={samples_run}, antecedent_hits={antecedent_hits}, obs={obs!r}"
                )
            if obs in {"COUNTEREXAMPLE_FOUND", "DIFFERENTIAL_MISMATCH"}:
                errors.append(f"CONTRADICTION: {prefix} claims {verdict} despite tool_observation={obs!r}")
            if side_fx.get("checked") is True and side_fx.get("matched") is not True:
                errors.append(
                    f"SIDE_EFFECT_DRIFT: {prefix} claims {verdict} with side_effects_compared.matched=false"
                )

        if verdict in {"IMPLEMENTATION_CONFORMANT", "VERIFIED"}:
            differential_claims.add(claim_id)
            if obs != "DIFFERENTIAL_MATCH":
                errors.append(f"INVALID_PROMOTION: {prefix} requires a bounded implementation differential match")
            external = adapters.get(claim_id)
            effects = side_fx.get("effects")
            scope = claim.get("scope")
            if (not isinstance(effects, list) or not effects or not all(_nonempty_str(v) for v in effects)
                    or not _nonempty_str(scope) or not claim_digest or not external):
                errors.append(f"ADAPTER_EVIDENCE: {prefix} lacks an admitted adapter, scope or effect list")
            else:
                expected = {
                    "adapterKind": "IMPLEMENTATION", "adapterId": tool_name, "claimSha256": claim_digest,
                    "modelRevision": receipt.get("model_revision"), "implementationRevision": receipt.get("implementation_revision"),
                    "mappingRevision": receipt.get("mapping_revision"), "scope": scope, "witnessKind": witness_kind,
                    "criticalEffects": effects, "samplesTried": samples_run, "premiseSatisfied": antecedent_hits,
                }
                if (any(external.get(k) != v or type(external.get(k)) is not type(v) for k, v in expected.items())
                        or external.get("criticalEffectsMatched") is not True):
                    errors.append(f"ADAPTER_EVIDENCE: {prefix} differs from the scoped implementation comparison")
        if verdict in POSITIVE_VERDICTS:
            if not all(_nonempty_str(v) for v in coordinates.values()):
                errors.append(f"UNPINNED_COORDINATE: {prefix} lacks an independent revision expectation")
            if any(re.fullmatch(r"[0-9a-f]{40}", receipt.get(f) or "") is None
                   for f in ("model_revision", "implementation_revision") if isinstance(receipt.get(f), str)):
                errors.append(f"UNPINNED_COORDINATE: {prefix} requires exact Git commit IDs")

        if obs == "DIFFERENTIAL_MATCH" and side_fx.get("checked") is not True:
            errors.append(f"MISSING_SIDE_EFFECT_CHECK: {prefix} reported DIFFERENTIAL_MATCH without side_effects_compared.checked=true")
        if obs == "DIFFERENTIAL_MATCH" and side_fx.get("matched") is not True:
            errors.append(f"SIDE_EFFECT_DRIFT: {prefix} reported DIFFERENTIAL_MATCH while side_effects_compared.matched=false")

        if verdict == "DRIFTED" or obs == "DIFFERENTIAL_MISMATCH" and exp == "EXPECTED_PASS":
            has_drifted = True
        if verdict == "INSUFFICIENT_COVERAGE_VACUOUS":
            has_vacuous = True

        # Accounting separating positive expectations vs negative controls
        if exp == "EXPECTED_PASS":
            computed_positive_total += 1
            positive_ids.add(claim_id)
            if verdict in POSITIVE_VERDICTS:
                computed_positive_verified += 1
        else:
            expected_observations = {
                "EXPECTED_VACUOUS": {"GAVE_UP"},
                "EXPECTED_COUNTEREXAMPLE": {"COUNTEREXAMPLE_FOUND", "DIFFERENTIAL_MISMATCH"},
                "EXPECTED_REJECT": {"COUNTEREXAMPLE_FOUND", "DIFFERENTIAL_MISMATCH"},
            }
            passed = (obs in expected_observations.get(exp, set()) and
                      (verdict == "NEGATIVE_CONTROL_PASSED" or
                       (exp == "EXPECTED_VACUOUS" and verdict == "INSUFFICIENT_COVERAGE_VACUOUS")))
            if exp == "EXPECTED_VACUOUS" and (antecedent_hits != 0 or samples_run < 1):
                passed = False
            if passed:
                computed_negative_passed += 1
            else:
                controls_verified = False
                if verdict in POSITIVE_VERDICTS | {"NEGATIVE_CONTROL_PASSED", "INSUFFICIENT_COVERAGE_VACUOUS"}:
                    errors.append(f"CONTROL_MISCLASSIFIED: {prefix} observation and fixture expectation disagree")

    if set(required_differential) - differential_claims:
        errors.append("required implementation comparisons missing: " + ", ".join(sorted(set(required_differential) - differential_claims)))
    if set(required_model_proofs) - model_claims:
        errors.append("required model-proof classes missing: " + ", ".join(sorted(set(required_model_proofs) - model_claims)))
    if set(required_claims) - positive_ids:
        errors.append("missing independently required positive claims: " + ", ".join(sorted(set(required_claims) - positive_ids)))
    agg = receipt.get("aggregate")
    if not isinstance(agg, dict):
        errors.append("aggregate must be an object")
        agg = {}
    else:
        if agg.get("positive_claims_total") != computed_positive_total:
            errors.append(
                f"aggregate.positive_claims_total={agg.get('positive_claims_total')} != computed {computed_positive_total}"
            )
        if agg.get("positive_claims_verified") != computed_positive_verified:
            errors.append(
                f"aggregate.positive_claims_verified={agg.get('positive_claims_verified')} != computed {computed_positive_verified}"
            )
        if agg.get("negative_controls_passed") != computed_negative_passed:
            errors.append(
                f"aggregate.negative_controls_passed={agg.get('negative_controls_passed')} != computed {computed_negative_passed}"
            )
        for name in ("positive_claims_total", "positive_claims_verified", "negative_controls_passed"):
            if type(agg.get(name)) is not int:
                errors.append(f"aggregate.{name} must be an integer")
        agg_verdict = agg.get("verdict")
        if agg_verdict not in ("VERIFIED", "DRIFTED", "STALE", "UNKNOWN", "INSUFFICIENT_COVERAGE_VACUOUS"):
            errors.append("invalid aggregate verdict")
        if agg_verdict == "VERIFIED":
            if computed_positive_verified == 0 or computed_positive_verified < computed_positive_total:
                errors.append("aggregate.verdict=VERIFIED but not all positive claims are verified")
            if not controls_verified:
                errors.append("aggregate.verdict=VERIFIED despite unconfirmed negative controls")
            if stale_errors:
                errors.append("aggregate.verdict=VERIFIED on stale coordinates")
            if has_drifted:
                errors.append("aggregate.verdict=VERIFIED despite DRIFTED claim")

    if stale_errors:
        effective = "STALE"
    elif has_drifted:
        effective = "DRIFTED"
    elif has_vacuous and computed_positive_verified < computed_positive_total:
        effective = "INSUFFICIENT_COVERAGE_VACUOUS"
    elif not errors and isinstance(agg, dict) and agg.get("verdict") == "VERIFIED":
        effective = "VERIFIED"
    else:
        effective = "UNKNOWN"

    return {
        "valid": len(errors) == 0,
        "effective_verdict": effective,
        "errors": errors,
        "summary": {
            "positive_claims_total": computed_positive_total,
            "positive_claims_verified": computed_positive_verified,
            "negative_controls_passed": computed_negative_passed,
        },
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Validate a Model-Code Conformance JSON receipt.")
    parser.add_argument("--receipt", required=True, type=Path)
    parser.add_argument("--expected-model-rev", default=None)
    parser.add_argument("--expected-impl-rev", default=None)
    parser.add_argument("--expected-spec-rev", default=None)
    parser.add_argument("--expected-mapping-rev")
    parser.add_argument("--expected-verifier-rev")
    parser.add_argument("--kernel-receipt", type=Path)
    parser.add_argument("--kernel-sha256", help="expected artifact digest from an independent verifier")
    parser.add_argument("--kernel-producer", default="mayf3/primitives")
    parser.add_argument("--adapter-receipt", type=Path)
    parser.add_argument("--adapter-sha256", help="digest from the independent adapter job")
    parser.add_argument("--adapter-producer", default="")
    parser.add_argument("--adapter-revision", default="")
    parser.add_argument("--claim-sha256", action="append", default=[], metavar="ID=HASH",
                        help="UTF-8 digest of a frozen positive statement from independent authority")
    parser.add_argument("--require-differential", action="append", default=[], help="required implementation comparison ID")
    parser.add_argument("--require-claim", action="append", default=[], help="required positive claim ID")
    parser.add_argument("--require-model-proof", action="append", default=[], help="required kernel-proof claim ID")
    parser.add_argument("--require-verified", action="store_true", help="require verified positive claims at use time")
    parser.add_argument("--receipt-sha256", help="trusted digest of the full aggregate from an independent job")
    args = parser.parse_args(argv)
    digests = {}
    for entry in args.claim_sha256:
        key, sep, digest = entry.partition("=")
        if not sep or not key.strip() or not re.fullmatch("[0-9a-f]{64}", digest) or key in digests:
            parser.error("each --claim-sha256 needs a unique ID and a lowercase SHA-256")
        digests[key] = digest
    if args.require_verified:
        typed = set(args.require_model_proof) | set(args.require_differential)
        if not args.receipt_sha256 or not typed or not typed <= digests.keys():
            parser.error("--require-verified needs a trusted aggregate digest and a frozen digest for every required typed claim")
    try:
        raw = args.receipt.read_bytes()
        if args.receipt_sha256 and hashlib.sha256(raw).hexdigest() != args.receipt_sha256:
            raise ValueError("aggregate SHA-256 differs from independent expectation")
        unique = runpy.run_path(str(Path(__file__).with_name("validate_verification_evidence.py")))["unique_object"]
        data = json.loads(raw, object_pairs_hook=unique)
        kernel = args.kernel_receipt.read_bytes() if args.kernel_receipt else None
        adapter = args.adapter_receipt.read_bytes() if args.adapter_receipt else None
    except (OSError, ValueError) as exc:
        print(json.dumps({"valid": False, "effective_verdict": "UNKNOWN", "errors": [str(exc)]}, indent=2))
        return 2

    res = validate_conformance_receipt(
        data,
        expected_model_revision=args.expected_model_rev,
        expected_implementation_revision=args.expected_impl_rev,
        expected_spec_revision=args.expected_spec_rev,
        expected_mapping_revision=args.expected_mapping_rev,
        expected_verifier_revision=args.expected_verifier_rev,
        kernel_receipt=kernel,
        kernel_receipt_sha256=args.kernel_sha256,
        kernel_producer=args.kernel_producer,
        required_claims=tuple(args.require_claim),
        required_model_proofs=tuple(args.require_model_proof),
        adapter_receipt=adapter, adapter_receipt_sha256=args.adapter_sha256,
        adapter_producer=args.adapter_producer, adapter_revision=args.adapter_revision,
        required_differential=tuple(args.require_differential), expected_claim_sha256=digests,
    )
    print(json.dumps(res, ensure_ascii=False, indent=2))
    return 0 if res["valid"] and (not args.require_verified or res["effective_verdict"] == "VERIFIED") else 1


if __name__ == "__main__":
    raise SystemExit(main())
