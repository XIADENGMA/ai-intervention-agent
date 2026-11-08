r"""R1070: "Test notification sent" is only said when a notification was sent.

The page has two "test notification" entry points: the button in Settings
(``settings-manager.js`` ``testNotification``) and ``Ctrl/Cmd+Shift+N``
(``app.js`` ``testNotification``).  Both did

    await notificationManager.sendNotification(...);
    showStatus(t("status.testNotifySent"), "success");

and ``sendNotification`` never throws: it answers with one ``{type, success}`` entry per
channel.  So the toast said "sent" whatever had happened: the browser had refused
notifications, the page was opened over plain HTTP (no Notification API at all, the usual
case for the Web UI on a phone or another machine), the master switch was off, the system
refused to show it.  Worse, the notification manager had *just* raised a warning that said
why ("Notification permission denied; ... Enable system notifications in your browser
settings"), and the second toast replaced it in the single toast element within the same
tick.  The person who pressed a button whose only purpose is "does this work?" was told yes.

Now:

* ``sendNotification`` says, for a web channel that failed while a fallback spoke during that
  very call, ``reason`` and (when the fallback had a sentence) ``hint``;
* ``describeTestResult`` turns the answer into ``{ok, hint}``: ``ok`` when the system
  notification was shown, or, with that channel switched off, when the sound played; a
  system notification that was tried and failed is never "sent", even when the sound played;
* the two buttons show "sent" when ``ok``, otherwise an error with the fallback's own sentence,
  or, when there is none, ``status.testNotifyNotShown`` (what to check).

The tests run the real ``notification-manager.js`` (source and minified) and the real
``testNotification`` of ``app.js`` and ``settings-manager.js`` (source and minified) in Node
with a fake browser, in twelve situations.
"""

from __future__ import annotations

import functools
import json
import re
import shutil
import subprocess
from pathlib import Path
from typing import Any

import pytest

from tests.test_new_task_notification_language_r822 import (
    AWAY,
    NOTIFICATION_MANAGER_JS,
    TRANSLATING,
    _harness,
)
from tests.test_notification_fallback_survives_page_order_r884 import _function_source

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
JS = STATIC / "js"
LOCALES = STATIC / "locales"

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

MANAGER_MIN = JS / "notification-manager.min.js"
ECHO = "{ t(key) { return key; } }"

# --- situations (what the test button meets) --------------------------------------------

DELIVERED = ""
DENIED = (
    "sandbox.Notification.permission = 'denied'; manager.syncPermissionState();"
    " manager.requestPermission = async () => false;"
)
NOT_ASKED = (
    "sandbox.Notification.permission = 'default'; manager.syncPermissionState();"
    " manager.requestPermission = async () => false;"
)
NOT_ASKED_BY_SETTING = (
    "sandbox.Notification.permission = 'default'; manager.syncPermissionState();"
    " manager.config.autoRequestPermission = false;"
)
UNSUPPORTED = "manager.isSupported = false;"
SYSTEM_REFUSES = "manager.showSystemNotification = async () => null;"
SYSTEM_THROWS = (
    "manager.showSystemNotification = async () => { throw new Error('boom'); };"
)
MASTER_OFF = "manager.config.enabled = false; manager.playSound = async () => false;"
WEB_OFF_SOUND_PLAYS = "manager.config.webEnabled = false;"
WEB_OFF_SOUND_FAILS = (
    "manager.config.webEnabled = false; manager.playSound = async () => false;"
)
BOTH_OFF = "manager.config.webEnabled = false; manager.config.soundEnabled = false;"

# (situation, secure page, what the person is told: ok / the fallback's key / the generic words)
SENT = ("ok", None)
GENERIC = ("error", "<<status.testNotifyNotShown>>")


def _hint(key: str) -> tuple[str, str]:
    return ("error", f"<<status.{key}|{{}}>>")


SITUATIONS: dict[str, tuple[str, bool, tuple[str, str | None]]] = {
    "delivered": (DELIVERED, True, SENT),
    "denied": (DENIED, True, _hint("notifFallbackPermDenied")),
    "not asked": (NOT_ASKED, True, _hint("notifFallbackPermDefault")),
    "not asked by setting": (
        NOT_ASKED_BY_SETTING,
        True,
        _hint("notifFallbackPermDisabled"),
    ),
    "insecure page": (DELIVERED, False, _hint("notifFallbackInsecure")),
    "unsupported": (UNSUPPORTED, True, _hint("notifFallbackUnsupported")),
    "system refuses": (SYSTEM_REFUSES, True, GENERIC),
    "system throws": (SYSTEM_THROWS, True, GENERIC),
    "master switch off": (MASTER_OFF, True, GENERIC),
    "desktop off, sound plays": (WEB_OFF_SOUND_PLAYS, True, SENT),
    "desktop off, sound fails": (WEB_OFF_SOUND_FAILS, True, GENERIC),
    "everything off": (BOTH_OFF, True, GENERIC),
}

