"""R1030: the page that a Bark test notification opens says so, in the page's language.

``POST /api/test-bark`` puts ``aiia_test=1`` on the link of the test notification (R63a). The page
that the link opens does not try to open a task by it, and, as that contract says, it shows a toast:
"Bark test notification opened — UI is working.", so that whoever tapped the notification on a phone
sees that the whole way, from the server through Bark to the page, works.

Two things were wrong with the toast:

* It was asked for while ``multi_task.js`` was being evaluated (``var pendingDeepLinkedTaskId =
  getDeepLinkedTaskIdFromUrl()``, one of the first statements of the file), and the page loads
  ``multi_task.js`` before ``app.js``, which is where ``_showToast`` is defined. The guard around
  the call (``typeof _showToast === "function"``) was false at that moment, so the call was skipped
  and the toast never appeared, in any language.
* Its words were English in the source, with no entry in the language files, so a page in Chinese
  would have said it in English.

The page now remembers that it was opened by a test, and says so when it starts
(``initMultiTaskSupport``, which ``app.js`` calls once the configuration is loaded: every script is
there by then), once, with ``status.barkTestOpened`` from the language files and the English words
as the fallback.

These tests run the real ``multi_task.js`` in Node, in the order of the page (``multi_task.js``
first, ``_showToast`` defined afterwards, as ``app.js`` does).
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path
from typing import Any

from tests.test_multi_task_active_task_reconcile_r452 import (
    MULTI_TASK_JS,
    _multi_task_harness,
    _node_available,
    _run_node,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
KEY = "status.barkTestOpened"
ENGLISH = "Bark test notification opened — UI is working."


def _locale(name: str) -> dict[str, Any]:
    return json.loads((LOCALES_DIR / name).read_text(encoding="utf-8"))


def _run(
    case_js: str, search: str = "?aiia_test=1", toast_before_load: bool = False
) -> Any:
    """Evaluate ``multi_task.js`` for a page opened with ``search``, then run ``case_js``.

    ``toast_before_load`` puts a ``_showToast`` in the page before the file is evaluated (a page
    whose scripts came in another order); by default it is not there, as on the real page.
    """
    script = _multi_task_harness(case_js)
    marker = "search: '',"
    assert script.count(marker) == 1, (
        "the harness changed: it no longer sets the query string"
    )
    script = script.replace(marker, f"search: {search!r},")
    if toast_before_load:
        anchor = "sandbox.window = sandbox;"
        assert script.count(anchor) == 1, (
            "the harness changed: no place for an early toast"
        )
        script = script.replace(
            anchor,
            "sandbox.__toasts = [];\n"
            "        sandbox._showToast = (message) => { sandbox.__toasts.push(message); };\n"
            "        " + anchor,
        )
    return json.loads(_run_node(script))


# What the cases below share. ``startPage`` is what app.js does once the configuration is loaded;
# ``state`` says whether that start failed (it must not: a toast is a courtesy).
_START = """
        async function startPage() {
          const run = api.initMultiTaskSupport();
          let state = 'pending';
          run.then(() => { state = 'done'; }, (error) => { state = 'rejected: ' + error; });
          for (let turn = 0; turn < 5; turn += 1) await Promise.resolve();
          return state;
        }
"""

# multi_task.js has been evaluated when a case starts (``_showToast`` is not there yet); this is
# what app.js adds when it is evaluated after it.
_APP_JS_HAS_LOADED = (
    """
        const toasts = [];
        const durations = [];
        const toastAtLoad = typeof _showToast;
        window._showToast = (message, durationMs) => {
          toasts.push(message);
          durations.push(durationMs);
        };
