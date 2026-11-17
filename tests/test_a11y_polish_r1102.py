r"""Locks a11y CSS and markup: placeholder contrast (WCAG 4.5:1), keyboard rings in ``@layer a11y``,
and heading levels on the Web UI page and the VS Code panel.

Tests read parsed stylesheets (contrast ratios, focus ring rules) and document heading order in both pages.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css"
MAIN_CSS = STATIC / "main.css"
STATE_CSS = STATIC / "tri-state-panel.css"
TEMPLATE = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
VSCODE = REPO_ROOT / "packages" / "vscode"
PANEL_CSS = VSCODE / "webview.css"
PANEL_TS = VSCODE / "webview.ts"

# ---- a small reader of a style sheet ------------------------------------------------------------------


def _split_selectors(prelude: str) -> list[str]:
    """The selectors of a rule: split at the commas that are not inside a pair of parentheses.

    ``:is(.a, .b):lang(zh)`` is one selector; a split at every comma would cut it in two.
    """
    parts: list[str] = []
    depth, start = 0, 0
    for index, char in enumerate(prelude):
        if char in "([":
            depth += 1
        elif char in ")]":
            depth -= 1
        elif char == "," and depth == 0:
            parts.append(prelude[start:index])
            start = index + 1
    parts.append(prelude[start:])
    return parts


def _flatten(css: str) -> list[tuple[tuple[str, ...], list[str], dict[str, str]]]:
    """Every style rule as (the at-rules around it, its selectors, its declarations)."""
    css = re.sub(r"/\*.*?\*/", "", css, flags=re.S)
    rules: list[tuple[tuple[str, ...], list[str], dict[str, str]]] = []
    context: list[str] = []
    i, n = 0, len(css)
    while i < n:
        brace = css.find("{", i)
        semicolon = css.find(";", i)
        if semicolon != -1 and (brace == -1 or semicolon < brace):
            i = semicolon + 1  # "@layer a, b;" and the like
            continue
        if brace == -1:
            break
        prelude = css[i:brace].strip()
        if prelude.startswith("@"):
            if prelude.split()[0] in ("@media", "@layer", "@supports", "@container"):
                context.append(" ".join(prelude.split()))
                i = brace + 1
                continue
            depth, j = (
                1,
                brace + 1,
            )  # @keyframes, @font-face: one block, no rules of ours
            while depth and j < n:
                depth += css[j] == "{"
                depth -= css[j] == "}"
                j += 1
            i = j
            continue
        end = css.find("}", brace)
        declarations: dict[str, str] = {}
        for part in css[brace + 1 : end].split(";"):
            name, colon, value = part.partition(":")
            if colon:
                declarations[name.strip()] = " ".join(value.split())
        selectors = [" ".join(s.split()) for s in _split_selectors(prelude)]
        rules.append((tuple(context), selectors, declarations))
        i = end + 1
        while context:
            closing = re.match(r"\s*\}", css[i:])
            if not closing:
                break
            context.pop()
            i += closing.end()
    return rules


def _rules_of(path: Path) -> list[tuple[tuple[str, ...], list[str], dict[str, str]]]:
    return _flatten(path.read_text(encoding="utf-8"))


def _declarations(
    path: Path, selector: str, *, context: tuple[str, ...] = ()
) -> dict[str, str]:
    """The declarations of one selector in one context; later rules win, like the cascade."""
    merged: dict[str, str] = {}
    for ctx, selectors, declarations in _rules_of(path):
        if ctx == context and selector in selectors:
            merged.update(declarations)
    return merged


# ---- WCAG contrast --------------------------------------------------------------------------------------


def _channel(value: float) -> float:
    value /= 255
    return value / 12.92 if value <= 0.03928 else ((value + 0.055) / 1.055) ** 2.4


def _luminance(rgb: tuple[float, float, float]) -> float:
    r, g, b = (_channel(v) for v in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def _contrast(a: tuple[float, float, float], b: tuple[float, float, float]) -> float:
    high, low = sorted((_luminance(a), _luminance(b)), reverse=True)
    return (high + 0.05) / (low + 0.05)


def _rgba(value: str) -> tuple[int, int, int, float]:
    match = re.fullmatch(
        r"rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*(?:,\s*([\d.]+)\s*)?\)",
        value.replace("!important", "").strip(),
    )
    assert match, value
    alpha = float(match.group(4)) if match.group(4) is not None else 1.0
    return int(match.group(1)), int(match.group(2)), int(match.group(3)), alpha


def _on(value: str, box: tuple[int, int, int]) -> float:
    """Contrast of a colour with alpha, drawn over a box of one colour."""
    r, g, b, alpha = _rgba(value)
    shown = (
        r * alpha + box[0] * (1 - alpha),
        g * alpha + box[1] * (1 - alpha),
        b * alpha + box[2] * (1 - alpha),
    )
    return _contrast(shown, box)


# The boxes, as the browser measured them on the real page: the Bark fields lie on the dialog and a
# fold of it (59 to 63 on each channel at rest) and a field with focus adds 3% of white (about 70); in
# the light theme the darkest box a placeholder meets is the cream of the feedback textarea; the
# textarea of the code dialog is 3% of white on the dialog (51 on the red and green channels).
DARK_BOX_OF_A_FIELD_WITH_FOCUS = (70, 70, 68)
LIGHT_DARKEST_BOX = (232, 230, 220)
DARK_BOX_OF_THE_CODE_TEXTAREA = (51, 51, 49)
AA_FOR_TEXT = 4.5


class TestPlaceholdersCanBeRead:
    def test_the_check_tells_the_old_values_from_the_new_ones(self) -> None:
        # a test that passes for the old 50% would pin nothing
        assert _on("rgba(245, 245, 247, 0.5)", DARK_BOX_OF_A_FIELD_WITH_FOCUS) < 3.6
        assert _on("rgba(20, 20, 19, 0.5)", LIGHT_DARKEST_BOX) < 3.4
        assert _on("rgb(117, 117, 117)", DARK_BOX_OF_THE_CODE_TEXTAREA) < 3

    def test_the_fields_of_the_settings_page_in_the_dark_theme(self) -> None:
        colour = _declarations(MAIN_CSS, ".setting-input::placeholder")["color"]
        assert _on(colour, DARK_BOX_OF_A_FIELD_WITH_FOCUS) >= AA_FOR_TEXT, colour

    def test_the_fields_of_the_settings_page_in_the_light_theme(self) -> None:
        colour = _declarations(
            MAIN_CSS, '[data-theme="light"] .setting-input::placeholder'
        )["color"]
        assert _on(colour, LIGHT_DARKEST_BOX) >= AA_FOR_TEXT, colour

    def test_a_placeholder_stays_lighter_than_what_is_typed(self) -> None:
        # not so strong that it reads as a value that is already there
        for selector, key in (
            (".setting-input::placeholder", 245),
            ('[data-theme="light"] .setting-input::placeholder', 20),
        ):
            colour = _declarations(MAIN_CSS, selector)["color"]
            r, _g, _b, alpha = _rgba(colour)
            assert r == key
            assert alpha <= 0.75, (selector, colour)

    def test_the_code_dialog_has_a_dark_rule_of_its_own(self) -> None:
        colour = _declarations(MAIN_CSS, ".code-paste-textarea::placeholder")["color"]
        assert _on(colour, DARK_BOX_OF_THE_CODE_TEXTAREA) >= AA_FOR_TEXT, colour

    def test_the_light_theme_still_colours_every_textarea(self) -> None:
        # the dark rule above must not be what the light theme shows
        light = _declarations(MAIN_CSS, '[data-theme="light"] textarea::placeholder')
        assert "!important" in light["color"]

    def test_the_panel_takes_the_colour_of_the_theme(self) -> None:
        for selector in ("input::placeholder", "textarea::placeholder"):
            colour = _declarations(PANEL_CSS, selector)["color"]
            assert re.match(
                r"var\(\s*--vscode-input-placeholderForeground\s*,", colour
            ), colour
            # a host that does not send the variable would leave the colour unset, and an
            # unset colour is the colour of the typed text
            assert "color-mix(" in colour, colour


HEADER_CONTROLS = (".settings-btn", ".theme-toggle-btn", ".settings-close-btn")


def _focus_rules_of(selector_class: str) -> list[tuple[str, dict[str, str]]]:
    found = []
    for ctx, selectors, declarations in _rules_of(MAIN_CSS):
        if "@layer a11y" in ctx:
            continue
        for selector in selectors:
            if re.search(rf"{re.escape(selector_class)}(?![\w-])", selector) and (
                ":focus" in selector
            ):
                found.append((selector, declarations))
    return found


class TestTheKeyboardSeesARing:
    @pytest.mark.parametrize("control", HEADER_CONTROLS)
    def test_the_halo_is_for_a_click_and_the_ring_for_a_key(self, control: str) -> None:
        rules = _focus_rules_of(control)
        assert rules, f"{control} lost the halo that a click leaves"
        for selector, declarations in rules:
            assert ":focus:not(:focus-visible)" in selector, selector
            assert "outline" not in declarations, selector
            assert "box-shadow" in declarations, selector

    def test_the_light_halo_of_the_settings_button_is_still_the_brand_colour(
        self,
    ) -> None:
        # Light theme: focus halo stays on brand colour, not ``--border-focus`` blue.
        shadow = _declarations(
            MAIN_CSS, '[data-theme="light"] .settings-btn:focus:not(:focus-visible)'
        )["box-shadow"]
        assert re.search(r"rgba\(\s*217\s*,\s*119\s*,\s*87", shadow)

    def test_the_layer_has_a_ring_that_these_controls_now_show(self) -> None:
        ring = _declarations(MAIN_CSS, ":focus-visible", context=("@layer a11y",))
        assert ring["outline"].startswith("2px solid")
        assert "--focus-ring-color" in ring["outline"]
        assert ring["outline-offset"] == "2px"

    @pytest.mark.parametrize("control", (*HEADER_CONTROLS, ".ios-a2hs-banner__dismiss"))
    def test_no_rule_outside_the_layer_takes_the_ring_away(self, control: str) -> None:
        for ctx, selectors, declarations in _rules_of(MAIN_CSS):
            if "@layer a11y" in ctx:
                continue
            for selector in selectors:
                if not re.search(rf"{re.escape(control)}(?![\w-])", selector):
                    continue
                if ":not(:focus-visible)" in selector:
                    continue
                outline = declarations.get("outline", "")
                assert not re.fullmatch(r"none|0", outline), (selector, outline)

    def test_the_banner_dismiss_button_has_no_faint_ring_of_its_own(self) -> None:
        css = MAIN_CSS.read_text(encoding="utf-8")
        assert ".ios-a2hs-banner__dismiss:focus-visible" not in css
        # and the button itself is still styled (the rule that the iOS test looks for)
        assert ".ios-a2hs-banner__dismiss" in css


def _heading_levels(markup: str) -> list[int]:
    return [int(m) for m in re.findall(r"<h([1-6])[\s>]", markup)]


def _skips(levels: list[int], *, top: int) -> list[tuple[int, int]]:
    """Pairs (previous, next) where the level goes down by more than one, plus a bad start."""
    bad: list[tuple[int, int]] = []
    previous = top - 1
    for level in levels:
        if level > previous + 1:
            bad.append((previous, level))
        previous = level
    return bad


class TestTheOutlineHasNoGap:
    def test_the_page_goes_down_one_level_at_a_time(self) -> None:
        levels = _heading_levels(TEMPLATE.read_text(encoding="utf-8"))
        assert levels[0] == 1
        assert _skips(levels, top=1) == []
        assert levels.count(1) == 1, "one h1: the name of the page"

    def test_the_helper_sees_a_gap(self) -> None:
        assert _skips([1, 3], top=1) == [(1, 3)]
        assert _skips([2], top=1) == [(0, 2)]
        assert _skips([1, 2, 3, 2, 3, 4, 3], top=1) == []

    def test_the_panel_has_no_level_above_its_first_title(self) -> None:
        levels = _heading_levels(PANEL_TS.read_text(encoding="utf-8"))
        assert levels, "the panel names its three states"
        assert set(levels) == {2}

    def test_the_three_state_panels_use_h2_on_both_screens(self) -> None:
        for path in (TEMPLATE, PANEL_TS):
            markup = path.read_text(encoding="utf-8")
            openings = list(re.finditer(r'<(h[1-6]) class="aiia-tsp-title"', markup))
            assert len(openings) == 3, path.name
            for opening in openings:
                closing = re.search(r"</(h[1-6])>", markup[opening.end() :])
                assert closing, path.name
                assert (opening.group(1), closing.group(1)) == ("h2", "h2"), path.name

    def test_each_dialog_title_is_h2_and_its_sections_h3_and_groups_h4(self) -> None:
        markup = TEMPLATE.read_text(encoding="utf-8")
        for title_id in ("code-paste-title", "settings-title"):
            assert re.search(rf'<h2 id="{title_id}"', markup), title_id
        assert not re.search(r"<h[45]\b[^>]*settings-main-title", markup)
        assert all(
            tag == "h3"
            for tag in re.findall(r"<(h[1-6])\b[^>]*\bsettings-main-title", markup)
        )
        assert all(
            tag == "h4"
            for tag in re.findall(r"<(h[1-6])\b[^>]*\bsetting-subgroup-title", markup)
        )

    def test_the_selectors_name_the_element_that_the_markup_uses(self) -> None:
        css = MAIN_CSS.read_text(encoding="utf-8")
        assert ".settings-header h3" not in css, "a selector of the old level is left"
        flat = {
            (ctx, selector)
            for ctx, selectors, _ in _rules_of(MAIN_CSS)
            for selector in selectors
        }
        assert ((), ".settings-header h2") in flat
        assert any(s == ".settings-header h2" and c for c, s in flat), (
            "the rule of the narrow screen"
        )

    def test_the_title_classes_give_size_margin_and_weight_themselves(self) -> None:
        # the reason the change of the level cannot change what is drawn: the browser's own size and
        # margin for a level are not used by any of these
        for path, selector in (
            (MAIN_CSS, ".settings-main-title"),
            (MAIN_CSS, ".setting-subgroup-title"),
            (MAIN_CSS, ".settings-header h2"),
            (STATE_CSS, ".aiia-tsp-title"),
        ):
            declarations = {}
            for ctx, selectors, found in _rules_of(path):
                if selector in selectors and not any("max-width" in c for c in ctx):
                    declarations.update(found)
            for needed in ("font-size", "font-weight"):
                assert needed in declarations, (selector, needed)
            assert "margin" in declarations, selector


class TestTheStyleSheetsStillParse:
    @pytest.mark.parametrize(
        "path", (MAIN_CSS, PANEL_CSS, STATE_CSS), ids=lambda p: p.name
    )
    def test_the_reader_finds_every_rule(self, path: Path) -> None:
        # a reader that silently skipped rules would turn every test above into a pass of nothing:
        # count the blocks that are neither an at-rule nor a step of a keyframe animation, and
        # require the reader to have found exactly that many style rules
        css = re.sub(r"/\*.*?\*/", "", path.read_text(encoding="utf-8"), flags=re.S)
        blocks = css.count("{")
        at_rules = len(
            re.findall(
                r"@(?:media|layer|supports|container|keyframes|-webkit-keyframes|font-face)[^{;]*\{",
                css,
            )
        )
        steps = 0
        for opening in re.finditer(r"@(?:-webkit-)?keyframes[^{]*\{", css):
            depth, j = 1, opening.end()
            while depth:
                depth += css[j] == "{"
                depth -= css[j] == "}"
                j += 1
            steps += css[opening.end() : j].count("{")
        assert len(_flatten(css)) == blocks - at_rules - steps

    def test_the_layer_of_the_rings_is_found(self) -> None:
        assert any(ctx == ("@layer a11y",) for ctx, _, _ in _rules_of(MAIN_CSS))
        assert any(ctx == ("@layer a11y",) for ctx, _, _ in _rules_of(PANEL_CSS))
