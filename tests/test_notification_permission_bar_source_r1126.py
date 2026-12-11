"""R1126 source contract: permission bar markup, locales, and CSS (no JS harness).

Locks the shipped template / locale / stylesheet surface that ``permission.rs`` draws.
Behaviour of ``renderPermissionHint`` stays in the Rust UI crate; this file is the static twin
of the parked Python markup/locale/style cases.
"""

from __future__ import annotations

import json
import re
from html.parser import HTMLParser
from pathlib import Path
from typing import Any

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
TEMPLATE = PACKAGE / "templates" / "web_ui.html"
MAIN_CSS = PACKAGE / "static" / "css" / "main.css"
LOCALES = PACKAGE / "static" / "locales"
LANGUAGES = ("en", "zh-CN", "zh-TW")

ENABLE = "notify.permissionBar.enable"
ENABLE_BUTTON = "notify.permissionBar.enableButton"
BLOCKED = "notify.permissionBar.blocked"
DISMISS = "notify.permissionBar.dismiss"
BAR_KEYS = (ENABLE, ENABLE_BUTTON, BLOCKED, DISMISS)


def _locale(language: str) -> dict[str, Any]:
    return json.loads((LOCALES / f"{language}.json").read_text(encoding="utf-8"))


def _leaf(data: dict[str, Any], dotted: str) -> Any:
    for part in dotted.split("."):
        assert isinstance(data, dict) and part in data, f"{dotted!r} is missing"
        data = data[part]
    return data


class _Node:
    def __init__(
        self, tag: str, attrs: dict[str, str | None], parent: _Node | None
    ) -> None:
        self.tag = tag
        self.attrs = attrs
        self.parent = parent
        self.children: list[_Node] = []
        self.text = ""

    def classes(self) -> list[str]:
        return list((self.attrs.get("class") or "").split())

    def find(self, predicate: Any) -> _Node | None:
        if predicate(self):
            return self
        for child in self.children:
            found = child.find(predicate)
            if found:
                return found
        return None

    def all_text(self) -> str:
        return " ".join(
            part
            for part in [self.text, *(child.all_text() for child in self.children)]
            if part.strip()
        )


class _Tree(HTMLParser):
    VOID = frozenset(
        {
            "area",
            "base",
            "br",
            "col",
            "embed",
            "hr",
            "img",
            "input",
            "link",
            "meta",
            "param",
            "source",
            "track",
            "wbr",
        }
    )

    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.root = _Node("#root", {}, None)
        self.stack = [self.root]

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        node = _Node(tag, dict(attrs), self.stack[-1])
        self.stack[-1].children.append(node)
        if tag not in self.VOID:
            self.stack.append(node)

    def handle_startendtag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        self.stack[-1].children.append(_Node(tag, dict(attrs), self.stack[-1]))

    def handle_endtag(self, tag: str) -> None:
        for depth in range(len(self.stack) - 1, 0, -1):
            if self.stack[depth].tag == tag:
                del self.stack[depth:]
                return

    def handle_data(self, data: str) -> None:
        self.stack[-1].text += data


def _template_tree() -> _Node:
    tree = _Tree()
    tree.feed(TEMPLATE.read_text(encoding="utf-8"))
    return tree.root


def _bar() -> _Node:
    bar = _template_tree().find(lambda n: n.attrs.get("id") == "notif-permission-bar")
    assert bar is not None, 'no element with id="notif-permission-bar" in web_ui.html'
    return bar


def _words(text: str) -> str:
    return " ".join(text.split())


def _child(bar: _Node, class_name: str) -> _Node:
    child = bar.find(lambda n: class_name in n.classes())
    assert child is not None, f"the bar has no .{class_name}"
    return child


def _rules(css: str) -> list[tuple[str, str]]:
    css = re.sub(r"/\*.*?\*/", "", css, flags=re.S)
    return [
        (" ".join(m.group(1).split()), m.group(2))
        for m in re.finditer(r"([^{}]+)\{([^{}]*)\}", css)
    ]


def _selectors(css: str) -> set[str]:
    return {
        selector.strip()
        for prelude, _body in _rules(css)
        for selector in prelude.split(",")
    }


class TestTheMarkup:
    def test_the_bar_sits_in_the_container_right_after_the_header(self) -> None:
        bar = _bar()
        container = bar.parent
        assert container is not None
        assert container.classes() == ["container"]
        assert container.attrs.get("role") == "main"
        elements = container.children
        previous = elements[elements.index(bar) - 1]
        assert previous.classes() == ["header"]

    def test_it_is_hidden_and_is_a_status(self) -> None:
        bar = _bar()
        assert "hidden" in bar.attrs
        assert bar.attrs.get("role") == "status"
        assert bar.classes() == ["notif-permission-bar"]

    def test_the_text_is_written_by_the_language_engine(self) -> None:
        text = _child(_bar(), "notif-permission-bar__text")
        assert text.attrs.get("data-i18n") == ENABLE

    def test_the_enable_button_is_a_button_with_words(self) -> None:
        action = _child(_bar(), "notif-permission-bar__action")
        assert action.tag == "button"
        assert action.attrs.get("type") == "button"
        assert action.attrs.get("data-i18n") == ENABLE_BUTTON

    def test_the_dismiss_button_has_a_name_in_every_language(self) -> None:
        dismiss = _child(_bar(), "notif-permission-bar__dismiss")
        assert dismiss.tag == "button"
        assert dismiss.attrs.get("type") == "button"
        assert dismiss.attrs.get("data-i18n-aria-label") == DISMISS
        assert (dismiss.attrs.get("aria-label") or "").strip()

    def test_the_words_before_the_language_loads_are_the_english_locale(self) -> None:
        en = _locale("en")
        bar = _bar()
        text = _words(_child(bar, "notif-permission-bar__text").all_text())
        action = _words(_child(bar, "notif-permission-bar__action").all_text())
        dismiss = _child(bar, "notif-permission-bar__dismiss")
        assert text == _leaf(en, ENABLE)
        assert action == _leaf(en, ENABLE_BUTTON)
        assert dismiss.attrs.get("aria-label") == _leaf(en, DISMISS)
        assert dismiss.attrs.get("title") == _leaf(en, DISMISS)

    def test_the_bar_has_no_cjk_and_no_inline_style(self) -> None:
        html = TEMPLATE.read_text(encoding="utf-8")
        start = html.index('id="notif-permission-bar"')
        start = html.rindex("<div", 0, start)
        # Closing of the outer bar div: find matching depth is heavy; take through dismiss SVG close.
        end = html.index("</div>", html.index("notif-permission-bar__dismiss", start))
        markup = html[start:end]
        assert not re.search(r"[\u3400-\u9fff\u3000-\u303f\uff00-\uffef]", markup)
        assert "style=" not in markup


