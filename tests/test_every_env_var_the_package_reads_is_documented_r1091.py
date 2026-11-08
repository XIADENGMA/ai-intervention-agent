"""R1091: every environment variable the package reads is named on the configuration pages, and only those.

``docs/configuration.md`` and ``docs/configuration.zh-CN.md`` are where a user looks up "which variable
do I set". Until R1091 two of the variables the package reads were on neither page:

* ``AI_AGENT_ENABLE_SWAGGER`` turns on the Swagger UI at ``/apidocs/``. The only place that said so was the
  page the Web UI serves at ``/apidocs/`` while the switch is off, which a user reaches by trying the
  address, and the generated API page of the Chinese docs;
* ``AIIA_BUILD_ID`` is echoed as ``build_id`` by ``GET /api/capabilities``. Its description claimed the value
  was "the git short SHA", which nothing in the code computes; it is whatever the variable holds.

Nothing noticed, because no test asks the question "is this variable written down?" in that direction.
The pages are checked one way by other guards (a documented name must exist, a documented key must be in
the template); this file closes the other way and keeps both ways in one place.

The rule, for the three prefixes the project owns (``AI_INTERVENTION_AGENT_``, ``AIIA_``, ``AI_AGENT_``):

* a name the package spells out as a whole string literal (every ``os.environ.get("NAME")``, every module
  constant holding a name, ...) appears on both pages;
* a name either page spells out is a name the package knows (a renamed or dropped variable cannot stay
  in the docs);
* the two pages name the same variables.

Names the platform owns (``XDG_CONFIG_HOME``, ``APPDATA``, ``COMSPEC``, ``UVX_PROJECT``) and the WSGI
environ keys of a request are out of scope: they are not the project's to define.
"""

from __future__ import annotations

import ast
import re
from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parent.parent
PACKAGE = REPO / "src" / "ai_intervention_agent"
PAGES = ("docs/configuration.md", "docs/configuration.zh-CN.md")

#: the prefixes the project owns; a name is the whole literal, so a sentence that mentions one is not one
NAME = re.compile(r"(?:AI_INTERVENTION_AGENT|AIIA|AI_AGENT)_[A-Z0-9_]*[A-Z0-9]")

#: a name as it is written in prose: "AI_INTERVENTION_AGENT_WEB_UI_*" is a family, not a variable
IN_PROSE = re.compile(
    r"\b(?:AI_INTERVENTION_AGENT|AIIA|AI_AGENT)_[A-Z0-9_]*[A-Z0-9](?![A-Z0-9_*])"
)


def names_in(source: str) -> set[str]:
    """Return the project's environment variable names that ``source`` spells out as whole string literals."""
    found: set[str] = set()
    for node in ast.walk(ast.parse(source)):
        if (
            isinstance(node, ast.Constant)
            and isinstance(node.value, str)
            and NAME.fullmatch(node.value)
        ):
            found.add(node.value)
    return found


def names_read_by_the_package() -> dict[str, list[str]]:
    """Map each name the package spells out to the files that spell it."""
    where: dict[str, list[str]] = {}
    for path in sorted(PACKAGE.rglob("*.py")):
        for name in names_in(path.read_text(encoding="utf-8")):
            where.setdefault(name, []).append(str(path.relative_to(REPO)))
    return where


def names_on_the_page(text: str) -> set[str]:
    """Return the names a page writes out as variables (not the ``PREFIX_*`` families)."""
    return set(IN_PROSE.findall(text))


def undocumented(read: dict[str, list[str]], text: str) -> list[str]:
    """Return the names of ``read`` that ``text`` never mentions."""
    return sorted(name for name in read if name not in text)


def unknown(read: dict[str, list[str]], text: str) -> list[str]:
    """Return the names ``text`` writes out that ``read`` does not hold."""
    return sorted(names_on_the_page(text) - set(read))


READ = names_read_by_the_package()
TEXT = {page: (REPO / page).read_text(encoding="utf-8") for page in PAGES}


