"""Multi-select options sit in a sticky bottom tray with a resizable, scrollable list.

``#options-dock`` uses ``position: sticky; bottom: 0``; ancestors avoid becoming scroll containers
(``overflow: clip`` on ``.container``). List height caps at ``min(var(--aiia-options-height, 40vh), 70vh)``;
a grip adjusts height (pointer and keyboard) and persists in ``localStorage``. ``scroll-margin-bottom``
keeps message links visible above the tray.

Tests read template, CSS, and JS; Node exercises resize math without a browser.

The Rust cutover removed the Python code that this file tested. Only the template and stylesheet checks stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE_DIR = REPO_ROOT / "src" / "ai_intervention_agent"
STATIC_DIR = PACKAGE_DIR / "static"
MAIN_CSS = STATIC_DIR / "css" / "main.css"
TEMPLATE = PACKAGE_DIR / "templates" / "web_ui.html"
LOCALES = STATIC_DIR / "locales"

PHONE = "@media (max-width: 768px)"
SMALL_PHONE = "@media (max-width: 480px)"

Rule = tuple[str, str, dict[str, str]]


def _split_selectors(prelude: str) -> list[str]:
    """Split a selector list on the commas that are not inside ``(...)`` or ``[...]``."""
    parts: list[str] = []
    depth = 0
    current: list[str] = []
    for char in prelude:
        if char in "([":
            depth += 1
        elif char in ")]":
            depth -= 1
        if char == "," and depth == 0:
            parts.append("".join(current))
            current = []
        else:
            current.append(char)
    parts.append("".join(current))
    return [" ".join(part.split()) for part in parts if part.strip()]


def _parse_css(text: str) -> list[Rule]:
    """``(enclosing at-rules, selector, declarations)`` of every style rule, nested ones included."""
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    rules: list[Rule] = []
    stack: list[str] = []
    buffer: list[str] = []
    index = 0
    while index < len(text):
        char = text[index]
        if char == "{":
            prelude = " ".join("".join(buffer).split())
            buffer = []
            if prelude.startswith("@"):
                stack.append(prelude)
                index += 1
                continue
            end = text.index("}", index)
            declarations: dict[str, str] = {}
            for declaration in text[index + 1 : end].split(";"):
                name, separator, value = declaration.partition(":")
                if separator:
                    declarations[name.strip().lower()] = " ".join(value.split())
            for selector in _split_selectors(prelude):
                rules.append((" ".join(stack), selector, declarations))
            index = end + 1
            continue
        if char == "}":
            if stack:
                stack.pop()
            buffer = []
        else:
            buffer.append(char)
        index += 1
    return rules


RULES = _parse_css(MAIN_CSS.read_text(encoding="utf-8"))


def _merged(selector: str, context: str = "") -> dict[str, str]:
    """Every declaration of the rules with exactly this selector inside this at-rule, later wins."""
    merged: dict[str, str] = {}
    found = False
    for rule_context, rule_selector, declarations in RULES:
        if rule_selector == selector and rule_context == context:
            merged.update(declarations)
            found = True
    assert found, f"no rule for {selector!r} in {context or 'the top level'}"
    return merged


def _declared_anywhere(selector: str, prefix: str) -> list[tuple[str, str, str]]:
    """``(context, property, value)`` for every declaration of ``selector`` that starts with ``prefix``."""
    return [
        (context, name, value)
        for context, rule_selector, declarations in RULES
        if rule_selector == selector
        for name, value in declarations.items()
        if name.startswith(prefix)
    ]


def _closing_div(template: str, start: int) -> int:
    """Index just past the ``</div>`` that closes the ``<div`` found at ``start``."""
    depth = 0
    for match in re.finditer(r"<div\b|</div>", template[start:]):
        depth += 1 if match.group(0).startswith("<div") else -1
        if depth == 0:
            return start + match.end()
    raise AssertionError("unbalanced <div> in the template")


def _template() -> str:
    return TEMPLATE.read_text(encoding="utf-8")


class TestTemplate:
    def test_the_tray_wraps_the_list_and_the_grip_and_precedes_the_separator(
        self,
    ) -> None:
        template = _template()
        start = template.index('<div class="options-dock" id="options-dock">')
        end = _closing_div(template, start)
        dock = template[start:end]

        assert template.count('id="options-dock"') == 1
        assert template.count('id="options-container"') == 1
        assert '<div class="options-container hidden" id="options-container">' in dock
        assert dock.count('id="options-resize-handle"') == 1
        assert dock.index('id="options-container"') < dock.index(
            'id="options-resize-handle"'
        )
        assert end <= template.index('id="separator"')
        assert template.index("skeleton-block") < start

    def test_the_grip_is_a_keyboard_operable_separator(self) -> None:
        template = _template()
        match = re.search(
            r'<div\s+class="options-resize-handle"(?P<attributes>[^>]*)></div>',
            template,
            re.S,
        )
        assert match is not None, "the grip is missing from the template"
        attributes = dict(re.findall(r'([\w-]+)="([^"]*)"', match.group("attributes")))

        assert attributes["role"] == "separator"
        assert attributes["aria-orientation"] == "horizontal"
        assert attributes["aria-controls"] == "options-container"
        assert attributes["tabindex"] == "0"
        assert attributes["id"] == "options-resize-handle"
        assert attributes["data-i18n-aria-label"] == "page.optionsResize"
        assert attributes["data-i18n-title"] == "page.optionsResizeHint"
        assert attributes["aria-label"].strip() and attributes["title"].strip()
        assert "style" not in attributes

    def test_the_grip_texts_exist_in_every_locale_of_the_page(self) -> None:
        for locale in ("en", "zh-CN", "zh-TW", "_pseudo/pseudo"):
            page = json.loads((LOCALES / f"{locale}.json").read_text("utf-8"))["page"]
            assert page["optionsResize"].strip(), locale
            assert page["optionsResizeHint"].strip(), locale


class TestStylesheet:
    def test_the_tray_is_pinned_to_the_bottom_of_the_window(self) -> None:
        dock = _merged(".options-dock")

        assert dock["position"] == "sticky"
        assert dock["bottom"] == "0"
        assert 10 < int(dock["z-index"]) < 900  # over the message, under the pop-ups
        assert "display" not in dock, "a flex tray would shrink the list to its content"

    def test_a_flex_layout_does_not_lift_the_tray_by_the_margin_of_the_list(
        self,
    ) -> None:
        """In a flex column the margin of the list stays inside the tray (in block layout it
        collapses through it), so the sticky edge moves down by that margin to keep the list
        itself flush with the window."""
        gap = _merged(".options-container")["margin-bottom"]

        assert gap == "1.25rem"
        assert _merged(".feedback-group", PHONE)["display"] == "flex"
        assert _merged(".options-dock", PHONE)["bottom"] == f"-{gap}"
        assert "display" not in _merged(".feedback-group")

    def test_the_list_is_as_tall_as_its_options_up_to_a_cap_and_scrolls(self) -> None:
        options = _merged(".options-container")

        assert options["max-height"] == "min(var(--aiia-options-height, 40vh), 70vh)"
        assert options["overflow-y"] == "auto"
        assert options["overscroll-behavior"] == "contain"
        assert options["display"] == "flex"
        assert options["flex-direction"] == "column"

    def test_the_list_is_a_framed_card_because_it_overlaps_the_message(self) -> None:
        options = _merged(".options-container")

        assert options["background"] == "var(--bg-secondary)"
        assert options["border"] == "1px solid var(--border-secondary)"
        assert options["border-radius"] == "24px"
        assert options["box-shadow"] == "var(--shadow-md)"
        assert options["padding-bottom"].startswith("calc(0.5rem + env(safe-area-")

    def test_the_list_has_a_scroll_bar_in_both_themes(self) -> None:
        bar = _merged(".options-container::-webkit-scrollbar")
        assert int(bar["width"].removesuffix("px")) >= 6

        dark = _merged(".options-container::-webkit-scrollbar-thumb")["background"]
        light = _merged(
            '[data-theme="light"] .options-container::-webkit-scrollbar-thumb'
        )["background"]
        assert dark and light and dark != light
        assert _merged(".options-container::-webkit-scrollbar-track")["background"] in (
            "transparent",
            "none",
        )

    def test_the_grip_is_a_resize_target(self) -> None:
        grip = _merged(".options-resize-handle")

        assert grip["cursor"] == "ns-resize"
        assert grip["touch-action"] == "none"
        assert grip["position"] == "absolute"
        assert grip["top"] == "0"
        assert int(grip["height"].removesuffix("px")) >= 12
        assert _merged(".options-resize-handle:focus-visible")[
            "outline-offset"
        ].startswith("-")
        assert _merged(".options-container.hidden + .options-resize-handle") == {
            "display": "none"
        }

    def test_the_tray_works_without_has_and_without_a_script(self) -> None:
        selectors = [
            selector
            for _, selector, _ in RULES
            if "options-dock" in selector
            or "options-resize-handle" in selector
            or "options-container" in selector
        ]

        assert selectors
        assert all(":has(" not in selector for selector in selectors)

    def test_container_clips_instead_of_hiding_so_that_sticky_works(self) -> None:
        css = MAIN_CSS.read_text(encoding="utf-8")

        fallback_then_clip = re.search(
            r"\n\.container \{[^}]*?overflow: hidden;\s*overflow: clip;", css
        )
        assert fallback_then_clip is not None, (
            ".container needs `overflow: hidden; overflow: clip;` in this order"
        )
        for context, name, value in _declared_anywhere(".container", "overflow"):
            assert value in ("hidden", "clip", "visible"), (context, name, value)

    def test_no_ancestor_of_the_tray_is_a_scroll_container(self) -> None:
        """Sticky is relative to the nearest scrolling ancestor: the page has to be it."""
        for selector in (".feedback-group", ".content", "#content-container"):
            for context, name, value in _declared_anywhere(selector, "overflow"):
                assert value in ("visible", "clip"), (selector, context, name, value)
        for context in ("", PHONE, SMALL_PHONE):
            assert "overflow-y" not in _merged(".content", context)
            assert "overflow" not in _merged(".content", context)

    def test_focusable_message_elements_stay_clear_of_the_tray(self) -> None:
        margin = _merged(".description :is(a[href], button, summary, [tabindex])")

        assert margin["scroll-margin-bottom"] == "var(--aiia-options-reserve, 0px)"
        assert not [
            rule
            for rule in RULES
            if "scroll-padding-bottom" in rule[2] or "scroll-padding" in rule[2]
        ], "a page-wide scroll-padding scrolls the page whenever the tray gets focus"

    def test_the_stylesheet_declares_the_defaults_of_the_variables_the_script_writes(
        self,
    ) -> None:
        """A custom property that only a script sets is a typo waiting to happen (see
        ``TestCSSVariableReferenceIntegrity``): ``:root`` declares both, with the value the
        ``var()`` fallbacks use, so a page the script has not touched looks the same."""
        defaults = _merged(":root")
        css = MAIN_CSS.read_text(encoding="utf-8")

        assert defaults["--aiia-options-height"] == "40vh"
        assert defaults["--aiia-options-reserve"] == "0px"
        for name in ("--aiia-options-height", "--aiia-options-reserve"):
            assert f"var({name}, {defaults[name]})" in css
