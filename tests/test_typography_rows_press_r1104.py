r"""Notes that are upright in Chinese, Japanese and Korean, rows that a line divides, and a press that is answered.

The settings of the page and of the panel were looked at in a real browser (dark and light, 1100 and 390
px, Chinese and English) and three things were found that a test of the markup cannot see.

* (A) A note in a Chinese, Japanese or Korean UI was slanted.  The notes under a setting
  (``.setting-description``), the status of the custom sound, the preview of the text that was not sent and the
  hint of the shortcut help are set in ``font-style: italic``.  A font of these three languages has no italic,
  so the browser slants the upright glyphs by a shear, which breaks the strokes and the even grid of the
  characters; every Chinese note of the settings was drawn that way.  They are upright now, for the three
  languages only (a language that has an italic keeps it).  The ``em`` of a markdown text is not touched: it
  is the emphasis that the author of the text chose.
* (B) A card inside a card.  The two folds of the prompts drew a card around the fold and another card
  around each row, so a group had two frames and two backgrounds, and the panel had a line between rows
  already.  A row of the page is told from the one before it by a line now.
* (C) A press had no answer.  The five buttons of a row have the tap highlight of the browser off and no
  ``:active`` rule, so a click or a tap changed nothing until the action ran.  The button goes down by one pixel
  and the fill is stronger than on a hover (the panel gets the stronger fill only); a button that is off does
  neither.

* (D) A stripe on one side.  The bar that offers back the text that was not sent had a card with a
  3 px stripe of the brand colour on its left edge, in both screens, which is what a detector of templated
  interfaces names first.  The colour is now on all four sides.  The blockquote of a markdown text keeps its
  stripe: it is the convention of that element.

What this module pins is the cause: the italic rules are found in the parsed sheets and each of them must have an
upright rule for the three languages that wins the cascade (specificity and order are computed, and a test shows
that the helper ranks the selectors right); the rows are looked up by selector in every theme and width; and
the press rules are compared with the hover rules.

Pattern: C (style read as the browser would) + a self-check of the specificity helper.
"""

from __future__ import annotations

import re

import pytest

from tests.test_a11y_polish_r1102 import (
    MAIN_CSS,
    PANEL_CSS,
    _declarations,
    _rgba,
    _rules_of,
    _split_selectors,
)

SHEETS = pytest.mark.parametrize("path", [MAIN_CSS, PANEL_CSS], ids=lambda p: p.name)
LANGUAGES = ("zh", "ja", "ko")
# An italic that stays, with the reason.
ITALIC_KEPT = {
    ".markdown-content em": "the emphasis that the author of the text chose, and the text can be in any language",
}
NOT_DISABLED = ':not([aria-disabled="true"])'
PHONE = ("@media (max-width: 480px)",)

# ---- the specificity of a selector ---------------------------------------------------------------------


def _ident_end(text: str, start: int) -> int:
    index = start
    while index < len(text) and (text[index].isalnum() or text[index] in "-_"):
        index += 1
    return index


def _close_of(text: str, open_at: int) -> int:
    depth = 0
    for index in range(open_at, len(text)):
        if text[index] == "(":
            depth += 1
        elif text[index] == ")":
            depth -= 1
            if depth == 0:
                return index
    raise AssertionError(f"unbalanced: {text!r}")


def _specificity(selector: str) -> tuple[int, int, int]:
    """(ids, classes + attributes + pseudo-classes, types + pseudo-elements); :is/:not/:has take the most specific argument."""
    ids = classes = types = 0
    index = 0
    while index < len(selector):
        char = selector[index]
        if char == "#":
            ids += 1
            index = _ident_end(selector, index + 1)
        elif char == ".":
            classes += 1
            index = _ident_end(selector, index + 1)
        elif char == "[":
            classes += 1
            index = selector.index("]", index) + 1
        elif char == ":" and selector.startswith("::", index):
            types += 1
            index = _ident_end(selector, index + 2)
        elif char == ":":
            end = _ident_end(selector, index + 1)
            name = selector[index + 1 : end]
            if end < len(selector) and selector[end] == "(":
                close = _close_of(selector, end)
                if name in ("is", "not", "has", "matches"):
                    inner = selector[end + 1 : close]
                    best = max(
                        (
                            _specificity(part.strip())
                            for part in _split_selectors(inner)
                        ),
                        default=(0, 0, 0),
                    )
                    ids, classes, types = (
                        ids + best[0],
                        classes + best[1],
                        types + best[2],
                    )
                elif name != "where":
                    classes += 1  # :lang(), :nth-child() and the like
                index = close + 1
            else:
                classes += 1
                index = end
        elif char.isalpha():
            types += 1
            index = _ident_end(selector, index)
        else:
            index += 1  # a combinator, a space, a star
    return ids, classes, types


