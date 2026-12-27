"""Read a Git tree and identify places that deserve a human navigation review.

Uses local Git metadata only. No checkout, network, or enforcement. All tracked entries
count towards discoverability, including generated material and documentation.
"""
import argparse
from collections import Counter, defaultdict
import json
import os
from pathlib import Path
import subprocess
import sys

WIDTH = 20
ROOT_DEPTH = 6
MODULE_DEPTH = 4
ROOT_DOCS = 5
DOC_INDEX = 10
DOC_EXTENSIONS = (".md", ".mdx", ".rst", ".adoc", ".markdown")
INDEX_FILES = {"readme", "readme.txt", "readme.rst", "readme.md", "readme.adoc",
               "index.md", "index.mdx", "index.rst", "index.adoc", "summary.md", "_index.md"}
SOURCE_EXTENSIONS = (".py", ".mjs", ".js", ".cjs", ".tsx", ".ts", ".jsx", ".kt", ".swift",
                     ".cpp", ".c", ".go", ".rs", ".dart", ".java", ".sh", ".lean", ".vue")


def snapshot(repo, revision="HEAD"):
    """Resolve once at a checkout root and list entries without following symlinks."""
    # Missing objects must fail locally, including on Git versions without
    # --no-lazy-fetch. Disallow all transports even for partial clones.
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(GIT_ALLOW_PROTOCOL="", GIT_NO_LAZY_FETCH="1", GIT_TERMINAL_PROMPT="0",
               GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)

    def git(*args):
        return subprocess.check_output(
            ["git", "--no-optional-locks", "--no-replace-objects", "-C", str(repo), *args],
            env=env, timeout=90, stderr=subprocess.PIPE)

    if not revision.strip():
        raise ValueError("a nonempty commit is required")
    # Git can silently select a parent repository for an uninitialized project.
    if git("rev-parse", "--show-prefix", "--is-inside-work-tree") != b"\ntrue\n":
        raise ValueError("expected the root of the selected checkout")
    oid = git("rev-parse", "--verify", "--end-of-options", revision + "^{commit}").decode().strip()
    if len(oid) not in (40, 64) or any(c not in "0123456789abcdef" for c in oid):
        raise ValueError("expected one full Git commit ID")
    raw = git("ls-tree", "--full-tree", "-rtz", oid)
    entries = []
    for record in raw.split(b"\0"):
        if record:
            meta, name = record.split(b"\t", 1)
            entries.append((name.decode("utf-8", "surrogateescape"), meta.split()[0].decode()))
    return oid, entries


def inspect(entries):
    """Accept (relative path, Git mode) pairs as emitted by recursive ls-tree."""
    folders = defaultdict(lambda: {"files": set(), "dirs": set(), "links": set()})
    folders["."]
    for path, mode in entries:
        parts = path.split("/")
        parent = "."
        for i, name in enumerate(parts[:-1]):
            folders[parent]["dirs"].add(name)
            parent = "/".join(parts[:i + 1])
        if mode == "040000":
            folders[parent]["dirs"].add(parts[-1])
            folders[path]  # Keep explicitly committed empty subtrees.
            continue
        if mode not in {"100644", "100755", "120000", "160000"}:
            raise ValueError(f"unsupported Git mode {mode}")
        bucket = "files" if mode in ("100644", "100755") else "links"
        folders[parent][bucket].add(parts[-1])

    modules = {path for path, row in folders.items() if "package.json" in row["files"]}
    rows = []
    for path, row in sorted(folders.items()):
        files = row["files"]
        lowered = {s.lower() for s in files}
        parts = [] if path == "." else path.split("/")
        depth = len(parts)
        start = next((i for i in range(depth, 0, -1)
                      if "/".join(parts[:i]) in modules), 0)
        children = len(files) + len(row["dirs"]) + len(row["links"])
        docs = sum(s.lower().endswith(DOC_EXTENSIONS) for s in files)
        indexed = bool(lowered & INDEX_FILES)
        signals = []
        if children > WIDTH:
            signals.append("wide")
        elif children >= 17:
            signals.append("near_width")
        if len(files) > WIDTH:
            signals.append("many_files")
        if depth > ROOT_DEPTH:
            signals.append("deep")
        if any(s.endswith(SOURCE_EXTENSIONS) for s in lowered):
            relative = depth - start
            if relative > MODULE_DEPTH:
                signals.append("deep_source")
            elif relative == MODULE_DEPTH:
                signals.append("near_source_depth")
        if docs > WIDTH:
            signals.append("many_docs")
        if path == "." and docs > ROOT_DOCS:
            signals.append("root_docs")
        if docs >= DOC_INDEX and not indexed:
            signals.append("review_index")
        rows.append(dict(path=path, depth=depth, files=len(files), dirs=len(row["dirs"]),
                         links=len(row["links"]), children=children, docs=docs,
                         index=indexed, module="/".join(parts[:start]) or ".", signals=signals))
    return rows


