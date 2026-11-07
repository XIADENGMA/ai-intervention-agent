"""R1025 — the strip of the chosen pictures is drawn for the light theme too.

The strip under the answer box (``.image-preview-container``: the header with the count and "Clear
all", and one tile ``.image-preview-item`` for each picture, each with a caption
``.image-preview-info`` and a remove button ``.image-preview-remove``) was drawn with layers of
translucent *white* and a near-white caption, for the dark theme only.  In the light theme, resolved
through the cascade (the colours of the real page, read in Chromium on a throw-away server, are the
same):

* the caption under a thumbnail is ``#f5f5f7`` text on a 30 % black layer over a white tile:
  2.02:1 (AA asks 4.5:1; the dark theme has 12.1:1);
* the remove button is a ``button`` and the light theme's catch-all
  ``[data-theme="light"] … button { color: var(--text-primary) }`` makes its glyph dark, on the
  button's own dark disc (a 55 % black layer over the picture): 3.9:1 over a white picture, 1.6:1
  over a mid-grey one and 1.1:1 over a dark one, where the "×" is simply not there (the dark theme's
  white glyph is 4.8:1 even over white and 21:1 over black);
* the frame of the container, the line under its header and the border of each tile are white at
  10 to 12 %, which on the light card is 1.01:1: a white screenshot has no edge at all and the
  header has no line (the dark theme has 1.74:1, 1.36:1 and 1.56:1); and the panel and the tiles
  are 1.003:1 and 1.002:1 from the surface under them (the dark theme's are 1.20:1 and 1.17:1), so
  the strip did not read as a panel of its own.

The tests resolve the real stylesheet through the cascade of R992, for the elements as the page
builds them (the chain of ancestors is the one of ``templates/web_ui.html`` and ``dom-security.js``).
The button's disc lies on the picture, whose colour nobody knows, so the glyph is checked over a
white, a mid-grey and a black one.  The dark theme was right and is pinned to the numbers it was
approved with, so that a rule written for the light theme cannot leak into it.
"""

from __future__ import annotations

import re

import pytest

from tests.test_effective_colours_reach_aa_r992 import (
    AA,
    THEMES,
    _backdrop,
    _chain,
    _colour,
    _contrast,
    _declared,
    _env,
    _sheets,
)
from tests.test_white_on_orange_contrast_r979 import _over, _ratio, _resolve, _rgba

# the ancestors of the strip, from the container up (the DOM of the page)
STRIP = (
    "div#image-previews.image-previews",
    "div#image-preview-container.image-preview-container",
    "div.feedback-group",
    "div#content-container.content",
    "div.container",
)
CONTAINER = STRIP[1:]
HEADER = ("div.image-preview-header", *CONTAINER)
ITEM = ("div.image-preview-item", *STRIP)
CAPTION = ("div.image-preview-info", *ITEM)
REMOVE = ("button.image-preview-remove", *ITEM)

PICTURES = {
    "white": (255.0, 255.0, 255.0),
    "grey": (128.0, 128.0, 128.0),
    "black": (0.0, 0.0, 0.0),
}
# What is needed to see an edge that is not text: the dark theme's weakest frame is 1.36:1.
FRAME_VISIBLE = 1.15
# A white picture against the border of its tile.
EDGE_OF_A_WHITE_PICTURE = 1.2
# A surface that is a layer of its own, against the one under it: the light theme's white panel on
# its cream card is 1.05:1 (the dark theme's are 1.17:1 and more, the old light ones 1.003:1).
SURFACES_APART = 1.03
HOVER_MINIMUM = {"light": AA, "dark": 3.0}

# The dark theme, as it was approved (the numbers of the cascade at R1025).
DARK_APPROVED = {
    "caption": 12.14,
    "glyph over a white picture": 4.76,
    "glyph over a black picture": 21.0,
    "hovered glyph": 3.41,
    "frame of the container": 1.741,
    "line under the header": 1.36,
    "frame of a tile": 1.562,
    "edge of a white picture": 7.215,
    "panel against card": 1.204,
    "tile against panel": 1.165,
}