class TestTheSpecificityHelper:
    @pytest.mark.parametrize(
        ("selector", "expected"),
        [
            (".a", (0, 1, 0)),
            (".a .b", (0, 2, 0)),
            ("#x .a", (1, 1, 0)),
            ("a.b:hover", (0, 2, 1)),
            ('[data-theme="light"] .a', (0, 2, 0)),
            ("p::before", (0, 0, 2)),
            (".a:not([hidden])", (0, 2, 0)),
            (".a:where(.b, .c)", (0, 1, 0)),
            (".a:is(.b, #c)", (1, 1, 0)),
            (":is(.a, .b):is(:lang(zh), :lang(ja))", (0, 2, 0)),
            (".a:lang(zh)", (0, 2, 0)),
            (".a + .a", (0, 2, 0)),
        ],
    )
    def test_ranks_the_selectors_as_the_browser_does(self, selector, expected):
        assert _specificity(selector) == expected


# ---- (A) the notes ----------------------------------------------------------------------------------------


def _italics(path) -> list[tuple[int, str]]:
    return [
        (index, selector)
        for index, (_, selectors, declarations) in enumerate(_rules_of(path))
        if declarations.get("font-style") == "italic"
        for selector in selectors
    ]


def _classes(selector: str) -> set[str]:
    return set(re.findall(r"\.[\w-]+", selector))


def _uprights(path, wanted: set[str]) -> list[tuple[int, str]]:
    """The selectors, in rules outside any at-rule that set the style to normal, that name every class of ``wanted``.

    A rule counts only if its selectors cover all three languages (one selector for each is enough).
    """
    found: list[tuple[int, str]] = []
    for index, (context, selectors, declarations) in enumerate(_rules_of(path)):
        if context or declarations.get("font-style") != "normal":
            continue
        naming = [s for s in selectors if wanted <= _classes(s)]
        covered = {
            language
            for selector in naming
            for language in LANGUAGES
            if f":lang({language})" in selector
        }
        if covered == set(LANGUAGES):
            found.extend((index, selector) for selector in naming)
    return found


class TestNotesAreUprightInCjk:
    @SHEETS
    def test_the_finder_finds_the_italic_notes(self, path):
        names = {selector for _, selector in _italics(path)}
        expected = {
            "main.css": {
                ".setting-description",
                ".custom-sound-status",
                ".unsent-text-preview",
                ".aiia-kshelp-hint",
            },
            "webview.css": {".unsent-text-preview", ".markdown-content em"},
        }[path.name]
        assert expected <= names, sorted(expected - names)

    @SHEETS
    def test_each_italic_note_has_an_upright_rule_for_the_three_languages(self, path):
        for _, selector in _italics(path):
            if selector in ITALIC_KEPT:
                continue
            assert _uprights(path, _classes(selector)), (
                f"{path.name}: {selector} is italic, and a font of Chinese, Japanese or Korean has no italic, "
                "so the browser would slant the upright glyphs; add an upright rule for :lang(zh), "
                ":lang(ja) and :lang(ko), or list the italic as kept with the reason"
            )

    @SHEETS
    def test_the_upright_rule_wins_the_cascade(self, path):
        rules = _rules_of(path)
        for _, selector in _italics(path):
            if selector in ITALIC_KEPT:
                continue
            uprights = _uprights(path, _classes(selector))
            assert uprights
            for upright_index, upright in uprights:
                # Every rule that sets an italic on this class must lose to the upright one.
                for index, (_, selectors, declarations) in enumerate(rules):
                    if declarations.get("font-style") != "italic":
                        continue
                    for other in selectors:
                        if not _classes(selector) <= _classes(other):
                            continue
                        mine, theirs = _specificity(upright), _specificity(other)
                        assert mine > theirs or (
                            mine == theirs and upright_index > index
                        ), f"{upright} loses to {other}"

    def test_the_kept_italics_are_still_italic_rules(self):
        names = {selector for _, selector in _italics(PANEL_CSS)}
        for selector in ITALIC_KEPT:
            assert selector in names

    def test_every_kept_italic_has_a_reason(self):
        for selector, reason in ITALIC_KEPT.items():
            assert len(reason.split()) >= 5, selector

    def test_the_language_of_the_document_is_what_the_rules_read(self):
        # :lang() reads the lang attribute of the root, which the page and the panel set from the language
        # of the UI and keep up to date when it changes.
        page = (MAIN_CSS.parent.parent / "js" / "i18n.js").read_text(encoding="utf-8")
        panel = (PANEL_CSS.parent / "i18n.js").read_text(encoding="utf-8")
        assert "docEl.lang = currentLang" in page
        assert "docEl.lang = currentLang" in panel


