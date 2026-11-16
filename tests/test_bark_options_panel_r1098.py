"""R1098: the settings panel of the VS Code extension edits the eleven options of a Bark push.

R1097 gave the settings page of the Web UI a fold named "Push options" with a box for each of the eleven
options of R1095 and R1096 (alert level, volume, sound, call, group, history, lifetime, subtitle, image,
Markdown and the retraction of a push).  The panel of the extension, the other screen that edits the
notification settings, still had the five fields of the first Bark version, so a person who works in the
editor had to leave it for ``config.toml`` or the browser to make the push ring in silent mode.  The panel
has the same fold now, in the Bark part, above the test button.

What this module runs and reads:

* the real ``webview-helpers.js`` (it holds the table and the readers of the options, so the two scripts
  that need them share one copy), ``webview-notify-core.js`` and ``webview-settings-ui.js`` in Node;
* the real markup in ``webview.ts``, ``webview.css`` and the three locales, read as the webview would;
* the Python registry of ``bark_options.py`` and the real ``settings-manager.js`` of the Web UI, which the
  panel has to agree with.

What it pins:

* (A) The readers.  The contract of R1097 is run again, sample by sample, against the readers of the panel
  (the very test class of R1097 is the base of the class here): every value that Python can read is kept
  as Python keeps it, a value that Python refuses is refused by the panel and no other is, and what the
  panel ends up holding is what the server keeps.  The two surfaces answer alike for every value, those
  that Python cannot read included, and the table (names, order, fall-backs, check boxes, what the test
  push carries) is the same on both and is the registry's.
* (B) The scripts.  The panel loads the options from the server through ``webview-notify-core.js`` (an old
  server, a hand-written file, a value that is not a value: valid settings in every case, and the same
  ones that ``normalize_*`` gives); it fills the boxes from the settings it keeps; it saves every option
  under the name the update route takes; a box that holds a value the server would refuse sends the value
  the server holds instead, so one wrong box cannot stop the other settings from being saved; a change
  shows what the server keeps (a number cut to its range, a line with its spaces folded) and a refused
  sound or image goes back with a warning; the volume row shows for the critical level only; the test
  push carries the boxes except the retraction.  Without ``webview-helpers.js`` the panel keeps working
  with the five fields it had.
* (C) The markup, the texts, the style and the documents.  Every option has a box of the right kind with
  the limits of the registry, a label or title, a hint that describes it; the fold is closed, inside the
  Bark fields, above the test button; the volume row starts hidden; the groups are fieldsets with
  legends; the three locales have every key, say what the page of the Web UI says, and the types file has
  them; the style draws one arrow and keeps a focus ring; both configuration pages and both READMEs name
  the fold.

Pattern: A (panel vs. registry and vs. page) + B (behaviour of the real scripts) + C (markup and texts).
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

import pytest

from ai_intervention_agent import bark_options
from tests import test_bark_options_page_r1097 as page_tests
from tests.test_bark_options_page_r1097 import (
    CHECK_BOXES,
    PAGE_KEYS,
    SAMPLES,
    SERVER_KEYS,
    Page,
    _inside,
    _label,
    _lookup,
    _words,
)
from tests.test_settings_manager_backend_sync_queue_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_settings_autosave_controller_lifecycle_r452 import (
    _settings_harness,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
VSCODE = REPO_ROOT / "packages" / "vscode"
WEBVIEW_TS = VSCODE / "webview.ts"
WEBVIEW_CSS = VSCODE / "webview.css"
HELPERS_JS = VSCODE / "webview-helpers.js"
NOTIFY_CORE_JS = VSCODE / "webview-notify-core.js"
SETTINGS_UI_JS = VSCODE / "webview-settings-ui.js"
I18N_TYPES = VSCODE / "i18n-keys.d.ts"
PANEL_LOCALES = VSCODE / "locales"
WEB_LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
CONFIGURATION_DOCS = (
    REPO_ROOT / "docs" / "configuration.md",
    REPO_ROOT / "docs" / "configuration.zh-CN.md",
)
READMES = (VSCODE / "README.md", VSCODE / "README.zh-CN.md")
LANGUAGES = ("en", "zh-CN", "zh-TW")
CJK = re.compile(r"[\u4e00-\u9fff]")

needs_node = pytest.mark.skipif(
    not _node_available(), reason="node runtime unavailable"
)


def _pascal(server_key: str) -> str:
    """``bark_is_archive`` -> ``IsArchive``: the part of the page name after ``bark``."""
    return PAGE_KEYS[server_key][len("bark") :]


BOX_IDS = {key: f"notifyBark{_pascal(key)}" for key in SERVER_KEYS}
HINT_IDS = {key: f"settingsBark{_pascal(key)}Hint" for key in SERVER_KEYS}
TITLE_IDS = {key: f"settingsBark{_pascal(key)}Title" for key in CHECK_BOXES}
FOLD = "settingsBarkOptions"
VOLUME_ROW = "settingsBarkVolumeField"
TEST_BUTTON = "settingsTestBarkBtn"
FIELDS = "settingsBarkFields"

KINDS = {
    "bark_level": ("select", None),
    "bark_volume": ("input", "number"),
    "bark_sound": ("input", "text"),
    "bark_call": ("input", "checkbox"),
    "bark_group": ("input", "text"),
    "bark_is_archive": ("select", None),
    "bark_ttl": ("input", "number"),
    "bark_subtitle": ("input", "text"),
    "bark_image": ("input", "text"),
    "bark_markdown": ("input", "checkbox"),
    "bark_retract": ("input", "checkbox"),
}
OLD_KEYS = (
    "enabled",
    "macosNativeEnabled",
    "barkEnabled",
    "barkUrl",
    "barkDeviceKey",
    "barkIcon",
    "barkAction",
    "barkUrlTemplate",
)
"""What the panel saved before the options: the body of a save without them."""
LOADED_BASE_KEYS = (
    "enabled",
    "webEnabled",
    "autoRequestPermission",
    "macosNativeEnabled",
    "soundEnabled",
    "soundMute",
    "soundVolume",
    "mobileOptimized",
    "mobileVibrate",
    "barkEnabled",
    "barkUrl",
    "barkDeviceKey",
    "barkIcon",
    "barkAction",
    "barkUrlTemplate",
)
"""What ``normalizeNotificationConfig`` gave before the options, in its order."""
OLD_BODY_NAMES = (
    "bark_url",
    "bark_device_key",
    "bark_icon",
    "bark_action",
    "bark_url_template",
)
"""What the test push carried before the options."""


# --------------------------------------------------------------------------------------------------
# Running the real scripts
# --------------------------------------------------------------------------------------------------


def _result(stdout: str) -> Any:
    # Not splitlines(): it also cuts at U+0085, U+2028 and U+2029, which JSON.stringify leaves as they are.
    lines = [line for line in stdout.split("\n") if line.startswith("RESULT ")]
    assert len(lines) == 1, stdout
    return json.loads(lines[0][len("RESULT ") :])


def run_helpers(case_js: str) -> Any:
    """Run ``case_js`` with ``helpers`` = ``webview-helpers.js`` as Node loads it; the case calls ``out(value)`` once."""
    script = (
        f"const helpers = require({json.dumps(str(HELPERS_JS))});\n"
        "const out = (value) => { console.log('RESULT ' + JSON.stringify(value)); };\n"
        + case_js
    )
    return _result(_run_node(script))


PANEL_PRELUDE = r"""
const BOX_IDS = __BOX_IDS__;
const FLAGS = __FLAGS__;
const api = AIIAWebviewSettingsUi;
const core = AIIAWebviewNotifyCore;
const panel = document.getElementById('settingsPanel');
const toasts = [];
globalThis.__AIIA_showToast = (text, options) => { toasts.push([text, options && options.kind]); };
const requests = [];
globalThis.fetch = async (url, options) => {
  const body = options && options.body ? JSON.parse(options.body) : null;
  requests.push({ url: String(url), body });
  const reply = String(url).endsWith('/api/get-feedback-prompts')
    ? { status: 'success', config: {} }
    : { status: 'success', message: 'ok' };
  return { ok: true, status: 200, json: async () => reply };
};
const settle = async () => { for (let i = 0; i < 40; i += 1) await Promise.resolve(); };
const box = (key) => document.getElementById(BOX_IDS[key]);
const row = () => document.getElementById('settingsBarkVolumeField');
const holding = () => Object.fromEntries(Object.entries(BOX_IDS).map(([key, id]) => {
  const element = document.getElementById(id);
  return [key, FLAGS.includes(key) ? element.checked : element.value];
}));
const type = (key, props, kind = 'input') => {
  Object.assign(box(key), props);
  panel.dispatch(kind, { target: box(key) });
};
const flush = async () => { __runNextTimer(500); await settle(); };
const saves = () => requests
  .filter((request) => request.url.endsWith('/api/update-notification-config'))
  .map((request) => request.body);
