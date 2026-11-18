"""``scripts/release_notes.py`` turns a CHANGELOG section into the body of a GitHub Release.

The release workflow runs the script for the tag and gives the result to ``gh release create``.
These tests pin what the Release page shows:

- the section of the tag, without its heading, and nothing of the sections around it;
- one line per paragraph and per list item (GitHub shows a single newline in a Release body as a
  line break, so a wrapped sentence would break in the middle);
- code blocks, tables, quotes and nested lists unchanged;
- a text over the limit cut at a whole line, with a link to the full file;
- exit code 1 and a message on stderr when there is no section to print.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
from itertools import pairwise
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPTS = REPO_ROOT / "scripts"
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import release_notes as M  # ty: ignore[unresolved-import]

SCRIPT = SCRIPTS / "release_notes.py"
CHANGELOG = REPO_ROOT / "CHANGELOG.md"

SAMPLE = """\
# Changelog

## [Unreleased]

- Not released yet.

## [1.9.2] - 2026-11-01

### Added

- A long item that the changelog
  wraps over three
  lines.
- A second item.

### Fixed

- A fix.

## [1.9.2-rc1] - 2026-10-30

- The candidate.

## [1.9.1] - 2026-10-28

- The old release.
"""

_LIST_ITEM = re.compile(r"^\s*(?:[-*+]|\d{1,9}[.)])(?:\s|$)")
_FENCE = re.compile(r"^\s*(?:```|~~~)")


def _headings(text: str) -> list[str]:
    return re.findall(r"^## \[([^\]]+)\]", text, re.MULTILINE)


# 1. extract_section


def test_the_section_has_no_heading_and_stops_at_the_next_version() -> None:
    body = M.extract_section(SAMPLE, "1.9.2")
    assert body is not None
    assert body.splitlines()[0] == "### Added"
    assert body.splitlines()[-1] == "- A fix."
    assert "## [" not in body
    assert "candidate" not in body and "old release" not in body


def test_the_unreleased_section_is_found_too() -> None:
    assert M.extract_section(SAMPLE, "Unreleased") == "- Not released yet."


def test_the_last_section_runs_to_the_end_of_the_file() -> None:
    assert M.extract_section(SAMPLE, "1.9.1") == "- The old release."


def test_a_version_is_not_found_by_its_prefix() -> None:
    """``1.9.2`` must not take the section of ``1.9.2-rc1``, and ``1.9`` takes neither."""
    only_candidate = "## [1.9.2-rc1] - 2026-10-30\n\n- The candidate.\n"
    assert M.extract_section(only_candidate, "1.9.2") is None
    assert M.extract_section(SAMPLE, "1.9") is None
    assert M.extract_section(SAMPLE, "1.9.2-rc1") == "- The candidate."


def test_a_heading_inside_a_code_block_does_not_end_the_section() -> None:
    text = "## [1.0.0]\n\n```md\n## [0.9.0]\n```\n\n- After the block.\n\n## [0.9.0]\n\n- Old.\n"
    body = M.extract_section(text, "1.0.0")
    assert body is not None and body.endswith("- After the block.")
    assert M.extract_section(text, "0.9.0") == "- Old."


def test_windows_line_endings_do_not_matter() -> None:
    text = SAMPLE.replace("\n", "\r\n")
    assert M.extract_section(text, "1.9.2") == M.extract_section(SAMPLE, "1.9.2")


# 2. unwrap


def test_a_wrapped_list_item_becomes_one_line() -> None:
    assert M.unwrap("- A long item that\n  wraps over\n  three lines.\n- Next.") == (
        "- A long item that wraps over three lines.\n- Next."
    )


def test_paragraphs_stay_apart_and_nested_items_stay_nested() -> None:
    body = "First paragraph\nover two lines.\n\nSecond paragraph.\n\n- Item\n  more of it\n  - Nested item\n    more of it\n  - Next nested"
    assert M.unwrap(body) == (
        "First paragraph over two lines.\n\nSecond paragraph.\n\n"
        "- Item more of it\n  - Nested item more of it\n  - Next nested"
    )


def test_a_line_that_starts_with_a_number_and_a_dot_is_text_not_a_list_item() -> None:
    """``1.5 s`` at the start of a wrapped line must not start a new list item."""
    assert M.unwrap("- The deletes take\n  1.5 s in all.") == (
        "- The deletes take 1.5 s in all."
    )
    assert M.unwrap("1. One\n2. Two") == "1. One\n2. Two"


def test_headings_rules_tables_quotes_and_html_are_not_joined() -> None:
    body = (
        "### Heading\n- Item\n"
        "| a | b |\n|---|---|\n| 1 | 2 |\n"
        "> quoted\n> more\n"
        "<br>\n"
        "text\n---\n"
    )
    assert M.unwrap(body) == body.rstrip("\n")


def test_a_line_that_starts_with_an_inline_tag_is_text() -> None:
    """``<code>`` and ``<kbd>`` at the start of a wrapped line do not start a block."""
    assert M.unwrap("- Press\n  <kbd>Ctrl</kbd> and <code>C</code>\n  to copy.") == (
        "- Press <kbd>Ctrl</kbd> and <code>C</code> to copy."
    )
    assert M.unwrap('- See\n  <a href="https://example.org">the page</a> now.') == (
        '- See <a href="https://example.org">the page</a> now.'
    )


@pytest.mark.parametrize(
    "block",
    [
        "<br>",
        "<br/>",
        "<hr>",
        "<div>",
        "</div>",
        '<div class="x">',
        "<details>",
        "<summary>More</summary>",
        "<!-- a comment -->",
        "<table>",
        "<h2>Title</h2>",
        "<P>upper case</P>",
    ],
)
def test_a_block_level_html_line_is_not_joined(block: str) -> None:
    body = f"- First line\n{block}\n  after"
    assert M.unwrap(body).split("\n")[1] == block


def test_a_code_block_is_copied_unchanged() -> None:
    body = (
        "- Run:\n\n  ```bash\n  uv run pytest \\\n    -q\n"
        "  echo one\n  echo two\n\n  # a comment\n  ```\n- Next"
    )
    assert M.unwrap(body) == body


def test_a_hard_line_break_is_kept() -> None:
    assert M.unwrap("- first  \n  second\n  third") == "- first  \n  second third"
    assert M.unwrap("- first\\\n  second") == "- first\\\n  second"


def test_unwrap_does_nothing_the_second_time() -> None:
    once = M.unwrap(M.extract_section(SAMPLE, "1.9.2") or "")
    assert M.unwrap(once) == once


# 3. fit


def _items(count: int) -> str:
    return "\n".join(f"- item number {n:03d}" for n in range(count))


def test_a_text_within_the_limit_is_not_touched() -> None:
    body = _items(5)
    assert M.fit(body, len(body), "FOOTER") == body


def test_a_longer_text_is_cut_at_a_whole_item_and_gets_the_footer() -> None:
    body = _items(100)
    cut = M.fit(body, 200, "FOOTER")
    assert len(cut) <= 200
    assert cut.endswith("\n\nFOOTER")
    kept = cut.removesuffix("\n\nFOOTER").split("\n")
    assert kept == body.split("\n")[: len(kept)], "only whole lines, from the start"
    assert 3 <= len(kept) < 100


def test_a_cut_leaves_no_heading_without_text_below_it() -> None:
    body = "- one\n- two\n\n### Fixed\n- three is a much longer item\n"
    # room for "- one", "- two" and the heading, but not for the item below the heading
    room = len("- one\n- two\n\n### Fixed\n") + 2
    limit = room + len("FOOTER") + 2
    assert len(body) > limit
    assert M.fit(body, limit, "FOOTER") == "- one\n- two\n\nFOOTER"


def test_a_cut_does_not_leave_a_code_block_open() -> None:
    body = "- one\n\n```bash\n" + "echo line\n" * 50 + "```\n- last"
    cut = M.fit(body, 120, "FOOTER")
    assert len(cut) <= 120
    assert sum(1 for line in cut.split("\n") if _FENCE.match(line)) % 2 == 0
    assert cut.endswith("FOOTER")


def test_when_nothing_fits_only_the_footer_is_left() -> None:
    assert M.fit("- a very long first item " * 5, 20, "FOOTER") == "FOOTER"


# 4. build_notes and the footer


def test_the_v_in_front_of_the_version_is_optional() -> None:
    assert M.build_notes(SAMPLE, "v1.9.2") == M.build_notes(SAMPLE, "1.9.2")
    assert M.build_notes(SAMPLE, "V1.9.2") == M.build_notes(SAMPLE, "1.9.2")


def test_the_notes_of_a_tag_are_its_section_on_one_line_per_item() -> None:
    assert M.build_notes(SAMPLE, "v1.9.2") == (
        "### Added\n\n"
        "- A long item that the changelog wraps over three lines.\n"
        "- A second item.\n\n"
        "### Fixed\n\n"
        "- A fix."
    )


def test_a_prerelease_tag_gets_its_own_section_only() -> None:
    assert M.build_notes(SAMPLE, "v1.9.2-rc1") == "- The candidate."


@pytest.mark.parametrize(
    ("changelog", "reason"),
    [
        ("# Changelog\n\n## [1.9.1] - 2026-10-28\n\n- Old.\n", "no `## [1.9.2]`"),
        ("# Changelog\n\n## [1.9.2] - 2026-11-01\n\n## [1.9.1]\n\n- Old.\n", "empty"),
        ("# Changelog\n\n## [1.9.2] - 2026-11-01\n\n   \n\n", "only blank lines"),
        ("", "empty file"),
    ],
)
def test_no_section_or_an_empty_one_is_an_error(changelog: str, reason: str) -> None:
    with pytest.raises(LookupError, match=r"1\.9\.2"):
        M.build_notes(changelog, "v1.9.2")


def test_the_footer_links_to_the_changelog_of_the_tag() -> None:
    footer = M.footer_for("v1.9.2", "XIADENGMA/ai-intervention-agent")
    assert footer == (
        "The rest of this section is in the [full changelog]"
        "(https://github.com/XIADENGMA/ai-intervention-agent/blob/v1.9.2/CHANGELOG.md)."
    )
    assert "https://" not in M.footer_for("v1.9.2", "")


def test_the_default_limit_leaves_room_below_the_limit_of_github() -> None:
    """GitHub refuses a body over 125,000 characters; the job would fail after PyPI has the version."""
    assert M.DEFAULT_MAX_CHARS <= 125_000 - 10_000
    text = "## [2.0.0]\n\n" + _items(9000) + "\n"
    notes = M.build_notes(text, "v2.0.0", "OWNER/REPO")
    assert len(text) > 125_000
    assert len(notes) <= M.DEFAULT_MAX_CHARS
    assert notes.endswith("/blob/v2.0.0/CHANGELOG.md).")


def test_a_long_section_is_cut_with_that_footer() -> None:
    text = "## [2.0.0]\n\n" + _items(400) + "\n\n## [1.9.9]\n\n- Old.\n"
    notes = M.build_notes(text, "v2.0.0", "OWNER/REPO", max_chars=1000)
    assert len(notes) <= 1000
    assert notes.endswith("(https://github.com/OWNER/REPO/blob/v2.0.0/CHANGELOG.md).")


# 5. The command line


def test_main_prints_the_notes_and_returns_zero(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    changelog = tmp_path / "CHANGELOG.md"
    changelog.write_text(SAMPLE, encoding="utf-8")
    assert M.main(["v1.9.2", "--changelog", str(changelog)]) == 0
    out = capsys.readouterr()
    assert out.out == M.build_notes(SAMPLE, "v1.9.2") + "\n"
    assert out.err == ""


@pytest.mark.parametrize("tag", ["v9.9.9", "v1.9.2"])
def test_main_returns_one_and_names_the_problem_on_stderr(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], tag: str
) -> None:
    changelog = tmp_path / "CHANGELOG.md"
    changelog.write_text("## [1.9.2]\n\n## [1.9.1]\n\n- Old.\n", encoding="utf-8")
    assert M.main([tag, "--changelog", str(changelog)]) == 1
    out = capsys.readouterr()
    assert out.out == ""
    assert tag.removeprefix("v") in out.err


def test_main_returns_one_when_the_file_is_missing(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    missing = tmp_path / "nope.md"
    assert M.main(["v1.9.2", "--changelog", str(missing)]) == 1
    out = capsys.readouterr()
    assert out.out == "" and str(missing) in out.err


def test_main_reads_the_repository_from_the_environment(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    changelog = tmp_path / "CHANGELOG.md"
    changelog.write_text("## [2.0.0]\n\n" + _items(300) + "\n", encoding="utf-8")
    monkeypatch.setenv("GITHUB_REPOSITORY", "OWNER/REPO")
    assert M.main(["v2.0.0", "--changelog", str(changelog), "--max-chars", "500"]) == 0
    assert "https://github.com/OWNER/REPO/blob/v2.0.0/CHANGELOG.md" in (
        capsys.readouterr().out
    )


def test_the_script_writes_utf8_even_when_the_console_is_not(tmp_path: Path) -> None:
    """A Windows console (cp1252, GBK) or ``PYTHONIOENCODING=ascii`` must not break the text."""
    changelog = tmp_path / "CHANGELOG.md"
    text = "## [1.0.0]\n\n- Café → 中文 … done.\n"
    changelog.write_text(text, encoding="utf-8")
    done = subprocess.run(
        [sys.executable, str(SCRIPT), "v1.0.0", "--changelog", str(changelog)],
        capture_output=True,
        env={**os.environ, "PYTHONIOENCODING": "ascii"},
        check=False,
    )
    assert done.returncode == 0, done.stderr.decode("utf-8", "replace")
    assert done.stdout.decode("utf-8") == "- Café → 中文 … done.\n"
    assert done.stderr == b""


# 6. The real CHANGELOG


def test_the_changelog_has_the_sections_the_script_looks_for() -> None:
    text = CHANGELOG.read_text(encoding="utf-8")
    assert _headings(text)[0] == "Unreleased"
    assert re.fullmatch(r"\d+\.\d+\.\d+", _headings(text)[1])


def test_every_released_section_turns_into_notes() -> None:
    text = CHANGELOG.read_text(encoding="utf-8")
    released = [h for h in _headings(text) if h != "Unreleased"]
    assert len(released) > 30
    for version in released:
        notes = M.build_notes(text, f"v{version}")
        assert notes.strip(), f"{version}: the section is empty"
        assert len(notes) <= M.DEFAULT_MAX_CHARS, f"{version}: more than the limit"
        assert "## [" not in notes, f"{version}: the section runs into the next one"


def test_no_wrapped_line_is_left_in_any_section_of_the_changelog() -> None:
    """A line that goes on after a text line would break in the middle on the Release page."""
    text = CHANGELOG.read_text(encoding="utf-8")
    left: list[str] = []
    for version in _headings(text):
        try:
            notes = M.build_notes(text, version)
        except LookupError:  # an empty [Unreleased] right after a release
            assert version == "Unreleased"
            continue
        in_fence = False
        lines = notes.split("\n")
        for before, line in pairwise(lines):
            if _FENCE.match(line):
                in_fence = not in_fence
            if in_fence or not before.strip():
                continue
            if line.startswith(" ") and not _LIST_ITEM.match(line):
                left.append(f"{version}: {line.strip()[:60]}")
    assert not left, left[:5]


def test_the_notes_keep_every_word_of_the_section() -> None:
    """Only the line breaks change; no word is lost or added."""
    text = CHANGELOG.read_text(encoding="utf-8")
    for version in _headings(text)[1:6]:
        section = M.extract_section(text, version)
        assert section is not None
        assert M.build_notes(text, version).split() == section.split(), version


def test_the_command_line_prints_the_newest_release_of_the_real_changelog() -> None:
    version = _headings(CHANGELOG.read_text(encoding="utf-8"))[1]
    done = subprocess.run(
        [sys.executable, str(SCRIPT), f"v{version}"],
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    assert done.returncode == 0, done.stderr
    assert done.stderr == ""
    assert done.stdout.startswith("###") or done.stdout.startswith("-")
