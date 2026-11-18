"""Section 22 of the troubleshooting guide states when the panel shows a message as plain text.

The numbers in the section (200,000 characters, 5 s, 2,000 characters, 64 equal characters) and
the log marker must be the ones in the code, in both languages. The guide must also list the
section in its index of areas.
"""

from __future__ import annotations

import inspect
import re
from pathlib import Path

import pytest

from ai_intervention_agent import web_ui
from ai_intervention_agent import web_ui_markdown_sandbox as sandbox

DOCS = Path(__file__).resolve().parents[1] / "docs"
GUIDES = {
    "en": DOCS / "troubleshooting.md",
    "zh-CN": DOCS / "troubleshooting.zh-CN.md",
}
LOG_MARKER = "改用纯文本显示"
# the entry of the index of areas that lists the VS Code sections
INDEX_ENTRY = {
    "en": r"VS Code extension → ([^·]*)·",
    "zh-CN": r"VS Code 扩展 → ([^·]*)·",
}


def _guide(language: str) -> str:
    return GUIDES[language].read_text(encoding="utf-8")


def _section(language: str) -> str:
    text = _guide(language)
    start = text.index("\n## 22. ")
    end = text.index("\n## ", start + 1)
    return re.sub(r"\s+", " ", text[start:end])


@pytest.mark.parametrize("language", sorted(GUIDES))
class TestTheSectionSaysWhatTheCodeDoes:
    def test_the_size_limit_is_the_one_in_the_code(self, language: str) -> None:
        assert f"{web_ui._MD_RENDER_MAX_CHARS:,}" in _section(language)

    def test_every_time_in_the_section_is_the_deadline_in_the_code(
        self, language: str
    ) -> None:
        times = re.findall(r"(\d+(?:\.\d+)?) ?(?:s\b|秒)", _section(language))

        assert len(times) >= 2
        assert set(times) == {f"{sandbox.SANDBOX_TIMEOUT_S:g}"}

    def test_the_two_child_process_limits_are_the_ones_in_the_code(
        self, language: str
    ) -> None:
        section = _section(language)

        assert f"{sandbox.SANDBOX_MIN_CHARS:,}" in section
        assert re.search(rf"\b{sandbox.SANDBOX_RUN_LENGTH}\b", section)

    def test_the_log_marker_is_written_by_the_code(self, language: str) -> None:
        assert LOG_MARKER in _section(language)
        assert LOG_MARKER in inspect.getsource(web_ui._warn_plain_text)

    def test_the_index_of_areas_lists_the_section(self, language: str) -> None:
        match = re.search(INDEX_ENTRY[language], _guide(language))

        assert match is not None
        assert "22" in re.findall(r"\d+", match.group(1))
