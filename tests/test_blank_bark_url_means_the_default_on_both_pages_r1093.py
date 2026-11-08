"""R1093: a blank Bark Push URL or click-link template means the default, on both settings pages.

Two screens edit the notification settings: the page of the Web UI and the panel of the VS Code
extension. Both talk to the same REST routes, and until R1093 they disagreed about two Bark fields that
the server keeps empty by default (``bark_url = ""``; the template may be empty on purpose):

* the VS Code panel showed, tested and saved ``https://api.day.app/push`` and
  ``{base_url}/?task_id={task_id}`` whenever the box was empty;
* the Web UI page loaded the empty value, posted the empty value, tested with the empty value, and its
  test button refused to run ("enter the Push URL and the Device Key first") although the very box it
  named already shows ``https://api.day.app/push`` as its placeholder.

So the same person got a working Bark from one screen and a silent "Bark配置不完整" from the other, and
a configuration written by one screen was read differently by the other. Decision 82A: the page behaves
like the panel. A blank (or whitespace-only) Push URL or click-link template is the default when the
page or the panel loads it, tests it and saves it; the Device Key has no default, so the page's test
button asks for that alone. The server does **not** change: what a client writes through the REST
route is stored as written (an empty ``bark_url`` still means "Bark is not set up", and an explicit
empty ``bark_url`` sent to ``/api/test-bark`` still cannot be sent), and the configuration pages say so.

What this module runs and reads:

* the real ``settings-manager.js`` of the page, the real ``webview-settings-ui.js`` of the panel and
  the real ``webview-notify-core.js`` of the panel, in Node, each driven through "loaded", "saved" and
  "tested" with the same four inputs (blank, whitespace only, own server, own server with padding),
  and the two surfaces must answer the same;
* the page's test button: no request without a Device Key (and the warning names only the key), a
  request with the default address when only the address is blank;
* the server: the REST route keeps a blank as a blank, ``/api/test-bark`` takes the default only for
  an absent key and cannot send with an explicit empty one;
* every spelling of the two defaults in code, locales, ``config.toml.default`` and the documentation
  is the same text, and the server default stays empty (that is the declared difference);
* the configuration pages and the OpenAPI text say what the surfaces do.
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any, NamedTuple
from unittest.mock import MagicMock, patch

import pytest
from flask.testing import FlaskClient

from ai_intervention_agent.shared_types import NotificationSectionConfig
from ai_intervention_agent.web_ui import WebFeedbackUI
from tests.test_settings_manager_backend_sync_queue_r452 import (
    _node_available,
    _run_node,
    _settings_manager_harness,
)
from tests.test_vscode_settings_autosave_controller_lifecycle_r452 import (
    _settings_harness as _panel_harness,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
VSCODE = REPO_ROOT / "packages" / "vscode"
DOCS = REPO_ROOT / "docs"
NOTIFY_CORE_JS = VSCODE / "webview-notify-core.js"
ROUTES_NOTIFICATION = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "notification.py"
)

DEFAULT_URL = "https://api.day.app/push"
DEFAULT_TEMPLATE = "{base_url}/?task_id={task_id}"
OWN_URL = "https://bark.example/push"
OWN_TEMPLATE = "https://agent.example/?t={task_id}"

needs_node = pytest.mark.skipif(
    not _node_available(), reason="node runtime unavailable"
)


class Scenario(NamedTuple):
    url: str
    template: str
    shown_url: str
    shown_template: str


SCENARIOS = {
    "blank": Scenario("", "", DEFAULT_URL, DEFAULT_TEMPLATE),
    "whitespace only": Scenario("   ", " \t ", DEFAULT_URL, DEFAULT_TEMPLATE),
    "own server": Scenario(OWN_URL, OWN_TEMPLATE, OWN_URL, OWN_TEMPLATE),
    "own server, padded": Scenario(
        f"  {OWN_URL}  ", f"  {OWN_TEMPLATE}  ", OWN_URL, OWN_TEMPLATE
    ),
}
SCENARIOS_JS = json.dumps({name: [s.url, s.template] for name, s in SCENARIOS.items()})
EXPECTED = {name: [s.shown_url, s.shown_template] for name, s in SCENARIOS.items()}
STEPS = ("loaded", "saved", "tested")


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


# --------------------------------------------------------------------------------------------------
# What each surface does with the four inputs (real code, in Node)
# --------------------------------------------------------------------------------------------------

_PAGE_CASE = """
const scenarios = __SCENARIOS__;
const bodyOf = (call) => (call ? call.body : null);
const pairOf = (body, first, second) => (body ? [body[first], body[second]] : null);
const out = {};
for (const [name, [url, template]] of Object.entries(scenarios)) {
  const loading = new exported.SettingsManager().loadSettings();
  sandbox.__fetchCalls[0].resolve({
    status: 'success',
    config: { bark_url: url, bark_url_template: template },
  });
  const loaded = await loading;
  sandbox.__fetchCalls.length = 0;

  const typed = () => {
    const manager = new exported.SettingsManager();
    manager.settings = {
      ...manager.defaultSettings,
      barkEnabled: true,
      barkDeviceKey: 'KEY',
      barkUrl: url,
      barkUrlTemplate: template,
    };
    return manager;
  };

  const saving = typed().syncConfigToBackend();
  const saved = bodyOf(sandbox.__fetchCalls[0]);
  if (sandbox.__fetchCalls[0]) sandbox.__fetchCalls[0].resolve();
  await saving;
  sandbox.__fetchCalls.length = 0;

  const testing = typed().testBarkNotification();
  const tested = bodyOf(sandbox.__fetchCalls[0]);
  if (sandbox.__fetchCalls[0]) {
    sandbox.__fetchCalls[0].resolve({ status: 'success', message: 'sent' });
  }
  await testing;
  sandbox.__fetchCalls.length = 0;

  out[name] = {
    loaded: [loaded.barkUrl, loaded.barkUrlTemplate],
    saved: pairOf(saved, 'barkUrl', 'barkUrlTemplate'),
    tested: pairOf(tested, 'bark_url', 'bark_url_template'),
  };
}
process.stdout.write(JSON.stringify(out));
""".replace("__SCENARIOS__", SCENARIOS_JS)


def _page(case_js: str) -> Any:
    return json.loads(_run_node(_settings_manager_harness(case_js)))


_PANEL_CASE = """
const [url, template] = __SCENARIO__;
const api = AIIAWebviewSettingsUi;
const panel = document.getElementById("settingsPanel");
const sent = [];
const realFetch = globalThis.fetch;
globalThis.fetch = (target, options) => {
  sent.push({
    url: String(target),
    body: options && options.body ? JSON.parse(options.body) : null,
  });
  return realFetch(target, options);
};

