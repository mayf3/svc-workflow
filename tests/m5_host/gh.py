#!/opt/homebrew/bin/python3 -I
"""Strict, read-only GitHub view for the isolated delivery fixture."""
import json
import pathlib
import sys
import time

root = pathlib.Path(__file__).resolve().parent.parent
argv = sys.argv[1:]
assert argv[:3] == ["pr", "view", "--repo"] and argv[4] == "--json"
assert argv[-2] == "--"
member = {"mayf3/mayf3-hybrid-workbench": "A", "mayf3/it-ops-control-plane": "B"}[argv[3]]
view = json.loads((root / ("pr" + member)).read_text())
assert view["number"] == int(argv[-1])
if argv[5] == "headRefOid,state":
    assert len(argv) == 8
    fault = root / ("ghfault" + member)
    mode = json.loads(fault.read_text()) if fault.exists() else ""
    if mode == "prMissing":
        sys.exit(f"Could not resolve to a PullRequest with the number of {argv[-1]}.")
    if mode == "ghError":
        sys.exit(2)
    if mode == "ghTimeout":
        # Longer than the pinned ADG subprocess timeout. A late reply would
        # otherwise be a perfectly valid OPEN view.
        time.sleep(17)
    if mode == "ghMalformed":
        print("not JSON")
        sys.exit(0)
    print(json.dumps(dict(headRefOid=view["head"], state=view["state"])))
else:
    assert len(argv) == 10 and argv[6] == "--jq"
    keys = ["url", "number", "state", "base", "base_oid", "head"]
    keys += (["oid", "merged_at", "executor"] if "mergeCommit" in argv[5] else
             ["source", "branch", "draft", "mergeable", "status", "author"])
    print(json.dumps({k: view.get(k) for k in keys}))
