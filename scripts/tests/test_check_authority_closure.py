"""Negative controls for the local authority-reference gate."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
import sys

sys.dont_write_bytecode = True

SCRIPT = Path(__file__).resolve().parents[1] / "check_authority_closure.py"
if not SCRIPT.exists():
    SCRIPT = Path(__file__).resolve().parent / "check_authority_closure.py"
SPEC = importlib.util.spec_from_file_location("authority_closure", SCRIPT)
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class AuthorityClosureTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.write(".agents/local/README.md", "PRODUCT_DIRECTION = docs/product/PRODUCT_V2.md (effective after paired merge)\nPRIMARY_ARCHITECTURE = docs/architecture/ARCH_V1.md (accepted)\n")
        self.document("docs/product/PRODUCT_V2.md", "authority_id: PRODUCT_V2\nstatus: accepted\nsupersedes: [MISSING_OLD_V1]\n")
        self.document("docs/architecture/ARCH_V1.md", "authority_id: ARCH_V1\nstatus: accepted\ngoverned_by: [PRODUCT_V2]\n")
        self.document("docs/specs/FEATURE_V1.md", "spec_id: FEATURE_V1\nstatus: accepted\ngoverned_by:\n  - PRODUCT_V2\narchitecture_authority: ARCH_V1\n")

    def write(self, path, content):
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content)

    def document(self, path, metadata):
        self.write(path, "---\n" + metadata + "---\n\nHistorical prose MISSING_BODY_V1 is not a declared parent.\n")

    def test_current_graph_passes_without_promoting_condition(self):
        result = MODULE.check(self.root)
        self.assertEqual(result["status"], "PASS_REFERENCE_CLOSURE_ONLY")
        self.assertIn("effective after paired merge", result["current_roots"]["PRODUCT_DIRECTION"]["declared_condition"])

    def test_missing_current_file_fails(self):
        (self.root / "docs/product/PRODUCT_V2.md").unlink()
        self.assertTrue(any("missing current authority file" in e for e in MODULE.check(self.root)["errors"]))

    def test_missing_active_parent_fails(self):
        self.document("docs/specs/FEATURE_V1.md", "spec_id: FEATURE_V1\nstatus: accepted\ngoverned_by: [MISSING_PARENT_V1]\n")
        self.assertTrue(any("MISSING_PARENT_V1" in e for e in MODULE.check(self.root)["errors"]))

    def test_unrelated_superseded_parent_does_not_expand_roots(self):
        self.document("docs/specs/OLD_V1.md", "spec_id: OLD_V1\nstatus: superseded\ngoverned_by: [MISSING_PARENT_V1]\n")
        self.assertFalse(MODULE.check(self.root)["errors"])

    def test_explicit_historical_parent_still_needs_its_parents(self):
        self.document("docs/specs/FEATURE_V1.md", "spec_id: FEATURE_V1\nstatus: accepted\ngoverned_by: [OLD_V1]\n")
        self.document("docs/specs/OLD_V1.md", "spec_id: OLD_V1\nstatus: superseded\ngoverned_by: [MISSING_PARENT_V1]\n")
        self.assertTrue(any("MISSING_PARENT_V1" in e for e in MODULE.check(self.root)["errors"]))

    def test_duplicate_identity_fails(self):
        self.document("docs/specs/OTHER_V1.md", "spec_id: FEATURE_V1\nstatus: accepted\n")
        self.assertTrue(any("duplicate authority ID" in e for e in MODULE.check(self.root)["errors"]))

    def test_same_repo_external_reference_checked(self):
        self.document("docs/specs/FEATURE_V1.md", "spec_id: FEATURE_V1\nstatus: accepted\nexternal_authorities:\n  - repository: mayf3/svc-workflow\n    authority_id: MISSING_LOCAL_V1\n    revision: abc\n")
        self.assertTrue(any("MISSING_LOCAL_V1" in e for e in MODULE.check(self.root)["errors"]))

    def test_other_repository_is_not_assumed_verified(self):
        self.document("docs/specs/FEATURE_V1.md", "spec_id: FEATURE_V1\nstatus: accepted\nexternal_authorities:\n  - repository: other/service\n    authority_id: REMOTE_V1\n    revision: abc\n")
        result = MODULE.check(self.root)
        self.assertFalse(result["errors"])
        self.assertEqual(result["external_references_not_verified"], 1)

    def test_duplicate_status_cannot_hide_active_reference(self):
        self.document("docs/specs/FEATURE_V1.md", "spec_id: FEATURE_V1\nstatus: accepted\nstatus: superseded\ngoverned_by: [MISSING_PARENT_V1]\n")
        self.assertTrue(any("duplicate frontmatter key" in e for e in MODULE.check(self.root)["errors"]))

    def test_legacy_annotated_parent_and_inline_list(self):
        self.document("docs/specs/FEATURE_V1.md", "spec_id: FEATURE_V1\nstatus: accepted\ngoverned_by:\n  - PRODUCT_V2 (accepted on main; preserves\n    existing product scope)\narchitecture_authority: ARCH_V1\n")
        self.assertFalse(MODULE.check(self.root)["errors"])

    def test_empty_or_alias_parent_is_not_silently_accepted(self):
        self.document("docs/specs/FEATURE_V1.md", "spec_id: FEATURE_V1\nstatus: accepted\ngoverned_by: *hidden\n")
        self.assertTrue(MODULE.check(self.root)["errors"])

    def test_empty_identity_is_not_filled_from_filename(self):
        self.document("docs/specs/FEATURE_V1.md", "spec_id:\nstatus: accepted\n")
        self.assertTrue(any(".id:" in e for e in MODULE.check(self.root)["errors"]))

    def test_quoted_status_with_comment_still_checks_parent(self):
        self.document("docs/specs/FEATURE_V1.md", "spec_id: FEATURE_V1\nstatus: 'accepted' # still active\ngoverned_by: [MISSING_PARENT_V1]\n")
        self.assertTrue(any("MISSING_PARENT_V1" in e for e in MODULE.check(self.root)["errors"]))


if __name__ == "__main__":
    unittest.main()