const pushes = () => requests
  .filter((request) => request.url.endsWith('/api/test-bark'))
  .map((request) => request.body);
const out = (value) => process.stdout.write('RESULT ' + JSON.stringify(value) + '\n');
const BASE = {
  enabled: true, macosNativeEnabled: false, barkEnabled: true, barkUrl: 'https://api.day.app/push',
  barkDeviceKey: 'KEY', barkIcon: '', barkAction: 'none', barkUrlTemplate: '{base_url}/?task_id={task_id}',
};
const open = async (settings) => {
  core.setCachedNotificationSettings({ ...BASE, ...(settings || {}) });
  await api.openSettings();
  await settle();
};
"""


def run_panel(case_js: str, *, helpers: bool = True) -> Any:
    """Run ``case_js`` against the real ``webview-settings-ui.js`` (with ``webview-helpers.js`` unless told not to)."""
    prelude = PANEL_PRELUDE.replace("__BOX_IDS__", json.dumps(BOX_IDS)).replace(
        "__FLAGS__", json.dumps(sorted(CHECK_BOXES))
    )
    script = _settings_harness(
        prelude + case_js,
        helpers=helpers,
        extra_ids=(*BOX_IDS.values(), VOLUME_ROW, TEST_BUTTON),
    )
    return _result(_run_node(script))


CORE_HARNESS = r"""
const vm = require('vm');
const helpersSource = __HELPERS__;
const source = __SOURCE__;
let serverConfig = {};
const context = {
  console: { debug() {}, warn() {}, error() {}, log() {} },
  document: {
    getElementById(id) {
      return id === 'aiia-config' ? { getAttribute: () => 'http://server' } : null;
    },
  },
  AbortController,
  setTimeout,
  clearTimeout,
  fetch: async () => ({
    ok: true,
    status: 200,
    json: async () => ({ status: 'success', config: serverConfig }),
  }),
};
context.globalThis = context;
context.window = context;
if (helpersSource) vm.runInNewContext(helpersSource, context, { filename: 'webview-helpers.js' });
vm.runInNewContext(source, context, { filename: 'webview-notify-core.js' });
const load = async (config) => {
  serverConfig = config;
  const result = await context.AIIAWebviewNotifyCore.refreshNotificationSettingsFromServer({
    force: true,
    silent: true,
  });
  return result.settings;
};
const out = (value) => process.stdout.write('RESULT ' + JSON.stringify(value) + '\n');
(async () => {
__CASE__
})().catch((err) => {
  console.error(err && err.stack ? err.stack : err);
  process.exit(1);
});
"""


def run_core(case_js: str, *, helpers: bool = True) -> Any:
    """Run ``case_js`` against the real ``webview-notify-core.js``; ``load(config)`` is what a server answer becomes."""
    script = (
        CORE_HARNESS.replace(
            "__HELPERS__",
            json.dumps(HELPERS_JS.read_text(encoding="utf-8") if helpers else ""),
        )
        .replace("__SOURCE__", json.dumps(NOTIFY_CORE_JS.read_text(encoding="utf-8")))
        .replace("__CASE__", case_js)
    )
    return _result(_run_node(script))


# --------------------------------------------------------------------------------------------------
# (A) The readers of the panel
# --------------------------------------------------------------------------------------------------


@pytest.fixture(scope="module")
def page_answers() -> dict[str, list[dict[str, Any]]]:
    """What the readers of the panel answer for every sample.  The name is the one the R1097 tests ask for."""
    if not _node_available():
        pytest.skip("node runtime unavailable")
    return run_helpers(
        """
        const samples = __SAMPLES__;
        const result = {};
        for (const option of helpers.BARK_OPTIONS) {
          result[option.server] = samples.map((sample) => {
            const value = option.read(sample);
            return value === undefined ? { refused: true } : { value };
          });
        }
        out(result);
        """.replace("__SAMPLES__", json.dumps(SAMPLES))
    )


@needs_node
class TestThePanelReadersAgreeWithThePythonOnes(
    page_tests.TestTheReadersAgreeWithThePythonOnes
):
    """Every test of the class of R1097 runs again, on the answers of ``page_answers`` above."""

    def test_white_space_is_the_white_space_of_python_for_every_code_point_of_the_basic_plane(
        self,
    ) -> None:
        """A line is folded where ``str.split()`` folds it; JavaScript's ``\\s`` differs (U+FEFF, U+001C-U+001F, U+0085)."""
        answers = run_helpers(
            """
            const group = helpers.BARK_OPTIONS.find((option) => option.server === 'bark_group');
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


@needs_node
class TestTheConstantsAreTheRegistryConstants:
    def test_every_limit_and_list_is_the_one_of_bark_options(self) -> None:
        constants = run_helpers(
            """
            out({
              levels: helpers.BARK_LEVELS,
              archiveModes: helpers.BARK_ARCHIVE_MODES,
              volumeMin: helpers.BARK_VOLUME_MIN,
              volumeMax: helpers.BARK_VOLUME_MAX,
              volumeDefault: helpers.BARK_VOLUME_DEFAULT,
              ttlMax: helpers.BARK_TTL_MAX,
              lineMax: helpers.BARK_LINE_MAX,
              imageMax: helpers.BARK_IMAGE_MAX,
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
        flags = run_helpers(
            """
            const flag = helpers.BARK_OPTIONS.find((option) => option.server === 'bark_call').read;
            out([flag(NaN), flag(Infinity), flag(-Infinity), flag(-1), flag(0), flag(-0), flag(0.5)]);
            """
        )
        python = [
            bark_options.as_flag(value)
            for value in (float("nan"), float("inf"), float("-inf"), -1, 0, -0.0, 0.5)
        ]
        assert flags == python == [False, True, True, True, False, False, True]


@needs_node
class TestTheTableIsTheRegistryAndThePageTable:
    def test_names_order_fall_backs_and_kinds(self) -> None:
        table = run_helpers(
            """
            out(helpers.BARK_OPTIONS.map((o) => [o.key, o.server, o.fallback, o.flag, o.sendOnTest]));
            """
        )
        assert table == [
            [
                PAGE_KEYS[key],
                key,
                bark_options.BARK_OPTION_DEFAULTS[key],
                key in CHECK_BOXES,
                key != "bark_retract",
            ]
            for key in SERVER_KEYS
        ]

    def test_a_missing_value_reads_as_the_fall_back_for_every_option(self) -> None:
        """The fall-back is what the reader gives for nothing, so a refused value and a missing one agree."""
        answers = run_helpers(
            """
            out(helpers.BARK_OPTIONS.map((o) => [o.read(undefined), o.read(null), o.read('')]));
            """
        )
        for key, row in zip(SERVER_KEYS, answers, strict=True):
            default = bark_options.BARK_OPTION_DEFAULTS[key]
            assert row == [default, default, default], key

    def test_the_page_and_the_panel_have_the_same_table(self) -> None:
        panel = run_helpers(
            "out(helpers.BARK_OPTIONS.map((o) => [o.key, o.server, o.flag, o.sendOnTest]));"
        )
        page = page_tests.run_page(
            "out(exported.BARK_OPTIONS.map((o) => [o.key, o.server, o.flag, o.sendOnTest]));"
        )
        assert panel == page

    def test_the_page_and_the_panel_answer_the_same_for_every_sample(
        self, page_answers: dict[str, list[dict[str, Any]]]
    ) -> None:
        """For the samples that Python cannot read as well: no value is read one way on one screen."""
        page = page_tests.run_page(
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
        differing = [
            (key, _label(sample), page[key][index], page_answers[key][index])
            for key in SERVER_KEYS
            for index, sample in enumerate(SAMPLES)
            if page[key][index] != page_answers[key][index]
        ]
        assert not differing

    def test_the_page_and_the_panel_cut_a_line_at_the_same_places(self) -> None:
        """Both scripts fold a line by their own copy of the rule; the cut is the same for a long line of
        wide characters, a line of combining marks and one that ends in white space after the cut."""
        lines = [
            "\U0001f600" * 150,
            "e\u0301" * 80,
            "a" * 99 + " b",
            "a" * 99 + "\u3000b",
            "x" * 100 + "  ",
            "\u00a0pad\u2028ded\x85 line\x1c",
        ]
        panel = run_helpers(
            """
            const group = helpers.BARK_OPTIONS.find((option) => option.server === 'bark_group');
            out(__LINES__.map((line) => group.read(line)));
            """.replace("__LINES__", json.dumps(lines))
        )
        page = page_tests.run_page(
            """
            const group = optionOf('bark_group');
            out(__LINES__.map((line) => group.read(line)));
            """.replace("__LINES__", json.dumps(lines))
        )
        assert panel == page == [bark_options.normalize_bark_line(x) for x in lines]


@needs_node
class TestReadingAServerAnswer:
    """``readBarkOptions`` is what the panel applies to a server answer and to its own copy."""

    def test_every_sample_gives_what_the_server_keeps(self) -> None:
        answers = run_helpers(
            """
            const samples = __SAMPLES__;
            const keys = __KEYS__;
            const result = {};
            for (const key of keys) {
              result[key] = samples.map((sample) => helpers.readBarkOptions({ [key]: sample }, 'server'));
            }
            out(result);
            """.replace("__SAMPLES__", json.dumps(SAMPLES)).replace(
                "__KEYS__", json.dumps(list(SERVER_KEYS))
            )
        )
        wrong = []
        for key in SERVER_KEYS:
            normalise = bark_options.BARK_OPTION_NORMALIZERS[key]
            for sample, options in zip(SAMPLES, answers[key], strict=True):
                if options[PAGE_KEYS[key]] != normalise(sample):
                    wrong.append((key, _label(sample), options[PAGE_KEYS[key]]))
        assert not wrong

    def test_one_bad_value_does_not_change_the_others(self) -> None:
        options = run_helpers(
            """
            out(helpers.readBarkOptions(
              { bark_level: 'critical', bark_sound: 'bad name', bark_ttl: '7200', bark_group: ' a  b ' },
              'server',
            ));
            """
        )
        assert options["barkLevel"] == "critical"
        assert options["barkSound"] == ""
        assert options["barkTtl"] == 7200
        assert options["barkGroup"] == "a b"
        assert options["barkVolume"] == bark_options.BARK_VOLUME_DEFAULT

    def test_both_spellings_of_a_name_are_read(self) -> None:
        options = run_helpers(
            """
            const server = helpers.readBarkOptions({ bark_volume: 3, barkVolume: 9 }, 'server');
            const key = helpers.readBarkOptions({ bark_volume: 3, barkVolume: 9 }, 'key');
            out([server.barkVolume, key.barkVolume]);
            """
        )
        assert options == [3, 9]

    @pytest.mark.parametrize("source", [None, {}, [], "text", 5, True])
    def test_nothing_usable_gives_the_defaults(self, source: Any) -> None:
        options = run_helpers(
            "out(helpers.readBarkOptions(__SOURCE__, 'server'));".replace(
                "__SOURCE__", json.dumps(source)
            )
        )
        assert options == {
            PAGE_KEYS[key]: bark_options.BARK_OPTION_DEFAULTS[key]
            for key in SERVER_KEYS
        }


# --------------------------------------------------------------------------------------------------
# (B) The scripts
# --------------------------------------------------------------------------------------------------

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


def _camel(options: dict[str, Any]) -> dict[str, Any]:
    return {PAGE_KEYS[key]: value for key, value in options.items()}


def _boxes(options: dict[str, Any]) -> dict[str, Any]:
    """What the boxes hold for these values: text boxes hold text, check boxes hold booleans."""
    return {
        key: (bool(value) if key in CHECK_BOXES else str(value))
        for key, value in options.items()
    }


DEFAULTS = dict(bark_options.BARK_OPTION_DEFAULTS)
NORMALISED_GARBAGE = {
    key: bark_options.BARK_OPTION_NORMALIZERS[key](value)
    for key, value in GARBAGE.items()
}


@needs_node
class TestLoadingFromTheServer:
    def _load(self, config: dict[str, Any]) -> dict[str, Any]:
        settings = run_core(
            "out(await load(__CONFIG__));".replace("__CONFIG__", json.dumps(config))
        )
        return {key: settings[PAGE_KEYS[key]] for key in SERVER_KEYS}

    def test_what_the_server_keeps_is_what_the_panel_holds(self) -> None:
        assert self._load(FROM_SERVER) == FROM_SERVER

    def test_an_old_server_that_has_none_of_the_keys_gives_the_defaults(self) -> None:
        assert self._load({"enabled": True}) == DEFAULTS

    def test_a_hand_written_file_with_unusable_values_gives_what_the_server_gives(
        self,
    ) -> None:
        assert self._load(GARBAGE) == NORMALISED_GARBAGE

    def test_every_sample_gives_what_the_server_keeps(self) -> None:
        """The whole path of a value: server answer -> ``webview-notify-core.js`` -> the settings of the panel."""
        rows = run_core(
            """
            const samples = __SAMPLES__;
            const keys = __KEYS__;
            const rows = {};
            for (const key of keys) {
              rows[key] = [];
              for (const sample of samples) {
                const settings = await load({ [key]: sample });
                rows[key].push(settings);
              }
            }
            out(rows);
            """.replace("__SAMPLES__", json.dumps(SAMPLES)).replace(
                "__KEYS__", json.dumps(list(SERVER_KEYS))
            )
        )
        wrong = []
        for key in SERVER_KEYS:
            normalise = bark_options.BARK_OPTION_NORMALIZERS[key]
            for sample, settings in zip(SAMPLES, rows[key], strict=True):
                if settings[PAGE_KEYS[key]] != normalise(sample):
                    wrong.append((key, _label(sample), settings[PAGE_KEYS[key]]))
        assert not wrong

    def test_the_other_settings_are_untouched_and_come_first(self) -> None:
        """The options come after the settings the panel had, in the order of the registry: the panel compares
        the settings by their text, so a new order would look like a change that nobody made."""
        settings = run_core(
            "out(await load({ bark_url: 'https://x/y', bark_level: 'passive', bark_device_key: 'K' }));"
        )
        assert list(settings) == [
            *LOADED_BASE_KEYS,
            *(PAGE_KEYS[key] for key in SERVER_KEYS),
        ]
        assert settings["barkUrl"] == "https://x/y"
        assert settings["barkDeviceKey"] == "K"
        assert settings["barkLevel"] == "passive"

    def test_without_the_helpers_the_settings_have_only_what_they_had(self) -> None:
        settings = run_core(
            "out(await load(__CONFIG__));".replace(
                "__CONFIG__", json.dumps(FROM_SERVER)
            ),
            helpers=False,
        )
        assert all(PAGE_KEYS[key] not in settings for key in SERVER_KEYS)
        assert settings["barkUrl"] == "https://api.day.app/push"


@needs_node
class TestFillingTheBoxes:
    def _fill(self, config: dict[str, Any]) -> dict[str, Any]:
        return run_panel(
            """
            await open(__SETTINGS__);
            out({ boxes: holding(), volumeHidden: row().hidden });
            """.replace("__SETTINGS__", json.dumps(config))
        )

    def test_every_box_shows_what_the_settings_hold(self) -> None:
        answer = self._fill(_camel(FROM_SERVER))
        assert answer["boxes"] == _boxes(FROM_SERVER)

    def test_settings_that_cannot_be_used_show_the_defaults_never_the_word_undefined(
        self,
    ) -> None:
        answer = self._fill(_camel(GARBAGE))
        assert answer["boxes"] == _boxes(NORMALISED_GARBAGE)
        assert "undefined" not in json.dumps(answer)

    def test_settings_from_before_the_options_show_the_defaults(self) -> None:
        answer = self._fill({})
        assert answer["boxes"] == _boxes(DEFAULTS)

    def test_a_box_that_is_not_in_the_page_does_not_stop_the_others_from_being_filled(
        self,
    ) -> None:
        """The script and the markup come in one package, but a lazy script that meets an older page must not throw."""
        answer = run_panel(
            """
            const original = document.getElementById.bind(document);
            document.getElementById = (id) => (id === BOX_IDS.bark_call ? null : original(id));
            await open(__SETTINGS__);
            out({
              group: box('bark_group').value,
              level: box('bark_level').value,
              markdown: box('bark_markdown').checked,
              volumeHidden: row().hidden,
            });
            """.replace("__SETTINGS__", json.dumps(_camel(FROM_SERVER)))
        )
        assert answer == {
            "group": FROM_SERVER["bark_group"],
            "level": FROM_SERVER["bark_level"],
            "markdown": FROM_SERVER["bark_markdown"],
            "volumeHidden": FROM_SERVER["bark_level"] != "critical",
        }

    def test_the_boxes_of_a_server_that_is_not_there_show_the_defaults(self) -> None:
        answer = run_panel(
            """
            core.setCachedNotificationSettings(null);
            await api.openSettings();
            await settle();
            out({ boxes: holding() });
            """
        )
        assert answer["boxes"] == _boxes(DEFAULTS)

    @pytest.mark.parametrize(
        ("level", "hidden"),
        [
            ("critical", False),
            ("Critical", False),
            ("default", True),
            ("active", True),
            ("timeSensitive", True),
            ("passive", True),
            ("critial", True),
            (None, True),
        ],
    )
    def test_the_volume_row_shows_for_the_critical_level_only(
        self, level: str | None, hidden: bool
    ) -> None:
        answer = self._fill({} if level is None else {"barkLevel": level})
        assert answer["volumeHidden"] is hidden


@needs_node
class TestSaving:
    def test_the_save_carries_every_option_under_the_name_the_route_takes(self) -> None:
        answer = run_panel(
            """
            await open(__SETTINGS__);
            type('bark_group', { value: 'agent' });
            await flush();
            out(saves());
            """.replace("__SETTINGS__", json.dumps(_camel(DEFAULTS)))
        )
        assert len(answer) == 1
        body = answer[0]
        assert list(body) == [*OLD_KEYS, *(PAGE_KEYS[key] for key in SERVER_KEYS)]
        assert body["barkGroup"] == "agent"
        assert {
            key: body[PAGE_KEYS[key]] for key in SERVER_KEYS if key != "bark_group"
        } == {key: value for key, value in DEFAULTS.items() if key != "bark_group"}

    def test_every_option_is_saved_as_the_boxes_hold_it(self) -> None:
        answer = run_panel(
            """
            await open(__SETTINGS__);
            type('bark_level', { value: 'critical' });
            type('bark_volume', { value: '7' });
            type('bark_sound', { value: ' alarm ' });
            type('bark_call', { checked: true });
            type('bark_group', { value: '  agent   one ' });
            type('bark_is_archive', { value: 'always' });
            type('bark_ttl', { value: '3600.9' });
            type('bark_subtitle', { value: 'sub' });
            type('bark_image', { value: ' https://a.b/c.png ' });
            type('bark_markdown', { checked: true });
            type('bark_retract', { checked: true });
            await flush();
            out(saves());
            """.replace("__SETTINGS__", json.dumps(_camel(DEFAULTS)))
        )
        assert len(answer) == 1
        body = answer[0]
        assert {key: body[PAGE_KEYS[key]] for key in SERVER_KEYS} == {
            "bark_level": "critical",
            "bark_volume": 7,
            "bark_sound": "alarm",
            "bark_call": True,
            "bark_group": "agent one",
            "bark_is_archive": "always",
            "bark_ttl": 3600,
            "bark_subtitle": "sub",
            "bark_image": "https://a.b/c.png",
            "bark_markdown": True,
            "bark_retract": True,
        }

    def test_a_refused_value_sends_the_value_the_server_holds_so_one_box_cannot_stop_the_rest(
        self,
    ) -> None:
        answer = run_panel(
            """
            await open(__SETTINGS__);
            type('bark_sound', { value: 'bad name' });
            type('bark_image', { value: 'ftp://x' });
            type('bark_ttl', { value: '99' });
            await flush();
            out(saves());
            """.replace("__SETTINGS__", json.dumps(_camel(FROM_SERVER)))
        )
        assert len(answer) == 1
        body = answer[0]
        assert body["barkSound"] == "minuet"
        assert body["barkImage"] == "https://a.b/c.png"
        assert body["barkTtl"] == 99

    def test_a_box_that_is_not_in_the_page_is_left_out_of_the_save(self) -> None:
        answer = run_panel(
            """
            await open(__SETTINGS__);
            const original = document.getElementById.bind(document);
            document.getElementById = (id) => (id === BOX_IDS.bark_call ? null : original(id));
            type('bark_group', { value: 'agent' });
            await flush();
            out(saves());
            """.replace("__SETTINGS__", json.dumps(_camel(DEFAULTS)))
        )
        assert len(answer) == 1
        body = answer[0]
        assert "barkCall" not in body
        assert body["barkGroup"] == "agent"
        assert set(body) == {
            *OLD_KEYS,
            *(PAGE_KEYS[key] for key in SERVER_KEYS if key != "bark_call"),
        }

    def test_a_refused_value_alone_saves_nothing(self) -> None:
        answer = run_panel(
            """
            await open(__SETTINGS__);
            type('bark_sound', { value: 'bad name' });
            type('bark_image', { value: 'not an address' });
            await flush();
            out({ saves: saves(), boxes: holding() });
            """.replace("__SETTINGS__", json.dumps(_camel(FROM_SERVER)))
        )
        assert answer["saves"] == []

    def test_a_refused_value_with_nothing_held_sends_the_default(self) -> None:
        answer = run_panel(
            """
            await open(__SETTINGS__);
            type('bark_sound', { value: 'bad name' });
            type('bark_ttl', { value: '5' });
            await flush();
            out(saves()[0]);
            """.replace("__SETTINGS__", json.dumps(_camel(DEFAULTS)))
        )
        assert answer["barkSound"] == ""
        assert answer["barkTtl"] == 5

    def test_the_value_that_was_saved_is_the_one_kept_for_the_next_refusal(
        self,
    ) -> None:
        answer = run_panel(
            """
            await open(__SETTINGS__);
            type('bark_sound', { value: 'first' });
            await flush();
            type('bark_sound', { value: 'bad name' }, 'change');
            out({ box: box('bark_sound').value, saves: saves().length });
            """.replace("__SETTINGS__", json.dumps(_camel(DEFAULTS)))
        )
        assert answer == {"box": "first", "saves": 1}

    def test_a_setting_that_is_not_a_value_never_reaches_the_save(self) -> None:
        answer = run_panel(
            """
            await open(__SETTINGS__);
            type('bark_ttl', { value: '1' });
            await flush();
            out(saves());
            """.replace("__SETTINGS__", json.dumps(_camel(GARBAGE)))
        )
        assert len(answer) == 1
        body = answer[0]
        assert {key: body[PAGE_KEYS[key]] for key in SERVER_KEYS} == {
            **NORMALISED_GARBAGE,
            "bark_ttl": 1,
        }

    def test_every_name_in_the_save_is_a_name_the_update_route_reads(self) -> None:
        for key in SERVER_KEYS:
            assert bark_options.camel_case_name(key) == PAGE_KEYS[key]

    def test_without_the_helpers_the_save_has_the_five_fields_it_had(self) -> None:
        answer = run_panel(
            """
            await open({});
            type('bark_group', { value: 'agent' });
            document.getElementById('notifyBarkUrl').value = 'https://x/y';
            panel.dispatch('input', { target: document.getElementById('notifyBarkUrl') });
            await flush();
            out(saves());
            """,
            helpers=False,
        )
        assert [list(body) for body in answer] == [list(OLD_KEYS)]
        assert answer[0]["barkUrl"] == "https://x/y"


@needs_node
class TestChangingABox:
    def _change(self, key: str, props: dict[str, Any], settings: dict[str, Any]) -> Any:
        return run_panel(
            """
            await open(__SETTINGS__);
            type(__KEY__, __PROPS__, 'change');
            await flush();
            out({ boxes: holding(), toasts, saves: saves(), volumeHidden: row().hidden });
            """.replace("__SETTINGS__", json.dumps(settings))
            .replace("__KEY__", json.dumps(key))
            .replace("__PROPS__", json.dumps(props))
        )

    @pytest.mark.parametrize(
        ("key", "typed", "shown"),
        [
            ("bark_volume", "99", "10"),
            ("bark_volume", "-3", "0"),
            ("bark_volume", "4.9", "4"),
            ("bark_volume", "", "5"),
            ("bark_ttl", "-4.7", "0"),
            ("bark_ttl", "99999999999", "31536000"),
            ("bark_ttl", "", "0"),
            ("bark_group", "  a   b  ", "a b"),
            ("bark_subtitle", "x\u3000\u3000y", "x y"),
            ("bark_sound", "  minuet  ", "minuet"),
            ("bark_image", "  https://a.b/c.png ", "https://a.b/c.png"),
        ],
    )
    def test_the_box_shows_what_the_server_will_keep(
        self, key: str, typed: str, shown: str
    ) -> None:
        answer = self._change(key, {"value": typed}, _camel(DEFAULTS))
        assert answer["boxes"][key] == shown
        assert not any(kind == "error" for _text, kind in answer["toasts"])

    @pytest.mark.parametrize(
        ("key", "typed", "warning"),
        [
            ("bark_sound", "bad name", "settings.hint.barkSoundInvalid"),
            ("bark_sound", "-bad", "settings.hint.barkSoundInvalid"),
            ("bark_sound", "x" * 65, "settings.hint.barkSoundInvalid"),
            ("bark_image", "ftp://x/y", "settings.hint.barkImageInvalid"),
            ("bark_image", "https://a b", "settings.hint.barkImageInvalid"),
            ("bark_image", "https://" + "x" * 2041, "settings.hint.barkImageInvalid"),
        ],
    )
    def test_a_refused_text_goes_back_to_what_was_kept_and_says_why(
        self, key: str, typed: str, warning: str
    ) -> None:
        answer = self._change(key, {"value": typed}, _camel(FROM_SERVER))
        assert answer["boxes"][key] == FROM_SERVER[key]
        assert [warning, "error"] in answer["toasts"]
        assert answer["saves"] == []

    def test_the_boxes_without_a_strict_format_never_refuse(self) -> None:
        for key in ("bark_group", "bark_subtitle", "bark_volume", "bark_ttl"):
            answer = self._change(key, {"value": "\x00\x01 whatever \x7f"}, {})
            assert not any(kind == "error" for _text, kind in answer["toasts"]), key

    def test_a_check_box_is_kept_as_it_was_set(self) -> None:
        for key in sorted(CHECK_BOXES):
            answer = self._change(key, {"checked": True}, {})
            assert answer["boxes"][key] is True, key
            answer = self._change(key, {"checked": False}, _camel({key: True}))
            assert answer["boxes"][key] is False, key

    @pytest.mark.parametrize("kind", ["input", "change"])
    @pytest.mark.parametrize(
        ("level", "hidden"),
        [("critical", False), ("passive", True), ("default", True)],
    )
    def test_the_volume_row_follows_the_level_on_both_events(
        self, kind: str, level: str, hidden: bool
    ) -> None:
        answer = run_panel(
            """
            await open({});
            type('bark_level', { value: __LEVEL__ }, __KIND__);
            out({ hidden: row().hidden });
            """.replace("__LEVEL__", json.dumps(level)).replace(
                "__KIND__", json.dumps(kind)
            )
        )
        assert answer["hidden"] is hidden

    def test_a_level_changed_away_from_critical_hides_the_row_again(self) -> None:
        answer = run_panel(
            """
            await open({});
            const shown = [];
            for (const level of ['critical', 'active', 'critical', 'default']) {
              type('bark_level', { value: level });
              shown.push(!row().hidden);
            }
            out(shown);
            """
        )
        assert answer == [True, False, True, False]

    def test_a_box_that_is_changed_does_not_touch_the_others(self) -> None:
        answer = run_panel(
            """
            await open(__SETTINGS__);
            const before = holding();
            type('bark_ttl', { value: '5' }, 'change');
            const after = holding();
            delete before.bark_ttl;
            delete after.bark_ttl;
            out({ same: JSON.stringify(before) === JSON.stringify(after) });
            """.replace("__SETTINGS__", json.dumps(_camel(FROM_SERVER)))
        )
        assert answer == {"same": True}

    def test_a_change_of_another_box_leaves_the_options_alone(self) -> None:
        answer = run_panel(
            """
            await open(__SETTINGS__);
            const before = holding();
            document.getElementById('notifyBarkUrl').value = 'https://x/y';
            panel.dispatch('change', { target: document.getElementById('notifyBarkUrl') });
            out({ same: JSON.stringify(before) === JSON.stringify(holding()), toasts });
            """.replace("__SETTINGS__", json.dumps(_camel(FROM_SERVER)))
        )
        assert answer["same"] is True
        assert not any(kind == "error" for _text, kind in answer["toasts"])

    def test_typing_changes_nothing_in_the_box_until_the_change_event(self) -> None:
        """A value half typed is left alone: the box is put right when the person is done."""
        answer = run_panel(
            """
            await open({});
            type('bark_ttl', { value: '-4.7' });
            type('bark_group', { value: '  a   b  ' });
            out(holding());
            """
        )
        assert answer["bark_ttl"] == "-4.7"
        assert answer["bark_group"] == "  a   b  "


@needs_node
class TestTheTestPush:
    def _push(self, settings: dict[str, Any], edits: str = "") -> dict[str, Any]:
        answer = run_panel(
            """
            await open(__SETTINGS__);
            __EDITS__
            document.getElementById('settingsTestBarkBtn').dispatch('click', {});
            await settle();
            out(pushes());
            """.replace("__SETTINGS__", json.dumps(settings)).replace(
                "__EDITS__", edits
            )
        )
        assert len(answer) == 1
        return answer[0]

    def test_the_push_carries_what_the_boxes_hold(self) -> None:
        body = self._push(_camel(FROM_SERVER))
        assert {key: body[key] for key in SERVER_KEYS if key != "bark_retract"} == {
            key: value for key, value in FROM_SERVER.items() if key != "bark_retract"
        }

    def test_the_push_does_not_carry_the_retraction(self) -> None:
        body = self._push(_camel(FROM_SERVER))
        assert "bark_retract" not in body
        assert "barkRetract" not in body

    def test_the_push_keeps_the_five_fields_it_had(self) -> None:
        body = self._push(
            {
                "barkUrl": "https://x/y",
                "barkDeviceKey": "KEY",
                "barkIcon": "i",
                "barkAction": "url",
                "barkUrlTemplate": "t",
            }
        )
        assert [body[name] for name in OLD_BODY_NAMES] == [
            "https://x/y",
            "KEY",
            "i",
            "url",
            "t",
        ]

    def test_a_refused_value_is_replaced_before_it_is_sent(self) -> None:
        body = self._push(
            _camel(FROM_SERVER),
            "type('bark_sound', { value: 'bad name' }); type('bark_image', { value: 'x' });",
        )
        assert body["bark_sound"] == "minuet"
        assert body["bark_image"] == "https://a.b/c.png"

    def test_a_value_typed_but_not_yet_saved_is_the_one_sent(self) -> None:
        body = self._push(
            _camel(DEFAULTS),
            "type('bark_level', { value: 'critical' }); type('bark_sound', { value: ' alarm ' });",
        )
        assert body["bark_level"] == "critical"
        assert body["bark_sound"] == "alarm"

    def test_the_defaults_are_sent_as_the_defaults(self) -> None:
        body = self._push({})
        for key in SERVER_KEYS:
            if key == "bark_retract":
                continue
            assert body[key] == DEFAULTS[key], key

    def test_without_the_helpers_the_push_has_the_five_fields_it_had(self) -> None:
        answer = run_panel(
            """
            await open({});
            document.getElementById('settingsTestBarkBtn').dispatch('click', {});
            await settle();
            out(pushes());
            """,
            helpers=False,
        )
        assert [sorted(body) for body in answer] == [sorted(OLD_BODY_NAMES)]


# --------------------------------------------------------------------------------------------------
# (C) The markup, the texts, the style and the documents
# --------------------------------------------------------------------------------------------------


def _panel_markup() -> str:
    """The markup of the settings dialog, as the webview renders it.

    ``${tl("some.key")}`` renders to the translated text, and the key stands in for it here (the locale
    files are checked on their own); any other ``${...}`` becomes a placeholder.
    """
    text = WEBVIEW_TS.read_text(encoding="utf-8")
    start = text.index('<div class="settings-overlay hidden" id="settingsOverlay">')
    end = text.index("<script nonce=", start)
    fragment = re.sub(r'\$\{tl\("([^"]+)"\)\}', r"\1", text[start:end])
    return re.sub(r"\$\{[^}]*\}", "X", fragment)


@pytest.fixture(scope="module")
def panel() -> Page:
    parser = Page()
    parser.feed(_panel_markup())
    return parser


def _locale(directory: Path, name: str) -> dict[str, Any]:
    return json.loads((directory / f"{name}.json").read_text(encoding="utf-8"))


class TestTheMarkup:
    @pytest.mark.parametrize("server_key", SERVER_KEYS)
    def test_every_option_has_a_box_of_the_right_kind(
        self, server_key: str, panel: Page
    ) -> None:
        node = panel.by_id[BOX_IDS[server_key]]
        tag, kind = KINDS[server_key]
        assert node["tag"] == tag
        if kind is not None:
            assert node["attrs"]["type"] == kind

    def test_the_numbers_have_the_limits_of_the_registry(self, panel: Page) -> None:
        volume = panel.by_id[BOX_IDS["bark_volume"]]["attrs"]
        assert (volume["min"], volume["max"], volume["step"]) == (
            str(bark_options.BARK_VOLUME_MIN),
            str(bark_options.BARK_VOLUME_MAX),
            "1",
        )
        assert volume["value"] == str(bark_options.BARK_VOLUME_DEFAULT)
        ttl = panel.by_id[BOX_IDS["bark_ttl"]]["attrs"]
        assert (ttl["min"], ttl["max"], ttl["step"]) == (
            "0",
            str(bark_options.BARK_TTL_MAX),
            "1",
        )
        assert ttl["value"] == "0"
        for attrs in (volume, ttl):
            assert attrs["inputmode"] == "numeric"

    def test_the_texts_have_the_lengths_of_the_registry(self, panel: Page) -> None:
        def length(key: str) -> str:
            return panel.by_id[BOX_IDS[key]]["attrs"]["maxlength"]

        assert length("bark_sound") == "64"
        assert length("bark_group") == str(bark_options.BARK_LINE_MAX)
        assert length("bark_subtitle") == str(bark_options.BARK_LINE_MAX)
        assert length("bark_image") == str(bark_options.BARK_IMAGE_MAX)

    def test_the_choices_are_the_choices_of_the_registry(self, panel: Page) -> None:
        def choices(key: str) -> list[str]:
            return [
                node["attrs"]["value"]
                for node in panel.i18n_nodes
                if node["tag"] == "option" and _inside(node, BOX_IDS[key])
            ]

        assert choices("bark_level") == list(bark_options.BARK_LEVELS)
        assert choices("bark_is_archive") == list(bark_options.BARK_ARCHIVE_MODES)

    def test_the_boxes_are_not_filled_in_by_the_browser_or_a_password_manager(
        self, panel: Page
    ) -> None:
        for key in ("bark_sound", "bark_group", "bark_subtitle", "bark_image"):
            assert panel.by_id[BOX_IDS[key]]["attrs"].get("autocomplete") == "off", key
        for key in ("bark_sound", "bark_image"):
            attrs = panel.by_id[BOX_IDS[key]]["attrs"]
            assert attrs.get("spellcheck") == "false", key
            assert attrs.get("autocapitalize") == "off", key

    @pytest.mark.parametrize("server_key", SERVER_KEYS)
    def test_every_box_has_a_name_and_a_hint_that_describes_it(
        self, server_key: str, panel: Page
    ) -> None:
        node = panel.by_id[BOX_IDS[server_key]]
        assert node["attrs"]["aria-describedby"] == HINT_IDS[server_key]
        hint = panel.by_id[HINT_IDS[server_key]]
        assert "settings-field-hint" in hint["attrs"]["class"].split()
        assert hint["attrs"]["data-i18n"].startswith("settings.bark.")
        if server_key in CHECK_BOXES:
            title = panel.by_id[TITLE_IDS[server_key]]
            assert node["attrs"]["aria-labelledby"] == TITLE_IDS[server_key]
            assert title["attrs"]["data-i18n"].startswith("settings.bark.")
            toggles = [
                item
                for item in node["ancestors"]
                if item["tag"] == "label"
                and "settings-toggle" in item["attrs"]["class"].split()
            ]
            assert len(toggles) == 1
        else:
            labels = [
                item
                for item in panel.i18n_nodes
                if item["tag"] == "label"
                and item["attrs"].get("for") == node["attrs"]["id"]
            ]
            assert len(labels) == 1
            assert "settings-label" in labels[0]["attrs"]["class"].split()

    def test_the_check_boxes_start_unchecked_as_the_defaults_are_off(
        self, panel: Page
    ) -> None:
        """Before the settings arrive from the server, a box shows the default, and the default of a switch is off."""
        for key in CHECK_BOXES:
            assert "checked" not in panel.by_id[BOX_IDS[key]]["attrs"], key

    def test_the_fold_is_closed_and_inside_the_part_that_hides_with_bark(
        self, panel: Page
    ) -> None:
        fold = panel.by_id[FOLD]
        assert fold["tag"] == "details"
        assert "open" not in fold["attrs"]
        assert _inside(fold, FIELDS)
        summaries = [
            node
            for node in panel.i18n_nodes
            if node["tag"] == "summary" and _inside(node, FOLD)
        ]
        assert len(summaries) == 1
        assert summaries[0]["attrs"]["data-i18n"] == "settings.bark.optionsSummary"
        assert summaries[0]["ancestors"][-1] is fold

    def test_every_box_is_inside_the_fold(self, panel: Page) -> None:
        for key in SERVER_KEYS:
            assert _inside(panel.by_id[BOX_IDS[key]], FOLD), key
            assert _inside(panel.by_id[HINT_IDS[key]], FOLD), key

    def test_the_volume_row_starts_hidden_and_holds_the_volume_box(
        self, panel: Page
    ) -> None:
        assert "hidden" in panel.by_id[VOLUME_ROW]["attrs"]
        assert _inside(panel.by_id[BOX_IDS["bark_volume"]], VOLUME_ROW)
        assert not any(
            _inside(panel.by_id[BOX_IDS[key]], VOLUME_ROW)
            for key in SERVER_KEYS
            if key != "bark_volume"
        )

    def test_the_groups_are_fieldsets_with_a_legend(self, panel: Page) -> None:
        legends = [
            node
            for node in panel.i18n_nodes
            if node["tag"] == "legend" and _inside(node, FOLD)
        ]
        assert [node["attrs"]["data-i18n"] for node in legends] == [
            "settings.bark.sectionAlert",
            "settings.bark.sectionContent",
            "settings.bark.sectionHistory",
        ]
        for legend in legends:
            assert legend["ancestors"][-1]["tag"] == "fieldset"

    def test_the_options_sit_in_the_group_that_names_them(self, panel: Page) -> None:
        def legend_of_group(key: str) -> str:
            fieldset = next(
                item
                for item in reversed(panel.by_id[BOX_IDS[key]]["ancestors"])
                if item["tag"] == "fieldset"
            )
            return fieldset["text"].split()[0]

        groups: dict[str, set[str]] = {}
        for key in SERVER_KEYS:
            groups.setdefault(legend_of_group(key), set()).add(key)
        assert groups == {
            "settings.bark.sectionAlert": {
                "bark_level",
                "bark_volume",
                "bark_sound",
                "bark_call",
            },
            "settings.bark.sectionContent": {
                "bark_subtitle",
                "bark_group",
                "bark_image",
                "bark_markdown",
            },
            "settings.bark.sectionHistory": {
                "bark_is_archive",
                "bark_ttl",
                "bark_retract",
            },
        }

    def test_the_fold_comes_after_the_old_fields_and_before_the_test_button(
        self, panel: Page
    ) -> None:
        order = panel.order
        assert order.index("notifyBarkUrlTemplate") < order.index(FOLD)
        assert order.index("settingsBarkBaseUrlStatus") < order.index(FOLD)
        assert order.index(FOLD) < order.index(TEST_BUTTON)
        assert not _inside(panel.by_id[TEST_BUTTON], FOLD)
        assert _inside(panel.by_id[TEST_BUTTON], FIELDS)

    def test_the_ids_are_unique(self, panel: Page) -> None:
        assert len(panel.order) == len(set(panel.order))
        text = _panel_markup()
        wanted = [FOLD, VOLUME_ROW, *BOX_IDS.values(), *HINT_IDS.values()]
        wanted += list(TITLE_IDS.values())
        for element_id in wanted:
            assert text.count(f'id="{element_id}"') == 1, element_id

    def test_the_script_names_every_box_it_reads(self) -> None:
        """The script finds a box by ``notify`` + the name of the option; the markup has exactly those."""
        assert set(BOX_IDS.values()) == {
            "notify" + PAGE_KEYS[key][0].upper() + PAGE_KEYS[key][1:]
            for key in SERVER_KEYS
        }
        source = SETTINGS_UI_JS.read_text(encoding="utf-8")
        assert (
            '"notify" + option.key.charAt(0).toUpperCase() + option.key.slice(1)'
            in source
        )
        assert f'"{VOLUME_ROW}"' in source
        assert '"notifyBarkLevel"' in source


class TestTheTexts:
    def _keys(self, panel: Page) -> list[str]:
        keys: list[str] = []
        for node in panel.i18n_nodes:
            if node["attrs"].get("id") != FOLD and not _inside(node, FOLD):
                continue
            for name in ("data-i18n", "data-i18n-placeholder"):
                if name in node["attrs"]:
                    keys.append(node["attrs"][name])
        return keys

    def test_the_fold_uses_many_keys(self, panel: Page) -> None:
        keys = self._keys(panel)
        assert len(set(keys)) == 36
        assert all(key.startswith("settings.bark.") for key in keys)

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_every_key_of_the_fold_is_in_every_locale(
        self, language: str, panel: Page
    ) -> None:
        locale = _locale(PANEL_LOCALES, language)
        for key in sorted(set(self._keys(panel))):
            value = _lookup(locale, key)
            assert isinstance(value, str) and value.strip(), (language, key)

    def test_every_key_is_in_the_types_of_the_extension(self, panel: Page) -> None:
        types = I18N_TYPES.read_text(encoding="utf-8")
        for key in [*self._keys(panel), *WARNING_KEYS]:
            assert f'"{key}"' in types, key

    def test_the_other_languages_are_translated(self, panel: Page) -> None:
        keys = sorted(set(self._keys(panel)) - {"settings.bark.soundPlaceholder"})
        keys = [key for key in keys if key != "settings.bark.imagePlaceholder"]
        english = _locale(PANEL_LOCALES, "en")
        for key in keys:
            assert not CJK.search(_lookup(english, key)), key
        for language in ("zh-CN", "zh-TW"):
            locale = _locale(PANEL_LOCALES, language)
            for key in keys:
                assert CJK.search(_lookup(locale, key)), (language, key)

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_panel_says_what_the_page_of_the_web_ui_says(
        self, language: str, panel: Page
    ) -> None:
        """One text for one thing: the same words on both screens, so a person who uses both reads the same."""
        locale = _locale(PANEL_LOCALES, language)
        web = _locale(WEB_LOCALES, language)
        for key in [*sorted(set(self._keys(panel))), *WARNING_KEYS]:
            assert _words(_lookup(locale, key)) == _words(_lookup(web, WEB_KEY[key])), (
                language,
                key,
            )

    @pytest.mark.parametrize("language", LANGUAGES)
    def test_the_two_warnings_of_the_script_are_in_every_locale(
        self, language: str
    ) -> None:
        locale = _locale(PANEL_LOCALES, language)
        for key in WARNING_KEYS:
            assert _lookup(locale, key), (language, key)
        source = SETTINGS_UI_JS.read_text(encoding="utf-8")
        for key in WARNING_KEYS:
            assert source.count(f't("{key}")') == 1, key

    def test_the_two_warnings_name_the_formats_that_the_panel_checks(self) -> None:
        english = _locale(PANEL_LOCALES, "en")
        sound = _lookup(english, "settings.hint.barkSoundInvalid")
        image = _lookup(english, "settings.hint.barkImageInvalid")
        assert "64" in sound
        assert "http://" in image and "https://" in image
        assert str(bark_options.BARK_IMAGE_MAX) in image

    def test_the_hints_say_the_limits_of_the_registry(self) -> None:
        english = _locale(PANEL_LOCALES, "en")

        def hint(name: str) -> str:
            return _lookup(english, f"settings.bark.{name}")

        assert (
            f"{bark_options.BARK_VOLUME_MIN} to {bark_options.BARK_VOLUME_MAX}"
            in hint("volumeHint")
        )
        assert f"{bark_options.BARK_TTL_MAX:,}" in hint("ttlHint")
        assert str(bark_options.BARK_LINE_MAX) in hint("groupHint")
        assert str(bark_options.BARK_LINE_MAX) in hint("subtitleHint")
        assert "64" in hint("soundHint")
        for level in ("Active", "Time-sensitive", "Passive", "Critical"):
            assert level in hint("levelHint")

    def test_the_label_of_the_levels_and_modes_read_in_the_order_of_the_registry(
        self, panel: Page
    ) -> None:
        english = _locale(PANEL_LOCALES, "en")
        levels = [
            _lookup(english, node["attrs"]["data-i18n"])
            for node in panel.i18n_nodes
            if node["tag"] == "option" and _inside(node, BOX_IDS["bark_level"])
        ]
        assert levels == [
            "Default (Active)",
            "Active",
            "Time-sensitive",
            "Passive",
            "Critical",
        ]


WARNING_KEYS = (
    "settings.hint.barkSoundInvalid",
    "settings.hint.barkImageInvalid",
)
WEB_KEY_OF_WARNING = {
    "settings.hint.barkSoundInvalid": "status.barkSoundInvalid",
    "settings.hint.barkImageInvalid": "status.barkImageInvalid",
}


class _WebKey(dict[str, str]):
    """The key the Web UI has for a text of the panel: ``settings.bark.levelHint`` -> ``settings.barkLevelHint``."""

    def __missing__(self, key: str) -> str:
        if key in WEB_KEY_OF_WARNING:
            return WEB_KEY_OF_WARNING[key]
        prefix = "settings.bark."
        assert key.startswith(prefix), key
        leaf = key[len(prefix) :]
        return "settings.bark" + leaf[0].upper() + leaf[1:]


WEB_KEY = _WebKey()


def _rules(selector: str) -> list[str]:
    """The bodies of the rules of ``webview.css`` whose selector list holds exactly ``selector``."""
    css = WEBVIEW_CSS.read_text(encoding="utf-8")
    css = re.sub(r"/\*.*?\*/", "", css, flags=re.S)
    bodies = []
    for head, body in re.findall(r"([^{}]+)\{([^{}]*)\}", css):
        wanted = [" ".join(part.split()) for part in head.split(",")]
        if selector in wanted:
            bodies.append(body)
    return bodies


def _declarations(selector: str) -> dict[str, str]:
    merged: dict[str, str] = {}
    for body in _rules(selector):
        for line in body.split(";"):
            if ":" in line:
                name, _, value = line.partition(":")
                merged[name.strip()] = " ".join(value.split())
    return merged


class TestTheStyle:
    def test_the_summary_is_a_row_the_pointer_and_the_keyboard_can_use(self) -> None:
        rule = _declarations(".settings-bark-options-summary")
        assert rule["cursor"] == "pointer"
        assert rule["display"] == "flex"
        assert rule["list-style"] == "none"

    def test_the_browser_marker_is_taken_off_and_one_arrow_is_drawn(self) -> None:
        marker = _declarations(".settings-bark-options-summary::-webkit-details-marker")
        assert marker["display"] == "none"
        arrow = _declarations(".settings-bark-options-summary::before")
        assert arrow["transform"] == "rotate(-45deg)"
        assert arrow["content"] == '""'
        opened = _declarations(
            ".settings-bark-options[open] > .settings-bark-options-summary::before"
        )
        assert opened["transform"] == "rotate(45deg)"

    def test_the_turn_of_the_arrow_has_no_transition_so_reduced_motion_has_nothing_to_cut(
        self,
    ) -> None:
        for selector in (
            ".settings-bark-options",
            ".settings-bark-options-summary",
            ".settings-bark-options-summary::before",
            ".settings-bark-options[open] > .settings-bark-options-summary::before",
        ):
            assert "transition" not in _declarations(selector), selector
            assert "animation" not in _declarations(selector), selector

    def test_the_summary_shows_a_focus_ring(self) -> None:
        ring = _declarations(".settings-bark-options-summary:focus-visible")
        assert "var(--vscode-focusBorder)" in ring["outline"]

    def test_a_fieldset_looks_like_a_caption_and_its_rows(self) -> None:
        group = _declarations(".settings-bark-group")
        assert group["border"] == "0"
        assert group["padding"] == "0"
        assert group["min-width"] == "0"
        assert group["display"] == "flex"
        assert group["flex-direction"] == "column"

    def test_the_legend_is_a_row_of_the_group_not_a_notch_in_its_border(self) -> None:
        legend = _declarations(".settings-bark-legend")
        assert legend["float"] == "left"

    def test_a_line_runs_between_two_groups(self) -> None:
        line = _declarations(".settings-bark-group + .settings-bark-group")
        assert "var(--vscode-panel-border)" in line["border-top"]

    def test_the_fields_inside_the_fold_are_not_cards_in_a_card(self) -> None:
        for selector in (
            ".settings-bark-options .settings-field",
            ".settings-bark-options .settings-toggle",
        ):
            flat = _declarations(selector)
            assert flat["border"] == "0", selector
            assert flat["padding"] == "0", selector
            assert flat["background"] == "none", selector

    def test_the_two_number_boxes_are_narrow(self) -> None:
        for selector in (
            ".settings-field input#notifyBarkVolume",
            ".settings-field input#notifyBarkTtl",
        ):
            assert _declarations(selector)["max-width"] == "140px", selector

    def test_the_fold_has_the_look_of_the_other_cards(self) -> None:
        fold = _declarations(".settings-bark-options")
        card = _declarations(".settings-field")
        assert fold["border"] == "1px solid rgba(127, 127, 127, 0.18)"
        assert fold["border-radius"] == card["border-radius"] == "10px"


class TestTheDocuments:
    @pytest.mark.parametrize("path", CONFIGURATION_DOCS, ids=lambda p: p.name)
    def test_the_configuration_pages_say_that_the_panel_has_the_fold_too(
        self, path: Path
    ) -> None:
        text = path.read_text(encoding="utf-8")
        sentence = (
            "The settings panel of the VS Code extension has the same fold"
            if path.name == "configuration.md"
            else "VS Code 扩展的设置面板里有同样的折叠区"
        )
        assert text.count(sentence) == 1

    @pytest.mark.parametrize(
        ("path", "language", "label"),
        [
            (READMES[0], "en", "**Push options**"),
            (READMES[1], "zh-CN", "**推送选项**"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_readmes_name_the_fold_the_way_the_panel_does(
        self, path: Path, language: str, label: str
    ) -> None:
        text = path.read_text(encoding="utf-8")
        assert text.count(label) == 1
        shown = _lookup(
            _locale(PANEL_LOCALES, language), "settings.bark.optionsSummary"
        )
        assert f"**{shown}**" == label

    def test_the_changelog_names_the_panel(self) -> None:
        text = (REPO_ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
        unreleased = text.split("\n## [", 2)[1]
        heading = re.search(r"^- \*\*(?P<title>[^*]*\(R1098\))\.\*\*", unreleased, re.M)
        assert heading, "the unreleased section has no bullet for R1098"
        assert "settings panel of the VS Code extension" in heading["title"]
        assert "Bark" in heading["title"]