def _border_colour(
    chain, index: int, names: tuple[str, ...], env: dict[str, str]
) -> str:
    value = _declared(_sheets(), chain, index, names)
    assert value, f"no {names} for {chain[index]}"
    match = re.search(
        r"(rgba?\([^)]*\)|#[0-9a-fA-F]{3,8}\b|var\([^()]*(?:\([^()]*\))?[^()]*\))",
        value,
    )
    assert match, f"no colour in {value!r}"
    return _resolve(match.group(1), env)


def _glyph_and_disc(theme: str, states: tuple[str, ...]) -> tuple[str, str]:
    env = _env(theme)
    chain = _chain(*REMOVE, theme=theme, states=states)
    disc = _declared(_sheets(), chain, 0, ("background", "background-color"))
    assert disc, "the button has no disc"
    return _colour(_sheets(), chain, env), _resolve(disc, env)


def _glyph(theme: str, picture: str, states: tuple[str, ...] = ()) -> float:
    glyph, disc = _glyph_and_disc(theme, states)
    below = _over(disc, PICTURES[picture])
    return _ratio(_over(glyph, below), below)


def _frame_against_outside(spec: tuple[str, ...], theme: str) -> float:
    env, rules = _env(theme), _sheets()
    chain = _chain(*spec, theme=theme)
    inside = _backdrop(rules, chain, env)
    outside = _backdrop(rules, chain[1:], env)
    frame = _over(_border_colour(chain, 0, ("border", "border-color"), env), inside)
    return _ratio(frame, outside)


def _line_under_header(theme: str) -> float:
    env, rules = _env(theme), _sheets()
    chain = _chain(*HEADER, theme=theme)
    backdrop = _backdrop(rules, chain, env)
    names = ("border-bottom", "border-bottom-color")
    line = _over(_border_colour(chain, 0, names, env), backdrop)
    return _ratio(line, backdrop)


def _edge_of_white_picture(theme: str) -> float:
    env, rules = _env(theme), _sheets()
    chain = _chain(*ITEM, theme=theme)
    inside = _backdrop(rules, chain, env)
    frame = _over(_border_colour(chain, 0, ("border", "border-color"), env), inside)
    return _ratio(frame, PICTURES["white"])


def _surface_against_the_one_under_it(spec: tuple[str, ...], theme: str) -> float:
    env, rules = _env(theme), _sheets()
    chain = _chain(*spec, theme=theme)
    return _ratio(_backdrop(rules, chain, env), _backdrop(rules, chain[1:], env))


class TestTheCaptionCanBeRead:
    @pytest.mark.parametrize("theme", THEMES)
    def test_the_caption_reaches_aa_on_its_tile(self, theme: str) -> None:
        ratio = _contrast(_sheets(), _chain(*CAPTION, theme=theme), theme)
        assert ratio >= AA, f"caption is {ratio:.2f}:1 in the {theme} theme"


