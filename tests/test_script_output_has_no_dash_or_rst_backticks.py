"""脚本打给人看的文字不用破折号 ``—``，也不用 reStructuredText 的双反引号。

终端不渲染双反引号，读到的是两层反引号原样；破折号把两个分句接成一条长句。两者都改成
短句或冒号。范围：``scripts/*.py`` 里 ``print``、``add_argument``（``help``）、
``parser.error``、``write`` 的字符串。docstring 和正则不在范围内。

``check_changelog_inline_code_style.py`` 的话题就是双反引号（它要求改写成单反引号），
所以它的消息可以提到 ``X``；它也不用破折号。
"""

from __future__ import annotations

import ast
from pathlib import Path

import pytest

SCRIPTS = Path(__file__).resolve().parent.parent / "scripts"
PRINTING_CALLS = {"print", "add_argument", "error", "exit", "write"}
DOUBLE_BACKTICK_IS_THE_TOPIC = {"check_changelog_inline_code_style.py"}


def _call_name(node: ast.Call) -> str:
    func = node.func
    if isinstance(func, ast.Name):
        return func.id
    if isinstance(func, ast.Attribute):
        return func.attr
    return ""


def printed_strings(path: Path) -> list[tuple[int, str]]:
    tree = ast.parse(path.read_text(encoding="utf-8"))
    found: list[tuple[int, str]] = []
    for node in ast.walk(tree):
        if isinstance(node, ast.Call) and _call_name(node) in PRINTING_CALLS:
            for child in ast.walk(node):
                if isinstance(child, ast.Constant) and isinstance(child.value, str):
                    found.append((child.lineno, child.value))
    return found


SCRIPT_FILES = sorted(SCRIPTS.glob("*.py"))


@pytest.mark.parametrize("path", SCRIPT_FILES, ids=lambda p: p.name)
def test_printed_text_has_no_em_dash(path: Path) -> None:
    bad = [(line, text) for line, text in printed_strings(path) if "—" in text]
    assert not bad, (
        f"{path.name}: use a colon or two sentences instead of a dash: {bad}"
    )


@pytest.mark.parametrize("path", SCRIPT_FILES, ids=lambda p: p.name)
def test_printed_text_has_no_double_backticks(path: Path) -> None:
    if path.name in DOUBLE_BACKTICK_IS_THE_TOPIC:
        pytest.skip("its messages talk about double backticks")
    bad = [(line, text) for line, text in printed_strings(path) if "``" in text]
    assert not bad, f"{path.name}: a terminal shows ``X`` as it is. Use `X`: {bad}"


def test_the_scan_sees_the_texts_it_is_meant_to_see() -> None:
    """Guard against a scan that finds nothing because the walker is wrong."""
    texts = [t for p in SCRIPT_FILES for _, t in printed_strings(p)]
    assert len(texts) > 300
    assert any("OK" in t for t in texts)
