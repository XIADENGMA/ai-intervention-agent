"""R1076 — the docs name what the repository has, not what it had.

Why this exists
---------------
A reading of the files under ``.github/`` and of a few pages under ``docs/`` found statements that
had been true once and were not any more:

* ``SECURITY.md`` told reporters that ``1.6.x`` is the supported line (the project is at 1.9) and
  named ``make run`` as the default deployment (the Makefile has no such target);
* ``CONTRIBUTING.md`` said the authoritative Node version is ``engines.node`` of the extension's
  ``package.json`` (it has no such key; CI pins Node 24 in its workflows);
* the pull-request templates, ``docs/i18n.md``, ``docs/perf-mcp-cold-start.md`` and
  ``scripts/README.md`` listed the locales as ``en`` and ``zh-CN``, and ``docs/i18n.md``'s
  "adding a string" steps never said that ``zh-TW`` is derived from ``zh-CN`` by a script, so a
  contributor who followed them shipped a key that Traditional Chinese users saw in English.

Nothing checked any of it: the existing documentation tests cover ``docs/`` and the code, and the
files under ``.github/`` sit in a hidden directory that most scans skip.

What this module pins (facts, not wording)
------------------------------------------
* every ``make <target>`` that a Markdown page names is a target of the Makefile;
* where ``SECURITY.md`` names a fixed ``M.m.x`` line as supported, it is the current minor of
  ``pyproject.toml``, and a ``< M.m`` end-of-life row leaves no minor unlisted (a version-agnostic
  table, as it is today, never goes stale and passes);
* ``CONTRIBUTING.md`` names the Node major that the workflows use, and does not point at an
  ``engines.node`` that no ``package.json`` declares;
* each place that lists the shipped locales lists exactly the ones in
  ``static/locales/*.json`` (``_pseudo`` where the sentence is about the parity gate), and the
  "adding a string" steps of ``docs/i18n.md`` name the script that derives ``zh-TW``.

The scanners themselves are tested on small samples, so that a pin that matches nothing cannot pass
unnoticed.

Pattern: A (documentation vs. repository facts).
"""

from __future__ import annotations

import json
import re
import tomllib
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
GITHUB = REPO_ROOT / ".github"
DOCS = REPO_ROOT / "docs"
LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"

# Where the pages that tell a reader what to type live.  ``docs/code-reviews/`` is the record of past
# reviews and ``docs/api*/`` is generated; neither instructs anyone.
_MARKDOWN_GLOBS = (
    "*.md",
    ".github/**/*.md",
    "docs/*.md",
    "scripts/*.md",
    "packages/vscode/*.md",
)

# A command that the changelog names is one it records (often one that is gone), and the catalogue of
# invariant tests quotes the mistakes its tests lock: neither is an instruction, so neither is read.
_NOT_INSTRUCTIONS = ("CHANGELOG", "contributor-guide-invariant-tests")

_MAKE_IN_CODE_SPAN = re.compile(r"`make\s+(?:-\w+\s+)*([a-z][\w-]*)")
_MAKE_AT_LINE_START = re.compile(
    r"^\s*(?:\$\s*)?make\s+(?:-\w+\s+)*([a-z][\w-]*)", re.M
)


def _markdown_pages() -> list[Path]:
    pages: set[Path] = set()
    for pattern in _MARKDOWN_GLOBS:
        pages.update(REPO_ROOT.glob(pattern))
    return sorted(
        page
        for page in pages
        if not any(skipped in page.name for skipped in _NOT_INSTRUCTIONS)
    )


def _makefile_targets() -> set[str]:
    text = (REPO_ROOT / "Makefile").read_text(encoding="utf-8")
    return set(re.findall(r"^([a-z][\w-]*):", text, re.M))


def _make_targets_named(text: str) -> set[str]:
    """The targets a page tells the reader to run: ``make x`` in a code span or opening a line."""
    return set(_MAKE_IN_CODE_SPAN.findall(text)) | set(
        _MAKE_AT_LINE_START.findall(text)
    )


