"""R1026 — the close button and the caption of the picture viewer can be seen in both themes.

Clicking a thumbnail opens the viewer (``.image-modal``: a dark overlay, the picture, a round close
button ``.image-modal-close`` and a caption ``.image-modal-info``).  The overlay is dark in both
themes, and the button was written for it: a white "×" on a white 20 % disc.  Resolved through the
cascade (the colours of the real page, read in Chromium on a throw-away server, are the same):

* in the light theme the button, being a ``button``, gets the catch-all
  ``[data-theme="light"] … button { color: var(--text-primary) }`` and its glyph is dark (``#141413``)
  on the dark overlay, 1.98:1 (AA asks 4.5:1; the dark theme's white glyph is 12.0:1);
* at 768 px and below the button is moved *onto the picture* (``top: 10px; right: 10px`` of the box
  that hugs the picture), where a translucent white disc and a white glyph are whatever the picture
  makes them: over a white picture the dark theme's "×" is 1.00:1, which is nothing at all (2.83:1
  over a grey one), and over a black one the light theme's dark "×" is 1.46:1;
* on a phone the caption is on the picture as well (white text on a 50 % black layer): 3.98:1 over a
  white picture.

The tests resolve the real stylesheet through the cascade of R992, for the elements as the page
builds them, in the layout of a desktop (the rules of the media blocks are not in it) and in the one
of a phone (the rules of every ``@media (max-width: 768px)`` block are added).  What lies under the
button is the overlay on a desktop, and on a phone a picture nobody knows the colour of, so there it
is checked over a white, a mid-grey and a black one.
"""

from __future__ import annotations

import pytest

from tests.test_effective_colours_reach_aa_r992 import (
    AA,
    THEMES,
    _backdrop,
    _chain,
    _colour,
    _declared,
    _env,
    _paint,
    _sheets,
    _top_rules,
)
from tests.test_white_on_orange_contrast_r979 import _css, _over, _ratio

MODAL = (
    "div#image-modal.image-modal.show",
    "div.feedback-group",
    "div#content-container.content",
    "div.container",
)
CONTENT = ("div.image-modal-content", *MODAL)
CLOSE = ("button.image-modal-close", *CONTENT)
INFO = ("div#modal-info.image-modal-info", *CONTENT)

PICTURES = {
    "white": (255.0, 255.0, 255.0),
    "grey": (128.0, 128.0, 128.0),
    "black": (0.0, 0.0, 0.0),
}
PHONE_QUERY = "@media (max-width: 768px)"


@pytest.fixture(scope="module")
def phone_sheets():
    """The base rules and, after them, the rules of every phone media block."""
    css = _css()
    found: list = []
    at = css.find(PHONE_QUERY)
    while at >= 0:
        start = css.index("{", at)
        depth, end = 0, start
        for end in range(start, len(css)):
            depth += css[end] == "{"
            depth -= css[end] == "}"
            if depth == 0:
                break
        found.extend(_top_rules(css[start + 1 : end]))
        at = css.find(PHONE_QUERY, end)
    assert found, "no phone rules"
    return (*_sheets(), *found)


def _over_overlay(rules, spec, theme, states=()) -> float:
    """Glyph (or text) of ``spec`` against what is under it on a desktop: the dark overlay."""
    env = _env(theme)
    chain = _chain(*spec, theme=theme, states=states)
    backdrop = _backdrop(rules, chain, env)
    return _ratio(_over(_colour(rules, chain, env), backdrop), backdrop)


def _over_picture(rules, spec, theme, picture, states=()) -> float:
    """Glyph (or text) of ``spec`` against its own layer lying on a picture of one colour."""
    env = _env(theme)
    chain = _chain(*spec, theme=theme, states=states)
    layer = _paint(_declared(rules, chain, 0, ("background", "background-color")), env)
    below = (
        _over(layer, PICTURES[picture]) if layer != "transparent" else PICTURES[picture]
    )
    return _ratio(_over(_colour(rules, chain, env), below), below)


class TestOnADesktopTheButtonIsOnTheOverlay:
    @pytest.mark.parametrize("states", [(), ("hover",)], ids=["rest", "hover"])
    @pytest.mark.parametrize("theme", THEMES)
    def test_the_glyph_reaches_aa(self, theme: str, states: tuple[str, ...]) -> None:
        ratio = _over_overlay(_sheets(), CLOSE, theme, states)
        assert ratio >= AA, (
            f"the glyph is {ratio:.2f}:1 on the overlay ({theme}, {states})"
        )

    @pytest.mark.parametrize("theme", THEMES)
    def test_control_the_caption_reaches_aa(self, theme: str) -> None:
        ratio = _over_overlay(_sheets(), INFO, theme)
        assert ratio >= AA, f"the caption is {ratio:.2f}:1 ({theme})"


class TestOnAPhoneTheButtonIsOnThePicture:
    @pytest.mark.parametrize("states", [(), ("hover",)], ids=["rest", "hover"])
    @pytest.mark.parametrize("picture", sorted(PICTURES))
    @pytest.mark.parametrize("theme", THEMES)
    def test_the_glyph_reaches_aa_over_any_picture(
        self, phone_sheets, theme: str, picture: str, states: tuple[str, ...]
    ) -> None:
        ratio = _over_picture(phone_sheets, CLOSE, theme, picture, states)
        assert ratio >= AA, (
            f"the glyph is {ratio:.2f}:1 over a {picture} picture ({theme}, {states})"
        )

    @pytest.mark.parametrize("picture", sorted(PICTURES))
    @pytest.mark.parametrize("theme", THEMES)
    def test_the_caption_reaches_aa_over_any_picture(
        self, phone_sheets, theme: str, picture: str
    ) -> None:
        ratio = _over_picture(phone_sheets, INFO, theme, picture)
        assert ratio >= AA, (
            f"the caption is {ratio:.2f}:1 over a {picture} picture ({theme})"
        )

    @pytest.mark.parametrize("states", [(), ("hover",)], ids=["rest", "hover"])
    def test_control_the_button_is_still_a_target_a_finger_can_hit(
        self, phone_sheets, states: tuple[str, ...]
    ) -> None:
        chain = _chain(*CLOSE, theme="light", states=states)
        for name in ("width", "height"):
            value = _declared(phone_sheets, chain, 0, (name,))
            assert value is not None and float(value.removesuffix("px")) >= 40, (
                name,
                value,
            )
