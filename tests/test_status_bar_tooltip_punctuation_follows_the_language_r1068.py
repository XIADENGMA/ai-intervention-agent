"""R1068: the status bar tooltip of the VS Code host punctuates its labels in the language of the window.

``buildStatusBarTooltip`` in ``packages/vscode/extension.ts`` wrote the title as
``AI Intervention Agent（Connected）`` and the task and reason lines as ``Tasks：Active 1  Pending 2
Total 3`` / ``Reason：...`` with the full-width brackets and colon of Chinese typography in every
language.  In an English window that is a full-width colon after "Tasks" and full-width brackets around
"Connected".  R1055 had put the labels into the locale files and the mocha test of it (``host-status-bar-tooltip
.test.js``) wrote the full-width colon into the line it expects for ``en`` as well: the test locked what the
code did, not what an English tooltip should look like.

The punctuation is now picked by ``tooltipPunctuation``: ``zh-CN`` and ``zh-TW`` keep the full-width colon
and brackets, every other language gets the ASCII colon and round brackets, so a language added later is
not written with full-width punctuation by default.  ``serverUrl: ...`` and ``Language: ...`` were ASCII
already and stay.

The tests here run the real ``tooltipPunctuation`` and ``buildStatusBarTooltip`` (cut out of
``extension.ts``, their types taken out by Node itself, see R1067) against the real host locale files, for
the three languages and a fourth that has no locale file of its own (the host falls back to English labels),
for a connected, a disconnected, an unknown and a never-told state; the expected lines are written out
here from the locale files and the punctuation of each language, not read from the code.  The same lines
in a real VS Code extension host are checked by ``packages/vscode/test/host-status-bar-tooltip.test.js``.

Pattern: A + Node runtime (the functions cut out of the host, run against the locale files).
"""

from __future__ import annotations

import json
import re
import subprocess
from pathlib import Path
from typing import Any

import pytest

from tests.test_terminal_notifier_value_escape_r824 import (
    NODE_FLAGS,
    _node_that_strips_types,
    needs_node_that_strips_types,
)

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE = REPO_ROOT / "packages" / "vscode"
EXTENSION_TS = VSCODE / "extension.ts"
LOCALES = VSCODE / "locales"
HOST_TEST = VSCODE / "test" / "host-status-bar-tooltip.test.js"

SERVER_URL = "http://127.0.0.1:8080"

#: (colon, opening bracket, closing bracket) of each language.  ``fr`` has no locale file: the host
#: falls back to the English one for its labels.
PUNCTUATION = {
    "en": (": ", " (", ")"),
    "zh-CN": ("：", "（", "）"),
    "zh-TW": ("：", "（", "）"),
    "fr": (": ", " (", ")"),
}
LOCALE_OF = {"en": "en", "zh-CN": "zh-CN", "zh-TW": "zh-TW", "fr": "en"}
FULL_WIDTH = "（）："

#: One scenario per state the tooltip is built for: what the status poll found, and what it said when it failed.
STATES: dict[str, dict[str, Any]] = {
    "connected": {"state": {"connected": True, "active": 1, "pending": 2}},
    "connected-many": {"state": {"connected": True, "active": 40, "pending": 70}},
    "connected-bad-counts": {
        "state": {"connected": True, "active": "3", "pending": float("nan")}
    },
    "disconnected-with-reason": {
        "state": {"connected": False},
        "error": {"name": "TypeError", "message": "fetch failed"},
    },
    "disconnected-reason-without-name": {
        "state": {"connected": False},
        "error": {"name": "", "message": "HTTP 502"},
    },
    "disconnected-no-reason": {"state": {"connected": False}},
    "unknown": {"state": {"connected": None}},
    "unknown-with-reason": {
        "state": {"connected": None},
        "error": {"name": "NoFetch", "message": "No fetch available"},
    },
    "never-told": {"state": {}},
}


