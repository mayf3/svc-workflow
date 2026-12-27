"""Summarize an authorized, local Git transfer without printing matched content.

The output is a reminder for human review. No determination of privacy,
consent, licensing or publication readiness is made.
"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import subprocess

LIMIT = 1024 * 1024
MAIL = re.compile(r"[\w.+-]+@([\w.-]+\.[a-z]{2,})", re.IGNORECASE)
HOME = re.compile(r"(?:/(?:users|home)/|[a-z]:[\\/]users[\\/])[^/\\ \t\r\n]+", re.IGNORECASE)
LFS = b"version https://git-lfs.github.com/spec/v1"
TEST_DOMAINS = {"example.invalid", "example.org", "example.com", "example.net"}
PROJECT_DOMAINS = {"users.noreply.github.com", "noreply.github.com"}


def hints(data):
    """Return categories, never substrings. Each category counts once per input."""
    if b"\0" in data:
        return {"opaque"}
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        return {"opaque"}
    marks = set()
    if data.startswith(LFS):
        marks.add("external_payload")
    if HOME.search(text):
        marks.add("home_path")
    for match in MAIL.finditer(text):
        domain = match[1].casefold()
        if domain not in TEST_DOMAINS | PROJECT_DOMAINS and match[0].casefold() != "noreply@github.com":
            marks.add("contact")
    return marks


def review(repo, head, base):
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1",
               GIT_ALLOW_PROTOCOL="", GIT_NO_LAZY_FETCH="1", GIT_TERMINAL_PROMPT="0")

    def git(*args):
        return subprocess.check_output(
            ["git", "--no-replace-objects", "--no-optional-locks", "-C", str(repo), *args],
            stderr=subprocess.PIPE, env=env, timeout=60)

    def commit(rev):
        if not rev.strip():
            raise ValueError("empty revision")
        oid = git("rev-parse", "--verify", "--end-of-options", rev + "^{commit}").strip()
        if not re.fullmatch(b"(?:[0-9a-f]{40}|[0-9a-f]{64})", oid):
            raise ValueError("expected a single commit")
        return oid.decode()

    # Do not use a parent project's history for an uninitialized directory.
    if git("rev-parse", "--show-prefix", "--is-inside-work-tree") != b"\ntrue\n":
        raise ValueError("expected the root of the selected checkout")
    if git("rev-parse", "--is-shallow-repository").strip() != b"false":
        raise ValueError("incomplete local history")
    tip = commit(head)
    span = tip
    if base is not None:
        prior = tip if base == head else commit(base)
        git("merge-base", "--is-ancestor", prior, tip)
        span = prior + ".." + tip
    commits = git("rev-list", "--parents", span).decode().splitlines()
    hits, skipped = Counter(), Counter()
    blobs = set()
    paths = set()

    def inspect(kind, oid):
        if int(git("cat-file", "-s", oid)) > LIMIT:
            skipped[kind + "_oversize"] += 1
            return
        for mark in hints(git("cat-file", kind, oid)):
            if mark in {"opaque", "external_payload"}:
                skipped[kind + "_" + mark] += 1
            else:
                hits[kind + "_" + mark] += 1

    for line in commits:
        oid, *parents = line.split()
        inspect("commit", oid)
        # Include every intermediate commit, even if a later deletion leaves
        # the same end tree. Review each new parent independently and use
        # the first parent for the merge result, including conflict edits.
        pair = [parents[0], oid] if parents else [oid]
        raw = git("diff-tree", "--no-commit-id", "--root", "-r", "-z",
                  "--no-renames", "--no-abbrev", "--no-ext-diff", "--no-textconv", *pair)
        records = raw.split(b"\0")
        if records[-1] or len(records) % 2 != 1:
            raise ValueError("incomplete change list")
        for meta, path in zip(records[::2], records[1::2]):
            _, mode, _, obj, status = meta.split()
            if path not in paths:
                paths.add(path)
                for mark in hints(path):
                    (skipped if mark == "opaque" else hits)["path_" + mark] += 1
            if status == b"D":
                continue
            if mode == b"160000":
                skipped["gitlink"] += 1
                continue
            if mode not in {b"100644", b"100755", b"120000"}:
                raise ValueError("unsupported entry")
            blobs.add(obj.decode())

    for oid in sorted(blobs):
        inspect("blob", oid)
    return dict(scope="reachable_history" if base is None else "added_history",
                commits=len(commits), paths=len(paths), blobs=len(blobs),
                hints=dict(sorted(hits.items())), uninspected=dict(sorted(skipped.items())),
                human_review_required=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("repo", type=Path, help="root of the selected Git checkout")
    p.add_argument("--head", default="HEAD")
    scope = p.add_mutually_exclusive_group(required=True)
    scope.add_argument("--base", help="last commit already available to the recipient")
    scope.add_argument("--full-history", action="store_true", help="all ancestors of the selected head")
    args = p.parse_args()
    try:
        result = review(args.repo, args.head, args.base)
    except (OSError, ValueError, subprocess.SubprocessError):
        p.exit(2, "Cannot read the requested local history. Check checkout root, objects and ancestry.\n")
    print(json.dumps(result, indent=2))
    return int(bool(result["hints"] or result["uninspected"]))


if __name__ == "__main__":
    raise SystemExit(main())