await api.openSettings();
document.getElementById("notifyBarkEnabled").checked = true;
document.getElementById("notifyBarkDeviceKey").value = "KEY";
document.getElementById("notifyBarkUrl").value = url;
document.getElementById("notifyBarkUrlTemplate").value = template;
panel.dispatch("input", { target: document.getElementById("notifyBarkUrl") });
__runNextTimer(500);
const saved = __saveRequests[0] ? __saveRequests[0].body : null;

document.getElementById("settingsTestBarkBtn").dispatch("click", {});
const testCall = sent.find((call) => call.url.endsWith("/api/test-bark"));
const tested = testCall ? testCall.body : null;
const pairOf = (body, first, second) => (body ? [body[first], body[second]] : null);

process.stdout.write(
  JSON.stringify({
    saved: pairOf(saved, "barkUrl", "barkUrlTemplate"),
    tested: pairOf(tested, "bark_url", "bark_url_template"),
  }),
);
"""


def _panel_script(case_js: str) -> str:
    script = _panel_harness(case_js)
    # The shared harness builds the form but not the test button; the panel wires the button when
    # the element exists, so it is created next to the other controls.
    anchor = 'element("settingsClose");'
    assert script.count(anchor) == 1, "the panel harness changed; update this anchor"
    return script.replace(anchor, anchor + '\n        element("settingsTestBarkBtn");')


def _panel_step(scenario: Scenario) -> dict[str, list[str]]:
    case = _PANEL_CASE.replace(
        "__SCENARIO__", json.dumps([scenario.url, scenario.template])
    )
    return json.loads(_run_node(_panel_script(case)))


_CORE_HARNESS = """
const vm = require("vm");
const source = __SOURCE__;
let serverConfig = {};
const context = {
  console: { debug() {}, warn() {}, error() {}, log() {} },
  document: {
    getElementById(id) {
      return id === "aiia-config" ? { getAttribute: () => "http://server" } : null;
    },
  },
  AbortController,
  setTimeout,
  clearTimeout,
  fetch: async () => ({
    ok: true,
    status: 200,
    json: async () => ({ status: "success", config: serverConfig }),
  }),
};
context.globalThis = context;
context.window = context;
vm.runInNewContext(source, context, { filename: "webview-notify-core.js" });