# --- running the real files ---------------------------------------------------------------


def _manager_path(minified: bool) -> Path:
    return MANAGER_MIN if minified else NOTIFICATION_MANAGER_JS


@functools.cache
def _run_node(script: str) -> dict[str, Any]:
    proc = subprocess.run(
        ["node", "-e", script],
        check=False,
        capture_output=True,
        text=True,
        timeout=30,
    )
    assert proc.returncode == 0, (
        f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
    )
    return json.loads(proc.stdout)


def _run_manager(
    case_js: str,
    *,
    secure: bool = True,
    i18n: str | None = TRANSLATING,
    minified: bool = False,
) -> dict[str, Any]:
    script = _harness(case_js, document=AWAY, secure=secure, i18n=i18n)
    script = script.replace(str(NOTIFICATION_MANAGER_JS), str(_manager_path(minified)))
    return _run_node(script)


SEND_AND_DESCRIBE = (
    "const results = await manager.sendNotification('T', 'M');"
    " report({ results, described: manager.describeTestResult(results) });"
)


def _situation(name: str, *, minified: bool = False, i18n: str | None = TRANSLATING):
    setup, secure, _ = SITUATIONS[name]
    return _run_manager(
        setup + SEND_AND_DESCRIBE, secure=secure, i18n=i18n, minified=minified
    )


def _app_source(minified: bool) -> str:
    path = JS / ("app.min.js" if minified else "app.js")
    return _function_source(
        path.read_text(encoding="utf-8"), "async function testNotification()"
    )


def _settings_source(minified: bool) -> str:
    path = JS / ("settings-manager.min.js" if minified else "settings-manager.js")
    return _function_source(
        path.read_text(encoding="utf-8"), "async testNotification()"
    )


def _page_scripts(button: str, minified: bool) -> str:
    """What the page has next to the notification script: the page's ``t`` and the button."""
    t = "function t(key) { return '<<' + key + '>>'; }"
    if button == "shortcut":
        body = _app_source(minified)
    else:
        body = f"var __holder = {{ {_settings_source(minified)} }};"
    return (
        f"vm.runInContext({json.dumps(t)}, sandbox);\n"
        f"vm.runInContext({json.dumps(body)}, sandbox);"
    )


def _press(
    button: str,
    setup: str,
    *,
    secure: bool = True,
    minified: bool = False,
    i18n: str | None = TRANSLATING,
) -> dict[str, Any]:
    call = (
        "await sandbox.testNotification();"
        if button == "shortcut"
        else "await sandbox.__holder.testNotification();"
    )
    script = _harness(
        f"{setup} {call} report();",
        document=AWAY,
        secure=secure,
        i18n=i18n,
        later_scripts=_page_scripts(button, minified),
    )
    script = script.replace(str(NOTIFICATION_MANAGER_JS), str(_manager_path(minified)))
    return _run_node(script)


def _told(out: dict[str, Any]) -> tuple[str, str]:
    """What the person ends up with: the last status call (one toast element, last wins)."""
    call = out["statusCalls"][-1]
    return call["type"], call["message"]


BUTTONS = ("shortcut", "settings")
FILES = (False, True)

# --- the manager's answer -----------------------------------------------------------------