def _slice() -> str:
    """``tooltipPunctuation`` and ``buildStatusBarTooltip``: the source between the two markers."""
    source = EXTENSION_TS.read_text(encoding="utf-8")
    start = source.index("const tooltipPunctuation = ")
    end = source.index("const applyStatusBarPresentation = ", start)
    return source[start:end]


HARNESS = r"""
const fs = require('fs')
const path = require('path')
const { stripTypeScriptTypes } = require('node:module')
const [source, localesDir, scenariosJson] = process.argv.slice(1)
const scenarios = JSON.parse(scenariosJson)
const js = stripTypeScriptTypes(source)
const hostTOf = locale => key => {
  let node = locale
  for (const part of key.split('.')) {
    if (node === null || node === undefined || typeof node !== 'object') return key
    node = node[part]
  }
  return typeof node === 'string' ? node : key
}
const out = []
for (const sc of scenarios) {
  const locale = JSON.parse(fs.readFileSync(path.join(localesDir, sc.locale + '.json'), 'utf8'))
  const build = new Function('hostT', 'hostLang', 'serverUrl', `
    let lastPollError = ${JSON.stringify(sc.error ? sc.error.message : '')}
    let lastPollErrorName = ${JSON.stringify(sc.error ? sc.error.name : '')}
    ${js}
    return buildStatusBarTooltip
  `)(hostTOf(locale), sc.lang, sc.serverUrl)
  const state = {}
  for (const [key, value] of Object.entries(sc.state)) {
    state[key] = value === '__NaN__' ? NaN : value
  }
  out.push(build(state))
}
process.stdout.write(JSON.stringify(out))
"""


def _scenarios() -> list[dict[str, Any]]:
    rows = []
    for lang in PUNCTUATION:
        for name, scenario in STATES.items():
            state = {
                key: ("__NaN__" if value != value else value)  # NaN is not JSON
                for key, value in scenario["state"].items()
            }
            rows.append(
                {
                    "id": f"{lang}/{name}",
                    "lang": lang,
                    "locale": LOCALE_OF[lang],
                    "serverUrl": SERVER_URL,
                    "state": state,
                    **({"error": scenario["error"]} if "error" in scenario else {}),
                }
            )
    return rows


