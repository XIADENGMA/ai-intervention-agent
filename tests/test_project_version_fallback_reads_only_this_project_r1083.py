"""R1083: the ``pyproject.toml`` fallback of ``get_project_version()`` reads this project's file, nobody else's.

Why this exists
---------------
``web_ui.get_project_version()`` asks the installed metadata first (``importlib.metadata``), and when a copy has no
``dist-info`` (it runs from source, or it is vendored into another project's tree) it reads ``project.version``
from the ``pyproject.toml`` two directories above the module, without asking whose file that is.  A copy vendored
as ``<project>/vendor/ai_intervention_agent/`` therefore announced the version of ``<project>`` as its own, in the
page footer, in ``/api/system/health`` (``version``) and in the ``aiia_build_info`` metric: the same hole as the
git commit of R1081, with less to lose, a wrong label.  The regex that reads the file when it cannot be parsed
took the first ``version = "..."`` anywhere in the text, so ``target-version = "py311"`` of a ``[tool.ruff]`` table
or the ``version`` of ``[tool.commitizen]`` could be taken for the version.

What this module pins
---------------------
* a copy next to a ``pyproject.toml`` of another project reports ``unknown``, not that project's version, for a
  file that parses and for one that does not; a file with no project name, a name that is not text, a name that
  only contains this project's, or no ``[project]`` table is not this project's either;
* this project's file is found under any spelling of its name (case and ``-`` ``_`` ``.`` do not matter, as for
  pip), by the parser and, when the file cannot be parsed, by the regex, which reads whole lines of the
  ``[project]`` table only;
* the installed metadata still comes first, whatever file sits next to the copy;
* the helper that decides whose name it is compares the way pip does.

That this checkout gets its own version from its own ``pyproject.toml`` is pinned by
``test_bug3_project_version_resolution.py``.

Pattern: runtime contract (``get_project_version`` called from layouts built in temporary directories).
"""

from __future__ import annotations

from importlib.metadata import PackageNotFoundError
from pathlib import Path

import pytest

from ai_intervention_agent import process_meta, web_ui

OURS = '[project]\nname = "{name}"\nversion = "3.2.1"\n'
FOREIGN = '[project]\nname = "someone-elses-app"\nversion = "7.7.7"\n'
# ``oops =`` has no value, so ``tomllib`` refuses the file and the regex has to read it.  Tables with a name and
# a version of their own come before and after ``[project]``: neither is the project's.
UNPARSABLE_PREFIX = (
    '[tool.ruff]\ntarget-version = "py311"\n'
    '[tool.bump]\nname = "someone-elses-app"\nversion = "0.0.0"\n'
    "[tool.broken]\noops =\n"
)
UNPARSABLE_SUFFIX = '[tool.commitizen]\nname = "someone-elses-app"\nversion = "0.0.1"\n'


@pytest.fixture(autouse=True)
def fresh_cache():
    web_ui.get_project_version.cache_clear()
    yield
    web_ui.get_project_version.cache_clear()


@pytest.fixture
def no_dist_info(monkeypatch: pytest.MonkeyPatch) -> None:
    def missing(name: str) -> str:
        raise PackageNotFoundError(name)

    monkeypatch.setattr("importlib.metadata.version", missing)


def version_next_to(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    pyproject: str,
    *,
    place: str = "vendor/ai_intervention_agent",
) -> str:
    """What the fallback answers for a copy at ``tmp_path/place`` when ``tmp_path/pyproject.toml`` says ``pyproject``."""
    (tmp_path / "pyproject.toml").write_text(pyproject, encoding="utf-8")
    monkeypatch.setattr(web_ui, "__file__", str(tmp_path / place / "web_ui.py"))
    web_ui.get_project_version.cache_clear()
    return web_ui.get_project_version()


def unparsable(project_table: str) -> str:
    """A ``pyproject.toml`` that ``tomllib`` refuses, with ``project_table`` as its ``[project]`` table."""
    return UNPARSABLE_PREFIX + project_table + UNPARSABLE_SUFFIX


