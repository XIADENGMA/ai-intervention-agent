"""A page that is told "no" keeps showing what it knows only when it cannot do better.

Two answers of the Web UI used to leave the open page as it was, with nothing that would change it:

* ``401`` on the task list. On a Web UI that listens beyond this computer, the sign-in of a browser
  ends when ``network_security.api_token`` is changed (the server says so: "the sign-in of every
  browser ends at once"). The page went on showing its last question; its stream could not
  reconnect and said "reconnecting" for good; only a reload by hand brought the sign-in form.
  The page now reloads itself, once, when no text or image that the reviewer added would go with it,
  and says what happened when something would.
* ``404`` / ``409`` on a submit. The question on screen is no longer open (it was answered in
  another window, or it is gone after a restart). The page said so and went on offering the question
  until the next poll, up to 30 seconds with the stream up. It now reads the task list at once.

The real ``app.js`` and ``multi_task.js`` run in the Node ``vm`` of
``test_closed_card_goes_away_when_the_service_is_back`` (small DOM, fake clock, scripted ``fetch``).
"""

from __future__ import annotations

import json
import unittest

import pytest

from tests.test_app_toast_runtime_r452 import _node_available
from tests.test_closed_card_goes_away_when_the_service_is_back import (
    APP_JS,
    MULTI_TASK_JS,
    REPO_ROOT,
    _function_body,
    _run,
)

pytestmark = pytest.mark.skipif(
    not _node_available(), reason="node runtime unavailable"
)

LOCALES = APP_JS.parent.parent / "locales"

QUESTION = "{ task_id: 'q1', status: 'active', prompt: 'p', auto_resubmit_timeout: 0 }"

# What the Web UI answers to a read of the task list, and a sessionStorage that works (the harness
# has one that forgets everything). ``answers.list`` is the HTTP status; 0 is "no answer at all".
LIST_ANSWERS = """
    const realFetch = sandbox.fetch;
    const answers = { list: 200 };
    sandbox.fetch = (url, options) => {
      const path = String(url).split('?')[0];
      if (path === '/api/tasks' && answers.list !== 200) {
        if (answers.list === 0) return Promise.reject(new TypeError('Failed to fetch'));
        return jsonResponse({ success: false, error: 'token_required' }, false, answers.list);
      }
      return realFetch(url, options);
    };
    function memoryStorage(initial) {
      const data = new Map(Object.entries(initial || {}));
      return {
        getItem: (key) => (data.has(key) ? data.get(key) : null),
        setItem: (key, value) => { data.set(key, String(value)); },
        removeItem: (key) => { data.delete(key); },
        data,
      };
    }
    const notices = [];
    const realShowStatus = sandbox.showStatus;
    sandbox.showStatus = (message, type) => { notices.push([message, type]); return realShowStatus(message, type); };
    TEXT.en['status.signInEnded'] = 'Your sign-in has ended.';
    const listReads = () => service.requests.filter((path) => path === '/api/tasks').length;
"""

BOOT_SIGNED_IN = (
    """
    await boot();
    sandbox.sessionStorage = memoryStorage();
"""
    + LIST_ANSWERS
)


def _case(body: str) -> dict:
    return _run(BOOT_SIGNED_IN + body)


