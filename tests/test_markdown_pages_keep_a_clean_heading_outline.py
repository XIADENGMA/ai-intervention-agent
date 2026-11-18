"""Every Markdown page keeps a clean heading outline.

A heading may be at most one level deeper than the heading before it. A page that
goes from ``#`` straight to ``###`` has no ``##`` in its outline, so the table of
contents, the screen-reader outline and the "on this page" list of a docs site
show a gap.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent

_HEADING = re.compile(r"^(#{1,6})[ \t]+\S")
_FENCE = re.compile(r"^[ \t]{0,3}(`{3,}|~{3,})")

# The pages this repository writes. The generated API pages and the vendored
# files are not part of it.
_PATTERNS = (
    "*.md",
    ".github/**/*.md",
    "docs/**/*.md",
    "packages/vscode/*.md",
    "scripts/*.md",
)
_GENERATED = (("docs", "api"), ("docs", "api.zh-CN"))


def _pages() -> list[Path]:
    pages: set[Path] = set()
    for pattern in _PATTERNS:
        for path in REPO_ROOT.glob(pattern):
            relative = path.relative_to(REPO_ROOT)
            if relative.parts[:2] in _GENERATED:
                continue
            pages.add(path)
    return sorted(pages)


def _heading_levels(text: str) -> list[tuple[int, int, str]]:
    """``(line number, level, line)`` of every heading outside a code fence."""
    found: list[tuple[int, int, str]] = []
    fence: str | None = None
    for number, line in enumerate(text.splitlines(), start=1):
        opening = _FENCE.match(line)
        if opening:
            marker = opening.group(1)
            if fence is None:
                fence = marker[0]
            elif marker[0] == fence:
                fence = None
            continue
        if fence is not None:
            continue
        heading = _HEADING.match(line)
        if heading:
            found.append((number, len(heading.group(1)), line))
    return found


def _gaps(text: str) -> list[str]:
    gaps: list[str] = []
    previous: int | None = None
    for number, level, line in _heading_levels(text):
        if previous is not None and level > previous + 1:
            gaps.append(
                f"line {number}: {line.strip()[:60]!r} follows a level-{previous} heading"
            )
        previous = level
    return gaps


class TestTheOutlineHelper:
    def test_a_jump_of_two_levels_is_a_gap(self) -> None:
        assert _gaps("# Title\n\n### Deep\n") == [
            "line 3: '### Deep' follows a level-1 heading"
        ]

    def test_going_back_up_is_fine(self) -> None:
        assert _gaps("# A\n## B\n### C\n## D\n# E\n") == []

    def test_a_heading_inside_a_code_fence_does_not_count(self) -> None:
        text = "# A\n\n```bash\n### not a heading\n```\n\n## B\n"
        assert _gaps(text) == []

    def test_the_first_heading_of_a_page_may_have_any_level(self) -> None:
        assert _gaps("## Only a section\n\n### Part\n") == []


def test_the_pages_are_found() -> None:
    names = {path.name for path in _pages()}
    assert {"README.md", "CHANGELOG.md", "workflow.md", "configuration.md"} <= names


@pytest.mark.parametrize(
    "page",
    _pages(),
    ids=lambda path: path.relative_to(REPO_ROOT).as_posix(),
)
def test_a_page_does_not_skip_a_heading_level(page: Path) -> None:
    gaps = _gaps(page.read_text(encoding="utf-8"))
    assert not gaps, f"{page.relative_to(REPO_ROOT)}: " + "; ".join(gaps)
