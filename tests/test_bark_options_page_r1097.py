"""Web UI settings page edits eleven Bark push options in line with ``bark_options.py``.

Runs ``settings-manager.js`` in Node (load, type, save, test, reset), reads ``web_ui.html``,
``main.css``, locales, and the Python registry.

Pins: (A) readers match Python per sample, including whitespace split and numeric parsing;
(B) option table, save/load, validation, volume row, test push, reset; (C) markup, i18n,
fold hidden when Bark is off.

After the cutover the Python registry and the page script are gone. This file keeps the tests of the template, the stylesheet, the locales and the guides, which stay. The limits that the registry held are written out below.
"""

from __future__ import annotations

import json
import re
from html.parser import HTMLParser
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest

# The limits that the Python registry (``bark_options.py``) held when the product was removed.
bark_options = SimpleNamespace(
    BARK_OPTION_DEFAULTS=dict.fromkeys(
        (
            "bark_level",
            "bark_volume",
            "bark_sound",
            "bark_call",
            "bark_group",
            "bark_is_archive",
            "bark_ttl",
            "bark_subtitle",
            "bark_image",
            "bark_markdown",
            "bark_retract",
        )
    ),
    BARK_VOLUME_MIN=0,
    BARK_VOLUME_MAX=10,
    BARK_VOLUME_DEFAULT=5,
    BARK_TTL_MAX=31536000,
    BARK_LINE_MAX=100,
    BARK_IMAGE_MAX=2048,
    BARK_LEVELS=("default", "active", "timeSensitive", "passive", "critical"),
    BARK_ARCHIVE_MODES=("default", "always", "never"),
)

REPO_ROOT = Path(__file__).resolve().parents[1]
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
TEMPLATE = PACKAGE / "templates" / "web_ui.html"
MAIN_CSS = PACKAGE / "static" / "css" / "main.css"
LOCALES = PACKAGE / "static" / "locales"
CONFIGURATION_DOCS = (
    REPO_ROOT / "docs" / "configuration.md",
    REPO_ROOT / "docs" / "configuration.zh-CN.md",
)

SERVER_KEYS = tuple(bark_options.BARK_OPTION_DEFAULTS)
BOX_IDS = {key: key.replace("_", "-") for key in SERVER_KEYS}

KINDS = {
    "bark_level": ("select", None),
    "bark_volume": ("input", "number"),
    "bark_sound": ("input", "text"),
    "bark_call": ("input", "checkbox"),
    "bark_group": ("input", "text"),
    "bark_is_archive": ("select", None),
    "bark_ttl": ("input", "number"),
    "bark_subtitle": ("input", "text"),
    "bark_image": ("input", "url"),
    "bark_markdown": ("input", "checkbox"),
    "bark_retract": ("input", "checkbox"),
}


# --------------------------------------------------------------------------------------------------
# (C) The markup, the style, the texts
# --------------------------------------------------------------------------------------------------


class Page(HTMLParser):
    """The elements of the template by id, with their attributes and the text of the ones that have a key."""

    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.by_id: dict[str, dict[str, Any]] = {}
        self.order: list[str] = []
        self.stack: list[dict[str, Any]] = []
        self.texts: dict[str, str] = {}
        self.i18n_nodes: list[dict[str, Any]] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        attributes = {
            name: (value if value is not None else "") for name, value in attrs
        }
        node = {
            "tag": tag,
            "attrs": attributes,
            "ancestors": list(self.stack),
            "text": "",
        }
        if tag not in {
            "input",
            "br",
            "meta",
            "link",
            "img",
            "hr",
            "source",
            "path",
            "line",
            "circle",
            "polyline",
            "rect",
        }:
            self.stack.append(node)
        if "id" in attributes:
            self.by_id[attributes["id"]] = node
            self.order.append(attributes["id"])
        if any(name.startswith("data-i18n") for name in attributes):
            self.i18n_nodes.append(node)

    def handle_startendtag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        self.handle_starttag(tag, attrs)
        if self.stack and self.stack[-1]["tag"] == tag:
            self.stack.pop()

    def handle_endtag(self, tag: str) -> None:
        for index in range(len(self.stack) - 1, -1, -1):
            if self.stack[index]["tag"] == tag:
                node = self.stack.pop(index)
                del self.stack[index:]
                node["closed"] = True
                break

    def handle_data(self, data: str) -> None:
        for node in self.stack:
            node["text"] += data


