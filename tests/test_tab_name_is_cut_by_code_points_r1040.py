"""标签页 ``header_label`` 按 Unicode 码点截到 16，与服务端一致。

``slice(0,16)`` 按 UTF-16 会截坏 emoji；VS Code 面板用 ``clampTabHeaderLabel``。本文件在 Node 中运行面板实现。

The Rust cutover removed the Python code that this file tested. The server limit is now the number that the vector ``ui_task_diff`` records. The tests that ran the page script are gone. The tests of the panel stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import random
import re
import shutil
import subprocess
import textwrap
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
PANEL_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
# the number the server cuts a tab name at (the vector ui_task_diff records it)
HEADER_LABEL_MAX_LENGTH = 16


def _node_available() -> bool:
    return shutil.which("node") is not None


def _extract_function(source: str, name: str) -> str:
    start = source.index(f"function {name}(")
    open_brace = source.index("{", start)
    depth = 1
    index = open_brace + 1
    while depth:
        char = source[index]
        depth += (char == "{") - (char == "}")
        index += 1
    return source[start:index]


LONE_SURROGATE = re.compile(
    "[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]"
)

SAMPLES = [
    "x" + "🔧" * 8,
    "🔧 修复登录问题并添加测试用例吧",
    "🔧" * 16,
    "🔧" * 20,
    "abc" + "🔧" * 14,
    "plain label",
    "一二三四五六七八九十一二三四五六七八",
    "  padded  ",
    "👨‍👩‍👧‍👦 family",
    "a" * 40,
    "é" * 20,
    "",
    "🔧",
]


def _random_samples() -> list[str]:
    rng = random.Random(1040)
    alphabet = (
        list("abcXYZ 019-_/")
        + list("汉字测试标签")
        + list("🔧🚀✅🧪👍")
        + ["é", "ñ", "\u0301"]
    )
    return [
        "".join(rng.choice(alphabet) for _ in range(rng.randint(0, 40)))
        for _ in range(300)
    ]


def _panel(samples: list[str]) -> list[str]:
    source = PANEL_JS.read_text(encoding="utf-8")
    script = (
        _extract_function(source, "clampTabHeaderLabel")
        + f"\nconst samples = {json.dumps(samples)};\n"
        "process.stdout.write(JSON.stringify(samples.map((label) => clampTabHeaderLabel(label))));"
    )
    proc = subprocess.run(
        ["node", "-e", textwrap.dedent(script)],
        capture_output=True,
        check=False,
        text=True,
        timeout=20,
    )
    assert proc.returncode == 0, proc.stderr
    return json.loads(proc.stdout)


# A task with no name of its own gets one made of its id (``task-1`` -> ``task 1``); the page
# asks for the name only when there is something left after stripping, the panel's helper is
# the same function either way.
NO_NAME_FALLBACK = "task 1"


def _expected(samples: list[str], *, fallback: str | None = None) -> list[str]:
    return [
        fallback
        if fallback is not None and not label.strip()
        else label.strip()[:HEADER_LABEL_MAX_LENGTH]
        for label in samples
    ]


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheTabNameIsCutLikeTheServerCutsIt(unittest.TestCase):
    def _shown(self) -> list[tuple[str, list[str], list[str]]]:
        """``(where, shown, expected)`` for the panel."""
        return [("panel", _panel(SAMPLES), _expected(SAMPLES))]

    def test_the_name_is_what_the_server_keeps(self) -> None:
        for where, shown, expected in self._shown():
            for label, want, got in zip(SAMPLES, expected, shown, strict=True):
                with self.subTest(where=where, label=label):
                    self.assertEqual(got, want)

    def test_no_half_of_a_character_is_left(self) -> None:
        for where, shown, _expected_names in self._shown():
            for label, got in zip(SAMPLES, shown, strict=True):
                with self.subTest(where=where, label=label):
                    self.assertIsNone(LONE_SURROGATE.search(got), repr(got))

    def test_three_hundred_random_names_come_out_the_same_everywhere(self) -> None:
        samples = _random_samples()
        for where, shown, expected in (("panel", _panel(samples), _expected(samples)),):
            mismatches = [
                (label, got)
                for label, want, got in zip(samples, expected, shown, strict=True)
                if got != want
            ]
            with self.subTest(where=where):
                self.assertEqual(mismatches, [])

    def test_the_limit_is_the_one_the_server_uses(self) -> None:
        self.assertEqual(HEADER_LABEL_MAX_LENGTH, 16)
        long_name = "a" * 40
        for where, shown in (("panel", _panel([long_name])),):
            with self.subTest(where=where):
                self.assertEqual(len(shown[0]), HEADER_LABEL_MAX_LENGTH)


class TestThePanelCutsByCodePoints(unittest.TestCase):
    def test_no_tab_name_is_cut_with_a_bare_slice(self) -> None:
        for path in (PANEL_JS,):
            text = path.read_text(encoding="utf-8")
            with self.subTest(file=path.name):
                self.assertNotIn("header_label.trim().slice(", text)
                self.assertIn("clampTabHeaderLabel(task.header_label)", text)

    def test_the_helper_counts_code_points(self) -> None:
        for path in (PANEL_JS,):
            source = path.read_text(encoding="utf-8")
            body = _extract_function(source, "clampTabHeaderLabel")
            with self.subTest(file=path.name):
                self.assertIn("Array.from(", body)
                self.assertIn(f"slice(0, {HEADER_LABEL_MAX_LENGTH})", body)


if __name__ == "__main__":
    unittest.main()