(async () => {
  const scenarios = __SCENARIOS__;
  const out = {};
  for (const [name, [url, template]] of Object.entries(scenarios)) {
    serverConfig = { bark_url: url, bark_url_template: template };
    const result = await context.AIIAWebviewNotifyCore.refreshNotificationSettingsFromServer({
      force: true,
      silent: true,
    });
    out[name] = [result.settings.barkUrl, result.settings.barkUrlTemplate];
  }
  process.stdout.write(JSON.stringify(out));
})().catch((err) => {
  console.error(err && err.stack ? err.stack : err);
  process.exit(1);
});
"""


def _core_loaded() -> dict[str, list[str]]:
    script = _CORE_HARNESS.replace("__SOURCE__", json.dumps(_read(NOTIFY_CORE_JS)))
    script = script.replace("__SCENARIOS__", SCENARIOS_JS)
    return json.loads(_run_node(script))


@pytest.fixture(scope="module")
def page_rows() -> dict[str, dict[str, list[str]]]:
    return _page(_PAGE_CASE)


@pytest.fixture(scope="module")
def panel_rows() -> dict[str, dict[str, list[str]]]:
    loaded = _core_loaded()
    rows: dict[str, dict[str, list[str]]] = {}
    for name, scenario in SCENARIOS.items():
        rows[name] = {"loaded": loaded[name], **_panel_step(scenario)}
    return rows


@needs_node
class TestThePageUsesTheDefaultsWhenABoxIsBlank:
    @pytest.mark.parametrize("step", STEPS)
    def test_every_step_shows_what_the_scenario_expects(
        self, page_rows: dict[str, dict[str, list[str]]], step: str
    ) -> None:
        assert {name: row[step] for name, row in page_rows.items()} == EXPECTED

    def test_a_blank_box_is_the_default_when_saved(
        self, page_rows: dict[str, dict[str, list[str]]]
    ) -> None:
        assert page_rows["blank"]["saved"] == [DEFAULT_URL, DEFAULT_TEMPLATE]

    def test_whitespace_alone_is_blank(
        self, page_rows: dict[str, dict[str, list[str]]]
    ) -> None:
        assert page_rows["whitespace only"] == page_rows["blank"]

    def test_the_own_server_survives_and_loses_only_its_padding(
        self, page_rows: dict[str, dict[str, list[str]]]
    ) -> None:
        assert page_rows["own server, padded"] == page_rows["own server"]
        assert page_rows["own server"]["tested"] == [OWN_URL, OWN_TEMPLATE]


@needs_node
class TestThePanelUsesTheDefaultsWhenABoxIsBlank:
    @pytest.mark.parametrize("step", STEPS)
    def test_every_step_shows_what_the_scenario_expects(
        self, panel_rows: dict[str, dict[str, list[str]]], step: str
    ) -> None:
        assert {name: row[step] for name, row in panel_rows.items()} == EXPECTED

    def test_whitespace_alone_is_blank(
        self, panel_rows: dict[str, dict[str, list[str]]]
    ) -> None:
        assert panel_rows["whitespace only"] == panel_rows["blank"]


@needs_node
class TestTheTwoSurfacesAgree:
    def test_the_page_and_the_panel_answer_the_same_for_every_input(
        self,
        page_rows: dict[str, dict[str, list[str]]],
        panel_rows: dict[str, dict[str, list[str]]],
    ) -> None:
        assert page_rows == panel_rows

    def test_the_scenarios_really_tell_the_surfaces_apart(self) -> None:
        # Not a vacuous table: the inputs differ from the outputs wherever a default applies.
        assert SCENARIOS["blank"].url != SCENARIOS["blank"].shown_url
        assert SCENARIOS["whitespace only"].template != DEFAULT_TEMPLATE
        assert SCENARIOS["own server, padded"].url != OWN_URL
        assert len(EXPECTED) == 4
        assert len({tuple(v) for v in EXPECTED.values()}) == 2


# --------------------------------------------------------------------------------------------------
# The page's test button asks for the Device Key alone
# --------------------------------------------------------------------------------------------------

_BUTTON_CASE = """
const shown = [];
sandbox.showStatus = (text, kind) => shown.push([text, kind]);
const settingsFor = (overrides) => ({
  ...new exported.SettingsManager().defaultSettings,
  barkEnabled: true,
  ...overrides,
});
const press = async (overrides) => {
  const manager = new exported.SettingsManager();
  manager.settings = settingsFor(overrides);
  shown.length = 0;
  sandbox.__fetchCalls.length = 0;
  const pending = manager.testBarkNotification();
  const requests = sandbox.__fetchCalls.map((call) => ({ url: call.url, body: call.body }));
  if (sandbox.__fetchCalls[0]) sandbox.__fetchCalls[0].resolve({ status: 'success', message: 'sent' });
  await pending;
  return { requests, shown: shown.map((entry) => entry.join('|')) };
};

