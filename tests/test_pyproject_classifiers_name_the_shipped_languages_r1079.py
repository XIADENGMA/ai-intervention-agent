"""Package metadata must name every language the Web UI ships.

The ``Natural Language ::`` trove classifiers of ``packaging/pypi/pyproject.toml`` (the metadata of
the wheel on PyPI) must match ``src/ai_intervention_agent/static/locales``. Each shipped locale has
a row in this module's table and no extra classifier may name a locale that is not shipped.
Classifier strings must match ``trove-classifiers`` exactly or PyPI upload fails. The root
``pyproject.toml`` describes the Python tools only and carries no classifiers.
"""

from __future__ import annotations

import tomllib
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
RECIPE = REPO_ROOT / "packaging" / "pypi" / "pyproject.toml"
LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
PREFIX = "Natural Language :: "

CLASSIFIER_OF = {
    "en": "Natural Language :: English",
    "zh-CN": "Natural Language :: Chinese (Simplified)",
    "zh-TW": "Natural Language :: Chinese (Traditional)",
}


def _shipped_locales() -> list[str]:
    """The locales the Web UI ships: ``en.json``, ``zh-CN.json``, ... (not the ``_pseudo`` directory)."""
    return sorted(
        path.stem for path in LOCALES.glob("*.json") if not path.name.startswith("_")
    )


def _metadata_languages() -> list[str]:
    with RECIPE.open("rb") as handle:
        classifiers = tomllib.load(handle)["project"]["classifiers"]
    return [c for c in classifiers if c.startswith(PREFIX)]


def _problems(
    shipped: list[str], listed: list[str], table: dict[str, str]
) -> list[str]:
    problems = []
    for locale in shipped:
        if locale not in table:
            problems.append(f"locale {locale!r} ships but has no row in CLASSIFIER_OF")
        elif table[locale] not in listed:
            problems.append(
                f"{table[locale]!r} is not a classifier of packaging/pypi/pyproject.toml ({locale!r} ships)"
            )
    wanted = {table[locale] for locale in shipped if locale in table}
    for classifier in listed:
        if classifier not in wanted:
            problems.append(
                f"{classifier!r} is a classifier of packaging/pypi/pyproject.toml but no shipped locale has it"
            )
    return problems


class TestTheScannerTellsTheDifference:
    ALL = list(CLASSIFIER_OF.values())

    def test_matching_metadata_has_no_problem(self) -> None:
        assert _problems(list(CLASSIFIER_OF), self.ALL, CLASSIFIER_OF) == []

    def test_a_missing_language_is_found(self) -> None:
        listed = [c for c in self.ALL if "Traditional" not in c]
        problems = _problems(list(CLASSIFIER_OF), listed, CLASSIFIER_OF)
        assert len(problems) == 1 and "Chinese (Traditional)" in problems[0]

    def test_an_extra_language_is_found(self) -> None:
        listed = [*self.ALL, "Natural Language :: Japanese"]
        problems = _problems(list(CLASSIFIER_OF), listed, CLASSIFIER_OF)
        assert len(problems) == 1 and "Japanese" in problems[0]

    def test_a_locale_without_a_row_is_found(self) -> None:
        problems = _problems(
            ["en", "ja"], ["Natural Language :: English"], CLASSIFIER_OF
        )
        assert len(problems) == 1 and "'ja'" in problems[0]

    def test_the_locales_are_the_json_files_and_not_their_copies_or_the_pseudo_one(
        self,
    ) -> None:
        shipped = _shipped_locales()
        assert "en" in shipped
        assert all(not name.startswith("_") and "." not in name for name in shipped)


class TestTheMetadataNamesTheShippedLanguages:
    def test_the_classifiers_are_the_languages_the_web_ui_ships(self) -> None:
        problems = _problems(_shipped_locales(), _metadata_languages(), CLASSIFIER_OF)
        assert problems == [], "\n".join(problems)

    def test_the_table_has_a_row_for_each_shipped_locale_and_for_no_other(
        self,
    ) -> None:
        assert sorted(CLASSIFIER_OF) == _shipped_locales(), (
            "a locale was added or removed: change CLASSIFIER_OF and the Natural Language "
            "classifiers of packaging/pypi/pyproject.toml together"
        )
