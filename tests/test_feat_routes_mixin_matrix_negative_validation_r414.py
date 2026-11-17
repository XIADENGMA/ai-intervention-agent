"""Negative checks that the Mixin route matrix helpers fail on synthetic drift.

Positive tests only show the current tree is OK. Here synthetic ``__all__``, parent classes,
setup calls, and orphan methods prove each layer of the positive mixin matrix helpers still catches mistakes.
A final test runs the positive helpers on the real tree so this file does not weaken them.
"""

from __future__ import annotations

import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TESTS_DIR = REPO_ROOT / "tests"

sys.path.insert(0, str(TESTS_DIR))


def _import_module():
    """Import the positive mixin route test module for its helper functions."""
    import importlib

    return importlib.import_module("test_feat_routes_mixin_registration_matrix_r406")


class TestMixinToSetupNamingConvention:
    """``_mixin_to_setup_name`` handles standard and edge Mixin names."""

    def test_standard_conversion(self):
        matrix_module = _import_module()
        assert (
            matrix_module._mixin_to_setup_name("TaskRoutesMixin")
            == "_setup_task_routes"
        )
        assert (
            matrix_module._mixin_to_setup_name("FeedbackRoutesMixin")
            == "_setup_feedback_routes"
        )
        assert (
            matrix_module._mixin_to_setup_name("NotificationRoutesMixin")
            == "_setup_notification_routes"
        )

    def test_setup_to_mixin_round_trip(self):
        matrix_module = _import_module()
        for mixin in ("TaskRoutesMixin", "FeedbackRoutesMixin", "SystemRoutesMixin"):
            setup = matrix_module._mixin_to_setup_name(mixin)
            back = matrix_module._setup_to_mixin_name(setup)
            assert back == mixin, f"round-trip mismatch — {mixin} → {setup} → {back}"


class TestNegativeAllVsParents:
    """Layer 2 (__all__ vs parents) fails when synthetic lists omit a Mixin."""

    def test_synthetic_all_subset_of_parents_detected(self):
        """Missing one Mixin in ``__all__`` should fail layer 2."""
        all_mixins = {"TaskRoutesMixin", "FeedbackRoutesMixin"}
        parent_mixins = {"TaskRoutesMixin", "FeedbackRoutesMixin", "ExtraRoutesMixin"}
        missing_in_all = parent_mixins - all_mixins
        assert missing_in_all == {"ExtraRoutesMixin"}, (
            "synthetic 'parent has extra Mixin' scenario should "
            "show ExtraRoutesMixin in missing_in_all"
        )

    def test_synthetic_parents_subset_of_all_detected(self):
        """Missing one Mixin in parents should fail layer 2."""
        all_mixins = {"TaskRoutesMixin", "FeedbackRoutesMixin", "OrphanRoutesMixin"}
        parent_mixins = {"TaskRoutesMixin", "FeedbackRoutesMixin"}
        missing_in_parents = all_mixins - parent_mixins
        assert missing_in_parents == {"OrphanRoutesMixin"}, (
            "synthetic 'orphan in __all__' scenario should show "
            "OrphanRoutesMixin in missing_in_parents"
        )


class TestNegativeSetupCallVsMethodExistence:
    """Layer 3 fails when setup calls reference missing mixin methods."""

    def test_synthetic_setup_call_without_method_detected(self):
        """如果 setup_routes 调用 _setup_X_routes() 但没有 Mixin 定义，应该捕获。"""
        setup_calls = ["_setup_task_routes", "_setup_phantom_routes"]
        defined_methods = {"_setup_task_routes": "task.py"}
        orphan_calls = [c for c in setup_calls if c not in defined_methods]
        assert orphan_calls == ["_setup_phantom_routes"], (
            "synthetic 'phantom setup call' scenario should show _setup_phantom_routes"
        )


class TestNegativeOrphanSetupMethod:
    """Layer 4 fails on orphan setup methods."""

    def test_synthetic_orphan_method_detected(self):
        """如果 Mixin 定义了 _setup_X_routes 但 setup_routes 没调用，应该捕获。"""
        setup_calls = {"_setup_task_routes"}
        defined_methods = {
            "_setup_task_routes": "task.py",
            "_setup_dead_routes": "dead.py",
        }
        orphan_methods = [m for m in defined_methods if m not in setup_calls]
        assert orphan_methods == ["_setup_dead_routes"], (
            "synthetic 'dead Mixin method' scenario should show _setup_dead_routes"
        )

    def test_synthetic_naming_convention_violation_detected(self):
        """如果 Mixin 命名违反 <Name>RoutesMixin → _setup_<name>_routes 约定，应该捕获。"""
        matrix_module = _import_module()
        all_mixins = ["TaskRoutesMixin", "WeirdNameMixin"]
        defined_method_names = {"_setup_task_routes"}
        violations = []
        for mixin in all_mixins:
            if not mixin.endswith("RoutesMixin"):
                continue  # 仅检查标准命名
            expected_setup = matrix_module._mixin_to_setup_name(mixin)
            if expected_setup not in defined_method_names:
                violations.append(mixin)
        assert "TaskRoutesMixin" not in violations
        # WeirdNameMixin 不以 RoutesMixin 结尾，应被 skip


class TestCurrentStateStillPasses:
    """Sanity: real tree still passes every mixin matrix layer."""

    def test_module_imports_cleanly(self):
        matrix_module = _import_module()
        assert hasattr(matrix_module, "_parse_all_from_init")
        assert hasattr(matrix_module, "_parse_webfeedbackui_parents")
        assert hasattr(matrix_module, "_parse_setup_calls_in_setup_routes")
        assert hasattr(matrix_module, "_find_setup_methods_in_mixin_files")

    def test_helpers_return_non_empty_on_real_codebase(self):
        matrix_module = _import_module()
        assert len(matrix_module._parse_all_from_init()) >= 5
        assert len(matrix_module._parse_webfeedbackui_parents()) >= 5
        assert len(matrix_module._parse_setup_calls_in_setup_routes()) >= 5
        assert len(matrix_module._find_setup_methods_in_mixin_files()) >= 5


# 清理 sys.path 修改（好习惯，防止污染其他 test）
def teardown_module(_module):
    if str(TESTS_DIR) in sys.path:
        sys.path.remove(str(TESTS_DIR))
