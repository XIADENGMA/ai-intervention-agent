"""The texts of the VS Code panel say what really happened.

* A task switch that fails names the real reason in the message that the user sees: the HTTP
  status, or "timed out" after an abort. The panel showed the task id as the reason, or the raw
  message of the browser engine.
* Opening the settings says "Loaded" once the values are in; "Saved" is for a save.
* A language switch paints the connection state again. ``translateDOM()`` resets the status
  text and the light titles to the texts of the first paint ("Connecting…"), so a connected
  panel said "Connecting…" until the next probe.
* The insert-code button does not blame the clipboard when the code could not be inserted.
  An empty clipboard has its own message and is checked first.
* The toast after a failed poll names what was not loaded: the current question. It
  said "the settings", which the panel only has behind the gear button.
"""

from __future__ import annotations

import json
import textwrap
import unittest
from pathlib import Path

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_panel_switch_is_not_taken_back_r932 import PRELUDE
from tests.test_settings_say_when_the_server_could_not_write_them_r1065 import (
    _run_panel,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

VSCODE_DIR = Path(__file__).resolve().parent.parent / "packages" / "vscode"

RECORDING_STUBS = {
    "const vscode = { postMessage() {} };": (
        "const posted = [];\n"
        "const vscode = { postMessage(message) { posted.push(message); } };"
    ),
    "function t(key) { return key; }": (
        "function t(key, params) {\n"
        "  return params ? key + ' ' + JSON.stringify(params) : key;\n"
        "}"
    ),
    "function logError() {}": (
        "const logged = [];\nfunction logError(text) { logged.push(text); }"
    ),
}


def _switch_prelude() -> str:
    prelude = PRELUDE
    for old, new in RECORDING_STUBS.items():
        assert prelude.count(old) == 1, f"the shared prelude no longer has: {old}"
        prelude = prelude.replace(old, new)
    return prelude


def _run_switch(case_js: str) -> dict:
    function = _extract_function(_vscode_source(), "switchToTask")
    script = (
        "(async () => {\n"
        + _switch_prelude()
        + "\n"
        + function
        + "\n"
        + case_js
        + "\n})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });"
    )
    return json.loads(_run_node(script))


def _shown(result: dict) -> list[str]:
    return [m["message"] for m in result["posted"] if m["type"] == "showInfo"]


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAFailedSwitchSaysWhy(unittest.TestCase):
    def test_a_refused_activation_names_the_http_status_not_the_task(self) -> None:
        result = _run_switch(
            """
            switchToTask('B');
            answer('/api/tasks/B/activate', { success: false }, 503);
            await settle();
            report({ posted, logged });
            """
        )
        shown = _shown(result)
        self.assertEqual(shown, ['ui.task.switchFailed {"reason":"HTTP 503"}'])
        self.assertEqual(result["logged"], shown)

    def test_an_abort_says_that_the_switch_timed_out(self) -> None:
        result = _run_switch(
            """
            switchToTask('B');
            const error = new Error('signal is aborted without reason');
            error.name = 'AbortError';
            take('/api/tasks/B/activate').reject(error);
            await settle();
            report({ posted, logged });
            """
        )
        shown = _shown(result)
        self.assertEqual(shown, ["ui.task.activateTimeoutCheckServer"])
        self.assertEqual(result["logged"], shown)

    def test_any_other_failure_gives_its_own_message_as_the_reason(self) -> None:
        result = _run_switch(
            """
            switchToTask('B');
            take('/api/tasks/B/activate').reject(new TypeError('Failed to fetch'));
            await settle();
            report({ posted, logged });
            """
        )
        shown = _shown(result)
        self.assertEqual(shown, ['ui.task.switchFailed {"reason":"Failed to fetch"}'])
        self.assertEqual(result["logged"], shown)

    def test_a_switch_that_works_shows_no_failure(self) -> None:
        result = _run_switch(
            """
            switchToTask('B');
            answer('/api/tasks/B/activate', { success: true });
            await settle();
            report({ posted, logged });
            """
        )
        self.assertEqual(_shown(result), [])
        self.assertEqual(result["logged"], [])


def _language_switch(case_js: str) -> dict:
    source = _vscode_source()
    functions = "\n\n".join(
        _extract_function(source, name)
        for name in (
            "applyServerLanguage",
            "rerenderServerStatus",
            "updateServerStatus",
        )
    )
    script = textwrap.dedent(
        """
        const posted = [];
        const toasts = [];
        function element() {
          return { title: '', textContent: '', classList: { remove() {}, add() {} } };
        }
        const els = {
          statusLight: element(),
          statusLightStandalone: element(),
          statusTextStandalone: element(),
          noContentProgress: element(),
        };
        const document = { getElementById: (id) => els[id] || null };
        const vscode = { postMessage: (message) => posted.push(message) };
        const t = (key) => key;
        function showToast(text) { toasts.push(text); }
        let _serverLangLastApplied = null;
        let currentLang = 'en';
        const i18n = {
          getLang: () => currentLang,
          setLang: (next) => { currentLang = next; },
          normalizeLang: (value) => value,
        };
        function getI18n() { return i18n; }
        function getAutoLanguage() { return 'en'; }
        function ensureLocaleRegistered() {}
        function rerenderSettingsDynamicText() {}
        // translateDOM() puts every [data-i18n] element back to the text of its key.
        function retranslateAllI18nElements() {
          els.statusTextStandalone.textContent = 'ui.noContent.connecting';
          els.statusLight.title = 'ui.status.serverStatus';
          els.statusLightStandalone.title = 'ui.status.serverStatus';
        }
        function seen() {
          return {
            text: els.statusTextStandalone.textContent,
            lightTitle: els.statusLight.title,
            standaloneTitle: els.statusLightStandalone.title,
          };
        }
        """
    )
    script += functions + "\n" + case_js
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestALanguageSwitchKeepsTheConnectionState(unittest.TestCase):
    def test_a_connected_panel_still_says_connected_in_the_new_language(self) -> None:
        result = _language_switch(
            """
            updateServerStatus(true);
            applyServerLanguage('zh-CN');
            process.stdout.write(JSON.stringify({ after: seen(), posted, toasts }));
            """
        )
        self.assertEqual(
            result["after"],
            {
                "text": "ui.status.connected",
                "lightTitle": "ui.status.serverConnected",
                "standaloneTitle": "ui.status.serverConnected",
            },
        )

    def test_a_panel_without_a_server_still_says_disconnected(self) -> None:
        result = _language_switch(
            """
            updateServerStatus(false);
            applyServerLanguage('zh-CN');
            process.stdout.write(JSON.stringify({ after: seen(), posted, toasts }));
            """
        )
        self.assertEqual(
            result["after"],
            {
                "text": "ui.status.disconnected",
                "lightTitle": "ui.status.serverDisconnected",
                "standaloneTitle": "ui.status.serverDisconnected",
            },
        )

    def test_the_repaint_is_not_reported_to_the_host_and_raises_no_toast(self) -> None:
        result = _language_switch(
            """
            updateServerStatus(true);
            const reportedBefore = posted.filter((m) => m.type === 'serverStatus').length;
            applyServerLanguage('zh-CN');
            process.stdout.write(JSON.stringify({
              reportedBefore,
              reportedAfter: posted.filter((m) => m.type === 'serverStatus').length,
              toasts,
            }));
            """
        )
        self.assertEqual(result["reportedBefore"], 1)
        self.assertEqual(result["reportedAfter"], 1)
        self.assertEqual(result["toasts"], [])

    def test_before_the_first_probe_the_first_paint_stays(self) -> None:
        result = _language_switch(
            """
            applyServerLanguage('zh-CN');
            process.stdout.write(JSON.stringify({ after: seen(), posted }));
            """
        )
        self.assertEqual(result["after"]["text"], "ui.noContent.connecting")
        self.assertEqual(
            [m["type"] for m in result["posted"]],
            ["langDetected"],
        )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestOpeningTheSettingsSaysLoaded(unittest.TestCase):
    def test_the_hint_after_the_load_is_not_the_one_of_a_save(self) -> None:
        got = _run_panel(
            """
            await api.openSettings();
            process.stdout.write(JSON.stringify({ said: said() }));
            """
        )
        self.assertEqual(got["said"][-1], "settings.hint.loaded:success")
        self.assertNotIn("settings.hint.synced:success", got["said"])

    def test_a_save_still_says_saved(self) -> None:
        got = _run_panel(
            """
            await api.openSettings();
            hints.length = 0;
            await saveNotification();
            process.stdout.write(JSON.stringify({ said: said() }));
            """
        )
        self.assertEqual(got["said"], ["settings.hint.synced:success"])


def _insert_from_clipboard(case_js: str) -> dict:
    source = _vscode_source()
    functions = "\n\n".join(
        _extract_function(source, name)
        for name in (
            "buildMarkdownCodeFence",
            "insertCodeBlockIntoFeedbackTextarea",
            "setInsertCodeBtnDisabled",
            "handleClipboardTextMessage",
        )
    )
    script = textwrap.dedent(
        """
        const posted = [];
        const vscode = { postMessage: (message) => posted.push(message) };
        function t(key, params) {
          return params ? key + ' ' + JSON.stringify(params) : key;
        }
        let clipboardRequestId = null;
        const els = {};
        const document = { getElementById: (id) => els[id] || null };
        function box() {
          return {
            value: '',
            selectionStart: 0,
            setSelectionRange() {},
            focus() {},
            dispatchEvent() {},
          };
        }
        """
    )
    script += functions + "\n" + case_js
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAFailedInsertDoesNotBlameTheClipboard(unittest.TestCase):
    def test_a_page_without_the_reply_box_says_only_that_nothing_was_inserted(
        self,
    ) -> None:
        result = _insert_from_clipboard(
            """
            handleClipboardTextMessage({ success: true, text: 'x = 1' });
            process.stdout.write(JSON.stringify({ posted }));
            """
        )
        self.assertEqual(
            result["posted"],
            [{"type": "showInfo", "message": "ui.clipboard.notInserted"}],
        )

    def test_an_empty_clipboard_has_its_own_message(self) -> None:
        result = _insert_from_clipboard(
            """
            els.feedbackText = box();
            handleClipboardTextMessage({ success: true, text: '   ' });
            process.stdout.write(JSON.stringify({ posted, value: els.feedbackText.value }));
            """
        )
        self.assertEqual(
            result["posted"],
            [{"type": "showInfo", "message": "ui.clipboard.empty"}],
        )
        self.assertEqual(result["value"], "")

    def test_a_clipboard_with_text_is_inserted_as_a_code_block(self) -> None:
        result = _insert_from_clipboard(
            """
            els.feedbackText = box();
            handleClipboardTextMessage({ success: true, text: 'x = 1' });
            process.stdout.write(JSON.stringify({ posted, value: els.feedbackText.value }));
            """
        )
        self.assertEqual(
            result["posted"],
            [{"type": "showInfo", "message": "ui.clipboard.inserted"}],
        )
        self.assertEqual(result["value"], "```\nx = 1\n```\n")

    def test_no_language_says_the_clipboard_has_no_code(self) -> None:
        for lang, blamed in (
            ("en", "clipboard"),
            ("zh-CN", "剪贴板"),
            ("zh-TW", "剪貼簿"),
        ):
            clipboard = json.loads(
                (VSCODE_DIR / "locales" / f"{lang}.json").read_text("utf-8")
            )["ui"]["clipboard"]
            self.assertNotIn("noCode", clipboard, lang)
            self.assertNotIn(blamed, clipboard["notInserted"].lower(), lang)


class TestTheFallbackToastNamesTheQuestion(unittest.TestCase):
    def test_the_poll_that_fails_loads_the_current_question(self) -> None:
        poll = _extract_function(_vscode_source(), "pollConfig")
        self.assertIn("fetch(SERVER_URL + '/api/config', options)", poll)
        route = (
            Path(__file__).resolve().parent.parent
            / "src"
            / "ai_intervention_agent"
            / "web_ui.py"
        ).read_text("utf-8")
        self.assertIn('@self.app.route("/api/config")', route)
        self.assertIn("获取当前激活任务的配置信息", route)

    def test_no_language_calls_that_load_the_settings(self) -> None:
        for lang, question, settings in (
            ("en", "current question", "settings"),
            ("zh-CN", "当前提问", "设置"),
            ("zh-TW", "目前提問", "設定"),
        ):
            toast = json.loads(
                (VSCODE_DIR / "locales" / f"{lang}.json").read_text("utf-8")
            )["ui"]["toast"]
            for key in ("configFallback", "configFallbackReason"):
                self.assertIn(question, toast[key], f"{lang} {key}")
                self.assertNotIn(settings, toast[key].lower(), f"{lang} {key}")


if __name__ == "__main__":
    unittest.main()
