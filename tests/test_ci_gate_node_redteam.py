"""``test.yml`` 的 ``tools`` job 必须真的跑 i18n red-team 脚本，缺 Node 时 fail-closed。

旧的 ``ci_gate.py`` 在缺 Node 和 fnm 时抛 ``RuntimeError``，只有 ``AIIA_SKIP_NODE_REDTEAM=1``
能跳过。现在由 workflow 承担同一份保证：

1. ``tools`` job 在 red-team 步骤之前用 ``actions/setup-node`` 装好 Node，所以 Node 不会缺；
2. red-team 步骤直接 ``node scripts/red_team_i18n_runtime.mjs --quiet``，没有 ``continue-on-error``，
   也没有 ``if`` 跳过条件；
3. ``make ci`` 跑同一条命令，缺 ``node`` 时由 shell 直接报 ``command not found``，不会静默通过；
4. 旧的跳过开关不再出现在 workflow 或 Makefile 里。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path
from typing import Any

import yaml

REPO_ROOT = Path(__file__).resolve().parents[1]
TEST_YML = REPO_ROOT / ".github" / "workflows" / "test.yml"
MAKEFILE = REPO_ROOT / "Makefile"
SCRIPT = "scripts/red_team_i18n_runtime.mjs"


def _tools_steps() -> list[dict[str, Any]]:
    workflow = yaml.safe_load(TEST_YML.read_text(encoding="utf-8"))
    return list(workflow["jobs"]["tools"]["steps"])


def _red_team_index(steps: list[dict[str, Any]]) -> int:
    for index, step in enumerate(steps):
        if SCRIPT in str(step.get("run", "")):
            return index
    return -1


class TestNodeRedteamFailClosed(unittest.TestCase):
    """缺 Node 时默认行为：fail-closed。"""

    def test_a_step_runs_the_red_team_script_with_node(self) -> None:
        steps = _tools_steps()
        index = _red_team_index(steps)
        self.assertGreaterEqual(index, 0, "tools job 没有 red-team 步骤")
        self.assertEqual(
            steps[index]["run"].strip(), f"node {SCRIPT} --quiet", "命令形态变了"
        )

    def test_node_is_set_up_before_the_red_team_step(self) -> None:
        steps = _tools_steps()
        index = _red_team_index(steps)
        setups = [
            position
            for position, step in enumerate(steps)
            if str(step.get("uses", "")).startswith("actions/setup-node@")
        ]
        self.assertTrue(setups, "tools job 没有 setup-node，red-team 步骤会缺 Node")
        self.assertLess(min(setups), index)

    def test_the_step_cannot_be_skipped_or_ignored(self) -> None:
        step = _tools_steps()[_red_team_index(_tools_steps())]
        self.assertNotIn("if", step, "red-team 步骤不应带 if 跳过条件")
        self.assertNotIn("continue-on-error", step, "red-team 失败必须让 job 失败")

    def test_make_ci_runs_the_same_command(self) -> None:
        text = MAKEFILE.read_text(encoding="utf-8")
        self.assertRegex(text, rf"(?m)^\tnode {re.escape(SCRIPT)} --quiet$")

    def test_the_old_skip_switch_is_gone(self) -> None:
        for path in (TEST_YML, MAKEFILE):
            self.assertNotIn(
                "AIIA_SKIP_NODE_REDTEAM",
                path.read_text(encoding="utf-8"),
                f"{path.name} 不应再提旧的跳过开关",
            )


if __name__ == "__main__":
    unittest.main()
