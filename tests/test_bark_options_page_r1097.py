"""Web UI settings page edits eleven Bark push options in line with ``bark_options.py``.

Runs ``settings-manager.js`` in Node (load, type, save, test, reset), reads ``web_ui.html``,
``main.css``, locales, and the Python registry.

Pins: (A) readers match Python per sample, including whitespace split and numeric parsing;
(B) option table, save/load, validation, volume row, test push, reset; (C) markup, i18n,
fold hidden when Bark is off.
"""

from __future__ import annotations

import json
import re
from html.parser import HTMLParser
from pathlib import Path
from typing import Any

import pytest

from ai_intervention_agent import bark_options
from tests.test_settings_manager_backend_sync_queue_r452 import (
    _node_available,
    _run_node,
    _settings_manager_harness,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
TEMPLATE = PACKAGE / "templates" / "web_ui.html"
SETTINGS_JS = PACKAGE / "static" / "js" / "settings-manager.js"
MAIN_CSS = PACKAGE / "static" / "css" / "main.css"
LOCALES = PACKAGE / "static" / "locales"
CONFIGURATION_DOCS = (
    REPO_ROOT / "docs" / "configuration.md",
    REPO_ROOT / "docs" / "configuration.zh-CN.md",
)

needs_node = pytest.mark.skipif(
    not _node_available(), reason="node runtime unavailable"
)

SERVER_KEYS = tuple(bark_options.BARK_OPTION_DEFAULTS)
PAGE_KEYS = {key: bark_options.camel_case_name(key) for key in SERVER_KEYS}
BOX_IDS = {key: key.replace("_", "-") for key in SERVER_KEYS}
CHECK_BOXES = frozenset({"bark_call", "bark_markdown", "bark_retract"})
STRICT = frozenset({"bark_level", "bark_sound", "bark_is_archive", "bark_image"})
"""The options whose page reader refuses what Python refuses (the others always give a value)."""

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
# Running the real script
# --------------------------------------------------------------------------------------------------

PRELUDE = r"""
const BOX_IDS = __BOX_IDS__;
const elements = {};
for (const id of [...Object.values(BOX_IDS), 'bark-volume-item']) {
  elements[id] = { id, value: '', checked: false, hidden: false };
}
sandbox.document.getElementById = (id) => (
  Object.prototype.hasOwnProperty.call(elements, id) ? elements[id] : null
);
const listeners = {};
sandbox.document.addEventListener = (type, fn) => {
  (listeners[type] = listeners[type] || []).push(fn);
};
const statuses = [];
sandbox.showStatus = (message, type) => { statuses.push([message, type]); };
const change = (id, props) => {
  Object.assign(elements[id], props);
  for (const fn of listeners.change || []) fn({ target: elements[id] });
};
const newManager = (settings) => {
  for (const type of Object.keys(listeners)) delete listeners[type];
  const manager = new exported.SettingsManager();
  manager.settings = { ...manager.defaultSettings, ...(settings || {}) };
  manager.initEventListeners();
  return manager;
};
const optionOf = (serverKey) => exported.BARK_OPTIONS.find((o) => o.server === serverKey);
const out = (value) => { console.log('RESULT ' + JSON.stringify(value)); };
"""


def run_page(case_js: str) -> Any:
    """Run ``case_js`` against the real ``settings-manager.js``; the case calls ``out(value)`` once."""
    prelude = PRELUDE.replace("__BOX_IDS__", json.dumps(BOX_IDS))
    stdout = _run_node(_settings_manager_harness(prelude + case_js))
    # Not splitlines(): it also cuts at U+0085, U+2028 and U+2029, which JSON.stringify leaves as they are.
    lines = [line for line in stdout.split("\n") if line.startswith("RESULT ")]
    assert len(lines) == 1, stdout
    return json.loads(lines[0][len("RESULT ") :])


# --------------------------------------------------------------------------------------------------
# (A) The readers agree with bark_options.py
# --------------------------------------------------------------------------------------------------

SAMPLES: list[Any] = [
    None,
    True,
    False,
    0,
    1,
    -1,
    2,
    5,
    7,
    10,
    11,
    12.5,
    -3.7,
    0.5,
    3600,
    31_536_000,
    31_536_001,
    10**20,
    1e300,
    "",
    " ",
    "\t",
    "\u3000",
    "0",
    "1",
    "5",
    " 7 ",
    "7.9",
    "-1",
    "-0",
    "1e3",
    "1E3",
    "+4",
    ".5",
    "5.",
    "abc",
    "NaN",
    "nan",
    "inf",
    "Infinity",
    "-inf",
    "1e999",
    "-1e999",
    "1e-999",
    "0x10",
    "true",
    "True",
    " true ",
    "\ttrue\n",
    " 1 ",
    " ON ",
    " Y ",
    "\u3000no\u3000",
    "FALSE",
    "yes",
    "no",
    "on",
    "off",
    "y",
    "n",
    "default",
    "Default",
    "active",
    "timeSensitive",
    "timesensitive",
    "TIMESENSITIVE",
    "passive",
    "critical",
    "critial",
    "always",
    "never",
    "Always",
    " never ",
    "minuet",
    "Minuet",
    "my.sound_1-x",
    "-bad",
    ".bad",
    "bad name",
    "x" * 64,
    "x" * 65,
    "\u00fc",
    "https://a.b/c.png",
    "http://a.b",
    "HTTPS://A.B/C",
    "ftp://a.b",
    "https://",
    "https://a b",
    "https://a.b/\u00a0x",
    "https://a.b/\ufeffx",
    "https://a.b/\x1cx",
    "https://" + "x" * 2040,
    "https://" + "x" * 2041,
    "https://a.b/" + "\U0001f600" * 1030,
    "https://a.b/" + "\U0001f600" * 2040,
    "a  b",
    "  a b  ",
    "a\tb\nc",
    "a\x00b",
    "a\x1cb",
    "a\x85b",
    "a\ufeffb",
    "\u3000a\u3000",
    "e\u0301",
    "\U0001f600" * 150,
    "x" * 150,
    "a" * 99 + " b",
    "a" * 99 + "  b",
    "a" * 100 + " b",
    [],
    {},
    [1],
    {"a": 1},
]
"""Values that a box, a file, a client of the REST routes or a bad copy can hold, with the awkward ones
(control characters, the white space that Python and JavaScript see differently, the edges of every
limit, things that are not text or numbers at all)."""


@pytest.fixture(scope="module")
def page_answers() -> dict[str, list[dict[str, Any]]]:
    if not _node_available():
        pytest.skip("node runtime unavailable")
    answers = run_page(
        """
        const samples = __SAMPLES__;
        const result = {};
        for (const option of exported.BARK_OPTIONS) {
          result[option.server] = samples.map((sample) => {
            const value = option.read(sample);
            return value === undefined ? { refused: true } : { value };
          });
        }
        out(result);
        """.replace("__SAMPLES__", json.dumps(SAMPLES))
    )
    return answers


def _label(sample: Any) -> str:
    return repr(sample)[:40]


@needs_node
class TestTheReadersAgreeWithThePythonOnes:
    @pytest.mark.parametrize("server_key", SERVER_KEYS)
    def test_every_value_that_python_can_read_is_kept_as_python_keeps_it(
        self, server_key: str, page_answers: dict[str, list[dict[str, Any]]]
    ) -> None:
        normalise = bark_options.BARK_OPTION_NORMALIZERS[server_key]
        disagreements = []
        for sample, answer in zip(SAMPLES, page_answers[server_key], strict=True):
            if bark_options.unusable_option_fields({server_key: sample}):
                continue
            if answer != {"value": normalise(sample)}:
                disagreements.append((_label(sample), answer, normalise(sample)))
        assert not disagreements

    def test_the_page_has_a_reader_for_every_option(
        self, page_answers: dict[str, list[dict[str, Any]]]
    ) -> None:
        assert list(page_answers) == list(SERVER_KEYS)
        assert all(len(answers) == len(SAMPLES) for answers in page_answers.values())

    @pytest.mark.parametrize("server_key", SERVER_KEYS)
    def test_what_the_page_ends_up_holding_is_what_the_server_would_keep(
        self, server_key: str, page_answers: dict[str, list[dict[str, Any]]]
    ) -> None:
        """Loading a value, readable or not, gives what ``normalize_*`` gives (the page puts the default
        where it refuses a value), so the page and a configuration file read the same thing alike."""
        normalise = bark_options.BARK_OPTION_NORMALIZERS[server_key]
        default = bark_options.BARK_OPTION_DEFAULTS[server_key]
        disagreements = []
        for sample, answer in zip(SAMPLES, page_answers[server_key], strict=True):
            held = answer.get("value", default)
            if held != normalise(sample):
                disagreements.append((_label(sample), held, normalise(sample)))
        assert not disagreements

    @pytest.mark.parametrize("server_key", SERVER_KEYS)
    def test_the_page_never_keeps_a_value_that_the_server_would_refuse_or_change(
        self, server_key: str, page_answers: dict[str, list[dict[str, Any]]]
    ) -> None:
        """A value kept is one that the server accepts and keeps as it is: the box shows what is saved."""
        normalise = bark_options.BARK_OPTION_NORMALIZERS[server_key]
        bad = []
        for sample, answer in zip(SAMPLES, page_answers[server_key], strict=True):
            if "value" not in answer:
                continue
            kept = answer["value"]
            if bark_options.unusable_option_fields({server_key: kept}):
                bad.append((_label(sample), "refused by the server", kept))
            elif normalise(kept) != kept:
                bad.append((_label(sample), "changed by the server", kept))
        assert not bad

    @pytest.mark.parametrize("server_key", sorted(STRICT))
    def test_a_text_that_python_refuses_is_refused_by_the_page_and_no_other_is(
        self, server_key: str, page_answers: dict[str, list[dict[str, Any]]]
    ) -> None:
        wrong = []
        for sample, answer in zip(SAMPLES, page_answers[server_key], strict=True):
            if not isinstance(sample, str):
                continue
            python_refuses = bool(
                bark_options.unusable_option_fields({server_key: sample})
            )
            page_refuses = answer == {"refused": True}
            if python_refuses != page_refuses:
                wrong.append((_label(sample), python_refuses, page_refuses))
        assert not wrong

    @pytest.mark.parametrize("server_key", sorted(set(SERVER_KEYS) - STRICT))
    def test_the_other_options_always_give_a_value(
        self, server_key: str, page_answers: dict[str, list[dict[str, Any]]]
    ) -> None:
        assert all("value" in answer for answer in page_answers[server_key])

    def test_the_samples_reach_every_branch(self) -> None:
        """A sample set in which nothing is refused would pass the tests above and prove nothing."""
        for server_key in STRICT:
            refused = [
                sample
                for sample in SAMPLES
                if isinstance(sample, str)
                and bark_options.unusable_option_fields({server_key: sample})
            ]
            accepted = [
                sample
                for sample in SAMPLES
                if isinstance(sample, str)
                and not bark_options.unusable_option_fields({server_key: sample})
            ]
            assert len(refused) >= 3, server_key
            assert len(accepted) >= 3, server_key

    def test_white_space_is_the_white_space_of_python_for_every_code_point_of_the_basic_plane(
        self,
    ) -> None:
        """A line is folded where ``str.split()`` folds it; JavaScript's ``\\s`` differs (U+FEFF, U+001C-U+001F, U+0085)."""
        answers = run_page(
            """
            const group = optionOf('bark_group');
            const cut = [];
            for (let cp = 0; cp <= 0xffff; cp += 1) {
              if (cp >= 0xd800 && cp <= 0xdfff) continue;
              cut.push([cp, group.read('a' + String.fromCharCode(cp) + 'b')]);
            }
            out(cut);
            """
        )
        wrong = []
        for code_point, got in answers:
            expected = bark_options.normalize_bark_line("a" + chr(code_point) + "b")
            if got != expected:
                wrong.append((hex(code_point), got, expected))
        assert not wrong
        assert len(answers) == 0x10000 - 0x800


# --------------------------------------------------------------------------------------------------
# (B) The page
# --------------------------------------------------------------------------------------------------


@needs_node
class TestTheConstantsAreTheRegistryConstants:
    def test_every_limit_and_list_is_the_one_of_bark_options(self) -> None:
        constants = run_page(
            """
            out({
              levels: exported.BARK_LEVELS,
              archiveModes: exported.BARK_ARCHIVE_MODES,
              volumeMin: exported.BARK_VOLUME_MIN,
              volumeMax: exported.BARK_VOLUME_MAX,
              volumeDefault: exported.BARK_VOLUME_DEFAULT,
              ttlMax: exported.BARK_TTL_MAX,
              lineMax: exported.BARK_LINE_MAX,
              imageMax: exported.BARK_IMAGE_MAX,
            });
            """
        )
        assert constants == {
            "levels": list(bark_options.BARK_LEVELS),
            "archiveModes": list(bark_options.BARK_ARCHIVE_MODES),
            "volumeMin": bark_options.BARK_VOLUME_MIN,
            "volumeMax": bark_options.BARK_VOLUME_MAX,
            "volumeDefault": bark_options.BARK_VOLUME_DEFAULT,
            "ttlMax": bark_options.BARK_TTL_MAX,
            "lineMax": bark_options.BARK_LINE_MAX,
            "imageMax": bark_options.BARK_IMAGE_MAX,
        }

    def test_a_number_is_a_flag_the_way_python_reads_it(self) -> None:
        """JSON cannot carry ``NaN`` or ``Infinity``, so the samples cannot reach these: ``nan`` is off,
        ``inf`` is on, as in ``as_flag``."""
        flags = run_page(
            """
            const flag = optionOf('bark_call').read;
            out([flag(NaN), flag(Infinity), flag(-Infinity), flag(-1), flag(0), flag(-0), flag(0.5)]);
            """
        )
        python = [
            bark_options.as_flag(value)
            for value in (float("nan"), float("inf"), float("-inf"), -1, 0, -0.0, 0.5)
        ]
        assert flags == python == [False, True, True, True, False, False, True]


@needs_node
class TestTheTableIsTheRegistry:
    def test_names_order_and_kinds(self) -> None:
        table = run_page(
            """
            out(exported.BARK_OPTIONS.map((o) => [o.key, o.server, o.id, o.flag, o.sendOnTest]));
            """
        )
        assert table == [
            [
                PAGE_KEYS[key],
                key,
                BOX_IDS[key],
                key in CHECK_BOXES,
                key != "bark_retract",
            ]
            for key in SERVER_KEYS
        ]

    def test_the_defaults_are_the_defaults_of_the_registry(self) -> None:
        defaults = run_page(
            """
            out(new exported.SettingsManager().defaultSettings);
            """
        )
        for key in SERVER_KEYS:
            assert defaults[PAGE_KEYS[key]] == bark_options.BARK_OPTION_DEFAULTS[key], (
                key
            )

    def test_the_page_names_are_the_names_the_update_route_takes(self) -> None:
        """``/api/update-notification-config`` takes ``barkLevel`` for ``bark_level`` (camel_case_name)."""
        assert PAGE_KEYS["bark_is_archive"] == "barkIsArchive"
        assert all(PAGE_KEYS[key].startswith("bark") for key in SERVER_KEYS)


@needs_node
class TestLoading:
    FROM_SERVER = {
        "bark_level": "critical",
        "bark_volume": 9,
        "bark_sound": "minuet",
        "bark_call": True,
        "bark_group": "agent",
        "bark_is_archive": "never",
        "bark_ttl": 7200,
        "bark_subtitle": "task",
        "bark_image": "https://a.b/c.png",
        "bark_markdown": True,
        "bark_retract": True,
    }
    GARBAGE = {
        "bark_level": "critial",
        "bark_volume": "loud",
        "bark_sound": "bad name",
        "bark_call": None,
        "bark_group": ["a"],
        "bark_is_archive": {"x": 1},
        "bark_ttl": -9,
        "bark_subtitle": 12,
        "bark_image": "ftp://x",
        "bark_markdown": "off",
        "bark_retract": 0,
    }

    def _load(self, config: dict[str, Any]) -> dict[str, Any]:
        loaded = run_page(
            """
            const loading = new exported.SettingsManager().loadSettings();
            sandbox.__fetchCalls[0].resolve({ status: 'success', config: __CONFIG__ });
            out(await loading);
            """.replace("__CONFIG__", json.dumps(config))
        )
        return {key: loaded[PAGE_KEYS[key]] for key in SERVER_KEYS}

    def test_what_the_server_keeps_is_what_the_page_holds(self) -> None:
        assert self._load(self.FROM_SERVER) == self.FROM_SERVER

    def test_an_old_server_that_has_none_of_the_keys_gives_the_defaults(self) -> None:
        assert self._load({"enabled": True}) == dict(bark_options.BARK_OPTION_DEFAULTS)

    def test_a_server_answer_with_unusable_values_gives_valid_ones(self) -> None:
        loaded = self._load(self.GARBAGE)
        assert loaded == {
            "bark_level": "default",
            "bark_volume": 5,
            "bark_sound": "",
            "bark_call": False,
            "bark_group": "",
            "bark_is_archive": "default",
            "bark_ttl": 0,
            "bark_subtitle": "12",
            "bark_image": "",
            "bark_markdown": False,
            "bark_retract": False,
        }
        for key, value in loaded.items():
            assert not bark_options.unusable_option_fields({key: value}), key

    def test_the_copy_in_the_browser_is_read_the_same_way_when_the_server_is_down(
        self,
    ) -> None:
        stored = {PAGE_KEYS[key]: value for key, value in self.GARBAGE.items()}
        stored["barkLevel"] = "TimeSensitive"
        loaded = run_page(
            """
            sandbox.localStorage.getItem = () => JSON.stringify(__STORED__);
            const loading = new exported.SettingsManager().loadSettings();
            sandbox.__fetchCalls[0].reject(new Error('down'));
            out(await loading);
            """.replace("__STORED__", json.dumps(stored))
        )
        assert loaded["barkLevel"] == "timeSensitive"
        assert loaded["barkVolume"] == 5
        assert loaded["barkSound"] == ""
        assert loaded["barkImage"] == ""
        assert loaded["barkIsArchive"] == "default"
        assert loaded["barkTtl"] == 0
        assert loaded["barkCall"] is False and loaded["barkRetract"] is False

    def test_a_browser_copy_from_before_these_options_gives_the_defaults(self) -> None:
        loaded = run_page(
            """
            sandbox.localStorage.getItem = () => JSON.stringify({ soundVolume: 30 });
            const loading = new exported.SettingsManager().loadSettings();
            sandbox.__fetchCalls[0].reject(new Error('down'));
            out(await loading);
            """
        )
        assert loaded["soundVolume"] == 30
        for key in SERVER_KEYS:
            assert loaded[PAGE_KEYS[key]] == bark_options.BARK_OPTION_DEFAULTS[key], key


@needs_node
class TestSaving:
    def _body(self, settings: dict[str, Any]) -> dict[str, Any]:
        return run_page(
            """
            const manager = newManager(__SETTINGS__);
            manager.syncConfigToBackend();
            const call = sandbox.__fetchCalls[0];
            out({ url: call.url, body: call.body });
            """.replace("__SETTINGS__", json.dumps(settings))
        )["body"]

    def test_the_save_carries_every_option_under_the_name_the_route_takes(self) -> None:
        settings = {
            "barkLevel": "passive",
            "barkVolume": 3,
            "barkSound": "alarm",
            "barkCall": True,
            "barkGroup": "g",
            "barkIsArchive": "always",
            "barkTtl": 60,
            "barkSubtitle": "s",
            "barkImage": "http://a.b/c",
            "barkMarkdown": True,
            "barkRetract": True,
        }
        body = self._body(settings)
        assert {name: body[name] for name in settings} == settings

    def test_a_setting_that_is_not_a_value_never_reaches_the_save(self) -> None:
        """One refused value is a 400 for the whole save: every other setting would stay unsaved."""
        body = self._body(
            {
                "barkLevel": "bogus",
                "barkVolume": "abc",
                "barkSound": "bad name",
                "barkCall": "yes",
                "barkGroup": "  a   b ",
                "barkIsArchive": "maybe",
                "barkTtl": -1,
                "barkImage": "ftp://x",
                "barkMarkdown": None,
            }
        )
        assert body["barkLevel"] == "default"
        assert body["barkVolume"] == 5
        assert body["barkSound"] == ""
        assert body["barkCall"] is True
        assert body["barkGroup"] == "a b"
        assert body["barkIsArchive"] == "default"
        assert body["barkTtl"] == 0
        assert body["barkImage"] == ""
        assert body["barkMarkdown"] is False
        for key in SERVER_KEYS:
            assert not bark_options.unusable_option_fields({key: body[PAGE_KEYS[key]]})

    def test_every_option_has_a_name_that_the_update_route_reads(self) -> None:
        """The names of the save are the camel-case names the route lists (a different spelling is dropped)."""
        route = (PACKAGE / "web_ui_routes" / "notification.py").read_text(
            encoding="utf-8"
        )
        assert "bark_options.camel_case_name(key)" in route
        for key in SERVER_KEYS:
            assert PAGE_KEYS[key] == bark_options.camel_case_name(key)


@needs_node
class TestTheTestPush:
    SETTINGS = {
        "barkEnabled": True,
        "barkDeviceKey": "KEY",
        "barkLevel": "critical",
        "barkVolume": 8,
        "barkSound": "minuet",
        "barkCall": True,
        "barkGroup": "g",
        "barkIsArchive": "never",
        "barkTtl": 90,
        "barkSubtitle": "s",
        "barkImage": "https://a.b/c.png",
        "barkMarkdown": True,
        "barkRetract": True,
    }

    def _push(self, settings: dict[str, Any]) -> dict[str, Any] | None:
        return run_page(
            """
            const manager = newManager(__SETTINGS__);
            const sending = manager.testBarkNotification();
            const call = sandbox.__fetchCalls[0];
            out(call ? { url: call.url, body: call.body } : null);
            """.replace("__SETTINGS__", json.dumps(settings))
        )

    def test_the_push_carries_what_the_boxes_hold(self) -> None:
        push = self._push(self.SETTINGS)
        assert push is not None and push["url"] == "/api/test-bark"
        body = push["body"]
        assert body["bark_device_key"] == "KEY"
        for key in SERVER_KEYS:
            if key == "bark_retract":
                continue
            assert body[key] == self.SETTINGS[PAGE_KEYS[key]], key

    def test_the_push_does_not_carry_the_retraction(self) -> None:
        """The test push belongs to no task, so it is never taken back; the route would ignore the key."""
        push = self._push(self.SETTINGS)
        assert push is not None
        assert "bark_retract" not in push["body"]
        assert "barkRetract" not in push["body"]

    def test_a_value_that_is_not_a_value_is_replaced_before_it_is_sent(self) -> None:
        push = self._push(
            {**self.SETTINGS, "barkLevel": "bogus", "barkSound": "bad name"}
        )
        assert push is not None
        assert push["body"]["bark_level"] == "default"
        assert push["body"]["bark_sound"] == ""

    def test_the_defaults_are_sent_as_the_defaults(self) -> None:
        push = self._push({"barkEnabled": True, "barkDeviceKey": "KEY"})
        assert push is not None
        for key in SERVER_KEYS:
            if key != "bark_retract":
                assert push["body"][key] == bark_options.BARK_OPTION_DEFAULTS[key], key

    def test_without_a_device_key_nothing_is_sent(self) -> None:
        """The old rule stays: the key is the one thing the push cannot do without."""
        assert self._push({**self.SETTINGS, "barkDeviceKey": ""}) is None

    def test_with_bark_off_nothing_is_sent(self) -> None:
        assert self._push({**self.SETTINGS, "barkEnabled": False}) is None


@needs_node
class TestTypingInABox:
    def _type(
        self,
        server_key: str,
        props: dict[str, Any],
        settings: dict[str, Any] | None = None,
    ) -> dict[str, Any]:
        return run_page(
            """
            const manager = newManager(__SETTINGS__);
            const before = manager.settings[__KEY__];
            const calls = sandbox.__fetchCalls.length;
            change(__ID__, __PROPS__);
            out({
              before,
              kept: manager.settings[__KEY__],
              box: elements[__ID__].value,
              checked: elements[__ID__].checked,
              posted: sandbox.__fetchCalls.length - calls,
              body: sandbox.__fetchCalls.length > calls ? sandbox.__fetchCalls[calls].body : null,
              statuses,
              volumeHidden: elements['bark-volume-item'].hidden,
            });
            """.replace("__SETTINGS__", json.dumps(settings or {}))
            .replace("__KEY__", json.dumps(PAGE_KEYS[server_key]))
            .replace("__ID__", json.dumps(BOX_IDS[server_key]))
            .replace("__PROPS__", json.dumps(props))
        )

    @pytest.mark.parametrize(
        ("server_key", "typed", "kept"),
        [
            ("bark_level", "critical", "critical"),
            ("bark_level", "timeSensitive", "timeSensitive"),
            ("bark_level", "passive", "passive"),
            ("bark_volume", "7", 7),
            ("bark_volume", "12", 10),
            ("bark_volume", "-4", 0),
            ("bark_volume", "7.9", 7),
            ("bark_volume", "", 5),
            ("bark_sound", "minuet", "minuet"),
            ("bark_sound", "  minuet  ", "minuet"),
            ("bark_sound", "", ""),
            ("bark_group", "  a   b  ", "a b"),
            ("bark_group", "x" * 150, "x" * 100),
            ("bark_group", "a\x00b", "ab"),
            ("bark_is_archive", "always", "always"),
            ("bark_is_archive", "never", "never"),
            ("bark_ttl", "3600", 3600),
            ("bark_ttl", "-5", 0),
            ("bark_ttl", "99999999999", 31_536_000),
            ("bark_ttl", "1.9", 1),
            ("bark_ttl", "", 0),
            ("bark_subtitle", "  Done   now ", "Done now"),
            ("bark_image", "https://a.b/c.png", "https://a.b/c.png"),
            ("bark_image", "  http://a.b/c  ", "http://a.b/c"),
            ("bark_image", "", ""),
        ],
    )
    def test_a_value_is_stored_shown_as_the_server_keeps_it_and_saved(
        self, server_key: str, typed: str, kept: Any
    ) -> None:
        answer = self._type(server_key, {"value": typed})
        assert answer["kept"] == kept
        assert answer["box"] == str(kept)
        assert answer["posted"] == 1
        assert answer["body"][PAGE_KEYS[server_key]] == kept
        assert answer["statuses"] == []
        # what the page shows is what the server keeps
        assert bark_options.BARK_OPTION_NORMALIZERS[server_key](kept) == kept

    @pytest.mark.parametrize("server_key", sorted(CHECK_BOXES))
    @pytest.mark.parametrize("checked", [True, False])
    def test_a_check_box_is_stored_and_saved(
        self, server_key: str, checked: bool
    ) -> None:
        answer = self._type(
            server_key,
            {"checked": checked},
            {PAGE_KEYS[server_key]: not checked},
        )
        assert answer["before"] is (not checked)
        assert answer["kept"] is checked
        assert answer["posted"] == 1
        assert answer["body"][PAGE_KEYS[server_key]] is checked

    @pytest.mark.parametrize(
        ("server_key", "typed", "message"),
        [
            ("bark_sound", "bad name", "status.barkSoundInvalid"),
            ("bark_sound", "-bad", "status.barkSoundInvalid"),
            ("bark_sound", "x" * 65, "status.barkSoundInvalid"),
            ("bark_image", "ftp://x", "status.barkImageInvalid"),
            ("bark_image", "example.com/x.png", "status.barkImageInvalid"),
            ("bark_image", "https://a b", "status.barkImageInvalid"),
            ("bark_image", "https://" + "x" * 2041, "status.barkImageInvalid"),
        ],
    )
    def test_a_refused_value_changes_nothing_sends_nothing_and_says_why(
        self, server_key: str, typed: str, message: str
    ) -> None:
        known = "minuet" if server_key == "bark_sound" else "https://a.b/known.png"
        answer = self._type(
            server_key,
            {"value": typed},
            {PAGE_KEYS[server_key]: known},
        )
        assert answer["kept"] == known
        assert answer["box"] == known, "the box goes back to what is kept"
        assert answer["posted"] == 0, "a refused value is not saved"
        assert answer["statuses"] == [[message, "warning"]]

    def test_the_boxes_without_a_strict_format_never_refuse(self) -> None:
        for server_key in sorted(set(SERVER_KEYS) - STRICT - CHECK_BOXES):
            answer = self._type(server_key, {"value": "@@@ %%% 99999999999"})
            assert answer["posted"] == 1, server_key
            assert answer["statuses"] == [], server_key

    def test_a_box_that_is_changed_does_not_touch_the_others(self) -> None:
        answer = run_page(
            """
            const manager = newManager({ barkSound: 'minuet', barkGroup: 'g', barkTtl: 5 });
            change('bark-subtitle', { value: 'hello' });
            out({ sound: manager.settings.barkSound, group: manager.settings.barkGroup, ttl: manager.settings.barkTtl, subtitle: manager.settings.barkSubtitle });
            """
        )
        assert answer == {
            "sound": "minuet",
            "group": "g",
            "ttl": 5,
            "subtitle": "hello",
        }


@needs_node
class TestTheVolumeRow:
    @pytest.mark.parametrize("level", bark_options.BARK_LEVELS)
    def test_it_is_shown_for_the_critical_level_only_when_the_level_is_chosen(
        self, level: str
    ) -> None:
        answer = run_page(
            """
            newManager({});
            elements['bark-volume-item'].hidden = true;
            change('bark-level', { value: __LEVEL__ });
            out(elements['bark-volume-item'].hidden);
            """.replace("__LEVEL__", json.dumps(level))
        )
        assert answer is (level != "critical")

    @pytest.mark.parametrize("level", bark_options.BARK_LEVELS)
    def test_it_is_shown_for_the_critical_level_only_when_the_page_is_drawn(
        self, level: str
    ) -> None:
        answer = run_page(
            """
            const manager = newManager({ barkLevel: __LEVEL__ });
            manager.updateUI();
            out(elements['bark-volume-item'].hidden);
            """.replace("__LEVEL__", json.dumps(level))
        )
        assert answer is (level != "critical")

    def test_a_level_that_is_not_one_is_hidden_and_the_old_level_stays(self) -> None:
        answer = run_page(
            """
            const manager = newManager({ barkLevel: 'critical' });
            manager.updateUI();
            elements['bark-level'].value = 'critical';
            change('bark-level', { value: 'bogus' });
            out({ kept: manager.settings.barkLevel, shown: elements['bark-level'].value, hidden: elements['bark-volume-item'].hidden });
            """
        )
        assert answer == {"kept": "critical", "shown": "critical", "hidden": False}


@needs_node
class TestDrawingAndResetting:
    def test_the_page_fills_every_box_from_the_settings(self) -> None:
        settings = {
            "barkLevel": "passive",
            "barkVolume": 2,
            "barkSound": "bell",
            "barkCall": True,
            "barkGroup": "g",
            "barkIsArchive": "always",
            "barkTtl": 11,
            "barkSubtitle": "s",
            "barkImage": "https://a.b/c",
            "barkMarkdown": True,
            "barkRetract": True,
        }
        shown = run_page(
            """
            const manager = newManager(__SETTINGS__);
            manager.updateUI();
            const shown = {};
            for (const option of exported.BARK_OPTIONS) {
              shown[option.key] = option.flag ? elements[option.id].checked : elements[option.id].value;
            }
            out(shown);
            """.replace("__SETTINGS__", json.dumps(settings))
        )
        assert shown == {
            name: (value if isinstance(value, bool) else str(value))
            for name, value in settings.items()
        }

    def test_settings_without_the_options_give_empty_boxes_never_the_word_undefined(
        self,
    ) -> None:
        shown = run_page(
            """
            const manager = newManager({});
            manager.settings = { barkEnabled: true };
            manager.updateUI();
            const shown = {};
            for (const option of exported.BARK_OPTIONS) {
              shown[option.key] = option.flag ? elements[option.id].checked : elements[option.id].value;
            }
            out(shown);
            """
        )
        for key in SERVER_KEYS:
            assert shown[PAGE_KEYS[key]] in ("", False), key

    def test_a_reset_gives_the_defaults_back_in_the_settings_and_the_boxes(
        self,
    ) -> None:
        answer = run_page(
            """
            sandbox.confirm = () => true;
            const manager = newManager({
              barkEnabled: true, barkDeviceKey: 'KEY', barkLevel: 'critical', barkVolume: 9, barkSound: 'bell',
              barkCall: true, barkGroup: 'g', barkIsArchive: 'never', barkTtl: 77, barkSubtitle: 's',
              barkImage: 'https://a.b/c', barkMarkdown: true, barkRetract: true,
            });
            manager.resetSettings();
            const shown = {};
            for (const option of exported.BARK_OPTIONS) {
              shown[option.key] = option.flag ? elements[option.id].checked : elements[option.id].value;
            }
            out({ settings: manager.settings, shown, hidden: elements['bark-volume-item'].hidden });
            """
        )
        for key in SERVER_KEYS:
            default = bark_options.BARK_OPTION_DEFAULTS[key]
            assert answer["settings"][PAGE_KEYS[key]] == default, key
            shown = answer["shown"][PAGE_KEYS[key]]
            assert shown == (default if isinstance(default, bool) else str(default)), (
                key
            )
        assert answer["hidden"] is True
        # as before: Bark is off again, the key (which has no default worth having) is kept
        assert answer["settings"]["barkEnabled"] is False
        assert answer["settings"]["barkDeviceKey"] == "KEY"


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

    @pytest.mark.parametrize("locale", ["en", "zh-CN", "zh-TW"])
    def test_the_two_warnings_of_the_script_are_in_every_locale(
        self, locale: str
    ) -> None:
        tree = _locale(locale)
        script = SETTINGS_JS.read_text(encoding="utf-8")
        for key in ("status.barkSoundInvalid", "status.barkImageInvalid"):
            assert f't("{key}")' in script
            assert isinstance(_lookup(tree, key), str) and _lookup(tree, key)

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
