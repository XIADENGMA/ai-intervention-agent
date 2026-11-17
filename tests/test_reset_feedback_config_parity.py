r"""``POST /api/reset-feedback-config`` 的 ``defaults`` 字段集与 ``SECTION_MODELS::feedback`` 一致。

端点应重置整个 ``feedback`` section 为 ``server_config.py`` 默认值。曾漏掉
``backend_max_wait``，导致部分重置。

AST 解析 ``reset_feedback_config`` 内 ``defaults = {...}`` 的 key，与 section model 字段集等价（不多不少）。
"""

from __future__ import annotations

import ast
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from ai_intervention_agent.shared_types import SECTION_MODELS

ROUTE_FILE = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "notification.py"
)


def _extract_reset_defaults_keys() -> set[str]:
    """静态解析 ``notification.py`` 中 ``reset_feedback_config`` 的 ``defaults`` dict key。

    用 ``ast`` 而非正则：dict 字面量的 key 可以是 ``"a"`` / ``'a'`` /
    multiline 拼接，正则易漏边界 case；AST 直接给出 ``Constant.value``。
    """
    tree = ast.parse(ROUTE_FILE.read_text(encoding="utf-8"))
    for node in ast.walk(tree):
        if isinstance(node, ast.FunctionDef) and node.name == "reset_feedback_config":
            for sub in ast.walk(node):
                if (
                    isinstance(sub, ast.Assign)
                    and len(sub.targets) == 1
                    and isinstance(sub.targets[0], ast.Name)
                    and sub.targets[0].id == "defaults"
                    and isinstance(sub.value, ast.Dict)
                ):
                    keys: set[str] = set()
                    for k in sub.value.keys:
                        if isinstance(k, ast.Constant) and isinstance(k.value, str):
                            keys.add(k.value)
                    return keys
    return set()


class TestResetFeedbackConfigParity(unittest.TestCase):
    """endpoint defaults dict 字段集必须 = ``SECTION_MODELS::feedback`` 字段集。"""

    def test_defaults_dict_keys_match_section_model_fields(self) -> None:
        endpoint_keys = _extract_reset_defaults_keys()
        # Sanity check：解析至少要拿到 1 个 key，否则说明 reset_feedback_config
        # 函数的 defaults 字面量赋值结构变了（比如改成 dict comprehension
        # 或拆成多个 .update(...) 调用），本测试需要先更新 AST 提取逻辑。
        self.assertGreater(
            len(endpoint_keys),
            0,
            "未能从 web_ui_routes/notification.py::reset_feedback_config "
            "中找到 `defaults = {...}` 的字面量 dict——可能函数结构被重构，"
            "本测试需要更新 _extract_reset_defaults_keys 逻辑",
        )

        feedback_model = SECTION_MODELS["feedback"]
        section_keys = set(feedback_model.model_fields.keys())

        self.assertEqual(
            endpoint_keys,
            section_keys,
            f"reset_feedback_config defaults dict keys = {sorted(endpoint_keys)} "
            f"but SECTION_MODELS::feedback fields = {sorted(section_keys)}. "
            f"\n\nMissing in endpoint (will be silently NOT reset): "
            f"{sorted(section_keys - endpoint_keys)}"
            f"\nExtra in endpoint (will pass through Pydantic extra='allow' "
            f"but is semantically a hidden field): "
            f"{sorted(endpoint_keys - section_keys)}"
            f"\n\nFix: update web_ui_routes/notification.py::reset_feedback_config "
            f"`defaults = {{...}}` to cover every field in SECTION_MODELS::feedback "
            f"(import the corresponding *_DEFAULT constant from server_config.py).",
        )


if __name__ == "__main__":
    unittest.main()