class TestTheAnswerSaysWhyTheSystemNotificationFailed:
    @pytest.mark.parametrize("minified", FILES)
    def test_a_delivered_notification_carries_no_reason(self, minified: bool) -> None:
        out = _situation("delivered", minified=minified)
        assert out["results"] == [
            {"type": "web", "success": True},
            {"type": "sound", "success": True},
        ]

    @pytest.mark.parametrize("minified", FILES)
    @pytest.mark.parametrize(
        ("name", "reason", "key"),
        [
            ("denied", "permission_denied", "notifFallbackPermDenied"),
            ("not asked", "permission_default", "notifFallbackPermDefault"),
            (
                "not asked by setting",
                "permission_disabled",
                "notifFallbackPermDisabled",
            ),
            ("insecure page", "insecure_context", "notifFallbackInsecure"),
            ("unsupported", "unsupported", "notifFallbackUnsupported"),
        ],
    )
    def test_a_refusal_the_fallback_explained_has_reason_and_sentence(
        self, name: str, reason: str, key: str, minified: bool
    ) -> None:
        web = _situation(name, minified=minified)["results"][0]
        assert web == {
            "type": "web",
            "success": False,
            "reason": reason,
            "hint": f"<<status.{key}|{{}}>>",
        }

    @pytest.mark.parametrize("minified", FILES)
    @pytest.mark.parametrize(
        ("name", "reason"),
        [
            ("system refuses", "system_notification_failed"),
            ("system throws", "show_notification_exception"),
        ],
    )
    def test_a_failure_without_a_sentence_has_a_reason_and_no_hint(
        self, name: str, reason: str, minified: bool
    ) -> None:
        web = _situation(name, minified=minified)["results"][0]
        assert web == {"type": "web", "success": False, "reason": reason}

    @pytest.mark.parametrize("minified", FILES)
    def test_a_switched_off_master_says_nothing_because_nobody_did(
        self, minified: bool
    ) -> None:
        web = _situation("master switch off", minified=minified)["results"][0]
        assert web == {"type": "web", "success": False}

    @pytest.mark.parametrize("minified", FILES)
    def test_a_missing_translation_gives_a_reason_and_no_raw_key(
        self, minified: bool
    ) -> None:
        # the fallback shows no sentence when the i18n module has none (it never shows a raw key),
        # so there is none to hand on
        web = _situation("denied", minified=minified, i18n=ECHO)["results"][0]
        assert web == {"type": "web", "success": False, "reason": "permission_denied"}

    @pytest.mark.parametrize("minified", FILES)
    def test_no_desktop_channel_means_no_desktop_entry(self, minified: bool) -> None:
        out = _situation("desktop off, sound plays", minified=minified)
        assert out["results"] == [{"type": "sound", "success": True}]

    @pytest.mark.parametrize("minified", FILES)
    def test_a_reason_from_an_earlier_call_does_not_leak_into_a_later_one(
        self, minified: bool
    ) -> None:
        # the first call raises a fallback (insecure page: no Notification API); the second is
        # stopped by the master switch before any fallback can speak: it has no reason of its own
        out = _run_manager(
            "const first = await manager.sendNotification('A', 'a');"
            " manager.config.enabled = false;"
            " const second = await manager.sendNotification('B', 'b');"
            " report({ first, second });",
            secure=False,
            minified=minified,
        )
        assert out["first"][0]["reason"] == "insecure_context"
        assert out["second"][0] == {"type": "web", "success": False}

    @pytest.mark.parametrize("minified", FILES)
    def test_the_sound_entry_is_unchanged(self, minified: bool) -> None:
        for name in SITUATIONS:
            out = _situation(name, minified=minified)
            for entry in out["results"]:
                if entry["type"] == "sound":
                    assert set(entry) == {"type", "success"}, name