class TestTheSignInEnds(unittest.TestCase):
    def test_a_401_on_the_task_list_reloads_the_page_to_the_sign_in_form(self) -> None:
        out = _case(
            """
            answers.list = 401;
            await sandbox.refreshTasksList();
            await settle();
            done({ reloads: sandbox.location.reloads, notices });
            """
        )
        assert out["reloads"] == 1
        assert out["notices"] == [], "nothing is said when the reload loses nothing"

    def test_the_poll_finds_it_out_without_anybody_asking(self) -> None:
        """The token is changed while the page sits there: the next poll (or a stream read) does it."""
        out = _case(
            """
            await advance(20000);
            const before = sandbox.location.reloads;
            answers.list = 401;
            // The page of the test is not replaced by the reload; a real page is, so it ends here.
            // Within the gap, the page that stays asks the server again and again and reloads once.
            await advance(25000);
            done({ before, reloads: sandbox.location.reloads });
            """
        )
        assert out["before"] == 0
        assert out["reloads"] == 1

    def test_one_reload_in_thirty_seconds_even_when_the_401_goes_on(self) -> None:
        out = _case(
            """
            answers.list = 401;
            await sandbox.refreshTasksList();
            await sandbox.refreshTasksList();
            await advance(25000);
            const inside = sandbox.location.reloads;
            await advance(10000);
            await sandbox.refreshTasksList();
            done({ inside, later: sandbox.location.reloads, mark: sandbox.sessionStorage.getItem('aiia.signInReloadAt') });
            """
        )
        assert out["inside"] == 1, "the reload is not repeated inside the gap"
        assert out["later"] == 2, "and it is tried again after it"
        assert out["mark"] is not None

    def test_the_gap_holds_across_the_reload_itself(self) -> None:
        """A page that comes back and meets the same 401 (a proxy in front) must not loop."""
        out = _run(
            """
            await boot();
            const realFetch = sandbox.fetch;
            sandbox.fetch = (url, options) => (String(url).split('?')[0] === '/api/tasks'
              ? jsonResponse({ success: false }, false, 401)
              : realFetch(url, options));
            // The page that was reloaded starts with the same storage and the time of the last reload.
            sandbox.sessionStorage = {
              getItem: (key) => (key === 'aiia.signInReloadAt' ? String(clock.now - 5000) : null),
              setItem() {},
              removeItem() {},
            };
            await sandbox.refreshTasksList();
            done({ reloads: sandbox.location.reloads });
            """
        )
        assert out["reloads"] == 0

    def test_a_time_written_by_a_clock_that_was_set_back_holds_nothing(self) -> None:
        out = _run(
            """
            await boot();
            const realFetch = sandbox.fetch;
            sandbox.fetch = (url, options) => (String(url).split('?')[0] === '/api/tasks'
              ? jsonResponse({ success: false }, false, 401)
              : realFetch(url, options));
            sandbox.sessionStorage = {
              getItem: (key) => (key === 'aiia.signInReloadAt' ? String(clock.now + 3600 * 1000) : null),
              setItem() {},
              removeItem() {},
            };
            await sandbox.refreshTasksList();
            done({ reloads: sandbox.location.reloads });
            """
        )
        assert out["reloads"] == 1

    def test_a_browser_without_session_storage_still_gets_one_reload_per_gap(
        self,
    ) -> None:
        out = _case(
            """
            sandbox.sessionStorage = {
              getItem() { throw new Error('storage is blocked'); },
              setItem() { throw new Error('storage is blocked'); },
            };
            answers.list = 401;
            await sandbox.refreshTasksList();
            await sandbox.refreshTasksList();
            done({ reloads: sandbox.location.reloads });
            """
        )
        assert out["reloads"] == 1

    def test_a_tab_in_the_background_reloads_when_it_is_shown(self) -> None:
        out = _case(
            """
            setHidden(true);
            answers.list = 401;
            await advance(120000);
            const hidden = sandbox.location.reloads;
            setHidden(false);
            await advance(5000);
            done({ hidden, shown: sandbox.location.reloads });
            """
        )
        assert out["hidden"] == 0, "a page nobody looks at does not poll"
        assert out["shown"] == 1


