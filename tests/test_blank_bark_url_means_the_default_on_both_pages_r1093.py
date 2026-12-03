"""A blank Bark Push URL or click-link template means the default, on Web UI and VS Code settings.

Web UI and the VS Code panel share REST routes. Both must treat empty ``bark_url`` and empty
templates like the defaults ``https://api.day.app/push`` and ``{base_url}/?task_id={task_id}``
when loading, testing, and saving. The Device Key has no default; the Web UI test button must
require only the key when URL fields are blank.

The server stores what clients send: empty ``bark_url`` means Bark is not set up, and
``/api/test-bark`` cannot send with an explicit empty URL.

Checks the real JS surfaces in Node, server routes, locales, ``config.toml.default``, docs,
and OpenAPI text for the same spelling and behaviour.

After the cutover the page script and the Flask routes are gone. This file keeps the VS Code panel half, which runs the script of the editor panel that stays. The page half, the test button, the server and the spelling and documentation checks are in Rust tests (gap_notify_blank_bark_page, gap_notify_test_bark_route and gap_notify_defaults_text).
"""

from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path
from typing import NamedTuple

import pytest

from tests.test_vscode_settings_autosave_controller_lifecycle_r452 import (
    _settings_harness as _panel_harness,
)

REPO_ROOT = Path(__file__).resolve().parents[1]


def _node_available() -> bool:
    return shutil.which("node") is not None


def _run_node(script: str) -> str:
    proc = subprocess.run(
        ["node", "-e", script],
        capture_output=True,
        check=False,
        text=True,
        timeout=20,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
        )
    return proc.stdout


VSCODE = REPO_ROOT / "packages" / "vscode"
NOTIFY_CORE_JS = VSCODE / "webview-notify-core.js"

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
def panel_rows() -> dict[str, dict[str, list[str]]]:
    loaded = _core_loaded()
    rows: dict[str, dict[str, list[str]]] = {}
    for name, scenario in SCENARIOS.items():
        rows[name] = {"loaded": loaded[name], **_panel_step(scenario)}
    return rows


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