# ---- (B) the rows -----------------------------------------------------------------------------------------


class TestRowsAreDividedByALine:
    CARD_PROPERTIES = (
        "border",
        "border-width",
        "border-style",
        "border-color",
        "border-radius",
        "background",
        "background-color",
        "box-shadow",
        "padding",
    )

    def test_a_row_is_not_a_card(self):
        base = _declarations(MAIN_CSS, ".prompt-row")
        assert not [name for name in self.CARD_PROPERTIES if name in base], base

    def test_a_line_and_room_come_between_two_rows(self):
        rule = _declarations(MAIN_CSS, ".prompt-row + .prompt-row")
        assert re.fullmatch(
            r"1px solid rgba\(255, 255, 255, 0\.\d+\)", rule["border-top"]
        )
        assert rule["padding-top"] == "0.75rem"

    def test_the_light_theme_draws_the_line_in_ink_and_no_card(self):
        selector = '[data-theme="light"] .prompt-row + .prompt-row'
        red, green, blue, alpha = _rgba(
            _declarations(MAIN_CSS, selector)["border-top-color"]
        )
        assert max(red, green, blue) < 100 and 0 < alpha <= 0.3
        assert not _declarations(MAIN_CSS, '[data-theme="light"] .prompt-row')

    def test_a_phone_has_less_room_between_rows_and_no_card_padding(self):
        assert _declarations(MAIN_CSS, ".prompt-row + .prompt-row", context=PHONE) == {
            "padding-top": "0.5rem"
        }
        assert not _declarations(MAIN_CSS, ".prompt-row", context=PHONE)

    def test_the_list_still_spaces_its_rows(self):
        rule = _declarations(MAIN_CSS, ".prompt-list")
        assert rule["display"] == "flex" and rule["flex-direction"] == "column"
        assert rule["gap"] == "0.75rem"

    def test_the_first_row_has_no_line_above_it(self):
        # The line is on the second row and the ones after it, so the first row has none, and a list of one
        # row is a row without a line.
        selectors = [
            selector
            for _, selectors, declarations in _rules_of(MAIN_CSS)
            for selector in selectors
            if "border-top" in declarations and ".prompt-row" in selector
        ]
        assert selectors
        assert all(".prompt-row + .prompt-row" in selector for selector in selectors)


# ---- (C) the press ----------------------------------------------------------------------------------------


def _last_alpha(value: str) -> float:
    """The alpha of the last rgba() in a value, whatever is around it (a var() with a fallback, for one)."""
    found = re.findall(r"rgba\([^)]*,\s*([\d.]+)\s*\)", value)
    assert found, value
    return float(found[-1])


