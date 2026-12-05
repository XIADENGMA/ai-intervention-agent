"""``docs/rust-rewrite/audit.md`` says each thing once.

A script that edited the audit inserted its text again every time it ran. The file then held
two copies of a paragraph pair and six copies of four bullets, and nobody saw it until a
re-read. The raw log blocks of the audit repeat lines on purpose: the same stage runs in
every round. So the check reads the prose only (outside the code fences) and refuses a long
line that stands twice.
"""

from __future__ import annotations

from collections import defaultdict
from pathlib import Path

import pytest

AUDIT = Path(__file__).resolve().parent.parent / "docs" / "rust-rewrite" / "audit.md"
LONG_LINE = 80


def prose_lines(text: str) -> list[tuple[int, str]]:
    """The (line number, line) pairs outside the code fences that are long enough to matter."""
    fenced = False
    kept = []
    for number, line in enumerate(text.split("\n"), start=1):
        if line.startswith("```"):
            fenced = not fenced
        elif not fenced and len(line) >= LONG_LINE:
            kept.append((number, line))
    return kept


def repeated(text: str) -> dict[str, list[int]]:
    seen: dict[str, list[int]] = defaultdict(list)
    for number, line in prose_lines(text):
        seen[line].append(number)
    return {line: numbers for line, numbers in seen.items() if len(numbers) > 1}


def test_the_audit_says_each_paragraph_and_bullet_once() -> None:
    twice = repeated(AUDIT.read_text(encoding="utf-8"))
    assert not twice, {line[:50]: numbers for line, numbers in twice.items()}


def test_the_check_sees_a_repeat_in_prose_and_not_one_in_a_log_block() -> None:
    paragraph = "x" * LONG_LINE
    assert repeated(f"{paragraph}\n\nother\n\n{paragraph}\n") == {paragraph: [1, 5]}
    assert repeated(f"```\n{paragraph}\n{paragraph}\n```\n") == {}


@pytest.mark.parametrize("short", ["", "a bullet", "x" * (LONG_LINE - 1)])
def test_a_short_line_may_repeat(short: str) -> None:
    assert repeated(f"{short}\n{short}\n") == {}