class TestWhatTheReviewerAddedIsNotLost(unittest.TestCase):
    def test_typed_text_stops_the_reload_and_the_page_says_why_once(self) -> None:
        out = _case(
            """
            find('feedback-text').value = 'half of an answer';
            answers.list = 401;
            await sandbox.refreshTasksList();
            await sandbox.refreshTasksList();
            await advance(30000);
            done({ reloads: sandbox.location.reloads, notices, text: find('feedback-text').value });
            """
        )
        assert out["reloads"] == 0
        assert out["text"] == "half of an answer"
        assert out["notices"] == [["Your sign-in has ended.", "error"]], (
            "one message, not one per poll"
        )

    def test_the_message_comes_again_after_a_minute(self) -> None:
        out = _case(
            """
            find('feedback-text').value = 'half of an answer';
            answers.list = 401;
            await sandbox.refreshTasksList();
            await advance(65000);
            await sandbox.refreshTasksList();
            done({ reloads: sandbox.location.reloads, count: notices.length });
            """
        )
        assert out["reloads"] == 0
        assert out["count"] == 2

    def test_the_reload_comes_once_the_text_is_gone(self) -> None:
        out = _case(
            """
            find('feedback-text').value = 'half of an answer';
            answers.list = 401;
            await sandbox.refreshTasksList();
            const held = sandbox.location.reloads;
            find('feedback-text').value = '';
            await sandbox.refreshTasksList();
            done({ held, reloads: sandbox.location.reloads });
            """
        )
        assert out["held"] == 0
        assert out["reloads"] == 1

    def test_blanks_alone_are_not_an_answer(self) -> None:
        out = _case(
            """
            find('feedback-text').value = '  \\n  ';
            answers.list = 401;
            await sandbox.refreshTasksList();
            done({ reloads: sandbox.location.reloads });
            """
        )
        assert out["reloads"] == 1

    def test_an_image_stops_the_reload(self) -> None:
        out = _case(
            """
            run("selectedImages = [{ file: {}, name: 'a.png' }]");
            answers.list = 401;
            await sandbox.refreshTasksList();
            done({ reloads: sandbox.location.reloads, count: notices.length });
            """
        )
        assert out == {"reloads": 0, "count": 1}

    def test_text_typed_for_another_task_stops_the_reload(self) -> None:
        out = _case(
            """
            sandbox.taskTextareaContents['other-task'] = 'an answer for the other question';
            answers.list = 401;
            await sandbox.refreshTasksList();
            done({ reloads: sandbox.location.reloads });
            """
        )
        assert out["reloads"] == 0

    def test_images_added_for_another_task_stop_the_reload(self) -> None:
        out = _case(
            """
            sandbox.taskImages['other-task'] = [{ file: {}, name: 'a.png' }];
            answers.list = 401;
            await sandbox.refreshTasksList();
            done({ reloads: sandbox.location.reloads });
            """
        )
        assert out["reloads"] == 0

    def test_what_is_stored_for_the_task_on_screen_is_older_than_the_box(self) -> None:
        """The box was emptied after the text was stored (a send, a clear): the box is the truth."""
        out = _case(
            f"""
            service.tasks = [{QUESTION}];
            await advance(40000);
            sandbox.taskTextareaContents['q1'] = 'stored when the page left this task once';
            sandbox.taskImages['q1'] = [{{ file: {{}}, name: 'old.png' }}];
            find('feedback-text').value = '';
            answers.list = 401;
            await sandbox.refreshTasksList();
            done({{ active: sandbox.activeTaskId, reloads: sandbox.location.reloads }});
            """
        )
        assert out == {"active": "q1", "reloads": 1}


class TestOtherAnswersDoNotReload(unittest.TestCase):
    def test_no_other_status_and_no_missing_answer_reloads_the_page(self) -> None:
        out = _case(
            """
            const reloads = {};
            for (const status of [0, 403, 404, 429, 500, 502, 503]) {
              answers.list = status;
              await sandbox.refreshTasksList();
              await advance(1000);
              reloads[status] = sandbox.location.reloads;
            }
            done({ reloads, notices: notices.length });
            """
        )
        assert set(out["reloads"].values()) == {0}, out
        assert out["notices"] == 0

    def test_a_page_that_is_signed_in_does_not_reload(self) -> None:
        out = _case(
            """
            await sandbox.refreshTasksList();
            await advance(120000);
            done({ reloads: sandbox.location.reloads, notices: notices.length });
            """
        )
        assert out == {"reloads": 0, "notices": 0}