class TestWhatTheAnswerAmountsTo:
    """``describeTestResult`` on answers made by hand: it is a pure function of the answer."""

    @staticmethod
    def _describe(results_js: str, *, minified: bool = False) -> dict[str, Any]:
        out = _run_manager(
            f"report({{ described: manager.describeTestResult({results_js}) }});",
            minified=minified,
        )
        return out["described"]

    @pytest.mark.parametrize("minified", FILES)
    @pytest.mark.parametrize(
        ("results", "ok", "hint"),
        [
            ("[{type:'web',success:true},{type:'sound',success:true}]", True, ""),
            ("[{type:'web',success:true},{type:'sound',success:false}]", True, ""),
            ("[{type:'web',success:true}]", True, ""),
            ("[{type:'sound',success:true}]", True, ""),
            ("[{type:'sound',success:false}]", False, ""),
            ("[{type:'web',success:false},{type:'sound',success:true}]", False, ""),
            (
                "[{type:'web',success:false,hint:'why'},{type:'sound',success:true}]",
                False,
                "why",
            ),
            ("[{type:'web',success:false,reason:'x'}]", False, ""),
            ("[]", False, ""),
        ],
    )
    def test_the_answers_a_caller_can_get(
        self, results: str, ok: bool, hint: str, minified: bool
    ) -> None:
        assert self._describe(results, minified=minified) == {"ok": ok, "hint": hint}

    @pytest.mark.parametrize("minified", FILES)
    @pytest.mark.parametrize(
        "results", ["undefined", "null", "'text'", "42", "{}", "{ length: 1 }"]
    )
    def test_something_that_is_not_an_answer_is_not_a_success(
        self, results: str, minified: bool
    ) -> None:
        assert self._describe(results, minified=minified) == {"ok": False, "hint": ""}

    @pytest.mark.parametrize("minified", FILES)
    def test_entries_that_are_not_entries_are_skipped(self, minified: bool) -> None:
        assert self._describe(
            "[null, undefined, 3, 'web', {type:'sound',success:true}]",
            minified=minified,
        ) == {"ok": True, "hint": ""}

    @pytest.mark.parametrize("minified", FILES)
    def test_only_a_real_true_is_a_success(self, minified: bool) -> None:
        for truthy in ("1", "'yes'", "{}", "[]"):
            assert self._describe(
                f"[{{type:'web',success:{truthy}}}]", minified=minified
            ) == {"ok": False, "hint": ""}
            assert self._describe(
                f"[{{type:'sound',success:{truthy}}}]", minified=minified
            ) == {"ok": False, "hint": ""}

    @pytest.mark.parametrize("minified", FILES)
    def test_a_hint_that_is_not_text_is_not_handed_on(self, minified: bool) -> None:
        assert self._describe(
            "[{type:'web',success:false,hint:{}}]", minified=minified
        ) == {"ok": False, "hint": ""}

    @pytest.mark.parametrize("minified", FILES)
    def test_a_failed_desktop_notification_wins_over_a_sound_that_played(
        self, minified: bool
    ) -> None:
        described = self._describe(
            "[{type:'web',success:false,hint:'blocked'},{type:'sound',success:true}]",
            minified=minified,
        )
        assert described == {"ok": False, "hint": "blocked"}


# --- what the buttons say -----------------------------------------------------------------


class TestWhatTheButtonsSay:
    @pytest.mark.parametrize("minified", FILES)
    @pytest.mark.parametrize("button", BUTTONS)
    @pytest.mark.parametrize("name", list(SITUATIONS))
    def test_the_last_word_is_true_in_every_situation(
        self, name: str, button: str, minified: bool
    ) -> None:
        setup, secure, expected = SITUATIONS[name]
        out = _press(button, setup, secure=secure, minified=minified)
        kind, message = _told(out)
        if expected is SENT:
            assert (kind, message) == ("success", "<<status.testNotifySent>>"), name
        else:
            assert (kind, message) == expected, name

    @pytest.mark.parametrize("button", BUTTONS)
    def test_sent_is_said_exactly_once_and_only_when_ok(self, button: str) -> None:
        for name, (setup, secure, expected) in SITUATIONS.items():
            out = _press(button, setup, secure=secure)
            sent = [
                c
                for c in out["statusCalls"]
                if c["message"] == "<<status.testNotifySent>>"
            ]
            assert len(sent) == (1 if expected is SENT else 0), name

    @pytest.mark.parametrize("button", BUTTONS)
    def test_a_failure_is_shown_as_an_error_not_a_warning_toast(
        self, button: str
    ) -> None:
        # a warning toast lasts 1.8 s whatever its length; the fallback's own warning is the one
        # that used to be replaced by "sent", and it is this longer-lived kind that carries the news
        for name in ("denied", "insecure page", "system refuses", "everything off"):
            setup, secure, _ = SITUATIONS[name]
            out = _press(button, setup, secure=secure)
            assert out["statusCalls"][-1]["type"] == "error", name

    @pytest.mark.parametrize("button", BUTTONS)
    def test_the_fallbacks_own_warning_still_comes_first(self, button: str) -> None:
        # unchanged: the manager still raises its warning (with the title, the message and the
        # reason); the button's error follows it and takes its place in the one toast element
        out = _press(button, DENIED)
        assert out["statusCalls"][0]["type"] == "warning"
        assert out["statusCalls"][0]["message"].endswith(
            "<<status.notifFallbackPermDenied|{}>>"
        )

    @pytest.mark.parametrize("minified", FILES)
    @pytest.mark.parametrize("button", BUTTONS)
    def test_a_missing_translation_falls_back_to_the_generic_words(
        self, button: str, minified: bool
    ) -> None:
        out = _press(button, DENIED, minified=minified, i18n=ECHO)
        assert _told(out) == ("error", "<<status.testNotifyNotShown>>")

    @pytest.mark.parametrize("minified", FILES)
    @pytest.mark.parametrize("button", BUTTONS)
    def test_an_answer_that_is_not_an_answer_is_a_failure_not_a_success(
        self, button: str, minified: bool
    ) -> None:
        setup = "manager.sendNotification = async () => undefined;"
        out = _press(button, setup, minified=minified)
        assert _told(out) == ("error", "<<status.testNotifyNotShown>>")

    @pytest.mark.parametrize("minified", FILES)
    def test_the_shortcut_still_reports_a_notification_that_throws(
        self, minified: bool
    ) -> None:
        setup = "manager.sendNotification = async () => { throw new Error('boom'); };"
        out = _press("shortcut", setup, minified=minified)
        assert _told(out) == ("error", "<<status.testNotifyFailed>>")

    @pytest.mark.parametrize("minified", FILES)
    def test_the_settings_button_still_reports_a_notification_that_throws(
        self, minified: bool
    ) -> None:
        setup = "manager.sendNotification = async () => { throw new Error('boom'); };"
        out = _press("settings", setup, minified=minified)
        assert _told(out) == ("error", "<<status.testNotifyFailed>>: boom")