@pytest.fixture(scope="module")
def page() -> Page:
    parser = Page()
    parser.feed(TEMPLATE.read_text(encoding="utf-8"))
    return parser


def _locale(name: str) -> dict[str, Any]:
    return json.loads((LOCALES / f"{name}.json").read_text(encoding="utf-8"))


def _lookup(tree: dict[str, Any], dotted: str) -> Any:
    node: Any = tree
    for part in dotted.split("."):
        if not isinstance(node, dict) or part not in node:
            return None
        node = node[part]
    return node


def _words(text: str) -> str:
    return " ".join(text.split())


def _inside(node: dict[str, Any], element_id: str) -> bool:
    return any(item["attrs"].get("id") == element_id for item in node["ancestors"])


class TestTheMarkup:
    @pytest.mark.parametrize("server_key", SERVER_KEYS)
    def test_every_option_has_a_box_of_the_right_kind(
        self, server_key: str, page: Page
    ) -> None:
        node = page.by_id[BOX_IDS[server_key]]
        tag, kind = KINDS[server_key]
        assert node["tag"] == tag
        if kind is not None:
            assert node["attrs"]["type"] == kind

    def test_the_numbers_have_the_limits_of_the_registry(self, page: Page) -> None:
        volume = page.by_id["bark-volume"]["attrs"]
        assert (volume["min"], volume["max"], volume["step"]) == (
            str(bark_options.BARK_VOLUME_MIN),
            str(bark_options.BARK_VOLUME_MAX),
            "1",
        )
        assert volume["value"] == str(bark_options.BARK_VOLUME_DEFAULT)
        ttl = page.by_id["bark-ttl"]["attrs"]
        assert (ttl["min"], ttl["max"], ttl["step"]) == (
            "0",
            str(bark_options.BARK_TTL_MAX),
            "1",
        )
        assert ttl["value"] == "0"
        for node in (volume, ttl):
            assert node["inputmode"] == "numeric"

    def test_the_texts_have_the_lengths_of_the_registry(self, page: Page) -> None:
        assert page.by_id["bark-sound"]["attrs"]["maxlength"] == "64"
        assert page.by_id["bark-group"]["attrs"]["maxlength"] == str(
            bark_options.BARK_LINE_MAX
        )
        assert page.by_id["bark-subtitle"]["attrs"]["maxlength"] == str(
            bark_options.BARK_LINE_MAX
        )
        assert page.by_id["bark-image"]["attrs"]["maxlength"] == str(
            bark_options.BARK_IMAGE_MAX
        )

    def test_the_choices_are_the_choices_of_the_registry(self, page: Page) -> None:
        options = [
            node["attrs"]["value"]
            for node in page.i18n_nodes
            if node["tag"] == "option" and _inside(node, "bark-level")
        ]
        assert options == list(bark_options.BARK_LEVELS)
        options = [
            node["attrs"]["value"]
            for node in page.i18n_nodes
            if node["tag"] == "option" and _inside(node, "bark-is-archive")
        ]
        assert options == list(bark_options.BARK_ARCHIVE_MODES)

    def test_the_boxes_are_not_filled_in_by_the_browser_or_a_password_manager(
        self, page: Page
    ) -> None:
        for key in ("bark_sound", "bark_group", "bark_subtitle", "bark_image"):
            assert page.by_id[BOX_IDS[key]]["attrs"].get("autocomplete") == "off", key
        for key in ("bark_sound", "bark_image"):
            assert page.by_id[BOX_IDS[key]]["attrs"].get("spellcheck") == "false", key

    @pytest.mark.parametrize("server_key", SERVER_KEYS)
    def test_every_box_has_a_label_and_a_hint_that_describes_it(
        self, server_key: str, page: Page
    ) -> None:
        node = page.by_id[BOX_IDS[server_key]]
        assert any(item["tag"] == "label" for item in node["ancestors"]), (
            "the label names the box"
        )
        assert node["attrs"]["aria-describedby"] == f"{BOX_IDS[server_key]}-hint"
        hint = page.by_id[node["attrs"]["aria-describedby"]]
        assert hint["tag"] == "p"
        assert "setting-description" in hint["attrs"]["class"].split()
        assert hint["attrs"]["data-i18n"].startswith("settings.bark")

    def test_the_fold_is_closed_and_inside_the_part_that_hides_with_bark(
        self, page: Page
    ) -> None:
        fold = page.by_id["bark-options"]
        assert fold["tag"] == "details"
        assert "open" not in fold["attrs"]
        assert _inside(fold, "bark-settings-fields")
        summaries = [node for node in page.i18n_nodes if node["tag"] == "summary"]
        assert len(summaries) == 1
        assert summaries[0]["attrs"]["data-i18n"] == "settings.barkOptionsSummary"

    def test_every_box_is_inside_the_fold(self, page: Page) -> None:
        for key in SERVER_KEYS:
            assert _inside(page.by_id[BOX_IDS[key]], "bark-options"), key

    def test_the_volume_row_starts_hidden(self, page: Page) -> None:
        row = page.by_id["bark-volume-item"]
        assert "hidden" in row["attrs"]
        assert _inside(page.by_id["bark-volume"], "bark-volume-item")

    def test_the_groups_are_fieldsets_with_a_legend(self, page: Page) -> None:
        fieldsets = [
            node
            for node in page.i18n_nodes
            if node["tag"] == "legend" and _inside(node, "bark-options")
        ]
        assert [node["attrs"]["data-i18n"] for node in fieldsets] == [
            "settings.barkSectionConnection",
            "settings.barkSectionAlert",
            "settings.barkSectionContent",
            "settings.barkSectionHistory",
        ]
        for legend in fieldsets:
            assert legend["ancestors"][-1]["tag"] == "fieldset"

    def test_the_test_button_comes_after_the_fold(self, page: Page) -> None:
        assert page.order.index("bark-options") < page.order.index(
            "test-bark-notification-btn"
        )
        assert page.order.index("bark-device-key") < page.order.index("bark-options")
        # The address, the icon, and the tap action sit inside the fold, first.
        assert page.order.index("bark-options") < page.order.index("bark-url")
        assert page.order.index("bark-url-template") < page.order.index("bark-level")

    def test_the_ids_are_unique(self) -> None:
        text = TEMPLATE.read_text(encoding="utf-8")
        for key in SERVER_KEYS:
            assert text.count(f'id="{BOX_IDS[key]}"') == 1, key
        assert text.count('id="bark-options"') == 1
        assert text.count('id="bark-volume-item"') == 1


