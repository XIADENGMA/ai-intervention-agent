r"""Under a Windows contrast theme (forced colors), pages keep their rings, shapes and active tab.

A contrast theme of Windows (the media feature ``forced-colors: active``) makes the browser paint every
text, border and background in the palette of the system and draw no ``box-shadow``.  System colours
(``ButtonText``, ``Highlight``, ``GrayText``) are kept, an author colour is not.  The pages were looked at
in a real browser with that feature emulated through CDP, and four things were lost, none of which a test
of the markup, the contrast or the screenshots of a normal browser can see:

* (A) Keyboard rings.  Many controls take their ring away (``outline: none``) and draw one with a border
  colour or a shadow instead (the fields, the textareas, the settings buttons).  Under forced colors the
  shadow is gone and the border colour is the system one, so a field with the focus looked like a field
  without it.  ``:focus-visible`` now sets the style and the colour of the outline, and only those two,
  so the width of the ring (a thick one for the setting of high contrast) is what the layer gave.
* (B) Shapes drawn with a background colour.  The cross of the close button of a dialog (two bars,
  ``background: currentColor``), the grip of the dock, the dots of the status and of the wait are
  backgrounds, and a background is painted in the colour of the page: all of them were gone.  The
  extension has the same grip and the same dots, and a light of the server whose three states (queued,
  passed, failed) were three green, red and grey colours, so the only sign of the server on the tab bar
  was gone as well.  A system colour is now given to each; the three states of the light get three
  different ones.
* (C) The tab of the task on show was told from the others by a tint and by the colour of its border.
  Both are forced, so the tab looked like all the others.  It has a ``Highlight`` border and an underlined
  title now, and the underline does not rely on a colour at all.

What this module pins is the cause, not the sample.  The shapes are found in the parsed style sheets by
what they are (a pseudo-element with content and a background colour, or a small box with a background
colour), so a new shape that is drawn the same way fails here until it has a forced colour or is listed as
decorative with a reason; the rules of the block are read back by selector; and a test shows that the
finder finds what it must find.

Pattern: C (the style is read as the browser would) + a self-check of the finder.
"""

from __future__ import annotations

import re

import pytest

from tests.test_a11y_polish_r1102 import (
    MAIN_CSS,
    PANEL_CSS,
    STATE_CSS,
    _rules_of,
)

FORCED = ("@media (forced-colors: active)",)
SYSTEM_COLOURS = frozenset(
    {"ButtonText", "CanvasText", "Highlight", "GrayText", "LinkText", "HighlightText"}
)
SHEETS = pytest.mark.parametrize("path", [MAIN_CSS, PANEL_CSS], ids=lambda p: p.name)

# A shape that a background colour draws and that needs no forced colour, with the reason.  Empty on purpose:
# a decorative dot is still a thing that a person with a contrast theme should see, or it is not drawn.
DECORATIVE: dict[str, str] = {}


def _is_colour(value: str) -> bool:
    value = value.replace("!important", "").strip()
    return value not in ("", "none", "transparent", "inherit", "initial", "unset")


def _background_of(declarations: dict[str, str]) -> str:
    for name in ("background-color", "background"):
        value = declarations.get(name, "")
        if _is_colour(value) and "gradient" not in value and "url(" not in value:
            return value
    return ""


def _is_small_box(declarations: dict[str, str]) -> bool:
    sizes = []
    for name in ("width", "height"):
        match = re.fullmatch(r"(\d+(?:\.\d+)?)(px|rem)", declarations.get(name, ""))
        if not match:
            return False
        number, unit = float(match.group(1)), match.group(2)
        sizes.append(number if unit == "px" else number * 16)
    return max(sizes) <= 12


def _shapes(path) -> list[str]:
    """The selectors of every shape that is drawn with a background colour, in a rule outside of forced colors."""
    found: list[str] = []
    for context, selectors, declarations in _rules_of(path):
        if context == FORCED or not _background_of(declarations):
            continue
        # Only a rule that draws something: a pseudo-element with content, or a box that is small and sized.
        draws_with_content = declarations.get("content") in ('""', "''")
        for selector in selectors:
            pseudo = "::before" in selector or "::after" in selector
            draws = (pseudo and draws_with_content) or (
                not pseudo and _is_small_box(declarations)
            )
            if draws and selector not in found:
                found.append(selector)
    return found


def _forced_rules(path) -> list[tuple[list[str], dict[str, str]]]:
    return [
        (selectors, declarations)
        for context, selectors, declarations in _rules_of(path)
        if context == FORCED
    ]


def _forced(path, selector: str) -> dict[str, str]:
    merged: dict[str, str] = {}
    for selectors, declarations in _forced_rules(path):
        if selector in selectors:
            merged.update(declarations)
    return merged


def _colour_word(value: str) -> str:
    return value.replace("!important", "").strip()


class TestTheBlockIsThere:
    @SHEETS
    def test_the_media_block_exists_and_holds_rules(self, path):
        assert _forced_rules(path), f"{path.name} has no forced-colors block"

    @SHEETS
    def test_the_block_is_written_once(self, path):
        text = path.read_text(encoding="utf-8")
        assert text.count("@media (forced-colors: active)") == 1

    def test_the_state_panel_sheet_draws_no_shape_that_needs_a_colour(self):
        # tri-state-panel.css draws the three state panels from text and borders only; if it ever gets a
        # shape drawn by a background colour, it needs the block like the two sheets above.
        assert _shapes(STATE_CSS) == []