class TestTheScanSeesTheVariables:
    def test_it_finds_the_variables_a_user_sets(self) -> None:
        assert {
            "AI_INTERVENTION_AGENT_CONFIG_FILE",
            "AI_INTERVENTION_AGENT_WEB_UI_PORT",
            "AI_INTERVENTION_AGENT_LOG_LEVEL",
            "AIIA_SSE_SCHEMA_VALIDATE",
            "AI_AGENT_ENABLE_SWAGGER",
            "AIIA_BUILD_ID",
        } <= set(READ), sorted(READ)

    def test_it_reads_the_whole_package_not_one_file(self) -> None:
        files = {path for paths in READ.values() for path in paths}
        assert len(files) >= 6, sorted(files)


class TestEveryVariableIsWrittenDown:
    @pytest.mark.parametrize("page", PAGES)
    def test_the_page_names_every_variable_the_package_reads(self, page: str) -> None:
        missing = undocumented(READ, TEXT[page])
        assert not missing, (
            f"{page} does not mention these environment variables, which the package reads: "
            + "; ".join(f"{name} ({', '.join(READ[name])})" for name in missing)
            + " — add them to the 'Ops / debug env vars' section (or the table that fits)."
        )

    @pytest.mark.parametrize("page", PAGES)
    def test_the_page_names_no_variable_the_package_does_not_know(
        self, page: str
    ) -> None:
        extra = unknown(READ, TEXT[page])
        assert not extra, (
            f"{page} writes out these variables, which no string literal of the package spells: "
            f"{extra} — a renamed or dropped variable must leave the docs too."
        )

    def test_the_two_pages_name_the_same_variables(self) -> None:
        english, chinese = (names_on_the_page(TEXT[page]) for page in PAGES)
        assert english == chinese, (
            f"only on {PAGES[0]}: {sorted(english - chinese)}; "
            f"only on {PAGES[1]}: {sorted(chinese - english)}"
        )


class TestTheScanUnderstandsTheShapes:
    def test_a_name_in_a_call_or_a_constant_counts(self) -> None:
        source = (
            "import os\n"
            'ENV = "AIIA_ONE"\n'
            'x = os.environ.get("AI_AGENT_TWO", "")\n'
            'y = os.getenv("AI_INTERVENTION_AGENT_THREE")\n'
        )
        assert names_in(source) == {
            "AIIA_ONE",
            "AI_AGENT_TWO",
            "AI_INTERVENTION_AGENT_THREE",
        }

    def test_a_sentence_that_mentions_a_name_does_not_count(self) -> None:
        source = (
            '"""Set AIIA_DOCSTRING to 1."""\n'
            'MSG = "see AIIA_IN_A_SENTENCE for details"\n'
            'FAMILY = "AI_INTERVENTION_AGENT_WEB_UI_*"\n'
            'LOWER = "aiia_metric_total"\n'
            'OTHER = "UVX_PROJECT"\n'
            'MIXED = "AIIA_x"\n'
            'BARE = "AIIA_"\n'
        )
        assert names_in(source) == set()

    def test_the_prose_scan_reads_names_but_not_families(self) -> None:
        text = (
            "Set `AIIA_BUILD_ID` or AI_AGENT_ENABLE_SWAGGER=1; the "
            "`AI_INTERVENTION_AGENT_WEB_UI_*` family is separate, and AIIA_ alone is a prefix."
        )
        assert names_on_the_page(text) == {"AIIA_BUILD_ID", "AI_AGENT_ENABLE_SWAGGER"}


class TestTheCheckerFlagsWhatIsWrong:
    READ_ONE = {"AIIA_ONE": ["src/ai_intervention_agent/a.py"]}

    def test_a_variable_the_page_lacks_is_flagged(self) -> None:
        assert undocumented(self.READ_ONE, "no variables here") == ["AIIA_ONE"]
        assert undocumented(self.READ_ONE, "mentions `AIIA_ONE` fine") == []

    def test_a_variable_the_package_lacks_is_flagged(self) -> None:
        assert unknown(self.READ_ONE, "`AIIA_ONE` and `AIIA_TWO`") == ["AIIA_TWO"]
        assert unknown(self.READ_ONE, "`AIIA_ONE` only") == []
