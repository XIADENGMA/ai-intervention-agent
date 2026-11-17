"""The screens use one vocabulary, and the product page names the screens as they read.

The words are question, reply, auto-reply, and tab. Two retired words must not come back
into any text the user reads: the old name of the auto-reply (``resubmit``) and the old name
of the text added to a reply (``suffix``). Config keys and API fields keep their old names,
so the check reads locale files only.

``docs/product.md`` and ``docs/product.zh-CN.md`` write the labels of the settings screen in
bold. Each label comes from the locale file, so a rename on the screen fails here until the
page follows.
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

import pytest

ROOT = Path(__file__).resolve().parent.parent
WEB = ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
PANEL = ROOT / "packages" / "vscode" / "locales"
EXTENSION = ROOT / "packages" / "vscode"

LANGUAGES = ("en", "zh-CN", "zh-TW")

TEXT_FILES = {
    "en": (
        WEB / "en.json",
        PANEL / "en.json",
        EXTENSION / "package.nls.json",
        EXTENSION / "l10n" / "bundle.l10n.json",
    ),
    "zh-CN": (
        WEB / "zh-CN.json",
        PANEL / "zh-CN.json",
        EXTENSION / "package.nls.zh-cn.json",
        EXTENSION / "l10n" / "bundle.l10n.zh-cn.json",
    ),
    "zh-TW": (
        WEB / "zh-TW.json",
        PANEL / "zh-TW.json",
        EXTENSION / "package.nls.zh-tw.json",
        EXTENSION / "l10n" / "bundle.l10n.zh-tw.json",
    ),
}

RETIRED_WORDS = {
    "en": re.compile(r"re-?submit|suffix", re.IGNORECASE),
    "zh-CN": re.compile(r"重调|后缀"),
    "zh-TW": re.compile(r"重調|後綴"),
}

PRODUCT_PAGES = {
    "en": ROOT / "docs" / "product.md",
    "zh-CN": ROOT / "docs" / "product.zh-CN.md",
}

SCREEN_LABELS = (
    "notifications",
    "feedbackTitle",
    "configSection",
    "barkOptionsSummary",
    "followupsSummary",
    "presetsSummary",
    "statusSection",
    "shortcutsSection",
)


def _read(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def _strings(node: object) -> list[str]:
    if isinstance(node, str):
        return [node]
    if isinstance(node, dict):
        return [text for value in node.values() for text in _strings(value)]
    return []


def _texts(path: Path) -> list[str]:
    node = _read(path)
    # The l10n bundles use the English source text as the key, so the keys are text too.
    keys = [str(key) for key in node] if path.parent.name == "l10n" else []
    return keys + _strings(node)


@pytest.mark.parametrize("language", LANGUAGES)
def test_no_text_uses_a_retired_word(language: str) -> None:
    pattern = RETIRED_WORDS[language]
    found = [
        f"{path.relative_to(ROOT)}: {text}"
        for path in TEXT_FILES[language]
        for text in _texts(path)
        if pattern.search(text)
    ]
    assert not found, found


@pytest.mark.parametrize("language", sorted(PRODUCT_PAGES))
def test_the_product_page_names_the_screens_as_they_read(language: str) -> None:
    page = PRODUCT_PAGES[language].read_text(encoding="utf-8")
    settings = _read(WEB / f"{language}.json")["settings"]
    missing = [
        settings[key] for key in SCREEN_LABELS if f"**{settings[key]}**" not in page
    ]
    assert not missing, f"{PRODUCT_PAGES[language].name} does not name: {missing}"
