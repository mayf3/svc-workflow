#!/opt/homebrew/bin/python3 -I
"""Strict, read-only GitHub view for the isolated delivery fixture."""
import json
import pathlib
import sys

root = pathlib.Path(__file__).resolve().parent.parent
argv = sys.argv[1:]
assert argv[:3] == ["pr", "view", "--repo"] and argv[4] == "--json"
assert argv[-2] == "--"
member = {"mayf3/mayf3-hybrid-workbench": "A", "mayf3/it-ops-control-plane": "B"}[argv[3]]
view = json.loads((root / ("pr" + member)).read_text())
assert view["number"] == int(argv[-1])
if argv[5] == "headRefOid,state":
    assert len(argv) == 8
    print(json.dumps(dict(headRefOid=view["head"], state=view["state"])))
else:
    assert len(argv) == 10 and argv[6] == "--jq"
    keys = ["url", "number", "state", "base", "base_oid", "head"]
    keys += (["oid", "merged_at", "executor"] if "mergeCommit" in argv[5] else
             ["source", "branch", "draft", "mergeable", "status", "author"])
    print(json.dumps({k: view.get(k) for k in keys}))