"""
    + _START
)


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheToastAppearsWhenThePageStarts(unittest.TestCase):
    def test_in_english_when_the_language_files_are_not_there(self) -> None:
        result = _run(
            _APP_JS_HAS_LOADED
            + """
        const state = await startPage();
        process.stdout.write(JSON.stringify({ toastAtLoad, toasts, state }));
        """
        )
        assert result == {
            "toastAtLoad": "undefined",
            "toasts": [ENGLISH],
            "state": "pending",
        }

    def test_in_the_language_of_the_page(self) -> None:
        for name in ("zh-CN.json", "zh-TW.json", "en.json"):
            with self.subTest(locale=name):
                words = _locale(name)["status"]["barkTestOpened"]
                result = _run(
                    _APP_JS_HAS_LOADED
                    + f"""
        const words = {json.dumps(words, ensure_ascii=False)};
        window.AIIA_I18N = {{ t: (key) => (key === {json.dumps(KEY)} ? words : key) }};
        await startPage();
        process.stdout.write(JSON.stringify({{ toasts }}));
        """
                )
                assert result == {"toasts": [words]}

    def test_it_stays_long_enough_to_read(self) -> None:
        # The toast is the only sign of the whole test and comes up while the page draws itself:
        # the 1.8 s a plain toast gets is short for it.
        result = _run(
            _APP_JS_HAS_LOADED
            + """
        await startPage();
        process.stdout.write(JSON.stringify({ durations }));
        """
        )
        (duration,) = result["durations"]
        assert 3000 <= duration <= 10000, duration

    def test_once_however_often_the_page_starts(self) -> None:
        result = _run(
            _APP_JS_HAS_LOADED
            + """
        await startPage();
        await startPage();
        process.stdout.write(JSON.stringify({ toasts }));
        """
        )
        assert result == {"toasts": [ENGLISH]}

    def test_once_even_when_the_page_could_show_it_at_once(self) -> None:
        # Scripts in another order: the toast exists while multi_task.js is evaluated. One toast
        # in all, wherever it is shown, never one from the evaluation and one from the start.
        result = _run(
            _START
            + """
        await startPage();
        await startPage();
        process.stdout.write(JSON.stringify({ toasts: __toasts }));
        """,
            toast_before_load=True,
        )
        assert result == {"toasts": [ENGLISH]}

    def test_a_page_without_a_toast_does_not_fail_and_says_it_when_it_can(self) -> None:
        result = _run(
            _START
            + """
        const toasts = [];
        const before = await startPage();
        window._showToast = (message) => { toasts.push(message); };
        const after = await startPage();
        process.stdout.write(JSON.stringify({ before, after, toasts }));
        """
        )
        assert result == {"before": "pending", "after": "pending", "toasts": [ENGLISH]}

    def test_a_toast_that_throws_does_not_stop_the_page_starting(self) -> None:
        result = _run(
            _START
            + """
        window._showToast = () => { throw new Error('no body yet'); };
        const state = await startPage();
        process.stdout.write(JSON.stringify({ state }));
        """
        )
        assert result == {"state": "pending"}

    def test_every_spelling_of_the_marker_counts(self) -> None:
        for spelling in ("1", "true", "yes", "TRUE", " Yes "):
            with self.subTest(spelling=spelling):
                result = _run(
                    _APP_JS_HAS_LOADED
                    + """
        await startPage();
        process.stdout.write(JSON.stringify({ toasts }));
        """,
                    search=f"?aiia_test={spelling}",
                )
                assert result == {"toasts": [ENGLISH]}


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAnOrdinaryPageSaysNothing(unittest.TestCase):
    def test_pages_that_no_test_notification_opened(self) -> None:
        for search in (
            "",
            "?task_id=abc",
            "?aiia_test=0",
            "?aiia_test=no",
            "?aiia_test=",
        ):
            with self.subTest(search=search):
                result = _run(
                    _APP_JS_HAS_LOADED
                    + """
        await startPage();
        process.stdout.write(JSON.stringify({ toasts }));
        """,
                    search=search,
                )
                assert result == {"toasts": []}

    def test_the_marker_still_keeps_the_page_from_opening_a_task(self) -> None:
        # R63a: the test link carries a task id that does not exist; the page must not go for it.
        result = _run(
            """
        process.stdout.write(JSON.stringify({ pending: pendingDeepLinkedTaskId }));
        """,
            search="?task_id=test-task-id&aiia_test=1",
        )
        assert result == {"pending": ""}

    def test_a_real_deep_link_is_still_followed(self) -> None:
        result = _run(
            """
        process.stdout.write(JSON.stringify({ pending: pendingDeepLinkedTaskId }));
        """,
            search="?task_id=abc-123",
        )
        assert result == {"pending": "abc-123"}


class TestTheWordsAreInTheLanguageFiles(unittest.TestCase):
    def test_every_language_file_has_them(self) -> None:
        for name in ("en.json", "zh-CN.json", "zh-TW.json", "_pseudo/pseudo.json"):
            with self.subTest(locale=name):
                words = _locale(name)["status"].get("barkTestOpened")
                assert isinstance(words, str)
                assert words.strip(), name

    def test_english_is_the_words_the_page_always_had(self) -> None:
        assert _locale("en.json")["status"]["barkTestOpened"] == ENGLISH

    def test_the_chinese_files_are_chinese(self) -> None:
        for name in ("zh-CN.json", "zh-TW.json"):
            with self.subTest(locale=name):
                words = _locale(name)["status"]["barkTestOpened"]
                assert words != ENGLISH
                assert any("\u4e00" <= ch <= "\u9fff" for ch in words), words
                assert "Bark" in words, words

    def test_the_source_names_the_key(self) -> None:
        source = MULTI_TASK_JS.read_text(encoding="utf-8")
        assert f'_t("{KEY}")' in source


class TestTheToastIsNotAskedForWhileTheFileLoads(unittest.TestCase):
    def test_the_marker_check_only_remembers(self) -> None:
        source = MULTI_TASK_JS.read_text(encoding="utf-8")
        start = source.index("function getDeepLinkedTaskIdFromUrl(")
        body = source[
            start : source.index("\n}\n", start)
        ]  # the first closing brace in column 0
        code = "\n".join(
            line for line in body.splitlines() if not line.lstrip().startswith("//")
        )
        assert "_showToast" not in code, code
        assert "barkTestOpenedPending = true" in code, code

    def test_the_page_start_says_it_before_the_first_wait(self) -> None:
        source = MULTI_TASK_JS.read_text(encoding="utf-8")
        start = source.index("async function initMultiTaskSupport(")
        body = source[start : source.index("\nasync function refreshTasksList", start)]
        assert "announceBarkTestOpened()" in body, body
        assert body.index("announceBarkTestOpened()") < body.index("await "), body
