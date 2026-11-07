"""R1024 — the volume row of the settings panel does not squeeze its title on a phone.

The row is one flex line, ``title | slider | value``.  The title had ``flex: 1`` (a basis of
zero) and so had the slider, but a slider cannot be made narrower than the 129 px the browser
gives it, so the title got whatever was left.  Measured in Chromium on a throw-away server,
in the light theme, with the settings panel open:

* 390 px: the title is 53 px wide and breaks into two lines (in English "Volume" does not fit
  its 56 px and the row overflows sideways);
* 360 px: the Chinese title ("音量调节", four characters) is 23 px wide and stands on **four
  lines, one character each**, 90 px high;
* 320 px: 16 px wide, four lines, and the row overflows.

360 px is the width of a large share of the phones in use.  A breakpoint would only move the
problem (the panel is 85 % of the screen between 481 and 768 px and the whole screen below, so the
row is 305 px wide at 520 px but 378 px at 480 px, and a longer translation needs more room again),
so the row now wraps by itself: the title and the slider with its value each ask for a width of their own
(``flex: 1 1 14rem``), and when the two do not fit side by side the slider and its value move to a
line below the title.  An item of a wrapping flex line is only ever made narrower than its basis
when it is alone on its line, so the title is never squeezed.  The slider and its value are put in
one wrapper (``.volume-control``) so that a wrap can never separate them (without it, a row in which
the title and the slider fit side by side but the value does not would leave the value alone on a
line).

The tests read the page template and the stylesheet: the template has the wrapper and the marker,
the row wraps, the title's basis is at least what the longest title of any language needs, and the
control's basis is at least what a slider and its value need.  The measurements on the real page are
in the CHANGELOG entry.
"""

from __future__ import annotations

import json
import re
from html.parser import HTMLParser
from pathlib import Path

import pytest

from tests.test_white_on_orange_contrast_r979 import _css, _rules

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
TEMPLATE = PACKAGE / "templates" / "web_ui.html"
LOCALES = PACKAGE / "static" / "locales"
LANGUAGES = ("en", "zh-CN", "zh-TW")

REM = 16.0
# A range input is 129 px wide in every browser that is used here and cannot be made narrower by
# flex alone; the value box has ``min-width: 50px`` and the slider keeps ``1rem`` from it.
SLIDER_PX = 129.0
VALUE_PX = 50.0
SLIDER_GAP_PX = 16.0


# --------------------------------------------------------------------------------------
# the page template, as a tree


class _Node:
    def __init__(self, tag: str, attrs: dict[str, str], parent: _Node | None) -> None:
        self.tag = tag
        self.attrs = attrs
        self.parent = parent
        self.children: list[_Node] = []

    @property
    def classes(self) -> set[str]:
        return set(self.attrs.get("class", "").split())

    def walk(self):
        yield self
        for child in self.children:
            yield from child.walk()


def _parent(node: _Node) -> _Node:
    assert node.parent is not None, f"<{node.tag}> has no parent"
    return node.parent


class _Tree(HTMLParser):
    VOID = {
        "input",
        "br",
        "img",
        "meta",
        "link",
        "hr",
        "source",
        "area",
        "base",
        "col",
        "wbr",
    }

    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.root = _Node("#root", {}, None)
        self._open = self.root

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        node = _Node(tag, {k: (v or "") for k, v in attrs}, self._open)
        self._open.children.append(node)
        if tag not in self.VOID:
            self._open = node

    def handle_startendtag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        node = _Node(tag, {k: (v or "") for k, v in attrs}, self._open)
        self._open.children.append(node)

    def handle_endtag(self, tag: str) -> None:
        node = self._open
        while node is not self.root and node.tag != tag:
            node = _parent(node)
        if node is not self.root:
            self._open = _parent(node)


def _template() -> _Node:
    tree = _Tree()
    tree.feed(TEMPLATE.read_text(encoding="utf-8"))
    return tree.root


def _find(root: _Node, predicate) -> list[_Node]:
    return [node for node in root.walk() if predicate(node)]


def _slider(root: _Node) -> _Node:
    (slider,) = _find(root, lambda n: n.attrs.get("id") == "sound-volume")
    return slider


# --------------------------------------------------------------------------------------
# the stylesheet


def _first(selector: str) -> dict[str, str]:
    """The first rule of ``selector``: the base rule (later ones sit in media queries)."""
    for found, decls in _rules(_css()):
        if found == selector:
            return dict(decls)
    raise AssertionError(f"no rule for {selector}")


def _px(value: str) -> float:
    match = re.fullmatch(r"(-?[0-9.]+)(px|rem)?", value.strip())
    assert match, f"not a length: {value!r}"
    number = float(match.group(1))
    return number * REM if match.group(2) == "rem" else number