def _shipped_locales() -> set[str]:
    return {path.stem for path in LOCALES.glob("*.json")}


def _locale_tokens(text: str) -> set[str]:
    """Locale codes written in backticks or single quotes: ``en``, ``zh-CN``, ``_pseudo``, ``ja``...

    Code-shaped on purpose (two or three letters, an optional region), so that a locale the repository
    does not ship is read too, and a path or a command in the same sentence is not.
    """
    code = r"_?pseudo|[a-z]{2,3}(?:-[A-Za-z0-9]{2,8})*"
    return set(re.findall(rf"[`']({code})[`']", text))


def _current_minor() -> tuple[int, int]:
    version = tomllib.loads((REPO_ROOT / "pyproject.toml").read_text("utf-8"))[
        "project"
    ]["version"]
    major, minor = version.split(".")[:2]
    return int(major), int(minor)


def _support_table_problems(table: str, current: tuple[int, int]) -> list[str]:
    """What is stale in a supported-versions table, given the current ``(major, minor)``."""
    problems: list[str] = []
    rows = re.findall(r"^\|\s*([^|]+?)\s*\|\s*([^|]+?)\s*\|\s*$", table, re.M)
    rows = [(version, status) for version, status in rows if not set(version) <= {"-"}]
    rows = [row for row in rows if row[0].lower() not in {"version", "版本"}]
    for version, status in rows:
        fixed = re.fullmatch(r"(\d+)\.(\d+)\.x", version)
        below = re.fullmatch(r"<\s*(\d+)\.(\d+)", version)
        if fixed and "✅" in status and (int(fixed[1]), int(fixed[2])) != current:
            problems.append(
                f"{version} is called supported, the current minor is {current}"
            )
        if below and (int(below[1]), int(below[2])) != current:
            problems.append(
                f"'{version}' leaves a minor between it and {current} unlisted"
            )
    if not any("✅" in status for _, status in rows):
        problems.append("no row says which version is supported")
    return problems


def _section(text: str, heading: str) -> str:
    """The body under ``heading`` (a Markdown heading line) up to the next heading."""
    body = re.search(
        rf"^{re.escape(heading)}[^\n]*\n(.*?)(?=^#{{1,3}} |\Z)", text, re.M | re.DOTALL
    )
    assert body, f"the page has no section {heading!r}"
    return body.group(1)


class TestEveryMakeCommandTheDocsNameIsATarget:
    """``make run`` stayed in SECURITY.md after the target it named was gone."""

    def test_the_pages_that_instruct_are_the_pages_read(self):
        """Every kind of page a contributor or a reporter reads is in, the two records of history are out."""
        read = {str(page.relative_to(REPO_ROOT)) for page in _markdown_pages()}
        assert {
            "README.md",
            ".github/SECURITY.md",
            ".github/CONTRIBUTING.md",
            ".github/PULL_REQUEST_TEMPLATE.md",
            "docs/workflow.md",
            "docs/i18n.md",
            "scripts/README.md",
            "packages/vscode/README.md",
        } <= read
        assert not {"CHANGELOG.md", "docs/contributor-guide-invariant-tests.md"} & read

    def test_pages_name_make_targets_at_all(self):
        """The scan is not vacuous: it sees the commands the contributor docs really give."""
        named = set().union(
            *(
                _make_targets_named(page.read_text(encoding="utf-8"))
                for page in _markdown_pages()
            )
        )
        assert {"ci", "vscode-check", "docs-check"} <= named

    def test_every_named_target_exists(self):
        targets = _makefile_targets()
        missing: dict[str, list[str]] = {}
        for page in _markdown_pages():
            absent = _make_targets_named(page.read_text(encoding="utf-8")) - targets
            if absent:
                missing[str(page.relative_to(REPO_ROOT))] = sorted(absent)
        assert not missing, f"pages name make targets the Makefile has not: {missing}"

    def test_the_security_policy_names_no_make_run(self):
        """The named case, in both languages: the default deployment is ``uvx``."""
        for name in ("SECURITY.md", "SECURITY.zh-CN.md"):
            assert "run" not in _make_targets_named(
                (GITHUB / name).read_text(encoding="utf-8")
            ), name


