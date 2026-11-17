"""Picture viewer close button and caption meet contrast in light and dark themes (desktop and phone layouts).

Resolves real CSS through the cascade; phones check glyph on white, grey, and black pictures.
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