class TestBothButtonsAskTheSameQuestion:
    @pytest.mark.parametrize("minified", FILES)
    def test_both_buttons_judge_through_the_managers_function(
        self, minified: bool
    ) -> None:
        for source in (_app_source(minified), _settings_source(minified)):
            assert "describeTestResult(" in source
            assert "status.testNotifyNotShown" in source
            assert "outcome.hint" in source

    @pytest.mark.parametrize("minified", FILES)
    def test_neither_button_says_sent_without_asking(self, minified: bool) -> None:
        for source in (_app_source(minified), _settings_source(minified)):
            sent = source.index("status.testNotifySent")
            asked = source.index("describeTestResult(")
            assert asked < sent
            # "sent" sits in the branch of ``outcome.ok``, not in the plain path of the ``try``
            assert re.search(r"if\s*\(\s*outcome\.ok\s*\)\s*\{", source)

    def test_the_two_buttons_give_the_same_words_for_the_same_failure(self) -> None:
        for name in ("denied", "system refuses", "everything off"):
            setup, secure, _ = SITUATIONS[name]
            shortcut = _told(_press("shortcut", setup, secure=secure))
            settings = _told(_press("settings", setup, secure=secure))
            assert shortcut == settings, name


# --- the words -----------------------------------------------------------------------------


def _status(language: str) -> dict[str, str]:
    data = json.loads((LOCALES / f"{language}.json").read_text(encoding="utf-8"))
    return data["status"]


CJK = re.compile(r"[\u3400-\u9fff]")


class TestTheWords:
    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_every_language_has_the_sentence(self, language: str) -> None:
        text = _status(language)["testNotifyNotShown"]
        assert isinstance(text, str)
        assert len(text) > 20

    def test_the_english_sentence_is_english_and_the_others_are_not(self) -> None:
        assert not CJK.search(_status("en")["testNotifyNotShown"])
        assert CJK.search(_status("zh-CN")["testNotifyNotShown"])
        assert CJK.search(_status("zh-TW")["testNotifyNotShown"])

    def test_traditional_is_not_a_copy_of_simplified(self) -> None:
        assert (
            _status("zh-TW")["testNotifyNotShown"]
            != _status("zh-CN")["testNotifyNotShown"]
        )

    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_sentence_has_no_placeholder_to_fill(self, language: str) -> None:
        text = _status(language)["testNotifyNotShown"]
        assert "{" not in text
        assert "}" not in text

    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_sentence_says_what_to_check(self, language: str) -> None:
        # not just "failed": it names where the switch is (Settings) and what the browser decides
        text = _status(language)["testNotifyNotShown"]
        needles = {
            "en": ("Settings", "browser"),
            "zh-CN": ("设置", "浏览器"),
            "zh-TW": ("設定", "瀏覽器"),
        }[language]
        for needle in needles:
            assert needle in text

    def test_the_old_words_are_still_there_for_the_path_that_throws(self) -> None:
        for language in ("en", "zh-CN", "zh-TW"):
            status = _status(language)
            assert "testNotifySent" in status
            assert "testNotifyFailed" in status