class TestTheTexts:
    def _keys(self, page: Page) -> list[tuple[str, str, dict[str, Any]]]:
        found = []
        for node in page.i18n_nodes:
            if (
                not _inside(node, "bark-options")
                and node["attrs"].get("id") != "bark-options"
            ):
                continue
            for name, value in node["attrs"].items():
                if name.startswith("data-i18n"):
                    found.append((name, value, node))
        return found

    def test_the_fold_uses_many_keys(self, page: Page) -> None:
        keys = {value for _, value, _ in self._keys(page)}
        assert len(keys) >= 30

    @pytest.mark.parametrize("locale", ["en", "zh-CN", "zh-TW"])
    def test_every_key_of_the_fold_is_in_every_locale(
        self, locale: str, page: Page
    ) -> None:
        tree = _locale(locale)
        missing = [
            value
            for _, value, _ in self._keys(page)
            if not isinstance(_lookup(tree, value), str) or not _lookup(tree, value)
        ]
        assert not missing

    def test_the_fallback_text_of_the_page_reads_like_the_english_locale(
        self, page: Page
    ) -> None:
        english = _locale("en")
        wrong = []
        for name, key, node in self._keys(page):
            written = _lookup(english, key)
            if name == "data-i18n" and _words(node["text"]) != _words(written):
                wrong.append((key, _words(node["text"])[:50]))
            elif (
                name == "data-i18n-placeholder"
                and node["attrs"]["placeholder"] != written
            ):
                wrong.append((key, node["attrs"]["placeholder"]))
        assert not wrong

    def test_the_two_warnings_name_the_formats_that_the_page_checks(self) -> None:
        english = _locale("en")
        sound = english["status"]["barkSoundInvalid"]
        assert "64" in sound
        image = english["status"]["barkImageInvalid"]
        assert (
            str(bark_options.BARK_IMAGE_MAX) in image
            and "http://" in image
            and "https://" in image
        )

    def test_the_hints_say_the_limits_of_the_registry(self) -> None:
        english = _locale("en")["settings"]
        assert str(bark_options.BARK_LINE_MAX) in english["barkSubtitleHint"]
        assert str(bark_options.BARK_LINE_MAX) in english["barkGroupHint"]
        assert "31,536,000" in english["barkTtlHint"]
        assert "1.5.2" in english["barkRetractHint"]
        assert "2.2.5" in english["barkRetractHint"]
        assert "Background App Refresh" in english["barkRetractHint"]

    @pytest.mark.parametrize(
        ("doc", "locale", "mention"),
        [
            (CONFIGURATION_DOCS[0], "en", "a fold named “{name}”"),
            (CONFIGURATION_DOCS[1], "zh-CN", "名为“{name}”的折叠区"),
        ],
        ids=["english", "chinese"],
    )
    def test_the_configuration_pages_name_the_fold_the_way_the_page_does(
        self, doc: Path, locale: str, mention: str
    ) -> None:
        name = _locale(locale)["settings"]["barkOptionsSummary"]
        sentence = mention.format(name=name)
        assert sentence in doc.read_text(encoding="utf-8"), (
            f"{doc.name} lacks {sentence!r}"
        )


