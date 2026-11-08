"""R1065 — the settings of the page and of the panel say "not written to the file" when the server says so.

Why this exists
---------------
``POST /api/update-notification-config``, ``POST /api/update-feedback-config`` and
``POST /api/reset-feedback-config`` now carry ``"persisted": false`` while the server's config file
cannot be parsed (the change is in force in the running process, but nothing can be written; see
``tests/test_config_routes_say_when_the_file_cannot_take_the_change_r1065.py``).  Both clients used
to look at ``status`` only:

* the page of the Web UI said "Feedback config saved" (``settings.feedbackConfigSaved``) or "Feedback
  config reset to defaults", and said nothing at all after a notification setting (it only speaks up
  when saving *fails*);
* the VS Code panel said "Synced" or "Feedback config saved".

Decision 51A: both say, in the same words ("Applied, but not written to the config file: it cannot
be parsed. Fix the file, then save again."), that the change is only in the running server:
``settings.configNotPersisted`` on the page, ``settings.hint.notPersisted`` in the panel, as an error
(a toast of six seconds on the page while the settings are open; four seconds, red, in the panel).

* the field is only ever sent as ``false``; an answer without it (every answer of an older server) is
  a normal "saved";
* a drain of several queued notification snapshots says it once, for the last answer;
* a failed request keeps its own message.

Pattern: C (runtime) — the real ``settings-manager.js`` (and its minified copy) and the real
``webview-settings-ui.js`` in a Node ``vm`` with a scripted ``fetch``; the locale files and the
generated key type are read as files.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
import textwrap
from pathlib import Path
from typing import Any

import pytest

from tests.test_settings_manager_feedback_config_save_queue_r452 import (
    SETTINGS_MANAGER_JS,
    _run_node,
    _settings_manager_harness,
)

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

REPO_ROOT = Path(__file__).resolve().parent.parent
SETTINGS_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-settings-ui.js"
WEB_LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
PANEL_LOCALES = REPO_ROOT / "packages" / "vscode" / "locales"
KEY_TYPE = REPO_ROOT / "packages" / "vscode" / "i18n-keys.d.ts"

NOT_WRITTEN = {"message": "settings.configNotPersisted", "kind": "error"}
FEEDBACK_SAVED = {"message": "settings.feedbackConfigSaved", "kind": "success"}
FEEDBACK_RESET = {"message": "settings.feedbackConfigReset", "kind": "success"}
NOTIFICATION_FAILED = {
    "message": "settings.notificationConfigSaveFailed",
    "kind": "error",
}


# ---------------------------------------------------------------------------
# The page
# ---------------------------------------------------------------------------
@pytest.fixture(params=["source", "minified"])
def run_page(request: pytest.FixtureRequest) -> Any:
    """Runs a case against ``settings-manager.js`` and against its minified copy."""
    variant = (
        SETTINGS_MANAGER_JS
        if request.param == "source"
        else SETTINGS_MANAGER_JS.with_name("settings-manager.min.js")
    )

    def go(case_js: str) -> Any:
        script = _settings_manager_harness(case_js)
        assert repr(str(SETTINGS_MANAGER_JS)) in script
        script = script.replace(repr(str(SETTINGS_MANAGER_JS)), repr(str(variant)))
        return json.loads(_run_node(script))

    return go


@needs_node
class TestThePageSaysSoAfterANotificationSetting:
    def test_persisted_false_says_it_once(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            const sync = manager.syncConfigToBackend();
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: false });
            await sync;
            process.stdout.write(JSON.stringify({
              urls: sandbox.__fetchCalls.map((call) => call.url),
              statusCalls: sandbox.__statusCalls,
            }));
            """
        )
        assert got["urls"] == ["/api/update-notification-config"]
        assert got["statusCalls"] == [NOT_WRITTEN]

    def test_a_normal_answer_stays_silent(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            const sync = manager.syncConfigToBackend();
            sandbox.__fetchCalls[0].resolve({ status: 'success' });
            await sync;
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == []

    def test_only_false_counts(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            const sync = manager.syncConfigToBackend();
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: true });
            await sync;
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == []

    def test_a_failed_request_keeps_its_own_message(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            const sync = manager.syncConfigToBackend();
            sandbox.__fetchCalls[0].resolve({ status: 'error', message: 'nope' }, false);
            await sync;
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == [NOTIFICATION_FAILED]

    def test_a_drain_of_two_snapshots_speaks_once_for_the_last_answer(
        self, run_page: Any
    ) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            const sync = manager.syncConfigToBackend();
            manager.syncConfigToBackend();     // queued behind the request in flight
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: false });
            await sandbox.__flushMicrotasks(8);
            const afterFirst = sandbox.__statusCalls.length;
            sandbox.__fetchCalls[1].resolve({ status: 'success', persisted: false });
            await sync;
            process.stdout.write(JSON.stringify({
              requests: sandbox.__fetchCalls.length,
              afterFirst,
              statusCalls: sandbox.__statusCalls,
            }));
            """
        )
        assert got["requests"] == 2
        assert got["afterFirst"] == 0
        assert got["statusCalls"] == [NOT_WRITTEN]

    def test_the_file_fixed_between_two_snapshots_leaves_nothing_to_say(
        self, run_page: Any
    ) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            const sync = manager.syncConfigToBackend();
            manager.syncConfigToBackend();
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: false });
            await sandbox.__flushMicrotasks(8);
            sandbox.__fetchCalls[1].resolve({ status: 'success' });
            await sync;
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == []


@needs_node
class TestThePageSaysSoAfterAFeedbackSetting:
    def test_persisted_false_is_not_saved(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            manager.feedbackConfig = { frontend_countdown: 240 };
            const save = manager.saveFeedbackConfig({ frontend_countdown: 60 });
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: false });
            await save;
            process.stdout.write(JSON.stringify({
              statusCalls: sandbox.__statusCalls,
              held: manager.feedbackConfig,
            }));
            """
        )
        assert got["statusCalls"] == [NOT_WRITTEN]
        # The server holds the value: the page's copy follows it.
        assert got["held"] == {"frontend_countdown": 60}

    def test_control_a_normal_answer_is_saved(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            manager.feedbackConfig = { frontend_countdown: 240 };
            const save = manager.saveFeedbackConfig({ frontend_countdown: 60 });
            sandbox.__fetchCalls[0].resolve({ status: 'success' });
            await save;
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == [FEEDBACK_SAVED]

    def test_a_failed_save_keeps_its_own_message(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            manager.feedbackConfig = { frontend_countdown: 240 };
            const save = manager.saveFeedbackConfig({ frontend_countdown: 60 });
            sandbox.__fetchCalls[0].resolve({ status: 'error', message: 'refused' }, false);
            await save;
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == [{"message": "refused", "kind": "error"}]

    def test_only_the_last_answer_of_a_queue_counts(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            manager.feedbackConfig = { frontend_countdown: 240 };
            const save = manager.saveFeedbackConfig({ frontend_countdown: 60 });
            manager.saveFeedbackConfig({ prompt_suffix: 'x' });
            sandbox.__fetchCalls[0].resolve({ status: 'success', persisted: false });
            await sandbox.__flushMicrotasks(8);
            sandbox.__fetchCalls[1].resolve({ status: 'success' });
            await save;
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == [FEEDBACK_SAVED]

    def test_a_reset_that_could_not_be_written_says_so(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            manager.feedbackConfig = { frontend_countdown: 60, prompt_suffix: 'mine' };
            const reset = manager.resetFeedbackConfig();
            await sandbox.__flushMicrotasks(4);
            sandbox.__fetchCalls[0].resolve({
              status: 'success',
              persisted: false,
              defaults: { frontend_countdown: 240, prompt_suffix: '' },
            });
            await reset;
            process.stdout.write(JSON.stringify({
              statusCalls: sandbox.__statusCalls,
              held: manager.feedbackConfig,
            }));
            """
        )
        assert got["statusCalls"] == [NOT_WRITTEN]
        assert got["held"] == {"frontend_countdown": 240, "prompt_suffix": ""}

    def test_control_a_normal_reset_is_a_reset(self, run_page: Any) -> None:
        got = run_page(
            """
            const manager = new exported.SettingsManager();
            manager.feedbackConfig = { frontend_countdown: 60 };
            const reset = manager.resetFeedbackConfig();
            await sandbox.__flushMicrotasks(4);
            sandbox.__fetchCalls[0].resolve({
              status: 'success',
              defaults: { frontend_countdown: 240 },
            });
            await reset;
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        assert got["statusCalls"] == [FEEDBACK_RESET]


# ---------------------------------------------------------------------------
# The panel
# ---------------------------------------------------------------------------
_PANEL_HARNESS = r"""
const vm = require("vm");
const source = __SOURCE__;
const requests = [];
const hints = [];
const answers = {};

function sleep(ms) { return new Promise((resolve) => setTimeout(resolve, ms)); }
async function waitFor(predicate, label) {
  const started = Date.now();
  while (Date.now() - started < 2000) {
    if (predicate()) return;
    await sleep(5);
  }
  throw new Error("Timed out waiting for " + label);
}

class ClassList {
  constructor() { this.values = new Set(); }
  add(value) { this.values.add(value); }
  remove(value) { this.values.delete(value); }
  contains(value) { return this.values.has(value); }
  toggle(value, force) {
    if (force === undefined ? !this.values.has(value) : force) {
      this.values.add(value);
      return true;
    }
    this.values.delete(value);
    return false;
  }
}

class TestElement {
  constructor(id) {
    this.id = id;
    this.checked = false;
    this.value = "";
    this.hidden = false;
    this.textContent = "";
    this.title = "";
    this.dataset = {};
    this.attributes = {};
    this.listeners = {};
    this.classList = new ClassList();
  }
  addEventListener(type, handler) {
    if (!this.listeners[type]) this.listeners[type] = [];
    this.listeners[type].push(handler);
  }
  dispatch(type, event) {
    const payload = Object.assign(
      { target: this, preventDefault() {}, stopPropagation() {} },
      event || {},
    );
    for (const handler of this.listeners[type] || []) handler(payload);
  }
  getAttribute(name) {
    return Object.prototype.hasOwnProperty.call(this.attributes, name) ? this.attributes[name] : "";
  }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  querySelectorAll() { return []; }
}

const elements = {};
function element(id) {
  if (!elements[id]) elements[id] = new TestElement(id);
  return elements[id];
}

element("aiia-config").setAttribute("data-server-url", "http://server");
element("settingsOverlay").classList.add("hidden");
element("settingsPanel");
element("settingsHint");
for (const id of [
  "notifyEnabled", "notifyMacOSNativeEnabled", "notifyBarkEnabled", "notifyBarkUrl",
  "notifyBarkDeviceKey", "notifyBarkIcon", "notifyBarkAction", "notifyBarkUrlTemplate",
  "feedbackCountdown", "feedbackResubmitPrompt", "feedbackPromptSuffix",
]) {
  element(id);
}

let cachedSettings = {
  enabled: false, macosNativeEnabled: false, barkEnabled: false,
  barkUrl: "https://api.day.app/push", barkDeviceKey: "", barkIcon: "",
  barkAction: "none", barkUrlTemplate: "{base_url}/?task_id={task_id}",
};

function response(payload, status) {
  return { ok: !status || status < 400, status: status || 200, json: async () => payload };
}

const context = {
  console: { debug() {}, warn() {}, error() {} },
  document: {
    getElementById(id) {
      return Object.prototype.hasOwnProperty.call(elements, id) ? elements[id] : null;
    },
    querySelectorAll() { return []; },
    createElement(tag) { return new TestElement(tag); },
    body: { appendChild() {}, removeChild() {} },
    execCommand() { return true; },
  },
  navigator: {},
  setTimeout(fn, ms, ...args) {
    // The pause before an autosave (500 ms) and the debounce of the feedback fields (800 ms)
    // shrink; the timeout of a request (3.5 s) and the rest stay.
    return setTimeout(fn, ms === 500 || ms === 800 ? 20 : ms, ...args);
  },
  clearTimeout, setInterval, clearInterval,
  fetch(url, options) {
    const body = options && options.body ? JSON.parse(options.body) : null;
    requests.push({ url: String(url).replace("http://server", ""), body });
    for (const suffix of Object.keys(answers)) {
      if (String(url).endsWith(suffix)) return Promise.resolve(response(answers[suffix].payload, answers[suffix].status));
    }
    if (String(url).endsWith("/api/get-feedback-prompts")) {
      return Promise.resolve(response({ status: "success", config: {} }));
    }
    return Promise.resolve(response({ status: "success" }));
  },
  __AIIA_showToast(message, options) {
    hints.push({ message: String(message), kind: options && options.kind });
  },
  AIIA_I18N: { t(key) { return key; } },
  AIIAWebviewNotifyCore: {
    refreshNotificationSettingsFromServer: async () => ({ ok: true, settings: cachedSettings }),
    getCachedNotificationSettings: () => cachedSettings,
    setCachedNotificationSettings(next) { cachedSettings = Object.assign({}, next || {}); },
  },
};
context.globalThis = context;
context.window = context;
vm.runInNewContext(source, context, { filename: "webview-settings-ui.js" });
const api = context.AIIAWebviewSettingsUi;

// Edits a notification switch and waits for the autosave to be answered.
async function saveNotification() {
  const before = requests.filter((r) => r.url === "/api/update-notification-config").length;
  element("notifyEnabled").checked = !element("notifyEnabled").checked;
  element("settingsPanel").dispatch("input", { target: element("notifyEnabled") });
  await waitFor(
    () => requests.filter((r) => r.url === "/api/update-notification-config").length > before,
    "the autosave request",
  );
  await sleep(40);
}

// Edits the countdown and flushes the debounce (closing the panel does the same), then waits.
async function saveFeedback(value) {
  const before = requests.filter((r) => r.url === "/api/update-feedback-config").length;
  element("feedbackCountdown").value = String(value);
  element("feedbackCountdown").dispatch("change");
  api.dispose();
  await waitFor(
    () => requests.filter((r) => r.url === "/api/update-feedback-config").length > before,
    "the feedback request",
  );
  await sleep(40);
}

const said = () => hints.map((hint) => hint.message + ":" + hint.kind);

(async () => {
  try {
__CASE__
  } finally {
    // The panel refreshes itself every two seconds while it is open; closing it lets node end.
    api.dispose();
  }
})().catch((err) => {
  console.error(err && err.stack ? err.stack : err);
  process.exit(1);
});
"""


def _run_panel(case_js: str) -> Any:
    source = SETTINGS_UI_JS.read_text(encoding="utf-8")
    script = _PANEL_HARNESS.replace("__SOURCE__", json.dumps(source)).replace(
        "__CASE__", textwrap.indent(case_js, "  ")
    )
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
    return json.loads(proc.stdout)


@needs_node
class TestThePanelSaysSoAfterANotificationSetting:
    def test_persisted_false_is_not_synced(self) -> None:
        got = _run_panel(
            """
            answers["/api/update-notification-config"] = {
              payload: { status: "success", persisted: false },
            };
            await api.openSettings();
            hints.length = 0;
            await saveNotification();
            process.stdout.write(JSON.stringify({ said: said() }));
            """
        )
        assert got["said"] == ["settings.hint.notPersisted:error"]

    def test_control_a_normal_answer_is_synced(self) -> None:
        got = _run_panel(
            """
            await api.openSettings();
            hints.length = 0;
            await saveNotification();
            process.stdout.write(JSON.stringify({ said: said() }));
            """
        )
        assert got["said"] == ["settings.hint.synced:success"]

    def test_a_refusal_keeps_its_own_hint(self) -> None:
        got = _run_panel(
            """
            answers["/api/update-notification-config"] = {
              payload: { status: "error", message: "refused" },
              status: 400,
            };
            await api.openSettings();
            hints.length = 0;
            await saveNotification();
            process.stdout.write(JSON.stringify({ said: said() }));
            """
        )
        assert got["said"] == ["refused:error"]


@needs_node
class TestThePanelSaysSoAfterAFeedbackSetting:
    def test_persisted_false_is_not_saved(self) -> None:
        got = _run_panel(
            """
            answers["/api/update-feedback-config"] = {
              payload: { status: "success", persisted: false },
            };
            await api.openSettings();
            hints.length = 0;
            await saveFeedback(60);
            process.stdout.write(JSON.stringify({
              said: said(),
              sent: requests.filter((r) => r.url === "/api/update-feedback-config")
                .map((r) => r.body),
            }));
            """
        )
        assert got["sent"] == [{"frontend_countdown": 60}]
        assert got["said"] == ["settings.hint.notPersisted:error"]

    def test_control_a_normal_answer_is_saved(self) -> None:
        got = _run_panel(
            """
            await api.openSettings();
            hints.length = 0;
            await saveFeedback(60);
            process.stdout.write(JSON.stringify({ said: said() }));
            """
        )
        assert got["said"] == ["settings.feedback.saved:success"]

    def test_a_refusal_keeps_its_own_hint(self) -> None:
        got = _run_panel(
            """
            answers["/api/update-feedback-config"] = {
              payload: { status: "error", message: "refused" },
              status: 400,
            };
            await api.openSettings();
            hints.length = 0;
            await saveFeedback(60);
            process.stdout.write(JSON.stringify({ said: said() }));
            """
        )
        assert got["said"] == ["settings.feedback.saveFailed (refused):error"]


# ---------------------------------------------------------------------------
# The words
# ---------------------------------------------------------------------------
def _lookup(tree: dict[str, Any], dotted: str) -> Any:
    node: Any = tree
    for part in dotted.split("."):
        node = node[part]
    return node


class TestTheWords:
    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_page_has_the_key_in_every_language(self, language: str) -> None:
        tree = json.loads((WEB_LOCALES / f"{language}.json").read_text("utf-8"))
        text = _lookup(tree, "settings.configNotPersisted")
        assert isinstance(text, str)
        assert len(text) > 20

    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_panel_has_the_key_in_every_language(self, language: str) -> None:
        tree = json.loads((PANEL_LOCALES / f"{language}.json").read_text("utf-8"))
        text = _lookup(tree, "settings.hint.notPersisted")
        assert isinstance(text, str)
        assert len(text) > 20

    def test_the_page_and_the_panel_say_it_in_the_same_words(self) -> None:
        for language in ("en", "zh-CN", "zh-TW"):
            page = json.loads((WEB_LOCALES / f"{language}.json").read_text("utf-8"))
            panel = json.loads((PANEL_LOCALES / f"{language}.json").read_text("utf-8"))
            assert _lookup(page, "settings.configNotPersisted") == _lookup(
                panel, "settings.hint.notPersisted"
            )

    def test_the_english_text_says_what_happened_and_what_to_do(self) -> None:
        tree = json.loads((WEB_LOCALES / "en.json").read_text("utf-8"))
        text = _lookup(tree, "settings.configNotPersisted")
        assert re.search(r"\bnot written\b", text)
        assert "cannot be parsed" in text
        assert re.search(r"\bsave again\b", text)

    def test_the_generated_key_type_lists_the_panel_key(self) -> None:
        source = KEY_TYPE.read_text(encoding="utf-8")
        assert (
            source.count('"settings.hint.notPersisted"') == 2
        )  # the union and the list

    def test_the_precompressed_page_locales_are_current(self) -> None:
        import gzip

        for language in ("en", "zh-CN", "zh-TW"):
            raw = (WEB_LOCALES / f"{language}.json").read_bytes()
            assert (
                gzip.decompress((WEB_LOCALES / f"{language}.json.gz").read_bytes())
                == raw
            )