def run_builder(source: str | None = None) -> dict[str, str]:
    """Tooltip text of every scenario, by id, from the real ``buildStatusBarTooltip``."""
    node = _node_that_strips_types()
    assert node is not None
    rows = _scenarios()
    proc = subprocess.run(
        [
            node,
            *NODE_FLAGS,
            "-e",
            HARNESS,
            _slice() if source is None else source,
            str(LOCALES),
            json.dumps(rows),
        ],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    assert proc.returncode == 0, proc.stderr
    texts = json.loads(proc.stdout)
    return {row["id"]: text for row, text in zip(rows, texts, strict=True)}


def _labels(lang: str) -> dict[str, str]:
    data = json.loads((LOCALES / f"{LOCALE_OF[lang]}.json").read_text(encoding="utf-8"))
    section = data["statusBar"]
    assert isinstance(section, dict)
    return section


_MISSING = (
    object()
)  # a state without a ``connected`` at all, which is neither false nor null


def expected_lines(lang: str, name: str) -> list[str]:
    """What the tooltip of ``name`` must say in ``lang``: written from the locale file and the punctuation."""
    colon, opening, closing = PUNCTUATION[lang]
    labels = _labels(lang)
    scenario = STATES[name]
    state = scenario["state"]
    connected = state.get("connected", _MISSING)
    shown = (
        "connected"
        if connected is True
        else "disconnected"
        if connected is False
        else "unknown"
    )
    lines = [f"AI Intervention Agent{opening}{labels[shown]}{closing}"]
    if connected is True:
        active = state["active"] if isinstance(state["active"], int | float) else 0
        pending = state["pending"] if isinstance(state["pending"], int | float) else 0
        pending = 0 if pending != pending else pending
        lines.append(
            f"{labels['tasks']}{colon}{labels['active']} {active}  "
            f"{labels['pending']} {pending}  {labels['total']} {active + pending}"
        )
    else:
        lines.append(f"{labels['tasks']}{colon}--")
    lines.append(f"{labels['language']}: {lang}")
    if connected is False or connected is None:
        lines.append(f"serverUrl: {SERVER_URL}")
        error = scenario.get("error")
        if error:
            prefix = f"{error['name']}: " if error["name"] else ""
            lines.append(f"{labels['reason']}{colon}{prefix}{error['message']}")
    return lines


@pytest.fixture(scope="module")
def tooltips() -> dict[str, str]:
    return run_builder()


@needs_node_that_strips_types
class TestTheTooltipSaysItInTheLanguageOfTheWindow:
    @pytest.mark.parametrize("lang", list(PUNCTUATION))
    @pytest.mark.parametrize("name", list(STATES))
    def test_every_line_of_the_tooltip(
        self, tooltips: dict[str, str], lang: str, name: str
    ) -> None:
        assert tooltips[f"{lang}/{name}"].split("\n") == expected_lines(lang, name)

    @pytest.mark.parametrize("name", list(STATES))
    def test_an_english_tooltip_has_no_full_width_punctuation(
        self, tooltips: dict[str, str], name: str
    ) -> None:
        text = tooltips[f"en/{name}"]
        assert not any(ch in text for ch in FULL_WIDTH), text

    @pytest.mark.parametrize("lang", ["zh-CN", "zh-TW"])
    def test_a_chinese_tooltip_keeps_the_full_width_punctuation(
        self, tooltips: dict[str, str], lang: str
    ) -> None:
        first, second = tooltips[f"{lang}/connected"].split("\n")[:2]
        assert "（" in first and "）" in first
        assert "：" in second
        assert " (" not in first and ": " not in second

    def test_a_language_without_a_locale_of_its_own_is_not_written_full_width(
        self, tooltips: dict[str, str]
    ) -> None:
        # the host falls back to the English labels for it; full-width punctuation is for the
        # Chinese languages, not for "whatever is not English"
        for name in STATES:
            text = tooltips[f"fr/{name}"]
            assert not any(ch in text for ch in FULL_WIDTH), text

    def test_the_lines_that_were_never_full_width_still_are_not(
        self, tooltips: dict[str, str]
    ) -> None:
        for lang in PUNCTUATION:
            lines = tooltips[f"{lang}/disconnected-with-reason"].split("\n")
            assert lines[2] == f"{_labels(lang)['language']}: {lang}"
            assert lines[3] == f"serverUrl: {SERVER_URL}"
            assert lines[4].endswith("TypeError: fetch failed")


class TestTheFullWidthPunctuationHasOnePlace:
    def test_no_other_line_of_the_host_writes_it(self) -> None:
        """A label gets its punctuation from ``tooltipPunctuation``, never from the line that writes it."""
        source = EXTENSION_TS.read_text(encoding="utf-8")
        helper = _slice().split("const buildStatusBarTooltip = ")[0]
        outside = source.replace(helper, "")
        offenders = [
            line.strip()
            for line in outside.splitlines()
            if re.search(f"[{FULL_WIDTH}]", line) and not line.strip().startswith("//")
        ]
        assert offenders == []

    def test_the_helper_names_the_two_chinese_languages_not_the_english_one(
        self,
    ) -> None:
        """``!== "en"`` would write every language that is added later in Chinese typography."""
        helper = _slice().split("const buildStatusBarTooltip = ")[0]
        assert '"zh-CN"' in helper and '"zh-TW"' in helper
        assert '"en"' not in helper


def test_the_host_test_checks_the_punctuation_in_a_real_extension_host() -> None:
    text = HOST_TEST.read_text(encoding="utf-8")
    assert "R1068" in text
    for language in ("'en'", "'zh-CN'", "'zh-TW'"):
        assert language in text
    assert "colon: ': '" in text and "colon: '：'" in text
