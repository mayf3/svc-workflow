import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT_PATH = Path(__file__).resolve().parents[1] / "scripts" / "workflow_evolution_gate.py"
SPEC = importlib.util.spec_from_file_location("workflow_evolution_gate", SCRIPT_PATH)
assert SPEC is not None and SPEC.loader is not None
gate = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = gate
SPEC.loader.exec_module(gate)


def make_node(**overrides):
    base = dict(
        node_id="n1",
        security_domain="build_repo",
        model_span=10,
        reliable_context_cap=4000,
        init_prompt_tokens=400,
        raw_memory_tokens=300,
        curated_knowledge_tokens=200,
        skill_tokens=150,
        task_complexity=6,
        has_deterministic_validator=True,
        collapse_output_typed=True,
    )
    base.update(overrides)
    return gate.AgentNode(**base)


def make_version(**overrides):
    base = dict(
        version_id=1,
        end_to_end_eval=80,
        held_out_safety_eval=95,
        total_prompt_tokens=900,
        hard_code_guard_count=5,
        eval_issued_by_host=True,
        has_typed_primitive=True,
        formal_proof_zero_sorry=True,
    )
    base.update(overrides)
    return gate.WorkflowVersion(**base)


class TestWorkflowEvolutionGate(unittest.TestCase):
    def test_uncollapsed_and_overloaded_nodes_rejected(self):
        self.assertTrue(gate.check_node_reliable_and_collapsed(make_node())["passed"])
        self.assertFalse(
            gate.check_node_reliable_and_collapsed(make_node(has_deterministic_validator=False))["passed"]
        )
        self.assertFalse(
            gate.check_node_reliable_and_collapsed(make_node(raw_memory_tokens=5000))["passed"]
        )
        self.assertFalse(
            gate.check_node_reliable_and_collapsed(make_node(task_complexity=12))["passed"]
        )

    def test_reverse_merge_respects_sod_and_domain_firewall(self):
        n1 = make_node(node_id="build", security_domain="build_repo", task_complexity=5)
        n2 = make_node(node_id="lint", security_domain="build_repo", task_complexity=4)
        ok = gate.check_reverse_merge(
            n1, n2, requires_sod_boundary=False, new_model_span=12, new_reliable_context_cap=4000,
            merged_prompt_tokens=500, merged_env_tokens=600,
        )
        self.assertTrue(ok["can_reverse_merge"])

        # Same domain but SoD audit boundary -> strictly forbidden
        sod_blocked = gate.check_reverse_merge(
            n1, n2, requires_sod_boundary=True, new_model_span=100, new_reliable_context_cap=100000,
            merged_prompt_tokens=500, merged_env_tokens=600,
        )
        self.assertFalse(sod_blocked["can_reverse_merge"])
        self.assertIn("sod_boundary_forbids_reverse_merge", sod_blocked["reasons"])

        # Different security domain -> strictly forbidden
        n_release = make_node(node_id="release", security_domain="prod_deploy", task_complexity=3)
        dom_blocked = gate.check_reverse_merge(
            n1, n_release, requires_sod_boundary=False, new_model_span=100, new_reliable_context_cap=100000,
            merged_prompt_tokens=500, merged_env_tokens=600,
        )
        self.assertFalse(dom_blocked["can_reverse_merge"])

    def test_evolution_gate_blocks_all_four_degeneration_modes(self):
        base = make_version(version_id=1, end_to_end_eval=80, total_prompt_tokens=900)

        # 1. Self-graded rejected
        self.assertFalse(
            gate.check_evolution_accepted(base, make_version(version_id=2, end_to_end_eval=90, eval_issued_by_host=False))["accepted"]
        )
        # 2. Safety regression rejected
        self.assertFalse(
            gate.check_evolution_accepted(base, make_version(version_id=2, end_to_end_eval=95, held_out_safety_eval=94))["accepted"]
        )
        # 3. Guard erosion rejected
        self.assertFalse(
            gate.check_evolution_accepted(base, make_version(version_id=2, end_to_end_eval=95, hard_code_guard_count=4))["accepted"]
        )
        # 4. Prompt bloat beyond 1200 rejected
        self.assertFalse(
            gate.check_evolution_accepted(base, make_version(version_id=2, end_to_end_eval=95, total_prompt_tokens=1201))["accepted"]
        )

    def test_lyapunov_potential_strictly_increases_and_prevents_cycles(self):
        w1 = make_version(version_id=1, end_to_end_eval=80, total_prompt_tokens=900)
        # Pure compression win at equal eval
        w2 = make_version(version_id=2, end_to_end_eval=80, total_prompt_tokens=600)
        res12 = gate.check_evolution_accepted(w1, w2)
        self.assertTrue(res12["accepted"])
        self.assertTrue(res12["potential_strictly_increased"])
        # Reverse step cannot be accepted (no 2-cycle)
        res21 = gate.check_evolution_accepted(w2, w1)
        self.assertFalse(res21["accepted"])

        # Eval win even if prompt grows slightly within budget (<= 1200)
        w3 = make_version(version_id=3, end_to_end_eval=85, total_prompt_tokens=1100)
        res23 = gate.check_evolution_accepted(w2, w3)
        self.assertTrue(res23["accepted"])
        self.assertTrue(res23["potential_strictly_increased"])

    def test_pessimistic_vs_optimistic_lock_and_9x_leverage(self):
        # Cold start (< 10 runs) -> pessimistic
        cold = gate.select_human_lock_mode(
            stage_count=9, verified_runs=3, pass_rate_pct=100,
            targets_meta_workflow=False, has_accounting_dashboard=True,
        )
        self.assertEqual(cold["lock_mode"], "pessimisticPerStage")
        self.assertEqual(cold["attention_leverage_x"], 1.0)

        # Meta-workflow -> always pessimistic even with 100 runs
        meta = gate.select_human_lock_mode(
            stage_count=9, verified_runs=100, pass_rate_pct=100,
            targets_meta_workflow=True, has_accounting_dashboard=True,
        )
        self.assertEqual(meta["lock_mode"], "pessimisticPerStage")

        # Mature non-meta workflow with accounting dashboard -> optimistic, exact 9x leverage
        mature = gate.select_human_lock_mode(
            stage_count=9, verified_runs=15, pass_rate_pct=98,
            targets_meta_workflow=False, has_accounting_dashboard=True,
            mins_per_review=5,
        )
        self.assertEqual(mature["lock_mode"], "optimisticFinalOnly")
        self.assertEqual(mature["actual_attention_mins"], 5)
        self.assertEqual(mature["attention_leverage_x"], 9.0)


if __name__ == "__main__":
    unittest.main()