class TestTheQuestionIsGone(unittest.TestCase):
    """404 and 409 on a submit: the list is read at once, and 5xx or no answer do not do that."""

    SUBMIT_ANSWERS = """
        const submitAnswers = { status: 200, error: '' };
        const answerFetch = sandbox.fetch;
        sandbox.fetch = (url, options) => {
          const path = String(url).split('?')[0];
          if (/^\\/api\\/tasks\\/[^/]+\\/submit$/.test(path) && submitAnswers.status !== 200) {
            if (submitAnswers.status === 0) return Promise.reject(new TypeError('Failed to fetch'));
            return jsonResponse({ success: false, error: submitAnswers.error }, false, submitAnswers.status);
          }
          return answerFetch(url, options);
        };
    """

    def _submit(self, status: int, error: str, how: str) -> dict:
        call = {
            "button": "await sandbox.submitFeedback();",
            "countdown": "await sandbox.submitTaskFeedback('q1', 'ok', [], [], false);",
        }[how]
        return _case(
            f"""
            service.tasks = [{QUESTION}];
            await advance(40000);
            {self.SUBMIT_ANSWERS}
            submitAnswers.status = {status};
            submitAnswers.error = {error!r};
            find('feedback-text').value = 'ok';
            const before = listReads();
            {call}
            await settle();
            done({{
              extraReads: listReads() - before,
              buttonEnabled: find('submit-btn').disabled === false,
              notices: notices.length,
            }});
            """
        )

    def test_the_submit_button_reads_the_list_after_a_409(self) -> None:
        out = self._submit(409, "task_already_answered", "button")
        assert out["extraReads"] == 1
        assert out["buttonEnabled"] is True
        assert out["notices"] == 1, "the reviewer is still told"

    def test_the_submit_button_reads_the_list_after_a_404(self) -> None:
        out = self._submit(404, "task not found", "button")
        assert out["extraReads"] == 1
        assert out["buttonEnabled"] is True

    def test_the_countdown_path_reads_the_list_after_a_409_and_a_404(self) -> None:
        for status, error in ((409, "task_already_answered"), (404, "task not found")):
            out = self._submit(status, error, "countdown")
            assert out["extraReads"] == 1, (status, out)

    def test_no_other_refusal_reads_the_list(self) -> None:
        for how in ("button", "countdown"):
            for status in (0, 400, 413, 429, 500, 503):
                out = self._submit(status, "refused", how)
                assert out["extraReads"] == 0, (how, status, out)
                assert out["notices"] == 1, (how, status, out)

    def test_a_list_read_that_stalls_does_not_hold_the_countdown_submit(self) -> None:
        """What the submit reports does not wait for the list. A read that never comes back would
        hold the countdown's turn, and one that fails would add a second message to the first."""
        out = _case(
            f"""
            service.tasks = [{QUESTION}];
            await advance(40000);
            {self.SUBMIT_ANSWERS}
            submitAnswers.status = 409;
            submitAnswers.error = 'task_already_answered';
            const listFetch = sandbox.fetch;
            sandbox.fetch = (url, options) => {{
              if (String(url).split('?')[0] === '/api/tasks') return new Promise(() => {{}});
              return listFetch(url, options);
            }};
            let finished = false;
            sandbox.submitTaskFeedback('q1', 'ok', [], [], false).then(() => {{ finished = true; }});
            await settle();
            done({{ finished, notices: notices.length }});
            """
        )
        assert out == {"finished": True, "notices": 1}

    def test_a_list_read_that_throws_adds_no_second_message(self) -> None:
        out = _case(
            f"""
            service.tasks = [{QUESTION}];
            await advance(40000);
            {self.SUBMIT_ANSWERS}
            submitAnswers.status = 404;
            submitAnswers.error = 'task not found';
            sandbox.refreshTasksList = () => Promise.reject(new Error('the list is broken'));
            await sandbox.submitTaskFeedback('q1', 'ok', [], [], false);
            await settle();
            done({{ notices: notices.length }});
            """
        )
        assert out == {"notices": 1}

    def test_a_countdown_answer_that_lost_the_race_stays_silent(self) -> None:
        """Pinned: the answer of an expired countdown held nothing of the reviewer's."""
        out = _case(
            f"""
            service.tasks = [{QUESTION}];
            await advance(40000);
            {self.SUBMIT_ANSWERS}
            submitAnswers.status = 409;
            submitAnswers.error = 'task_already_answered';
            const before = listReads();
            await sandbox.submitTaskFeedback('q1', 'ok', [], [], true);
            await settle();
            done({{ extraReads: listReads() - before, notices: notices.length }});
            """
        )
        assert out == {"extraReads": 0, "notices": 0}