class TestAPressIsAnswered:
    ACTIVE = f".prompt-row-btn:active{NOT_DISABLED}"
    HOVER = f".prompt-row-btn:hover{NOT_DISABLED}"
    LIGHT = '[data-theme="light"] '

    def test_the_button_goes_down_by_one_pixel_and_the_fill_is_stronger_than_a_hover(
        self,
    ):
        press = _declarations(MAIN_CSS, self.ACTIVE)
        hover = _declarations(MAIN_CSS, self.HOVER)
        assert press["transform"] == "translateY(1px)"
        assert _last_alpha(press["background"]) > _last_alpha(hover["background"])

    def test_the_light_theme_has_its_own_stronger_fill(self):
        press = _declarations(MAIN_CSS, self.LIGHT + self.ACTIVE)
        hover = _declarations(MAIN_CSS, self.LIGHT + self.HOVER)
        red, green, blue, alpha = _rgba(press["background"])
        assert max(red, green, blue) < 100, "ink on a light page"
        assert alpha > _last_alpha(hover["background"])

    def test_a_button_that_is_off_does_not_move_or_light_up(self):
        selectors = [
            selector
            for _, selectors, _ in _rules_of(MAIN_CSS)
            for selector in selectors
            if ".prompt-row-btn" in selector and ":active" in selector
        ]
        assert len(selectors) == 2, selectors
        assert all(NOT_DISABLED in selector for selector in selectors), selectors

    def test_the_press_is_not_animated(self):
        # A transition on the transform would make the answer arrive after the click; the fill may fade.
        transition = _declarations(MAIN_CSS, ".prompt-row-btn")["transition"]
        assert "transform" not in transition

    def test_the_panel_buttons_get_a_fill_stronger_than_a_hover(self):
        press = _declarations(PANEL_CSS, f".settings-prompt-btn:active{NOT_DISABLED}")
        hover = _declarations(PANEL_CSS, f".settings-prompt-btn:hover{NOT_DISABLED}")
        assert _last_alpha(press["background"]) > _last_alpha(hover["background"])

    def test_the_panel_press_leaves_the_buttons_that_are_off_alone(self):
        selectors = [
            selector
            for _, selectors, _ in _rules_of(PANEL_CSS)
            for selector in selectors
            if ".settings-prompt-btn" in selector and ":active" in selector
        ]
        assert len(selectors) == 1, selectors
        assert NOT_DISABLED in selectors[0]


# ---- (D) the stripe ---------------------------------------------------------------------------------------

# A thick border on one side of a box, with the reason that it stays.
SIDE_STRIPES_KEPT = {
    ".markdown-content blockquote": "a quotation is marked by a bar on its edge in every text on the web",
}


class TestNoStripeOnOneSide:
    @SHEETS
    def test_the_unsent_bar_has_a_border_on_all_four_sides(self, path):
        rule = _declarations(path, ".unsent-text-bar")
        sides = [
            name
            for name in rule
            if re.fullmatch(r"border-(left|right|top|bottom)(-[a-z]+)?", name)
        ]
        assert not sides, sides
        assert rule["border"].startswith("1px solid"), rule["border"]

    def test_the_page_draws_that_border_in_the_brand_colour(self):
        border = _declarations(MAIN_CSS, ".unsent-text-bar")["border"]
        match = re.fullmatch(r"1px solid (rgba\(217, 119, 87, [\d.]+\))", border)
        assert match, border
        assert 0.3 <= _rgba(match.group(1))[3] <= 0.6

    def test_the_panel_draws_it_in_the_colour_of_the_focus_of_the_theme(self):
        border = _declarations(PANEL_CSS, ".unsent-text-bar")["border"]
        assert re.search(r"var\(\s*--vscode-focusBorder\s*,", border), border

    @SHEETS
    def test_no_other_box_has_a_thick_stripe_on_its_left_or_right_edge(self, path):
        found = []
        for _, selectors, declarations in _rules_of(path):
            for name, value in declarations.items():
                if not re.fullmatch(r"border-(left|right)(-width)?", name):
                    continue
                width = re.match(r"(\d+(?:\.\d+)?)px", value)
                if not width or float(width.group(1)) < 3:
                    continue
                found.extend(s for s in selectors if s not in SIDE_STRIPES_KEPT)
        assert not found, (
            f"{path.name}: {found} has a stripe of 3 px or more on one side, which marks a templated "
            "interface; draw the border on all four sides, or list the box as kept with the reason"
        )

    @SHEETS
    def test_every_kept_stripe_has_a_reason_and_is_still_there(self, path):
        names = {
            selector
            for _, selectors, declarations in _rules_of(path)
            if "border-left" in declarations
            for selector in selectors
        }
        for selector, reason in SIDE_STRIPES_KEPT.items():
            assert len(reason.split()) >= 5, selector
            assert selector in names, (
                f"{path.name}: {selector} is listed as a kept stripe and has none; "
                "remove it from the list"
            )