class TestEveryRingIsKept:
    @SHEETS
    def test_focus_visible_sets_the_style_and_the_colour(self, path):
        rule = _forced(path, ":focus-visible")
        assert _colour_word(rule.get("outline-style", "")) == "solid"
        assert _colour_word(rule.get("outline-color", "")) == "Highlight"

    @SHEETS
    def test_both_declarations_are_important(self, path):
        rule = _forced(path, ":focus-visible")
        assert rule.get("outline-style", "").endswith("!important")
        assert rule.get("outline-color", "").endswith("!important")

    @SHEETS
    def test_the_width_is_left_to_the_layer(self, path):
        # A width or the shorthand here would flatten the thick ring of the setting of high contrast.
        rule = _forced(path, ":focus-visible")
        assert set(rule) == {"outline-style", "outline-color"}


class TestEveryShapeHasAForcedColour:
    @SHEETS
    def test_the_finder_finds_the_shapes_that_it_must(self, path):
        shapes = set(_shapes(path))
        expected = {
            "main.css": {
                ".settings-close-btn::before",
                ".settings-close-btn::after",
                ".options-resize-handle::before",
                ".sse-status-dot",
                ".no-content-progress-dot",
            },
            "webview.css": {
                ".options-resize-handle::before",
                ".textarea-resize-handle:hover::before",
                ".textarea-resize-handle:active::before",
                ".no-content-progress-dot",
                ".breathing-light",
            },
        }[path.name]
        assert expected <= shapes, f"the finder lost {sorted(expected - shapes)}"

    @SHEETS
    def test_every_shape_has_a_system_colour_in_the_block(self, path):
        missing: list[str] = []
        for selector in _shapes(path):
            if selector in DECORATIVE:
                continue
            background = _colour_word(
                _forced(path, selector).get("background-color", "")
            )
            if background not in SYSTEM_COLOURS:
                missing.append(selector)
        assert not missing, (
            f"{path.name} draws {missing} with a background colour, which a contrast theme paints "
            "in the colour of the page; give each a system colour in the forced-colors block "
            "(or list it as decorative, with the reason)"
        )

    @SHEETS
    def test_the_colours_are_important(self, path):
        # The rules they have to beat (the colours of the light theme, a state class) are more specific.
        for selectors, declarations in _forced_rules(path):
            if "background-color" in declarations:
                assert declarations["background-color"].endswith("!important"), (
                    selectors
                )

    def test_the_decorative_list_has_a_reason_for_each_entry(self):
        for selector, reason in DECORATIVE.items():
            assert len(reason.split()) >= 5, selector


class TestTheLightOfTheServer:
    """The light on the tab bar of the extension is the only sign of the server there; it keeps three states."""

    def test_the_three_states_get_three_different_system_colours(self):
        colours = {
            state: _colour_word(_forced(PANEL_CSS, selector)["background-color"])
            for state, selector in (
                ("queued", ".breathing-light"),
                ("passed", ".breathing-light.connected"),
                ("failed", ".breathing-light.disconnected"),
            )
        }
        assert set(colours.values()) <= SYSTEM_COLOURS
        assert len(set(colours.values())) == 3, colours


class TestTheActiveTab:
    def test_the_border_is_the_highlight_colour(self):
        rule = _forced(MAIN_CSS, ".task-tab.active")
        assert _colour_word(rule.get("border-color", "")) == "Highlight"
        assert rule["border-color"].endswith("!important")

    def test_the_title_is_underlined_without_a_colour(self):
        rule = _forced(MAIN_CSS, ".task-tab.active .task-tab-text")
        assert rule.get("text-decoration") == "underline"

    def test_the_markup_uses_the_two_classes(self):
        script = (MAIN_CSS.parent.parent / "js" / "multi_task.js").read_text(
            encoding="utf-8"
        )
        # createTaskTab() builds the tab, gives it the class active when the task is the one on show, and puts
        # the title in a span of the class task-tab-text.
        assert 'tab.className = "task-tab";' in script
        assert 'tab.classList.add("active");' in script
        assert 'textSpan.className = "task-tab-text";' in script


class TestNothingElseIsInTheBlock:
    """The block says what it says: the selectors that it names are the ones that the tests above know."""

    def test_the_selectors_of_the_page(self):
        names = sorted(s for selectors, _ in _forced_rules(MAIN_CSS) for s in selectors)
        assert names == sorted(
            [
                ":focus-visible",
                ".settings-close-btn::before",
                ".settings-close-btn::after",
                ".options-resize-handle::before",
                ".sse-status-dot",
                ".no-content-progress-dot",
                ".task-tab.active",
                ".task-tab.active .task-tab-text",
            ]
        )

    def test_the_selectors_of_the_panel(self):
        names = sorted(
            s for selectors, _ in _forced_rules(PANEL_CSS) for s in selectors
        )
        assert names == sorted(
            [
                ":focus-visible",
                ".options-resize-handle::before",
                ".textarea-resize-handle:hover::before",
                ".textarea-resize-handle:active::before",
                ".no-content-progress-dot",
                ".breathing-light",
                ".breathing-light.connected",
                ".breathing-light.disconnected",
            ]
        )

    @SHEETS
    def test_only_system_colours_are_used(self, path):
        for selectors, declarations in _forced_rules(path):
            for name, value in declarations.items():
                if name.endswith("color"):
                    assert _colour_word(value) in SYSTEM_COLOURS, (selectors, name)
