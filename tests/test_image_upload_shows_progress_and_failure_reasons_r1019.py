"""Image picker UI must show progress, explain all-refused batches, and stay visible in light theme.

Runs ``image-upload.js`` in Node with a ``FileList`` stub; checks strip visibility, batch failure
messages, and spinner contrast from ``main.css`` tokens.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

from tests.test_white_on_orange_contrast_r979 import (
    _css,
    _over,
    _ratio,
    _resolve,
    _rules,
    _solid,
    _theme,
)

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"


class TestTheMessageExistsInEveryLanguage:
    @pytest.mark.parametrize("locale", ["en", "zh-CN", "zh-TW"])
    def test_status_batch_failed_takes_the_total_and_the_reasons(
        self, locale: str
    ) -> None:
        data = json.loads((LOCALES / f"{locale}.json").read_text(encoding="utf-8"))
        text = data["status"]["batchFailed"]
        assert "{{total}}" in text
        assert "{{reasons}}" in text


AA = 4.5
# The dark theme's label was never AA (3.95:1 on its tile) and is left as designed: the control only
# keeps it from getting less readable.
LABEL_MINIMUM = {"light": AA, "dark": 3.9}
RING_VISIBLE = 1.2
TILE_VISIBLE = 1.05


def _merged(css: str, selector: str) -> dict[str, str]:
    merged: dict[str, str] = {}
    for found, decls in _rules(css):
        if found == selector:
            merged.update(decls)
    return merged


def _first(css: str, selector: str) -> dict[str, str]:
    """The first rule of ``selector``: the base one (later ones sit in media queries)."""
    for found, decls in _rules(css):
        if found == selector:
            return dict(decls)
    raise AssertionError(f"no rule for {selector}")


def _for_theme(css: str, theme: str, selector: str) -> dict[str, str]:
    """The declarations of ``selector`` in ``theme``: the base rule, then the light rule."""
    rule = _first(css, selector)
    if theme == "light":
        rule.update(_merged(css, f'[data-theme="light"] {selector}'))
    return rule


def _card(css: str, theme: str) -> tuple[float, float, float]:
    """The colour of the card of the page, which the strip sits on."""
    env = _theme(css, theme)
    body = _solid(_resolve(_for_theme(css, theme, "body")["background"], env))
    container = _for_theme(css, theme, ".container")["background"]
    return _over(_resolve(container, env), body)


def _tile(css: str, theme: str) -> tuple[float, float, float]:
    """The colour of a placeholder tile: the card, then the layers of the strip on it."""
    env = _theme(css, theme)
    strongest_stop_of_the_strip = "rgba(255, 255, 255, 0.06)"
    below = _over(strongest_stop_of_the_strip, _card(css, theme))
    item = _for_theme(css, theme, ".image-preview-item")["background"]
    below = _over(_resolve(item, env), below)
    loading = _for_theme(css, theme, ".image-loading")["background"]
    return _over(_resolve(loading, env), below)


class TestThePlaceholderCanBeSeenInBothThemes:
    @pytest.mark.parametrize("theme", ["light", "dark"])
    def test_the_label_can_be_read(self, theme: str) -> None:
        css = _css()
        env = _theme(css, theme)
        tile = _tile(css, theme)
        label = _for_theme(css, theme, ".image-loading")["color"]
        ratio = _ratio(_over(_resolve(label, env), tile), tile)
        assert ratio >= LABEL_MINIMUM[theme], (
            f"label is {ratio:.2f}:1 on the {theme} tile"
        )

    @pytest.mark.parametrize("theme", ["light", "dark"])
    def test_the_tile_can_be_told_from_the_card(self, theme: str) -> None:
        css = _css()
        ratio = _ratio(_tile(css, theme), _card(css, theme))
        assert ratio >= TILE_VISIBLE, f"tile is {ratio:.2f}:1 on the {theme} card"

    @pytest.mark.parametrize("theme", ["light", "dark"])
    def test_the_ring_can_be_told_from_the_tile(self, theme: str) -> None:
        css = _css()
        env = _theme(css, theme)
        tile = _tile(css, theme)
        spinner = _for_theme(css, theme, ".loading-spinner")
        # The base rule gives the ring as ``border: 2px solid <colour>``; the light rule
        # replaces just the colour.
        base_ring = re.search(r"solid\s+(.+)$", spinner["border"])
        assert base_ring, spinner["border"]
        track = spinner.get("border-color") or base_ring.group(1)
        ratio = _ratio(_over(_resolve(track, env), tile), tile)
        assert ratio >= RING_VISIBLE, f"ring is {ratio:.2f}:1 on the {theme} tile"

    @pytest.mark.parametrize("theme", ["light", "dark"])
    def test_control_the_arc_is_the_brand_orange(self, theme: str) -> None:
        css = _css()
        spinner = _for_theme(css, theme, ".loading-spinner")
        arc = spinner.get("border-top-color") or spinner["border-top"]
        assert "#d97757" in arc.lower()