class TestTheRemoveButtonCanBeSeenOnAnyPicture:
    @pytest.mark.parametrize("theme", THEMES)
    @pytest.mark.parametrize("picture", sorted(PICTURES))
    def test_the_glyph_reaches_aa_on_the_disc_over_the_picture(
        self, theme: str, picture: str
    ) -> None:
        ratio = _glyph(theme, picture)
        assert ratio >= AA, (
            f"the glyph is {ratio:.2f}:1 over a {picture} picture ({theme})"
        )

    @pytest.mark.parametrize("theme", THEMES)
    def test_the_glyph_can_still_be_read_when_the_button_is_hovered(
        self, theme: str
    ) -> None:
        ratio = _glyph(theme, "white", ("hover",))
        assert ratio >= HOVER_MINIMUM[theme], f"hovered: {ratio:.2f}:1 ({theme})"

    @pytest.mark.parametrize("theme", THEMES)
    def test_the_glow_has_the_colour_of_the_hovered_disc(self, theme: str) -> None:
        _glyph_colour, disc = _glyph_and_disc(theme, ("hover",))
        chain = _chain(*REMOVE, theme=theme, states=("hover",))
        shadow = _declared(_sheets(), chain, 0, ("box-shadow",))
        assert shadow, "the hovered button has no glow"
        match = re.search(r"rgba?\([^)]*\)", shadow)
        assert match, f"no colour in {shadow!r}"
        assert _rgba(match.group(0))[:3] == _rgba(disc)[:3], (
            f"glow {shadow!r} does not match the disc {disc!r} ({theme})"
        )

    @pytest.mark.parametrize("theme", THEMES)
    def test_control_the_glyph_does_not_change_colour_on_hover(
        self, theme: str
    ) -> None:
        rest, _disc = _glyph_and_disc(theme, ())
        hover, _disc = _glyph_and_disc(theme, ("hover",))
        assert rest == hover


class TestTheFramesCanBeSeen:
    @pytest.mark.parametrize("theme", THEMES)
    def test_the_container_has_a_visible_frame(self, theme: str) -> None:
        ratio = _frame_against_outside(CONTAINER, theme)
        assert ratio >= FRAME_VISIBLE, (
            f"the frame is {ratio:.3f}:1 on its card ({theme})"
        )

    @pytest.mark.parametrize("theme", THEMES)
    def test_the_header_has_a_visible_line(self, theme: str) -> None:
        ratio = _line_under_header(theme)
        assert ratio >= FRAME_VISIBLE, f"the line is {ratio:.3f}:1 ({theme})"

    @pytest.mark.parametrize("theme", THEMES)
    def test_a_tile_has_a_visible_frame(self, theme: str) -> None:
        ratio = _frame_against_outside(ITEM, theme)
        assert ratio >= FRAME_VISIBLE, f"the tile frame is {ratio:.3f}:1 ({theme})"

    @pytest.mark.parametrize("theme", THEMES)
    def test_a_white_picture_has_an_edge(self, theme: str) -> None:
        ratio = _edge_of_white_picture(theme)
        assert ratio >= EDGE_OF_A_WHITE_PICTURE, (
            f"{ratio:.3f}:1 against white ({theme})"
        )


class TestTheSurfacesAreToldApart:
    @pytest.mark.parametrize("theme", THEMES)
    def test_the_panel_is_not_the_colour_of_the_card(self, theme: str) -> None:
        ratio = _surface_against_the_one_under_it(CONTAINER, theme)
        assert ratio >= SURFACES_APART, f"panel against card: {ratio:.3f}:1 ({theme})"

    @pytest.mark.parametrize("theme", THEMES)
    def test_a_tile_is_not_the_colour_of_the_panel(self, theme: str) -> None:
        ratio = _surface_against_the_one_under_it(ITEM, theme)
        assert ratio >= SURFACES_APART, f"tile against panel: {ratio:.3f}:1 ({theme})"


class TestTheDarkThemeIsLeftAlone:
    def test_its_numbers_are_the_ones_it_was_approved_with(self) -> None:
        measured = {
            "caption": _contrast(_sheets(), _chain(*CAPTION, theme="dark"), "dark"),
            "glyph over a white picture": _glyph("dark", "white"),
            "glyph over a black picture": _glyph("dark", "black"),
            "hovered glyph": _glyph("dark", "white", ("hover",)),
            "frame of the container": _frame_against_outside(CONTAINER, "dark"),
            "line under the header": _line_under_header("dark"),
            "frame of a tile": _frame_against_outside(ITEM, "dark"),
            "edge of a white picture": _edge_of_white_picture("dark"),
            "panel against card": _surface_against_the_one_under_it(CONTAINER, "dark"),
            "tile against panel": _surface_against_the_one_under_it(ITEM, "dark"),
        }
        assert measured == pytest.approx(DARK_APPROVED, rel=0.01)