class TestTheSupportTableOfTheSecurityPolicyIsNotStale:
    PAGES = (
        ("SECURITY.md", "## Supported versions"),
        ("SECURITY.zh-CN.md", "## 支持的版本"),
    )

    @pytest.mark.parametrize(("name", "heading"), PAGES, ids=["en", "zh-CN"])
    def test_the_table_is_true_of_the_current_version(self, name, heading):
        text = (GITHUB / name).read_text(encoding="utf-8")
        table = _section(text, heading)
        assert _support_table_problems(table, _current_minor()) == []

    def test_a_table_that_names_an_old_line_is_caught(self):
        stale = "| Version | Status |\n| --- | --- |\n| 1.6.x | ✅ Supported |\n| < 1.6 | ❌ EOL |"
        assert _support_table_problems(stale, (1, 9))

    def test_a_supported_old_line_alone_is_caught(self):
        only = "| Version | Status |\n| --- | --- |\n| 1.6.x | ✅ Supported |"
        assert _support_table_problems(only, (1, 9))

    def test_a_current_table_is_not_flagged(self):
        current = "| Version | Status |\n| --- | --- |\n| 1.9.x | ✅ Supported |\n| < 1.9 | ❌ EOL |"
        assert _support_table_problems(current, (1, 9)) == []

    def test_a_gap_between_the_rows_is_caught(self):
        gap = "| Version | Status |\n| --- | --- |\n| 1.9.x | ✅ Supported |\n| < 1.6 | ❌ EOL |"
        assert _support_table_problems(gap, (1, 9))

    def test_a_table_without_a_version_is_fine_but_needs_a_supported_row(self):
        agnostic = "| Version | Status |\n| --- | --- |\n| The latest minor | ✅ Supported |\n| Older | ❌ EOL |"
        assert _support_table_problems(agnostic, (1, 9)) == []
        assert _support_table_problems("| Version | Status |\n| --- | --- |", (1, 9))


class TestContributingNamesTheNodeVersionCiUses:
    PAGES = ("CONTRIBUTING.md", "CONTRIBUTING.zh-CN.md")

    @staticmethod
    def _ci_node_majors() -> set[str]:
        majors: set[str] = set()
        for workflow in sorted((GITHUB / "workflows").glob("*.y*ml")):
            majors.update(
                re.findall(
                    r"node-version:\s*[\"']?(\d+)", workflow.read_text(encoding="utf-8")
                )
            )
        return majors

    def test_the_workflows_agree_on_one_node_major(self):
        """Otherwise no single sentence in CONTRIBUTING could be true."""
        assert len(self._ci_node_majors()) == 1, self._ci_node_majors()

    @pytest.mark.parametrize("name", PAGES, ids=["en", "zh-CN"])
    def test_every_node_major_the_page_names_is_that_one(self, name):
        (major,) = self._ci_node_majors()
        text = (GITHUB / name).read_text(encoding="utf-8")
        named = set(re.findall(r"Node (\d+)", text))
        assert named == {major}, (
            f"{name} names Node {sorted(named)}, CI uses Node {major}"
        )

    @pytest.mark.parametrize("name", PAGES, ids=["en", "zh-CN"])
    def test_the_page_does_not_cite_an_engines_node_nobody_declares(self, name):
        declared = any(
            "node" in json.loads(path.read_text(encoding="utf-8")).get("engines", {})
            for path in (
                REPO_ROOT / "package.json",
                REPO_ROOT / "packages/vscode/package.json",
            )
            if path.exists()
        )
        text = (GITHUB / name).read_text(encoding="utf-8")
        assert declared or "engines.node" not in text