class TestTheWordsInEveryLanguage:
    @pytest.mark.parametrize("language", LANGUAGES)
    def test_every_key_is_a_sentence_or_a_label(self, language: str) -> None:
        data = _locale(language)
        for key in BAR_KEYS:
            value = _leaf(data, key)
            assert isinstance(value, str)
            assert value.strip() == value
            assert value

    def test_the_three_languages_have_the_same_keys_and_placeholders(self) -> None:
        shapes = {}
        for language in LANGUAGES:
            group = _leaf(_locale(language), "notify.permissionBar")
            shapes[language] = {
                key: re.findall(r"\{\{?\s*\w+\s*\}?\}", value)
                for key, value in group.items()
            }
        assert set(shapes["en"]) == {"enable", "enableButton", "blocked", "dismiss"}
        assert shapes["zh-CN"] == shapes["en"] == shapes["zh-TW"]

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_no_word_names_a_bell(self, language: str) -> None:
        group = _leaf(_locale(language), "notify.permissionBar")
        text = " ".join(group.values()).lower()
        for word in ("bell", "\U0001f514", "\u94c3", "\u9234"):
            assert word not in text

    def test_the_chinese_words_are_chinese(self) -> None:
        for language in ("zh-CN", "zh-TW"):
            for key in BAR_KEYS:
                assert re.search(r"[\u3400-\u9fff]", _leaf(_locale(language), key))

    def test_the_blocked_words_say_what_the_person_can_do(self) -> None:
        en = _locale("en")
        assert "site settings" in _leaf(en, BLOCKED)
        assert "site settings" in _leaf(en, "status.notifFallbackPermDenied")

    def test_the_enable_words_do_not_promise_what_the_button_does_not_do(self) -> None:
        en = _locale("en")
        assert "not allowed yet" in _leaf(en, ENABLE)


class TestTheStyle:
    def test_every_part_of_the_bar_has_a_rule(self) -> None:
        selectors = _selectors(MAIN_CSS.read_text(encoding="utf-8"))
        for selector in (
            ".notif-permission-bar",
            ".notif-permission-bar__text",
            ".notif-permission-bar__action",
            ".notif-permission-bar__dismiss",
        ):
            assert selector in selectors, selector

    def test_the_rule_that_lays_the_bar_out_does_not_override_the_hidden_attribute(
        self,
    ) -> None:
        css = MAIN_CSS.read_text(encoding="utf-8")
        bodies = dict(_rules(css))
        bar_rule = bodies.get(".notif-permission-bar")
        assert bar_rule is not None, ".notif-permission-bar has no rule"
        assert re.search(r"display\s*:\s*(flex|grid|block)", bar_rule)
        assert not re.search(r"display\s*:[^;]*!important", bar_rule)
        assert re.search(r"\[hidden\]\s*\{[^}]*display\s*:\s*none\s*!important", css)

    def test_the_bar_is_in_the_flow_and_not_fixed(self) -> None:
        css = MAIN_CSS.read_text(encoding="utf-8")
        rules = [
            (prelude, body)
            for prelude, body in _rules(css)
            if ".notif-permission-bar" in prelude
        ]
        assert rules, "no rule mentions .notif-permission-bar"
        for prelude, body in rules:
            assert not re.search(r"position\s*:\s*(fixed|absolute|sticky)", body), (
                prelude
            )

    def test_there_is_a_light_theme_variant(self) -> None:
        selectors = _selectors(MAIN_CSS.read_text(encoding="utf-8"))
        assert '[data-theme="light"] .notif-permission-bar' in selectors

    def test_the_button_keeps_its_white_text_in_the_light_theme(self) -> None:
        css = MAIN_CSS.read_text(encoding="utf-8")
        light = [
            body
            for prelude, body in _rules(css)
            if prelude == '[data-theme="light"] .notif-permission-bar__action'
        ]
        assert len(light) == 1, "the light theme has no rule for the button"
        assert re.search(
            r"(?<![-\w])color\s*:\s*(#fff|#ffffff)\s*;?\s*$", light[0], re.I
        )

    def test_the_colours_are_the_brand_colours(self) -> None:
        css = MAIN_CSS.read_text(encoding="utf-8")
        body = " ".join(
            body for prelude, body in _rules(css) if ".notif-permission-bar" in prelude
        )
        assert re.search(r"217,\s*119,\s*87|#d97757|var\(--primary|#a855f7", body, re.I)
        assert not re.search(r"#007aff|#0a84ff|0,\s*122,\s*255", body, re.I)