process.stdout.write(
  JSON.stringify({
    noKeyBlankUrl: await press({ barkDeviceKey: '', barkUrl: '' }),
    noKeyWithUrl: await press({ barkDeviceKey: '', barkUrl: 'https://bark.example/push' }),
    keyBlankUrl: await press({ barkDeviceKey: 'KEY', barkUrl: '' }),
    off: await press({ barkEnabled: false, barkDeviceKey: 'KEY' }),
  }),
);
"""


@pytest.fixture(scope="module")
def presses() -> dict[str, Any]:
    return _page(_BUTTON_CASE)


@needs_node
class TestThePageTestButton:
    def test_no_request_without_a_device_key_whatever_the_address(
        self, presses: dict[str, Any]
    ) -> None:
        for name in ("noKeyBlankUrl", "noKeyWithUrl"):
            assert presses[name]["requests"] == [], name
            assert presses[name]["shown"] == ["status.configureBark|warning"], name

    def test_a_blank_address_alone_does_not_stop_the_test(
        self, presses: dict[str, Any]
    ) -> None:
        sent = presses["keyBlankUrl"]["requests"]
        assert [r["url"] for r in sent] == ["/api/test-bark"]
        assert sent[0]["body"]["bark_url"] == DEFAULT_URL
        assert sent[0]["body"]["bark_device_key"] == "KEY"
        assert presses["keyBlankUrl"]["shown"][-1] == "sent|success"

    def test_bark_switched_off_still_comes_first(self, presses: dict[str, Any]) -> None:
        assert presses["off"]["requests"] == []
        assert presses["off"]["shown"] == ["status.enableBarkFirst|warning"]

    def test_the_warning_names_the_device_key_and_not_the_address(self) -> None:
        for language in ("en", "zh-CN", "zh-TW"):
            locale = json.loads(_read(STATIC / "locales" / f"{language}.json"))
            text = locale["status"]["configureBark"]
            assert "Key" in text, (language, text)
            assert not re.search(r"URL|Push|地址|网址|網址|位址|推送|推播", text), (
                language,
                text,
            )


_FALLBACK_CASE = """
const stored = (value) => {
  sandbox.localStorage.getItem = () => JSON.stringify(value);
};
const loadWhenTheServerIsDown = async () => {
  const manager = new exported.SettingsManager();
  sandbox.__fetchCalls.length = 0;
  const loading = manager.loadSettings();
  sandbox.__fetchCalls[0].reject(new Error('offline'));
  const loaded = await loading;
  return [loaded.barkUrl, loaded.barkUrlTemplate];
};

