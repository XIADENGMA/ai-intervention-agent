"""VS Code host status bar tooltip task counts use ``hostT`` locale keys.

``buildStatusBarTooltip`` must resolve ``statusBar.active``, ``statusBar.pending``, and
``statusBar.total`` in every host locale. Runtime behaviour is covered by the Mocha host test;
this module pins locale files and ``CHAR_MAP_v2`` for plain ``pytest`` runs.
"""

from __future__ import annotations

import importlib.util
import json
import re
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
GENERATOR = REPO_ROOT / "scripts" / "gen_zhtw_from_zhcn.py"
VSCODE = REPO_ROOT / "packages" / "vscode"
EXTENSION_TS = VSCODE / "extension.ts"
LOCALES = VSCODE / "locales"
KEYS_TYPE = VSCODE / "i18n-keys.d.ts"
HOST_TEST = VSCODE / "test" / "host-status-bar-tooltip.test.js"

COUNT_KEYS = ("active", "pending", "total")
LOCALE_FILES = {
    "en": LOCALES / "en.json",
    "zh-CN": LOCALES / "zh-CN.json",
    "zh-TW": LOCALES / "zh-TW.json",
    "pseudo": LOCALES / "_pseudo" / "pseudo.json",
}
ENGLISH_LABELS = {"active": "Active", "pending": "Pending", "total": "Total"}


def status_bar_labels(name: str) -> dict[str, object]:
    data = json.loads(LOCALE_FILES[name].read_text(encoding="utf-8"))
    section = data["statusBar"]
    assert isinstance(section, dict)
    return section


def tooltip_builder() -> str:
    """The source of ``buildStatusBarTooltip``, up to the next top-level helper of the host."""
    source = EXTENSION_TS.read_text(encoding="utf-8")
    start = source.index("const buildStatusBarTooltip = ")
    end = source.index("const applyStatusBarPresentation = ", start)
    return source[start:end]


@pytest.mark.parametrize("name", list(LOCALE_FILES))
def test_every_host_locale_labels_the_three_counts(name: str) -> None:
    labels = status_bar_labels(name)
    for key in COUNT_KEYS:
        value = labels.get(key)
        assert isinstance(value, str) and value.strip(), (
            f"{name}: statusBar.{key} is missing or empty"
        )


def test_the_english_labels_are_the_words_the_code_used_to_hold() -> None:
    labels = status_bar_labels("en")
    assert {key: labels[key] for key in COUNT_KEYS} == ENGLISH_LABELS


@pytest.mark.parametrize("name", ["zh-CN", "zh-TW"])
def test_the_chinese_labels_are_chinese_not_the_english_words(name: str) -> None:
    labels = status_bar_labels(name)
    for key in COUNT_KEYS:
        value = labels[key]
        assert isinstance(value, str)
        assert not re.search(r"[A-Za-z]", value), (
            f"{name}: statusBar.{key} still has Latin letters: {value!r}"
        )
        assert re.search(r"[\u4e00-\u9fff]", value), (
            f"{name}: statusBar.{key} has no Chinese text: {value!r}"
        )


def test_the_traditional_labels_use_traditional_characters() -> None:
    """The first draft of the derived zh-TW text kept the simplified 进；nothing else catches one character."""
    traditional = status_bar_labels("zh-TW")
    assert traditional["active"] == "進行中"


def test_the_generator_makes_the_shipped_traditional_labels_of_the_simplified_ones(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """``进`` was missing from ``CHAR_MAP_v2`` (only the word ``进度`` was there), so a fresh derivation of
    ``进行中`` stayed Simplified; the shipped zh-TW labels are what the generator now makes of zh-CN."""
    spec = importlib.util.spec_from_file_location("gen_zhtw_from_zhcn_r1055", GENERATOR)
    assert spec is not None and spec.loader is not None
    generator = importlib.util.module_from_spec(spec)
    monkeypatch.setitem(
        sys.modules, spec.name, generator
    )  # the @dataclass of the script looks it up
    spec.loader.exec_module(generator)
    simplified, traditional = status_bar_labels("zh-CN"), status_bar_labels("zh-TW")
    for key in COUNT_KEYS:
        assert generator._convert_value(simplified[key]) == traditional[key], key


def test_the_tooltip_builder_asks_the_locale_for_every_label_of_the_counts() -> None:
    body = tooltip_builder()
    for key in COUNT_KEYS:
        assert f'hostT("statusBar.{key}")' in body, (
            f"buildStatusBarTooltip does not use statusBar.{key}"
        )


def test_the_tooltip_builder_has_no_label_of_the_counts_written_into_it() -> None:
    body = tooltip_builder()
    literal = re.findall(r"\b(?:Active|Pending|Total)\b", body)
    assert literal == [], (
        f"hard-coded English labels in buildStatusBarTooltip: {literal}"
    )


def test_the_key_type_knows_the_three_labels() -> None:
    """Both halves of the generated file: the union that ``hostT`` is checked against, and the list."""
    declared = KEYS_TYPE.read_text(encoding="utf-8")
    for key in COUNT_KEYS:
        assert f'  | "statusBar.{key}"\n' in declared, (
            f"the I18nKey union has no statusBar.{key}"
        )
        assert f'  "statusBar.{key}",\n' in declared, (
            f"I18N_KEYS has no statusBar.{key}"
        )


def test_the_host_test_runs_the_tooltip_in_all_three_languages() -> None:
    text = HOST_TEST.read_text(encoding="utf-8")
    assert "the counts of the tasks are labelled in" in text
    for language in ("'en'", "'zh-CN'", "'zh-TW'"):
        assert language in text, (
            f"host-status-bar-tooltip.test.js does not cover {language}"
        )
