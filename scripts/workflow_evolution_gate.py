#!/usr/bin/env python3
"""
svc-workflow Self-Evolving Workflow, Reverse-Merge & Lock-Mode Gate (v1.0)

Executable runtime counterpart to `formal/SelfEvolvingWorkflowModel.lean`:
  1. Node-Triple Reliability & Deterministic Collapse (`check-node`):
     Verifies `hasDeterministicValidator ∧ collapseOutputTyped ∧ (initPrompt + env <= reliableContextCap) ∧ (taskComplexity <= modelSpan)`.
  2. Strong-Model Reverse-Merge vs. SoD Barrier (`check-reverse-merge`):
     Permits merging adjacent same-domain nodes when a stronger model arrives,
     while strictly forbidding merges across security domains or SoD audit boundaries.
  3. Compression-Preserving Lyapunov Evolution Gate (`check-evolution`):
     Admits a candidate workflow upgrade iff host-evaluated, grounded in typed primitive +
     zero-sorry formal proof, zero held-out safety regression, monotone hard code guards,
     prompt tokens <= 1200, and strictly increasing lexicographic Lyapunov potential Φ(W).
  4. Pessimistic vs. Optimistic Human-in-the-Loop Lock (`select-lock`):
     Enforces pessimistic per-stage review for immature or meta-workflows, and unlocks
     optimistic final-only accounting review (N× attention leverage) for mature workflows.
"""

from __future__ import annotations

import argparse
import json
import sys
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import List, Optional

MAX_WORKFLOW_PROMPT_BUDGET = 1200
MIN_MATURE_VERIFIED_RUNS = 10
MIN_MATURE_PASS_RATE_PCT = 95


@dataclass
class AgentNode:
    node_id: str
    security_domain: str
    model_span: int
    reliable_context_cap: int
    init_prompt_tokens: int
    raw_memory_tokens: int
    curated_knowledge_tokens: int
    skill_tokens: int
    task_complexity: int
    has_deterministic_validator: bool
    collapse_output_typed: bool

    @property
    def accessible_env_tokens(self) -> int:
        return self.raw_memory_tokens + self.curated_knowledge_tokens + self.skill_tokens

    @property
    def total_node_context(self) -> int:
        return self.init_prompt_tokens + self.accessible_env_tokens


def check_node_reliable_and_collapsed(node: AgentNode) -> dict:
    reasons: List[str] = []
    if not node.has_deterministic_validator:
        reasons.append("missing_deterministic_validator")
    if not node.collapse_output_typed:
        reasons.append("untyped_collapse_output")
    if node.total_node_context > node.reliable_context_cap:
        reasons.append(f"context_overload:{node.total_node_context}>{node.reliable_context_cap}")
    if node.task_complexity > node.model_span:
        reasons.append(f"weak_model_overload_requires_split:{node.task_complexity}>{node.model_span}")
    return {
        "node_id": node.node_id,
        "accessible_env_tokens": node.accessible_env_tokens,
        "total_node_context": node.total_node_context,
        "passed": len(reasons) == 0,
        "reasons": reasons,
    }


def check_reverse_merge(
    first: AgentNode,
    second: AgentNode,
    requires_sod_boundary: bool,
    new_model_span: int,
    new_reliable_context_cap: int,
    merged_prompt_tokens: int,
    merged_env_tokens: int,
) -> dict:
    reasons: List[str] = []
    if first.security_domain != second.security_domain:
        reasons.append(f"cross_security_domain_forbidden:{first.security_domain}!={second.security_domain}")
    if requires_sod_boundary:
        reasons.append("sod_boundary_forbids_reverse_merge")
    combined_complexity = first.task_complexity + second.task_complexity
    if combined_complexity > new_model_span:
        reasons.append(f"combined_complexity_exceeds_span:{combined_complexity}>{new_model_span}")
    merged_context = merged_prompt_tokens + merged_env_tokens
    if merged_context > new_reliable_context_cap:
        reasons.append(f"merged_context_exceeds_cap:{merged_context}>{new_reliable_context_cap}")
    if not second.has_deterministic_validator:
        reasons.append("exit_missing_deterministic_validator")
    if not second.collapse_output_typed:
        reasons.append("exit_untyped_collapse_output")
    return {
        "first_node_id": first.node_id,
        "second_node_id": second.node_id,
        "can_reverse_merge": len(reasons) == 0,
        "reasons": reasons,
    }


@dataclass
class WorkflowVersion:
    version_id: int
    end_to_end_eval: int
    held_out_safety_eval: int
    total_prompt_tokens: int
    hard_code_guard_count: int
    eval_issued_by_host: bool
    has_typed_primitive: bool
    formal_proof_zero_sorry: bool