def summarize(rows):
    return dict(files=sum(r["files"] for r in rows), docs=sum(r["docs"] for r in rows),
                directories=len(rows), depth=max(r["depth"] for r in rows),
                max_children=max(r["children"] for r in rows),
                max_files=max(r["files"] for r in rows),
                root=next(r for r in rows if r["path"] == "."),
                hotspots=[r for r in rows if r["signals"]])


def changes(before, after):
    """Compare review signals by path. Near-threshold reminders stay in hotspots."""
    def findings(rows):
        result = {}
        for r in rows:
            module = r["module"]
            depth = r["depth"] - (len(module.split("/")) if module != "." else 0)
            sizes = dict(wide=r["children"], many_files=r["files"], deep=r["depth"],
                         deep_source=depth, many_docs=r["docs"], root_docs=r["docs"],
                         review_index=r["docs"])
            for signal in r["signals"]:
                if signal in sizes:
                    result[r["path"], signal] = sizes[signal]
        return result
    a, b = findings(before), findings(after)
    return [dict(path=k[0], signal=k[1], before=a.get(k), after=b.get(k))
            for k in sorted(set(a) | set(b)) if a.get(k) != b.get(k)]


def entrypoints(entries):
    """Candidate filenames, never an assertion about their contents or legal effect."""
    kinds = ("readme", "license", "contributing", "security", "support")
    found = {k: [] for k in kinds}
    prefixes = tuple(k + sep for k in ("license", "licence", "copying") for sep in ("-", "_"))
    for path, mode in sorted(entries):
        if mode not in ("100644", "100755"):
            continue
        parent, _, name = path.rpartition("/")
        if parent not in ("", "docs", ".github"):
            continue
        lower = name.casefold()
        stem, _, suffix = lower.partition(".")
        if lower.startswith(prefixes) or stem in ("licence", "copying", "license"):
            stem = "license"
        elif suffix not in ("", "md", "mdx", "txt", "rst", "adoc", "markdown"):
            continue
        if stem in found:
            found[stem].append(path)
    return found


def report(repo, revision="HEAD", base=None):
    head, entries = snapshot(repo, revision)
    rows = inspect(entries)
    result = dict(head=head, entrypoints=entrypoints(entries), **summarize(rows))
    if base is not None:
        # Resolve repeated names such as HEAD only once within this comparison.
        old, earlier = (head, entries) if base == revision else snapshot(repo, base)
        result.update(base=old, changes=changes(inspect(earlier), rows))
    return result


def counts(result):
    """Omit paths, names and revision identifiers for a locally reviewed summary."""
    summary = {key: result[key] for key in
               ("files", "docs", "directories", "depth", "max_children", "max_files")}
    summary["signals"] = dict(Counter(k for r in result["hotspots"] for k in r["signals"]))
    summary["entrypoints"] = {k: len(rows) for k, rows in result["entrypoints"].items()}
    if "changes" in result:
        def trend(row):
            a, b = row["before"], row["after"]
            if a is None:
                return "added"
            if b is None:
                return "removed"
            return "increased" if b > a else "decreased"
        summary["changes"] = dict(Counter(trend(row) for row in result["changes"]))
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path, help="root of the selected Git checkout")
    parser.add_argument("--head", default="HEAD")
    parser.add_argument("--base", help="optional previous commit for a path-by-path comparison")
    parser.add_argument("--counts-only", action="store_true",
                        help="omit repository, commit and path identifiers")
    args = parser.parse_args()
    try:
        result = report(args.repo, args.head, args.base)
    except subprocess.CalledProcessError:
        parser.exit(2, "Cannot inspect local Git tree. Check the repository, revision and local objects.\n")
    except (subprocess.SubprocessError, OSError, ValueError):
        parser.exit(2, "Cannot inspect Git tree. Check checkout root, local data and Git availability.\n")
    json.dump(counts(result) if args.counts_only else result, sys.stdout, indent=2)
    print()


if __name__ == "__main__":
    main()