class TestEveryPlaceThatListsTheLocalesListsTheShippedOnes:
    def test_the_reference_set_is_the_set_the_extension_has_too(self):
        """The pins below take the Web UI's locale files as the shipped set; the extension's agree."""
        host = {
            path.stem
            for path in (REPO_ROOT / "packages" / "vscode" / "locales").glob("*.json")
        }
        assert host == _shipped_locales()

    def test_the_i18n_guide_lists_the_supported_languages(self):
        text = (DOCS / "i18n.md").read_text(encoding="utf-8")
        sentence = re.search(r"Supported languages today:(.*?)\n\n", text, re.DOTALL)
        assert sentence, "docs/i18n.md no longer says which languages are supported"
        assert _locale_tokens(sentence.group(1)) - {"pseudo"} == _shipped_locales()

    def test_the_i18n_guide_lists_the_languages_of_the_dropdown(self):
        text = (DOCS / "i18n.md").read_text(encoding="utf-8")
        dropdown = re.search(r"language\s+dropdown \(([^)]*)\)", text)
        assert dropdown, "docs/i18n.md no longer describes the language dropdown"
        assert _locale_tokens(dropdown.group(1)) == _shipped_locales()

    def test_the_adding_a_string_steps_name_the_zh_tw_generator(self):
        text = (DOCS / "i18n.md").read_text(encoding="utf-8")
        steps = _section(text, "## Adding a new user-facing string")
        assert "scripts/gen_zhtw_from_zhcn.py" in steps
        assert (REPO_ROOT / "scripts" / "gen_zhtw_from_zhcn.py").exists()

    @pytest.mark.parametrize(
        ("name", "pattern"),
        [
            ("PULL_REQUEST_TEMPLATE.md", r"aligned across every locale \(([^)]*)\)"),
            ("PULL_REQUEST_TEMPLATE.zh-CN.md", r"在所有 locale 对齐（([^）]*)）"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_pull_request_templates_list_every_locale_of_the_parity_check(
        self, name, pattern
    ):
        text = (GITHUB / name).read_text(encoding="utf-8")
        listed = re.search(pattern, text)
        assert listed, f"{name} no longer lists the locales a change must align"
        assert _locale_tokens(listed.group(1)) == _shipped_locales() | {"_pseudo"}

    @pytest.mark.parametrize(
        "name",
        ["perf-mcp-cold-start.md", "perf-mcp-cold-start.zh-CN.md"],
        ids=["en", "zh-CN"],
    )
    def test_the_cold_start_page_lists_the_languages_that_are_inlined(self, name):
        text = (DOCS / name).read_text(encoding="utf-8")
        listed = re.search(r"language ∈ \{([^}]*)\}", text)
        assert listed, (
            f"{name} no longer says for which languages the locale is inlined"
        )
        assert _locale_tokens(listed.group(1)) == _shipped_locales()

    def test_the_scripts_readme_lists_the_locales_the_parity_gate_compares(self):
        text = (REPO_ROOT / "scripts" / "README.md").read_text(encoding="utf-8")
        listed = re.search(r"must match across\s+(.*?)\.\n", text, re.DOTALL)
        assert listed, "scripts/README.md no longer says what the parity gate compares"
        assert _locale_tokens(listed.group(1)) == _shipped_locales() | {"_pseudo"}


class TestTheScannersTellTheDifference:
    """A pin that matches nothing passes for the wrong reason; these show that these ones match."""

    def test_make_in_prose_is_not_a_command(self):
        text = "Make sure it works; we make it so.\nRun `make ci` and\n\n```bash\nmake docs-check\n$ make -j2 lint\n```\n"
        assert _make_targets_named(text) == {"ci", "docs-check", "lint"}

    def test_locale_tokens_read_backticks_and_quotes(self):
        assert _locale_tokens("(`en`, `zh-CN`, `_pseudo`)") == {
            "en",
            "zh-CN",
            "_pseudo",
        }
        assert _locale_tokens("{'en', 'zh-CN', 'zh-TW'}") == {"en", "zh-CN", "zh-TW"}

    def test_locale_tokens_read_a_locale_that_is_not_shipped_but_not_a_path_or_a_word(
        self,
    ):
        sentence = "`en` and `ja`, not `scripts/gen.py`, `make`, `auto` or `zh_CN.json`"
        assert _locale_tokens(sentence) == {"en", "ja"}
