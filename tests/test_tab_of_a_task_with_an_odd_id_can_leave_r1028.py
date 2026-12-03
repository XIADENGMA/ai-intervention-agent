"""任务 id 含引号或反斜杠时仍能正确移除对应标签。

``querySelector('[data-task-id="…"]')`` 未转义时，引号致 SyntaxError，反斜杠
可能匹配错误 id，标签会变成幽灵。``CSS.escape``（及等价 fallback）转义 id。
Node 运行 ``multi_task.js``，假 DOM 按浏览器规则解析选择器。

The Rust cutover removed the Python code that this file tested. Only the selector scan stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

from tests.test_multi_task_active_task_reconcile_r452 import (
    REPO_ROOT,
)


def _first_argument(text: str, start: int) -> str:
    """The raw text of the first argument of the call whose ``(`` ends at ``start``."""
    depth = 0
    index = start
    length = len(text)
    out: list[str] = []
    while index < length:
        char = text[index]
        if char in "'\"":
            end = index + 1
            while end < length and text[end] != char:
                end += 2 if text[end] == "\\" else 1
            out.append(text[index : end + 1])
            index = end + 1
            continue
        if char == "`":
            end = index + 1
            braces = 0
            while end < length:
                if text[end] == "\\":
                    end += 2
                    continue
                if text.startswith("${", end):
                    braces += 1
                    end += 2
                    continue
                if text[end] == "}" and braces:
                    braces -= 1
                elif text[end] == "`" and not braces:
                    break
                end += 1
            out.append(text[index : end + 1])
            index = end + 1
            continue
        if char in "([{":
            depth += 1
        elif char in ")]}":
            if depth == 0:
                break
            depth -= 1
        elif char == "," and depth == 0:
            break
        out.append(char)
        index += 1
    return "".join(out)


def _is_built_at_run_time(argument: str) -> bool:
    """A selector put together from pieces: a template with ``${}`` or a ``+``."""
    if "${" in argument:
        return True
    blanked = re.sub(r"""(['"`])(?:(?!\1)[^\\]|\\.)*\1""", "S", argument)
    return "+" in blanked


class TestNoSelectorIsBuiltFromAnUnescapedId(unittest.TestCase):
    """Every first-party script that puts a variable into a selector escapes it."""

    VENDOR = {"marked.js", "prism.js", "tex-mml-chtml.js", "lottie.min.js"}
    # The pieces of these are constants, not ids: the data attribute i18n binds.
    CONSTANT_PIECES = ("binding.dataAttr",)

    def _scripts(self) -> list[Path]:
        paths = [
            *sorted((REPO_ROOT / "src/ai_intervention_agent/static/js").glob("*.js")),
            *sorted((REPO_ROOT / "packages/vscode").glob("*.js")),
        ]
        return [
            path
            for path in paths
            if not path.name.endswith(".min.js") and path.name not in self.VENDOR
        ]

    def _built_selectors(self) -> list[tuple[str, int, str]]:
        found: list[tuple[str, int, str]] = []
        for path in self._scripts():
            text = path.read_text(encoding="utf-8")
            for match in re.finditer(r"\bquerySelector(?:All)?\(", text):
                argument = _first_argument(text, match.end()).strip()
                if _is_built_at_run_time(argument):
                    line = text.count("\n", 0, match.start()) + 1
                    found.append((str(path.relative_to(REPO_ROOT)), line, argument))
        return found

    def test_every_variable_in_a_selector_is_escaped_or_a_constant(self) -> None:
        offenders = [
            f"{path}:{line}: {argument}"
            for path, line, argument in self._built_selectors()
            if "CSS.escape(" not in argument
            and "_cssEscape(" not in argument
            and not any(piece in argument for piece in self.CONSTANT_PIECES)
        ]
        assert not offenders, "\n".join(offenders)

    def test_the_scan_calls_an_unescaped_template_a_built_selector(self) -> None:
        assert _is_built_at_run_time('`[data-task-id="${id}"]`')
        assert _is_built_at_run_time("'[' + name + ']'")
        assert not _is_built_at_run_time("'.task-tab:not(.task-tab-exit)'")
        assert not _is_built_at_run_time("`.static-selector`")
        assert not _is_built_at_run_time("ROOT_SELECTOR")
