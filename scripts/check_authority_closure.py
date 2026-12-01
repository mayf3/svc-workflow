#!/usr/bin/env python3
"""Check local authority-reference availability, not semantic acceptance.

Only the current Product/Architecture paths in .agents/local/README.md and
explicit local parent references in accepted frontmatter are roots. Historical
supersession links and references in carried predecessor prose are not roots.
The constrained extractor supports the repository's scalar/list frontmatter;
it is not a YAML parser, a lifecycle verifier, or an authorization grant.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

REPOSITORY = "mayf3/svc-workflow"
AUTHORITY_ID = re.compile(r"\b[A-Z][A-Z0-9_]*_V[0-9]+(?:_[0-9]+)*\b")
TOP_KEY = re.compile(r"^([a-z][a-z0-9_]*):(?:[ \t]*(.*))?$")
DIRECTORIES = ("docs/product", "docs/architecture", "docs/specs", "docs/contracts")
CURRENT_KEYS = ("PRODUCT_DIRECTION", "PRIMARY_ARCHITECTURE")


def frontmatter(text: str, path: str) -> dict[str, str]:
    """Retain top-level blocks without interpreting unrelated YAML values."""
    lines = text.splitlines()
    if not lines or lines[0] != "---":
        return {}
    try:
        end = lines.index("---", 1)
    except ValueError as error:
        raise ValueError(f"{path}: unterminated frontmatter") from error
    blocks: dict[str, str] = {}
    key = None
    for line in lines[1:end]:
        match = TOP_KEY.fullmatch(line)
        if match:
            key = match[1]
            if key in blocks:
                raise ValueError(f"{path}: duplicate frontmatter key {key}")
            blocks[key] = match[2] or ""
        elif line and not line[0].isspace() and not line.startswith("#"):
            raise ValueError(f"{path}: unsupported top-level frontmatter syntax")
        elif key is not None:
            blocks[key] += "\n" + line
    return blocks


def scalar(block: str, label: str) -> str:
    value = block.split(" #", 1)[0].strip()
    if not value or "\n" in value:
        raise ValueError(f"{label}: expected a nonempty one-line scalar")
    if value[0] in "\"'":
        if value[-1] != value[0]:
            raise ValueError(f"{label}: unterminated quoted scalar")
        value = value[1:-1]
    return value


def references(block: str, label: str) -> list[str]:
    # Existing legacy frontmatter annotates some IDs with parenthesized prose.
    # Consume only declared field blocks, never IDs mentioned in the body.
    clean = "\n".join(line.split(" #", 1)[0] for line in block.splitlines())
    result = list(dict.fromkeys(AUTHORITY_ID.findall(clean)))
    if not result and clean.strip() not in ("", "[]", "null"):
        raise ValueError(f"{label}: reference field has no recognizable authority ID")
    if re.search(r"(?:^|\s)[*&][A-Za-z]", clean):
        raise ValueError(f"{label}: YAML aliases/anchors are unsupported")
    return result


def local_external_references(block: str, label: str) -> tuple[list[str], int]:
    """Check only records explicitly owned by this repo; other repos stay external."""
    result: list[str] = []
    external = 0
    entries = re.split(r"(?m)^\s*-\s+repository:\s*", block)
    for entry in entries[1:]:
        owner, _, rest = entry.partition("\n")
        owner = scalar(owner, label + ".repository")
        if owner != REPOSITORY:
            external += 1
            continue
        match = re.search(r"(?m)^\s+authority_id:\s*(.*(?:\n(?!\s+\w+:).*)*)", rest)
        if match is None:
            raise ValueError(f"{label}: same-repository reference lacks authority_id")
        ids = references(match[1], label + ".authority_id")
        if len(ids) != 1:
            raise ValueError(f"{label}: same-repository entry must identify one authority")
        result += ids
    # Legacy plain prose external entries are reported, not treated as local grants.
    external += len(re.findall(r"(?m)^\s*-\s+(?!repository:)", entries[0]))
    return result, external


def check(repo: Path, selected: list[str] | None = None) -> dict:
    repo = repo.resolve()
    errors: list[str] = []
    indexed: dict[str, tuple[Path, dict[str, str]]] = {}
    inputs: dict[str, str] = {}
    roots: dict[str, dict[str, str]] = {}
    edges: list[dict[str, str]] = []
    external_count = 0

    def read(path: Path) -> str:
        if not path.resolve().is_relative_to(repo):
            raise ValueError(f"{path}: authority path leaves the repository")
        content = path.read_bytes()
        inputs[str(path.relative_to(repo))] = hashlib.sha256(content).hexdigest()
        return content.decode("utf-8")

    try:
        local = read(repo / ".agents/local/README.md")
        for key in CURRENT_KEYS:
            matches = re.findall(rf"(?m)^{key} = (\S+)([^\n]*)$", local)
            if len(matches) != 1:
                raise ValueError(f"local authority index: expected one {key} assignment")
            path, condition = matches[0]
            roots[key] = {"path": path, "declared_condition": condition.strip()}
            if not (repo / path).is_file():
                errors.append(f"{key}: missing current authority file {path}")
        paths = [repo / "PRODUCT-BOUNDARY.md"]
        for directory in DIRECTORIES:
            paths += sorted((repo / directory).glob("*.md"))
        for path in paths:
            if not path.is_file():
                continue
            relative = str(path.relative_to(repo))
            metadata = frontmatter(read(path), relative)
            identity = metadata.get("authority_id", metadata.get("spec_id"))
            # Legacy accepted Architecture contracts have no frontmatter.
            if identity is None:
                if not AUTHORITY_ID.fullmatch(path.stem):
                    continue
                identity = path.stem
            else:
                identity = scalar(identity, relative + ".id")
                if not AUTHORITY_ID.fullmatch(identity):
                    raise ValueError(f"{relative}: unsupported authority ID {identity}")
            if "status" in metadata:
                metadata["status"] = scalar(metadata["status"], relative + ".status")
            if identity in indexed:
                errors.append(f"duplicate authority ID {identity}: {relative}")
                continue
            indexed[identity] = (path, metadata)

        queue: list[str] = []
        for root in roots.values():
            root_ids = [key for key, (path, _) in indexed.items()
                        if str(path.relative_to(repo)) == root["path"]]
            if (repo / root["path"]).is_file() and len(root_ids) != 1:
                errors.append(f"current root has no unique authority identity: {root['path']}")
            queue += root_ids
        if selected:
            queue += selected
        else:
            for identity, (_, metadata) in indexed.items():
                if metadata.get("status") == "accepted":
                    queue.append(identity)
        seen: set[str] = set()
        while queue:
            identity = queue.pop(0)
            if identity in seen:
                continue
            seen.add(identity)
            if identity not in indexed:
                errors.append(f"missing explicitly referenced local authority {identity}")
                continue
            path, metadata = indexed[identity]
            relative = str(path.relative_to(repo))
            parents: list[tuple[str, str]] = []
            for field in ("governed_by", "architecture_authority"):
                parents += [(field, target) for target in references(metadata.get(field, ""),
                                                                    relative + "." + field)]
            same_repo, external = local_external_references(metadata.get("external_authorities", ""),
                                                           relative + ".external_authorities")
            external_count += external
            parents += [("external_authorities (same repository)", target) for target in same_repo]
            for relation, target in parents:
                edges.append({"source": identity, "relation": relation, "target": target})
                queue.append(target)
    except (OSError, UnicodeError, ValueError) as error:
        errors.append(str(error))

    return {
        "schema": "svc-workflow-authority-reference-closure/v1",
        "status": "FAIL_REFERENCE_CLOSURE" if errors else "PASS_REFERENCE_CLOSURE_ONLY",
        "current_roots": roots,
        "checked_authorities": sorted(seen) if "seen" in locals() else [],
        "local_edges": edges,
        "external_references_not_verified": external_count,
        "input_sha256": dict(sorted(inputs.items())),
        "errors": sorted(set(errors)),
        "limits": [
            "Availability and identity of declared local references only; no semantic acceptance or implementation conformance proof.",
            "Current-root effective-after conditions are retained and are not evaluated or promoted to effective by this check.",
            "Explicitly referenced historical parents are readable inputs; unrelated superseded documents and body references are not traversal roots.",
            "External repository revisions, acceptance artifacts, production deployment, and runtime assumptions require separate evidence.",
        ],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo-root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--spec", action="append", help="Check this affected Spec plus current roots instead of all accepted records")
    args = parser.parse_args()
    result = check(args.repo_root, args.spec)
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 1 if result["errors"] else 0


if __name__ == "__main__":
    sys.exit(main())