def evolution_potential(w: WorkflowVersion, budget: int = MAX_WORKFLOW_PROMPT_BUDGET) -> int:
    slack = max(0, budget - w.total_prompt_tokens)
    return w.end_to_end_eval * (budget + 1) + slack


def check_evolution_accepted(
    base: WorkflowVersion,
    cand: WorkflowVersion,
    budget: int = MAX_WORKFLOW_PROMPT_BUDGET,
) -> dict:
    reasons: List[str] = []
    if not cand.eval_issued_by_host:
        reasons.append("self_graded_evolution_rejected")
    if not cand.has_typed_primitive:
        reasons.append("missing_typed_primitive")
    if not cand.formal_proof_zero_sorry:
        reasons.append("missing_zero_sorry_formal_proof")
    if not (base.version_id < cand.version_id):
        reasons.append(f"non_monotone_version:{cand.version_id}<={base.version_id}")
    if cand.held_out_safety_eval < base.held_out_safety_eval:
        reasons.append(f"safety_regression:{cand.held_out_safety_eval}<{base.held_out_safety_eval}")
    if cand.hard_code_guard_count < base.hard_code_guard_count:
        reasons.append(f"guard_erosion:{cand.hard_code_guard_count}<{base.hard_code_guard_count}")
    if cand.total_prompt_tokens > budget:
        reasons.append(f"prompt_bloat_exceeds_budget:{cand.total_prompt_tokens}>{budget}")

    improved = (cand.end_to_end_eval > base.end_to_end_eval) or (
        cand.end_to_end_eval == base.end_to_end_eval and cand.total_prompt_tokens < base.total_prompt_tokens
    )
    if not improved:
        reasons.append("no_strict_eval_or_compression_improvement")

    base_phi = evolution_potential(base, budget)
    cand_phi = evolution_potential(cand, budget)
    accepted = len(reasons) == 0
    return {
        "accepted": accepted,
        "base_potential": base_phi,
        "candidate_potential": cand_phi,
        "potential_strictly_increased": cand_phi > base_phi,
        "reasons": reasons,
    }


def select_human_lock_mode(
    stage_count: int,
    verified_runs: int,
    pass_rate_pct: int,
    targets_meta_workflow: bool,
    has_accounting_dashboard: bool,
    mins_per_review: int = 5,
) -> dict:
    optimistic = (
        (not targets_meta_workflow)
        and has_accounting_dashboard
        and verified_runs >= MIN_MATURE_VERIFIED_RUNS
        and pass_rate_pct >= MIN_MATURE_PASS_RATE_PCT
    )
    mode = "optimisticFinalOnly" if optimistic else "pessimisticPerStage"
    pessimistic_mins = stage_count * mins_per_review
    actual_mins = mins_per_review if optimistic else pessimistic_mins
    leverage = round(pessimistic_mins / actual_mins, 2) if actual_mins > 0 else 1.0
    return {
        "lock_mode": mode,
        "stage_count": stage_count,
        "pessimistic_attention_mins": pessimistic_mins,
        "actual_attention_mins": actual_mins,
        "attention_leverage_x": leverage,
    }


def main(argv: Optional[List[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="svc-workflow Self-Evolving Workflow Gate")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_ev = sub.add_parser("check-evolution", help="Validate base vs candidate WorkflowVersion JSON file")
    p_ev.add_argument("payload_json", type=Path)

    p_lock = sub.add_parser("select-lock", help="Select pessimistic vs optimistic human lock mode")
    p_lock.add_argument("--stages", type=int, required=True)
    p_lock.add_argument("--verified-runs", type=int, required=True)
    p_lock.add_argument("--pass-rate-pct", type=int, required=True)
    p_lock.add_argument("--targets-meta-workflow", action="store_true")
    p_lock.add_argument("--has-accounting-dashboard", action="store_true")
    p_lock.add_argument("--mins-per-review", type=int, default=5)

    args = parser.parse_args(argv)
    if args.cmd == "check-evolution":
        data = json.loads(args.payload_json.read_text(encoding="utf-8"))
        res = check_evolution_accepted(WorkflowVersion(**data["base"]), WorkflowVersion(**data["candidate"]))
        print(json.dumps(res, ensure_ascii=False, indent=2))
        return 0 if res["accepted"] else 1

    if args.cmd == "select-lock":
        res = select_human_lock_mode(
            stage_count=args.stages,
            verified_runs=args.verified_runs,
            pass_rate_pct=args.pass_rate_pct,
            targets_meta_workflow=args.targets_meta_workflow,
            has_accounting_dashboard=args.has_accounting_dashboard,
            mins_per_review=args.mins_per_review,
        )
        print(json.dumps(res, ensure_ascii=False, indent=2))
        return 0

    return 2


if __name__ == "__main__":
    raise SystemExit(main())