stored({ barkUrl: '', barkUrlTemplate: '' });
const blank = await loadWhenTheServerIsDown();
stored({ barkUrl: '  https://bark.example/push  ', barkUrlTemplate: '  https://agent.example/?t={task_id}  ' });
const own = await loadWhenTheServerIsDown();
stored({ barkEnabled: true });
const absent = await loadWhenTheServerIsDown();

const manager = new exported.SettingsManager();
manager.settings = {
  ...manager.defaultSettings,
  barkEnabled: true,
  barkUrl: '',
  barkDeviceKey: 'KEY',
  barkUrlTemplate: 'https://agent.example/?t={task_id}',
};
sandbox.confirm = () => true;
manager.resetSettings();
await sandbox.__flushMicrotasks(6);
const posted = sandbox.__fetchCalls[sandbox.__fetchCalls.length - 1].body;

process.stdout.write(
  JSON.stringify({
    blank,
    own,
    absent,
    reset: [posted.barkUrl, posted.barkDeviceKey, posted.barkUrlTemplate, posted.barkEnabled],
  }),
);
"""


@pytest.fixture(scope="module")
def fallback_rows() -> dict[str, Any]:
    return _page(_FALLBACK_CASE)


@needs_node
class TestTheOtherWaysTheSettingsReachThePage:
    def test_the_copy_in_the_browser_is_read_the_same_way(
        self, fallback_rows: dict[str, Any]
    ) -> None:
        assert fallback_rows["blank"] == [DEFAULT_URL, DEFAULT_TEMPLATE]
        assert fallback_rows["own"] == [OWN_URL, OWN_TEMPLATE]

    def test_a_copy_without_the_two_fields_gets_the_defaults(
        self, fallback_rows: dict[str, Any]
    ) -> None:
        assert fallback_rows["absent"] == [DEFAULT_URL, DEFAULT_TEMPLATE]

    def test_a_reset_keeps_the_key_and_writes_the_default_for_a_blank_address(
        self, fallback_rows: dict[str, Any]
    ) -> None:
        # R976 keeps the key and the address (a blank address reaches the server as the default, like
        # every other save); the template and the switch go back to their defaults, as before.
        assert fallback_rows["reset"] == [DEFAULT_URL, "KEY", DEFAULT_TEMPLATE, False]


# --------------------------------------------------------------------------------------------------
# The server does not change
# --------------------------------------------------------------------------------------------------


@pytest.fixture(scope="module")
def client() -> FlaskClient:
    ui = WebFeedbackUI(prompt="", auto_resubmit_timeout=0, port=19101)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    return ui.app.test_client()


LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
ROUTE_PATCHES = "ai_intervention_agent.web_ui_routes.notification"


class TestTheServerKeepsWhatItIsGiven:
    def test_the_defaults_the_server_declares_are_blank_for_the_address(self) -> None:
        section = NotificationSectionConfig()
        assert section.bark_url == ""
        assert section.bark_url_template == DEFAULT_TEMPLATE
        toml = _read(REPO_ROOT / "config.toml.default")
        assert re.search(r'^bark_url = ""$', toml, re.M)
        assert f'bark_url_template = "{DEFAULT_TEMPLATE}"' in toml

    def test_the_rest_route_stores_a_blank_address_and_template_as_blank(
        self, client: FlaskClient
    ) -> None:
        before = client.get("/api/get-notification-config", environ_base=LOOPBACK)
        previous = before.get_json()["config"]
        try:
            response = client.post(
                "/api/update-notification-config",
                json={"barkUrl": "", "barkUrlTemplate": ""},
                environ_base=LOOPBACK,
            )
            assert response.status_code == 200
            stored = client.get(
                "/api/get-notification-config", environ_base=LOOPBACK
            ).get_json()["config"]
            assert stored["bark_url"] == ""
            assert stored["bark_url_template"] == ""
        finally:
            client.post(
                "/api/update-notification-config",
                json={
                    "barkUrl": previous["bark_url"],
                    "barkUrlTemplate": previous["bark_url_template"],
                },
                environ_base=LOOPBACK,
            )

    @patch(f"{ROUTE_PATCHES}.NOTIFICATION_AVAILABLE", True)
    @patch(f"{ROUTE_PATCHES}.BarkNotificationProvider")
    @patch(f"{ROUTE_PATCHES}.NotificationEvent")
    def test_test_bark_takes_the_default_address_only_for_an_absent_key(
        self, _event: MagicMock, provider: MagicMock, client: FlaskClient
    ) -> None:
        provider.return_value.send.return_value = True
        response = client.post(
            "/api/test-bark", json={"bark_device_key": "KEY"}, environ_base=LOOPBACK
        )
        assert response.status_code == 200
        temp_config = provider.call_args.args[0]
        assert temp_config.bark_url == DEFAULT_URL

    @patch(f"{ROUTE_PATCHES}.NOTIFICATION_AVAILABLE", True)
    def test_test_bark_cannot_send_with_an_explicit_empty_address(
        self, client: FlaskClient
    ) -> None:
        # The real provider runs; the network is stubbed so that a route which filled the address in
        # would be caught by the call it makes, not by a request that leaves the machine.
        with patch("httpx.Client.post") as post:
            response = client.post(
                "/api/test-bark",
                json={"bark_device_key": "KEY", "bark_url": ""},
                environ_base=LOOPBACK,
            )
        assert response.status_code == 500
        assert response.get_json()["status"] == "error"
        post.assert_not_called()


# --------------------------------------------------------------------------------------------------
# One spelling of each default, everywhere
# --------------------------------------------------------------------------------------------------

URL_SPELLING = re.compile(r"(https?://)?api\.day\.app/push([^\s\"'<>，。）)`]*)")
TEMPLATE_SPELLING = re.compile(r"\{base_url\}/\?task_id=\{task_id\}([^\s\"'`]*)")

CODE_AND_LOCALES = (
    STATIC / "js" / "settings-manager.js",
    STATIC / "locales" / "en.json",
    STATIC / "locales" / "zh-CN.json",
    STATIC / "locales" / "zh-TW.json",
    REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html",
    ROUTES_NOTIFICATION,
    REPO_ROOT / "src" / "ai_intervention_agent" / "notification_manager.py",
    REPO_ROOT / "src" / "ai_intervention_agent" / "shared_types.py",
    VSCODE / "webview-settings-ui.js",
    VSCODE / "webview-notify-core.js",
    VSCODE / "locales" / "en.json",
    VSCODE / "locales" / "zh-CN.json",
    VSCODE / "locales" / "zh-TW.json",
    REPO_ROOT / "config.toml.default",
    DOCS / "configuration.md",
    DOCS / "configuration.zh-CN.md",
)


class TestOneSpellingOfEachDefault:
    def test_every_spelling_of_the_default_address_is_the_same_text(self) -> None:
        for path in CODE_AND_LOCALES:
            for match in URL_SPELLING.finditer(_read(path)):
                assert match.group(1) == "https://", (path.name, match.group(0))
                assert match.group(2) == "", (path.name, match.group(0))

    def test_every_spelling_of_the_default_template_is_the_same_text(self) -> None:
        for path in CODE_AND_LOCALES:
            for match in TEMPLATE_SPELLING.finditer(_read(path)):
                assert match.group(1) == "", (path.name, match.group(0))

    def test_each_surface_spells_the_defaults_it_applies(self) -> None:
        page = _read(STATIC / "js" / "settings-manager.js")
        assert f'barkUrl: "{DEFAULT_URL}"' in page
        assert f'barkUrlTemplate: "{DEFAULT_TEMPLATE}"' in page
        panel = _read(VSCODE / "webview-settings-ui.js")
        assert f'|| "{DEFAULT_URL}"' in panel
        assert DEFAULT_TEMPLATE in panel
        core = _read(NOTIFY_CORE_JS)
        assert f"|| '{DEFAULT_URL}'" in core
        assert f"|| '{DEFAULT_TEMPLATE}'" in core
        assert f'data.get("bark_url", "{DEFAULT_URL}")' in _read(ROUTES_NOTIFICATION)
        assert f'data.get("bark_url_template", "{DEFAULT_TEMPLATE}")' in _read(
            ROUTES_NOTIFICATION
        )

    def test_the_scan_sees_the_spellings_it_is_meant_to_check(self) -> None:
        urls = sum(len(URL_SPELLING.findall(_read(p))) for p in CODE_AND_LOCALES)
        templates = sum(
            len(TEMPLATE_SPELLING.findall(_read(p))) for p in CODE_AND_LOCALES
        )
        assert urls >= 10
        assert templates >= 14

    def test_the_scans_refuse_a_variant(self) -> None:
        for variant in (
            "http://api.day.app/push",
            "api.day.app/push",
            "https://api.day.app/push/",
            "https://api.day.app/push?x=1",
        ):
            match = URL_SPELLING.search(f'"{variant}"')
            assert match is not None, variant
            assert (match.group(1), match.group(2)) != ("https://", ""), variant
        spelled_right = URL_SPELLING.search(f'"{DEFAULT_URL}"')
        assert spelled_right is not None
        assert (spelled_right.group(1), spelled_right.group(2)) == ("https://", "")
        longer = TEMPLATE_SPELLING.search(f"{DEFAULT_TEMPLATE}&x=1")
        assert longer is not None
        assert longer.group(1) == "&x=1"
        exact = TEMPLATE_SPELLING.search(f'"{DEFAULT_TEMPLATE}"')
        assert exact is not None
        assert exact.group(1) == ""


# --------------------------------------------------------------------------------------------------
# The documentation says what the two screens do
# --------------------------------------------------------------------------------------------------


def _paragraphs(text: str) -> list[str]:
    return [p for p in re.split(r"\n\s*\n", text) if p.strip()]


@pytest.fixture(scope="module")
def spec() -> dict[str, Any]:
    with pytest.MonkeyPatch.context() as patcher:
        patcher.setenv("AI_AGENT_ENABLE_SWAGGER", "1")
        ui = WebFeedbackUI(prompt="", auto_resubmit_timeout=0, port=19102)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    response = ui.app.test_client().get("/apispec_1.json", environ_base=LOOPBACK)
    assert response.status_code == 200
    document = response.get_json()
    assert isinstance(document, dict)
    return document


def body_properties(spec: dict[str, Any], path: str) -> dict[str, Any]:
    operation = spec["paths"][path]["post"]
    body = next(p for p in operation["parameters"] if p["in"] == "body")
    properties = body["schema"]["properties"]
    assert isinstance(properties, dict)
    return properties


class TestTheDocumentationSaysWhatTheScreensDo:
    @pytest.mark.parametrize("name", ["configuration.md", "configuration.zh-CN.md"])
    def test_the_configuration_page_names_the_defaults_the_screens_fill_in(
        self, name: str
    ) -> None:
        wanted = ("`bark_url`", "`bark_url_template`", DEFAULT_URL, "VS Code")
        found = [
            p for p in _paragraphs(_read(DOCS / name)) if all(w in p for w in wanted)
        ]
        assert len(found) == 1, name

    def test_the_openapi_document_says_what_the_route_and_the_screens_do(
        self, spec: dict[str, Any]
    ) -> None:
        test_bark = body_properties(spec, "/api/test-bark")["bark_url"]["description"]
        assert "没给这个键时用 day.app 官方实例" in test_bark
        assert "VS Code 面板" in test_bark
        update = body_properties(spec, "/api/update-notification-config")
        for key in ("barkUrl", "barkUrlTemplate"):
            description = update[key]["description"]
            assert "接口收到什么就存什么" in description, key
            assert "VS Code 面板" in description, key