@pytest.mark.usefixtures("no_dist_info")
class TestAnotherProjectsFileIsNotRead:
    def test_a_parsable_file_of_another_project(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        assert version_next_to(monkeypatch, tmp_path, FOREIGN) == "unknown"

    def test_an_unparsable_file_of_another_project(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        text = unparsable('[project]\nname = "someone-elses-app"\nversion = "7.7.7"\n')
        assert version_next_to(monkeypatch, tmp_path, text) == "unknown"

    @pytest.mark.parametrize(
        "text",
        [
            '[project]\nversion = "7.7.7"\n',
            '[project]\nname = 5\nversion = "7.7.7"\n',
            '[project]\nname = ""\nversion = "7.7.7"\n',
            '[project]\nname = "ai-intervention-agent-extras"\nversion = "7.7.7"\n',
            '[tool.other]\nname = "ai-intervention-agent"\nversion = "7.7.7"\n',
            'project = "not a table"\n',
            "",
        ],
    )
    def test_a_file_that_does_not_name_this_project(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path, text: str
    ) -> None:
        assert version_next_to(monkeypatch, tmp_path, text) == "unknown"

    @pytest.mark.parametrize(
        "project_table",
        [
            '[project]\nversion = "7.7.7"\n',
            '[project]\nnickname = "ai-intervention-agent"\nname = "someone-elses-app"\nversion = "7.7.7"\n',
            '[project]\nname = "ai-intervention-agent-extras"\nversion = "7.7.7"\n',
            '[tool.other]\nname = "ai-intervention-agent"\nversion = "7.7.7"\n',
            "",
        ],
    )
    def test_an_unparsable_file_that_does_not_name_this_project(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path, project_table: str
    ) -> None:
        text = unparsable(project_table)
        assert version_next_to(monkeypatch, tmp_path, text) == "unknown"


@pytest.mark.usefixtures("no_dist_info")
class TestThisProjectsFileIsRead:
    @pytest.mark.parametrize(
        "name",
        ["ai-intervention-agent", "AI_Intervention.Agent", "ai_intervention_agent"],
    )
    @pytest.mark.parametrize(
        "place", ["src/ai_intervention_agent", "vendor/ai_intervention_agent"]
    )
    def test_under_any_spelling_of_its_name(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path, name: str, place: str
    ) -> None:
        text = OURS.format(name=name)
        assert version_next_to(monkeypatch, tmp_path, text, place=place) == "3.2.1"

    def test_a_project_written_as_an_inline_table(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        text = 'project = { name = "ai-intervention-agent", version = "2.0.0" }\n'
        assert version_next_to(monkeypatch, tmp_path, text) == "2.0.0"

    def test_a_version_that_is_not_text_is_made_text(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        text = '[project]\nname = "ai-intervention-agent"\nversion = 3\n'
        assert version_next_to(monkeypatch, tmp_path, text) == "3"

    @pytest.mark.parametrize(
        "project_table",
        [
            '[project]\nname = "ai-intervention-agent"\nversion = "4.5.6"\n',
            "[project]\nversion = '4.5.6'\nname = 'AI_Intervention.Agent'\n",
            '[ project ]  # the project\nname="ai-intervention-agent"\nversion="4.5.6"\n',
            '[project]\ndescription = "x"\nname = "ai-intervention-agent"\nversion = "4.5.6"\n',
            '[project]\nrequires-version = "0.0.9"\nname = "ai-intervention-agent"\nversion = "4.5.6"\n',
        ],
    )
    def test_an_unparsable_file_is_read_by_the_project_table_only(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path, project_table: str
    ) -> None:
        # ``target-version`` of ``[tool.ruff]`` comes first and the ``version`` of ``[tool.commitizen]`` last:
        # neither is the project's.
        text = unparsable(project_table)
        assert version_next_to(monkeypatch, tmp_path, text) == "4.5.6"

    def test_an_unparsable_project_table_without_a_version(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        text = unparsable('[project]\nname = "ai-intervention-agent"\n')
        assert version_next_to(monkeypatch, tmp_path, text) == "unknown"


class TestTheOrderOfTheSources:
    def test_the_installed_metadata_comes_first(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        monkeypatch.setattr("importlib.metadata.version", lambda name: "9.9.9")
        assert version_next_to(monkeypatch, tmp_path, FOREIGN) == "9.9.9"


class TestWhoseNameItIs:
    @pytest.mark.parametrize(
        "name",
        [
            "ai-intervention-agent",
            "AI-INTERVENTION-AGENT",
            "ai_intervention_agent",
            "ai.intervention.agent",
            "Ai__Intervention--Agent",
        ],
    )
    def test_this_project_under_every_spelling_pip_accepts(self, name: str) -> None:
        assert process_meta.is_this_project(name) is True

    @pytest.mark.parametrize(
        "name",
        [
            "ai-intervention-agent-extras",
            "my-ai-intervention-agent",
            "ai intervention agent",
            "aiinterventionagent",
            "",
            None,
            5,
            ["ai-intervention-agent"],
        ],
    )
    def test_nothing_else(self, name: object) -> None:
        assert process_meta.is_this_project(name) is False