def _basis(selector: str) -> float:
    """The flex-basis, in px, of the rule of ``selector`` (``flex: grow shrink basis``)."""
    rule = _first(selector)
    if "flex-basis" in rule:
        return _px(rule["flex-basis"])
    parts = rule.get("flex", "").split()
    assert len(parts) == 3, (
        f"{selector}: flex is {rule.get('flex')!r}, no basis of its own"
    )
    return _px(parts[2])


def _estimated_width(text: str, font_px: float = 16.0) -> float:
    """A generous width of ``text`` in a 600-weight system font: 0.62 em for a Latin
    character, 1 em for a CJK one."""
    return sum(font_px * (1.0 if ord(ch) > 0x2E80 else 0.62) for ch in text)


def _title(language: str) -> str:
    data = json.loads((LOCALES / f"{language}.json").read_text(encoding="utf-8"))
    return data["settings"]["volumeControl"]


ROW = ".setting-label.has-slider"
TITLE = ".setting-label.has-slider .setting-title"
CONTROL = ".volume-control"
SLIDER = ".volume-control .volume-slider"


# --------------------------------------------------------------------------------------
# A. the template


class TestTheSliderAndItsValueAreOnePiece:
    def test_the_row_carries_its_marker(self) -> None:
        slider = _slider(_template())
        label = _parent(_parent(slider))
        assert label.tag == "label"
        assert {"setting-label", "has-slider"} <= label.classes

    def test_the_slider_and_its_value_share_a_wrapper(self) -> None:
        root = _template()
        slider = _slider(root)
        wrapper = _parent(slider)
        assert "volume-control" in wrapper.classes
        values = [n for n in wrapper.children if "volume-value" in n.classes]
        assert len(values) == 1, (
            "the value must sit next to the slider, in the same wrapper"
        )

    def test_the_wrapper_is_a_sibling_of_the_title_inside_the_label(self) -> None:
        slider = _slider(_template())
        label = _parent(_parent(slider))
        titles = [n for n in label.children if "setting-title" in n.classes]
        assert len(titles) == 1
        assert [n.tag for n in label.children] == ["span", "span"]

    def test_control_the_slider_is_still_inside_the_label(self) -> None:
        # A label around the slider is what lets a tap on the title move focus to it.
        slider = _slider(_template())
        node, tags = slider.parent, []
        while node is not None:
            tags.append(node.tag)
            node = node.parent
        assert "label" in tags

    def test_control_the_script_still_finds_its_elements(self) -> None:
        root = _template()
        slider = _slider(root)
        assert slider.attrs.get("type") == "range"
        assert "volume-slider" in slider.classes
        assert len(_find(root, lambda n: "volume-value" in n.classes)) == 1


# --------------------------------------------------------------------------------------
# B. the stylesheet


class TestTheRowWrapsInsteadOfSqueezingItsTitle:
    def test_the_row_wraps(self) -> None:
        assert _first(ROW).get("flex-wrap") == "wrap"

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_title_asks_for_the_width_of_its_words(self, language: str) -> None:
        needed = _estimated_width(_title(language))
        assert _basis(TITLE) >= needed, (
            f"the title basis is {_basis(TITLE):.0f} px; {_title(language)!r} needs about {needed:.0f} px"
        )

    def test_the_title_can_still_grow_to_fill_the_line(self) -> None:
        # On a line of its own the title takes the width of the row, as it did.
        grow = _first(TITLE).get("flex", "").split()[0]
        assert float(grow) >= 1

    def test_the_control_asks_for_the_width_of_a_slider_and_its_value(self) -> None:
        need = SLIDER_PX + SLIDER_GAP_PX + VALUE_PX
        assert _basis(CONTROL) >= need, f"{_basis(CONTROL):.0f} px < {need:.0f} px"

    def test_the_control_lays_out_the_slider_and_the_value_in_a_row(self) -> None:
        rule = _first(CONTROL)
        assert rule.get("display") == "flex"
        assert rule.get("align-items") == "center"

    def test_the_slider_may_shrink_when_the_control_is_alone_on_its_line(self) -> None:
        # Without it a very narrow screen (under 300 px) would make the row overflow.
        assert _first(SLIDER).get("min-width") == "0"

    def test_the_slider_lines_up_with_the_title_when_it_has_a_line_of_its_own(
        self,
    ) -> None:
        margin = _first(SLIDER).get("margin", "")
        parts = margin.split()
        assert len(parts) == 4 and _px(parts[3]) == 0, f"margin is {margin!r}"

    def test_the_slider_keeps_its_distance_from_the_value(self) -> None:
        parts = _first(SLIDER).get("margin", "").split()
        assert len(parts) == 4 and _px(parts[1]) >= 8, parts

    def test_control_only_the_volume_row_wraps(self) -> None:
        # Every other row of the panel stays one line: the base rule of a label has no wrap.
        assert "flex-wrap" not in _first(".setting-label")

    def test_control_the_value_keeps_its_box(self) -> None:
        rule = _first(".volume-value")
        assert _px(rule["min-width"]) == VALUE_PX
        assert rule["text-align"] == "right"
