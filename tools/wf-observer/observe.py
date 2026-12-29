"""Pipe a scope-limited snapshot into this offline analyzer. No service connections."""

import argparse
import json
import os
import re
import shutil
import sys
import tempfile
from pathlib import Path
from datetime import datetime, timezone

from jsonschema import Draft202012Validator

from analytics import analyze, check, grouped
from ledger import read_ledger
from replay import ReplayUnavailable


def schema():
    return json.loads(Path(__file__).with_name("analytics.schema.json").read_text())


def display_names(rows, population, approved):
    """Only copy catalog labels explicitly reviewed for this local report."""
    labels = {}
    tasks = grouped(rows, "rank")
    for rank, group in grouped(population, "rank").items():
        alias = f"t{rank}"
        key = group[0]["template"]
        labels[alias] = f"{alias} {key}" if key in approved else alias
        for i, node in enumerate(grouped(tasks[rank], "node"), 1):
            if node in approved:
                labels[alias, f"n{i}"] = node
    return labels


def markdown(report, labels):
    cut = datetime.fromtimestamp(report["cut_us"] / 1_000_000, timezone.utc)
    lines = [
        "# 主力工作流瓶颈热点榜",
        "",
        f"最近 {report['days']} 天 · BUSINESS · NATIVE_UNSEALED · 截点 {cut.isoformat(timespec='seconds')}",
        f"活跃模板 {report['active_templates']} 个，活跃实例 {report['active_instances']} 单。",
        "按域内模板去重排名。查回同版只表示连续未见变化，不能证明检查多余。",
        "",
        "| 模板 / 版本 | 节点 | 活跃 | 取消 | 求助小时 | 等待占比 | 在途 / 等待 / 未知 | 停滞率 | RETURN | 查回 / 同版 / 不可用 | 计划覆盖 |",
        "|---|---|---:|---:|---:|---:|---|---|---:|---|---|",
    ]

    def append(label, node, m):
        wait = "—" if m["wait_fraction"] is None else f"{m['wait_fraction']:.2%}"
        s = m["stall_at_cut"]
        reason = "无分母" if s["reason"] == "EMPTY_DENOMINATOR" else "未知"
        lines.append(
            f"| {label} | {node} | {m['active_instances']} | {m['cancelled_instances']} | "
            f"{m['wait_us'] / 3.6e9:.2f} | {wait} | {s['open']} / {s['excluded_wait']} / {s['unknown']} | "
            f"{reason} | {m['return_reentry_visits']} | {m['readback_checked']} / "
            f"{m['same_version_repeat']} / {m['unavailable']} | {m['plan_covered_visits']}/{m['task_visits']} |"
        )

    append("榜内总计", "全部", report["totals"])
    for template in report["templates"]:
        key = template["definition_key"]
        for group in [template, *template["versions"]]:
            label = labels[key] + (f" v{group['version']}" if "version" in group else "")
            append(label, "合计", group["metrics"])
            for n in sorted(group["nodes"], key=lambda n: -n["metrics"]["wait_us"]):
                append(label, labels.get((key, n["node"]), n["node"]), n["metrics"])
    lines += [
        "",
        "求助时长按任务区间取交集，重叠部分只计一次。不同节点的实例数不可相加。",
        "计划覆盖为已观察到计划的到访数 / 窗内任务到访数。缺失不补零，未知就绪不算停滞。",
    ]
    return "\n".join(lines) + "\n"


def publish(dest, report, text):
    Draft202012Validator(schema()).validate(report)
    parent = dest.parent.resolve(strict=True)
    check(not any((p / ".git").exists() for p in [parent, *parent.parents]), "OUTPUT_IN_REPOSITORY")
    check(not os.path.lexists(dest), "OUTPUT_EXISTS")
    staging = Path(tempfile.mkdtemp(dir=parent))
    try:
        (staging / "report.json").write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
        (staging / "report.md").write_text(text, encoding="utf-8")
        staging.rename(dest)
    finally:
        if staging.exists():
            shutil.rmtree(staging)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--wal", type=Path, required=True, help="authorized WEC attempts JSONL")
    p.add_argument("--router", type=Path, help="optional scoped Router JSONL for timeline linkage")
    p.add_argument("--timelines", action="store_true", help="include local per-root task detail")
    p.add_argument("--labels", type=Path, help="approved technical keys, one per line, Markdown only")
    p.add_argument("--output", type=Path, required=True, help="new directory outside Git")
    args = p.parse_args()
    os.umask(0o077)
    try:
        data = json.load(sys.stdin)
        rows = data["visits"]
        approved = set(args.labels.read_text().splitlines()) if args.labels else set()
        check(all(re.fullmatch(r"[A-Za-z][A-Za-z0-9_.-]{0,79}", k) for k in approved), "LABEL")
        current = {row["visit"] for row in rows}
        scope = current | {row["visit"] for row in data["history"]}
        wal = read_ledger(args.wal, scope)
        links = []
        if args.router:
            check(args.timelines, "ROUTER_REQUIRES_TIMELINES")
            ids = {
                e["attemptId"]
                for e in wal
                if e["kind"] == "attempt_planned"
                and e["nodeVisitId"] in current
                and e["atMs"] * 1000 < data["cut_us"]
            }
            links = read_ledger(args.router, ids, router=True)
        report = analyze(data, wal, links, args.timelines)
        labels = display_names(
            rows + [r for r in data["history"] if "counts" in r], data["population"], approved
        )
        publish(args.output, report, markdown(report, labels))
    except ReplayUnavailable:
        sys.exit("Stopped. Multiple plans require Node and the pinned Core sources in WF_CORE_ROOT.")
    except Exception as error:
        # Validation and parser exceptions may contain raw input.
        sys.exit(f"Stopped ({type(error).__name__}). Check snapshot, ledger and new output directory.")


if __name__ == "__main__":
    main()