class TestTheStyle:
    css = MAIN_CSS.read_text(encoding="utf-8")

    def _rule(self, selector: str) -> str:
        match = re.search(re.escape(selector) + r"\s*\{([^}]*)\}", self.css)
        assert match, selector
        return match.group(1)

    def test_the_summary_is_a_touch_target(self) -> None:
        rule = self._rule(".bark-options-summary")
        assert re.search(r"min-height:\s*2\.75rem", rule), "44 px at the base size"
        assert "cursor: pointer" in rule
        assert "list-style: none" in rule

    def test_the_browser_markers_are_taken_off_and_one_arrow_is_drawn(self) -> None:
        assert "display: none" in self._rule(
            ".bark-options-summary::-webkit-details-marker"
        )
        assert "transform: rotate(-45deg)" in self._rule(
            ".bark-options-summary::before"
        )
        assert "transform: rotate(45deg)" in self._rule(
            ".bark-options[open] > .bark-options-summary::before"
        )

    def test_the_turn_of_the_arrow_is_shortened_by_the_reduced_motion_rule_of_the_page(
        self,
    ) -> None:
        arrow = self._rule(".bark-options-summary::before")
        assert re.search(r"transition:\s*transform", arrow)
        reduced = re.search(
            r"@media \(prefers-reduced-motion: reduce\)\s*\{\s*\*,\s*\*::before,\s*\*::after\s*\{([^}]*)\}",
            self.css,
        )
        assert reduced and "transition-duration: 0.01ms !important" in reduced.group(1)

    def test_a_fieldset_looks_like_a_caption_and_its_rows(self) -> None:
        rule = self._rule(".bark-option-group")
        assert "border: 0" in rule and "min-width: 0" in rule

    def test_the_light_theme_has_its_own_colours(self) -> None:
        for selector in (
            '[data-theme="light"] .bark-options',
            '[data-theme="light"] .bark-options-summary',
            '[data-theme="light"] .bark-option-legend',
        ):
            rule = self._rule(selector)
            assert re.search(r"(?:color|background|border-color):", rule), selector

    FIELD_HINT = ".bark-fields .setting-label.has-input + .setting-description"
    BOX = '.setting-label input[type="checkbox"]'
    # The width queries of the page that change the rows of the settings, from wide to narrow.
    TIERS = {
        "wide": [],
        "tablet": ["max-width: 768px"],
        "phone": ["max-width: 768px", "max-width: 480px"],
    }

    def _depth_at(self, selector: str) -> int:
        """How many blocks (a media query, for one) enclose the first rule of ``selector``."""
        before = self.css[: self.css.index(selector)]
        before = re.sub(r"/\*.*?\*/", "", before, flags=re.DOTALL)
        return before.count("{") - before.count("}")

    def _media_body(self, query: str) -> str:
        """The body of the first ``@media (query)`` that holds the rule of ``.setting-description``."""
        plain = re.sub(r"/\*.*?\*/", "", self.css, flags=re.DOTALL)
        for opening in re.finditer(re.escape(f"@media ({query})") + r"\s*\{", plain):
            depth, end = 1, opening.end()
            while depth:
                depth += (plain[end] == "{") - (plain[end] == "}")
                end += 1
            body = plain[opening.end() : end - 1]
            if ".setting-description {" in body:
                return body
        raise AssertionError(
            f"no @media ({query}) holds the rule of .setting-description"
        )

    @staticmethod
    def _declarations(rule: str) -> dict[str, str]:
        return {
            name: value.strip()
            for name, value in re.findall(r"([\w-]+):\s*([^;]+);", rule)
        }

    def _effective(self, selector: str, width: str) -> dict[str, str]:
        """What the rules of ``selector`` set at a width: the plain rule, then the media rules that apply."""
        plain = re.sub(r"/\*.*?\*/", "", self.css, flags=re.DOTALL)
        found: dict[str, str] = {}
        top = re.search(r"(?m)^" + re.escape(selector) + r"\s*\{([^}]*)\}", plain)
        if top:
            found.update(self._declarations(top.group(1)))
        for query in self.TIERS[width]:
            inner = re.search(
                r"(?m)^\s+" + re.escape(selector) + r"\s*\{([^}]*)\}",
                self._media_body(query),
            )
            if inner:
                found.update(self._declarations(inner.group(1)))
        return found

    @staticmethod
    def _px(value: str) -> float:
        if value.endswith("rem"):
            return float(value[:-3]) * 16
        if value.endswith("px"):
            return float(value[:-2])
        assert float(value) == 0, value
        return 0.0

    @pytest.mark.parametrize("width", ["wide", "tablet", "phone"])
    def test_the_hint_of_a_check_box_starts_under_the_words_of_the_box(
        self, width: str
    ) -> None:
        label = self._effective(".setting-label", width)
        box = self._effective(self.BOX, width)
        note = self._effective(".setting-description", width)
        words = (
            self._px(label["padding"]) + self._px(box["width"]) + self._px(label["gap"])
        )
        assert self._px(note["margin-left"]) == words, (
            f"{width}: the padding, the box and the gap of the label make {words} px"
        )

    @pytest.mark.parametrize("width", ["wide", "tablet", "phone"])
    def test_the_hint_of_a_field_starts_at_the_edge_of_the_field(
        self, width: str
    ) -> None:
        label = self._effective(".setting-label", width)
        hint = self._effective(self.FIELD_HINT, width)
        assert self._px(hint["margin-left"]) == self._px(label["padding"]), (
            f"{width}: the field sits inside the padding of its label"
        )

    def test_the_rule_for_the_hint_of_a_field_is_not_only_for_a_phone(self) -> None:
        assert self._depth_at(self.FIELD_HINT) == 0, (
            "inside a media query the hint of a field kept the indent of a check box on a wide screen"
        )

    def test_the_note_of_the_address_check_starts_under_its_title(self) -> None:
        selector = ".bark-base-url-status .setting-description"
        assert re.search(r"margin-left:\s*0\s*;", self._rule(selector)), (
            "no indent: the note has no field and no check box to line up with"
        )
        assert self._depth_at(selector) == 0
