"""R1023 — the connection pill in the page header says what is wrong, in the colour of what is wrong.

The pill (``#sse-status-indicator``) is hidden while the live stream works and appears when it
does not: "reconnecting" (amber) while the page retries, "disconnected" (red) once the back-off has
reached its cap.  Three things made it say less than it should (real Chromium on a throw-away
server, the server stopped and started again, and the states forced by hand at 1280 and 390 px):

* **The words never changed.**  The visible label was the static ``Live`` (实时) in every state.
  ``_setSseStatus`` updated the tooltip and the ``aria-label`` but not the text, so the one moment
  the pill is on screen, it read "Live" next to a red tint, with the real state ("Disconnected —
  retrying automatically") only in a tooltip nobody gets on a phone.  Screen readers got nothing
  either: the pill is a live region, and a live region announces changed *text*, not a changed
  attribute.  The words now follow the state ("Reconnecting…", "Offline"; ``Live`` when connected),
  from three short strings of their own, in every language.

* **In the light theme the dot and the words were black.**  The light theme has a catch-all
  ``[data-theme="light"] … span { color: var(--text-primary) }``.  It is more specific than
  inheritance, so the two ``span`` children of the pill did not take the pill's colour: the page
  measured ``rgb(20, 20, 19)`` for both, in every state, and only the faint tint of the pill's
  background told amber from red.  (Same family as R992.)  In the dark theme the colours were
  simply too dark for 12 px text: amber 3.35:1 and red 2.64:1 on the pill.  The pill now takes the
  theme's own warning and error colours (the ones the rest of the page uses), the children take
  the pill's colour, and every state is at least WCAG AA (4.5:1) in both themes.

* **At 390 px the words broke in two.**  The pill is a flex item of the header, next to a title
  that wraps; with nothing to stop it, the pill was squeezed until its two-character label
  wrapped ("实" over "时", a 24 px tall label in a 24 px pill).  The pill now keeps its size and
  its words stay on one line.

Pattern: C (runtime) + cascade - the real ``_setSseStatus`` from ``multi_task.js`` in a Node
``vm`` with the real locale files behind ``_t``; the colours come from the cascade of ``main.css``
worked out the way R992 does (specificity, order, inheritance, the backdrop composed up the DOM
chain of the real page).
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
from pathlib import Path
from typing import Any

import pytest

from tests.test_effective_colours_reach_aa_r992 import (
    AA,
    THEMES,
    El,
    _backdrop,
    _colour,
    _contrast,
    _declared,
    _el,
    _env,
    _sheets,
)
from tests.test_white_on_orange_contrast_r979 import _over, _ratio

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
MULTI_TASK_JS = STATIC / "js" / "multi_task.js"
LOCALES = STATIC / "locales"
LANGUAGES = ("en", "zh-CN", "zh-TW")
SHOWN_STATES = ("reconnecting", "disconnected")
ALL_STATES = ("connected", *SHOWN_STATES)

# state -> (key of the words on the pill, key of the long description in the tooltip)
WORDS_KEY = {
    "connected": "label",
    "reconnecting": "reconnecting",
    "disconnected": "labelDisconnected",
}
LONG_KEY = {
    "connected": "connected",
    "reconnecting": "reconnecting",
    "disconnected": "disconnected",
}
ENGLISH_FALLBACK = {
    "connected": "Live",
    "reconnecting": "Reconnecting…",
    "disconnected": "Offline",
}

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


def _locale(language: str) -> dict[str, Any]:
    return json.loads((LOCALES / f"{language}.json").read_text(encoding="utf-8"))


def _status_strings(language: str) -> dict[str, str]:
    return _locale(language)["page"]["sseStatus"]


# --------------------------------------------------------------------------------------
# A. The words follow the state

_PRELUDE = r"""
const SSE_RECONNECT_MAX_MS = 5000;  // read by the constants that follow in the slice
const LOCALE = __LOCALE__;
const MISSING = __MISSING__;
const EMPTY = __EMPTY__;
function _t(key) {
  if (MISSING) return key;
  if (EMPTY) return '';
  const found = key.split('.').reduce((o, k) => (o && typeof o === 'object' ? o[k] : undefined), LOCALE);
  return typeof found === 'string' ? found : key;
}
function node(initial) {
  const attrs = Object.assign({}, initial);
  return {
    textContent: '',
    attrs,
    setAttribute(name, value) { attrs[name] = String(value); },
    getAttribute(name) { return name in attrs ? attrs[name] : null; },
  };
}
const words = node({ 'data-i18n': 'page.sseStatus.label' });
words.textContent = 'Live';
const dot = node({});
const indicator = node({ 'data-sse-state': 'connected' });
indicator.querySelector = (selector) => {
  if (!__HAS_WORDS__) return null;
  if (selector === '.sse-status-label') return words;
  if (selector === '.sse-status-dot') return dot;
  return null;
};
const document = { getElementById: (id) => (id === 'sse-status-indicator' ? indicator : null) };
function seen() {
  return {
    state: indicator.getAttribute('data-sse-state'),
    words: words.textContent,
    wordsKey: words.getAttribute('data-i18n'),
    title: indicator.getAttribute('title'),
    aria: indicator.getAttribute('aria-label'),
    titleKey: indicator.getAttribute('data-i18n-title'),
  };
}
"""


def _slice_of_multi_task() -> str:
    source = MULTI_TASK_JS.read_text(encoding="utf-8")
    start = source.index("var SSE_STATUS_CONNECTED")
    end = source.index("var _suppressConfigChangedToastUntilMs")
    return source[start:end]


def _run(
    steps: list[str],
    language: str = "en",
    missing: bool = False,
    words: bool = True,
    empty: bool = False,
) -> list[dict[str, Any]]:
    prelude = (
        _PRELUDE.replace("__LOCALE__", json.dumps(_locale(language)))
        .replace("__MISSING__", "true" if missing else "false")
        .replace("__EMPTY__", "true" if empty else "false")
        .replace("__HAS_WORDS__", "true" if words else "false")
    )
    script = (
        prelude
        + _slice_of_multi_task()
        + "\nconst out = [];\n"
        + "".join(
            f"_setSseStatus({json.dumps(step)}); out.push(seen());\n" for step in steps
        )
        + "process.stdout.write(JSON.stringify(out));\n"
    )
    proc = subprocess.run(
        ["node", "-e", script], capture_output=True, text=True, timeout=20, check=False
    )
    if proc.returncode != 0:
        raise AssertionError(f"node exited {proc.returncode}: {proc.stderr}")
    return json.loads(proc.stdout)


@needs_node
class TestTheWordsFollowTheState:
    @pytest.mark.parametrize("language", LANGUAGES)
    @pytest.mark.parametrize("state", ALL_STATES)
    def test_the_words_are_the_short_string_of_the_state(
        self, language: str, state: str
    ) -> None:
        (got,) = _run([state], language)
        assert got["words"] == _status_strings(language)[WORDS_KEY[state]]

    @pytest.mark.parametrize("state", ALL_STATES)
    def test_the_words_carry_the_key_a_language_change_translates_by(
        self, state: str
    ) -> None:
        (got,) = _run([state])
        assert got["wordsKey"] == f"page.sseStatus.{WORDS_KEY[state]}"

    @pytest.mark.parametrize("language", LANGUAGES)
    @pytest.mark.parametrize("state", ALL_STATES)
    def test_control_the_tooltip_and_the_aria_label_keep_the_long_description(
        self, language: str, state: str
    ) -> None:
        (got,) = _run([state], language)
        long_text = _status_strings(language)[LONG_KEY[state]]
        assert got["title"] == long_text
        assert got["aria"] == long_text
        assert got["state"] == state

    def test_every_step_of_a_longer_story_shows_its_own_words(self) -> None:
        story = [
            "reconnecting",
            "disconnected",
            "reconnecting",
            "connected",
            "disconnected",
        ]
        got = _run(story)
        strings = _status_strings("en")
        assert [row["words"] for row in got] == [strings[WORDS_KEY[s]] for s in story]

    @pytest.mark.parametrize("state", ALL_STATES)
    def test_words_that_are_not_translated_fall_back_to_english(
        self, state: str
    ) -> None:
        (got,) = _run([state], missing=True)
        assert got["words"] == ENGLISH_FALLBACK[state]

    @pytest.mark.parametrize("state", ALL_STATES)
    def test_words_that_are_translated_to_nothing_fall_back_to_english(
        self, state: str
    ) -> None:
        # ``AIIA_I18N.t`` hands an empty string back as it is; a pill without words is a dot nobody can read.
        (got,) = _run([state], empty=True)
        assert got["words"] == ENGLISH_FALLBACK[state]

    def test_a_page_without_the_label_still_gets_its_state(self) -> None:
        (got,) = _run(["disconnected"], words=False)
        assert got["state"] == "disconnected"
        assert got["title"] == _status_strings("en")["disconnected"]


class TestTheShortStringsExist:
    @pytest.mark.parametrize("language", LANGUAGES)
    @pytest.mark.parametrize("key", sorted(set(WORDS_KEY.values())))
    def test_each_language_has_the_short_string(self, language: str, key: str) -> None:
        text = _status_strings(language).get(key)
        assert isinstance(text, str) and text.strip(), (
            f"{language} lacks page.sseStatus.{key}"
        )

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_short_strings_are_short_enough_for_a_pill(self, language: str) -> None:
        # The pill sits next to the title, the theme button and the settings button on a phone.
        limit = 14 if language == "en" else 8
        for key in WORDS_KEY.values():
            text = _status_strings(language)[key]
            assert len(text) <= limit, (
                f"{language} {key} is {len(text)} characters: {text!r}"
            )

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_three_states_are_told_apart_by_their_words(
        self, language: str
    ) -> None:
        strings = _status_strings(language)
        shown = {strings[WORDS_KEY[state]] for state in ALL_STATES}
        assert len(shown) == 3


# --------------------------------------------------------------------------------------
# B. The colour of the pill reaches its dot and its words, and can be read


def _pill(part: str, state: str, theme: str) -> list[El]:
    """The chain of the real page: the part, the pill, then what the pill sits in."""
    return [
        _el(part),
        _el(
            "span#sse-status-indicator.sse-status-indicator",
            attrs={"data-sse-state": state},
        ),
        _el("div.header-actions"),
        _el("div.header"),
        _el("div.container"),
        _el("body"),
        _el("html", attrs={"data-theme": theme}),
    ]


WORDS = "span.sse-status-label"
DOT = "span.sse-status-dot"


def _colour_of(chain: list[El], theme: str) -> str:
    return _colour(_sheets(), chain, _env(theme)).lower()


class TestTheDotAndTheWordsTakeTheColourOfThePill:
    @pytest.mark.parametrize("theme", THEMES)
    @pytest.mark.parametrize("state", ALL_STATES)
    @pytest.mark.parametrize("part", [WORDS, DOT])
    def test_the_part_is_drawn_in_the_colour_of_the_pill(
        self, theme: str, state: str, part: str
    ) -> None:
        chain = _pill(part, state, theme)
        assert _colour_of(chain, theme) == _colour_of(chain[1:], theme)

    @pytest.mark.parametrize("theme", THEMES)
    @pytest.mark.parametrize("state", SHOWN_STATES)
    def test_that_colour_is_not_the_plain_text_colour(
        self, theme: str, state: str
    ) -> None:
        plain = _env(theme)["--text-primary"].lower()
        assert _colour_of(_pill(WORDS, state, theme), theme) != plain

    @pytest.mark.parametrize("theme", THEMES)
    def test_amber_and_red_are_told_apart(self, theme: str) -> None:
        amber = _colour_of(_pill(WORDS, "reconnecting", theme), theme)
        red = _colour_of(_pill(WORDS, "disconnected", theme), theme)
        assert amber != red


class TestTheWordsCanBeRead:
    @pytest.mark.parametrize("theme", THEMES)
    @pytest.mark.parametrize("state", SHOWN_STATES)
    def test_the_words_reach_aa_on_the_pill(self, theme: str, state: str) -> None:
        ratio = _contrast(_sheets(), _pill(WORDS, state, theme), theme)
        assert ratio >= AA, f"{state} words are {ratio:.2f}:1 on the {theme} pill"

    @pytest.mark.parametrize("theme", THEMES)
    @pytest.mark.parametrize("state", SHOWN_STATES)
    def test_the_dot_reaches_the_contrast_asked_of_a_graphic(
        self, theme: str, state: str
    ) -> None:
        # The dot is painted with its own colour (``background-color: currentColor``) on the pill,
        # so what it stands on is the backdrop of the pill, not its own paint.  A graphic needs 3:1.
        rules, env = _sheets(), _env(theme)
        chain = _pill(DOT, state, theme)
        backdrop = _backdrop(rules, chain[1:], env)
        ratio = _ratio(_over(_colour(rules, chain, env), backdrop), backdrop)
        assert ratio >= 3.0, f"{state} dot is {ratio:.2f}:1 on the {theme} pill"


# --------------------------------------------------------------------------------------
# C. The pill keeps its size and its words stay on one line


def _css() -> str:
    return re.sub(
        r"/\*.*?\*/",
        "",
        (STATIC / "css" / "main.css").read_text(encoding="utf-8"),
        flags=re.S,
    )


PHONE = "@media (max-width: 480px)"


def _phone_rules() -> list[tuple[str, dict[str, str]]]:
    """The rules inside every ``@media (max-width: 480px)`` block of the stylesheet."""
    css = _css()
    found: list[tuple[str, dict[str, str]]] = []
    at = css.find(PHONE)
    while at >= 0:
        start = css.index("{", at)
        depth, end = 0, start
        for end in range(start, len(css)):
            depth += css[end] == "{"
            depth -= css[end] == "}"
            if depth == 0:
                break
        inner = css[start + 1 : end]
        for match in re.finditer(r"([^{}]+)\{([^{}]*)\}", inner):
            selector = " ".join(match.group(1).split())
            decls = {
                name.strip(): value.strip()
                for name, _, value in (
                    part.partition(":")
                    for part in match.group(2).split(";")
                    if ":" in part
                )
            }
            found.append((selector, decls))
        at = css.find(PHONE, end)
    return found


def _phone(selector: str) -> dict[str, str]:
    merged: dict[str, str] = {}
    for found, decls in _phone_rules():
        if selector in [part.strip() for part in found.split(",")]:
            merged.update(decls)
    return merged


RECONNECTING_WORDS = (
    '.sse-status-indicator[data-sse-state="reconnecting"] .sse-status-label'
)


class TestOnAPhoneTheReconnectingPillIsJustItsDot:
    """The header of a phone has no room for words beside the title: a pill with
    "Reconnecting…" next to it made the title wrap onto a third line (header 64 -> 103 px at
    390 px).  Reconnecting lasts a few seconds, so there the pill keeps its pulsing dot and the
    words stay for the screen reader; the words of "Offline" are short and stay."""

    def test_the_words_of_the_reconnecting_pill_are_taken_out_of_the_flow(self) -> None:
        rule = _phone(RECONNECTING_WORDS)
        assert rule.get("position") == "absolute", rule

    def test_but_they_are_not_removed_for_the_screen_reader(self) -> None:
        rule = _phone(RECONNECTING_WORDS)
        assert rule, "no phone rule for the reconnecting words"
        assert rule.get("display") != "none"
        assert rule.get("visibility") != "hidden"
        assert "clip" in rule or "clip-path" in rule, rule

    def test_the_dot_alone_is_a_round_pill(self) -> None:
        rule = _phone('.sse-status-indicator[data-sse-state="reconnecting"]')
        assert rule.get("min-width") == "24px", rule
        assert rule.get("justify-content") == "center", rule

    def test_the_words_of_offline_stay_on_a_phone(self) -> None:
        for selector, decls in _phone_rules():
            if "disconnected" in selector and "sse-status-label" in selector:
                assert decls.get("position") != "absolute", (selector, decls)
                assert decls.get("display") != "none", (selector, decls)

    def test_the_pill_is_a_little_tighter_on_a_phone(self) -> None:
        rule = _phone(".sse-status-indicator")
        padding = rule.get("padding", "")
        assert padding.split()[-1:] in (["8px"], ["6px"], ["7px"]), padding


class TestThePillDoesNotBreak:
    @pytest.mark.parametrize("state", SHOWN_STATES)
    def test_the_words_stay_on_one_line(self, state: str) -> None:
        rules = _sheets()
        chain = _pill(WORDS, state, "light")
        held = [_declared(rules, chain, index, ("white-space",)) for index in (0, 1)]
        assert "nowrap" in held, f"white-space of the words and of the pill: {held}"

    @pytest.mark.parametrize("state", SHOWN_STATES)
    def test_the_pill_is_not_squeezed_by_its_neighbours(self, state: str) -> None:
        rules = _sheets()
        chain = _pill(WORDS, state, "light")
        shrink = _declared(rules, chain, 1, ("flex-shrink",))
        shorthand = (_declared(rules, chain, 1, ("flex",)) or "").split()
        assert shrink == "0" or shorthand == ["none"] or shorthand[:2] == ["0", "0"], (
            f"flex-shrink={shrink!r} flex={shorthand!r}"
        )