class TestTheWiring(unittest.TestCase):
    """What the behaviour hangs on stays where it is."""

    def setUp(self) -> None:
        self.app = APP_JS.read_text(encoding="utf-8")
        self.multi = MULTI_TASK_JS.read_text(encoding="utf-8")

    def test_the_task_list_asks_about_401_before_it_treats_a_status_as_an_error(
        self,
    ) -> None:
        body = _function_body(self.multi, "fetchAndApplyTasks")
        self.assertIn("response.status === 401", body)
        self.assertLess(
            body.index("response.status === 401"), body.index("!response.ok")
        )
        self.assertLess(
            body.index("response.status === 401"), body.index("response.json()")
        )

    def test_only_the_task_list_reads_do_this(self) -> None:
        """A 401 anywhere else (a setting, a submit) is an answer to the person who just asked."""
        self.assertEqual(self.multi.count("noteSignInEnded()"), 2)  # definition + call
        self.assertNotIn("noteSignInEnded", self.app)

    def test_the_reload_looks_at_what_was_typed_and_at_the_gap_first(self) -> None:
        body = _function_body(self.multi, "noteSignInEnded")
        reload_at = body.index("window.location.reload()")
        self.assertLess(body.index("_hasTypedInput()"), reload_at)
        self.assertLess(body.index("_signInReloadAllowed(now)"), reload_at)
        self.assertLess(body.index("setItem(SIGN_IN_RELOAD_MARK_KEY"), reload_at)

    def test_the_message_is_its_own_text_in_every_language(self) -> None:
        """ "Refresh the page" is the wrong advice to a reviewer who holds a half-written answer unless
        the text says to copy it first: the general 401/403 text does not, so this one has its own."""
        body = _function_body(self.multi, "noteSignInEnded")
        self.assertIn('_t("status.signInEnded")', body)
        for name in ("en", "zh-CN", "zh-TW"):
            locale = json.loads((LOCALES / f"{name}.json").read_text(encoding="utf-8"))
            text = locale["status"]["signInEnded"]
            self.assertNotEqual(text, locale["status"]["unauthorized"], name)
        english = json.loads((LOCALES / "en.json").read_text(encoding="utf-8"))
        self.assertRegex(english["status"]["signInEnded"], r"(?i)copy it.*refresh")

    def test_both_submit_paths_ask_about_404_and_409(self) -> None:
        # The button waits for the list (it keeps the button off until the card is right, as
        # after a success); the countdown's submit does not (see the stall test above).
        for source, name, call in (
            (self.app, "submitFeedback", "await refreshTasksList()"),
            (
                self.multi,
                "submitTaskFeedback",
                "Promise.resolve(refreshTasksList()).catch(",
            ),
        ):
            body = _function_body(source, name)
            squeezed = " ".join(body.split())
            branch = squeezed.index(
                "response.status === 404 || response.status === 409"
            )
            self.assertIn(call, squeezed[branch:], name)


DOCS = REPO_ROOT / "docs"


def _flat(name: str) -> str:
    return " ".join((DOCS / name).read_text(encoding="utf-8").split())


def _squeezed(name: str) -> str:
    """A line break inside a Chinese sentence is not a space: the guide may break anywhere."""
    return "".join((DOCS / name).read_text(encoding="utf-8").split())


class TestTheGuidesSayWhatThePageDoes(unittest.TestCase):
    def test_the_thirty_seconds_are_the_slowest_poll_of_the_page(self) -> None:
        multi = MULTI_TASK_JS.read_text(encoding="utf-8")
        self.assertIn("var TASKS_POLL_MAX_MS = 30000;", multi)
        self.assertIn("var TASKS_POLL_SSE_FALLBACK_MS = 30000;", multi)
        for name in ("configuration.md", "troubleshooting.md"):
            self.assertIn("within about 30 seconds", _flat(name), name)
        for name in ("configuration.zh-CN.md", "troubleshooting.zh-CN.md"):
            self.assertIn("约30秒内", _squeezed(name), name)

    def test_the_guides_say_that_text_is_kept_and_what_the_page_says(self) -> None:
        english = json.loads((LOCALES / "en.json").read_text(encoding="utf-8"))
        self.assertIn("sign-in has ended", english["status"]["signInEnded"])
        for name in ("configuration.md", "troubleshooting.md"):
            self.assertIn("says that the sign-in has ended", _flat(name), name)
            self.assertIn("text or an image of yours", _flat(name), name)
        for name in ("configuration.zh-CN.md", "troubleshooting.zh-CN.md"):
            self.assertIn("提示登录已失效", _squeezed(name), name)
            self.assertIn("文字或图片", _squeezed(name), name)


if __name__ == "__main__":
    unittest.main()
