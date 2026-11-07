"""R925: the VS Code host announces the first question after the Web UI starts, reads the task list
when its event stream opens, and reconnects within 5 s.

The MCP server starts the Web UI on the first ``interactive_feedback`` call of its life
(``service_manager.ensure_web_ui_running``) and the Web UI goes away with it, so the first question of
a session always arrives while the extension host cannot reach the server.  Three things in
``packages/vscode/extension.ts`` made the host late or silent for it:

1. The first successful status poll only records the task ids it sees (``extTaskTrackingInitialized``),
   so that tasks that were open before the host started are not announced.  When the server was
   started *by* the first question, that first successful poll already holds the question, and the
   host took it as the baseline without a word.
2. Opening the event stream did nothing but sync the language.  The stream only carries what happens
   after the server subscribed it, and a restarted server numbers its events from 1 again, so the
   ``last_event_id`` the host remembers replays nothing (R837).  A task created before the stream
   opened waited for the next scheduled poll, which is 60 s away while the stream is up.
3. Reconnecting backed off 1, 2, 4 ... up to 30 s, so after a longer outage the host found the
   restarted Web UI up to 30 s late, and then still waited for its next poll.

Now:

- When the stream is accepted (the ``200`` branch of ``_connectSSE``) the host asks for one poll at
  once (``pollOnStreamOpen``), the rule the page and the panel follow since R837.  If a poll is already
  running, one more follows right after it (``statusPollAgain``): polls stay single-flight, and the
  poll that reads the list started after the stream was open.
- A successful poll no longer opens the stream while a reconnect is scheduled (``!_sseReconnectTimer``).
  With a poll on every opening, that shortcut would turn a server that accepts the stream and ends it
  at once into a loop without any back-off (accepted, poll, ended, poll succeeds, reconnect at once);
  even before, every successful poll reopened such a stream at once, so the R718 back-off held only
  while ``/api/tasks`` failed as well.
- An attempt that got no response at all is retried within 5 s (``SSE_RECONNECT_MAX_MS``: 1, 2, 4, 5,
  5 ... s), the page's and the panel's rule since R926; after a stream the server accepted and then
  dropped, the 30 s cap of R718 stays (``SSE_RECONNECT_MAX_AFTER_DROP_MS``), since each such cycle
  costs a poll. The base, the doubling and the 10 s rule for a stable connection (R718, R821) are
  unchanged, and so is the status-poll back-off.
- ``extServerWasUnreachable`` is set when a status poll or a stream request gets no HTTP answer at all
  (refused, reset, the 1.5 s timeout of the poll) and is cleared by a ``serverUrl`` change.  If it is
  set when the first snapshot arrives, the tasks of that snapshot that are not ``completed`` and that
  the panel has not reported count as new and take the existing dispatch path: the panel in view
  still keeps the host quiet, and the notification centre still dedupes.  If the very first poll
  succeeds, the snapshot stays a baseline as before.  An answer with an error status (a 429, a 500, a
  proxy's 502) means the server was reachable and does not count.

The behaviour is tested in a real VS Code extension host by
``packages/vscode/test/host-first-question.test.js``; this module pins the source the tests rely on.
"""

from __future__ import annotations

import re
from pathlib import Path

from tests.test_vscode_extension_status_poll_url_change_r452 import (
    _extract_config_change_handler,
    _extract_function_body,
)

REPO_ROOT = Path(__file__).resolve().parent.parent
EXTENSION_TS = REPO_ROOT / "packages" / "vscode" / "extension.ts"


def _source() -> str:
    return EXTENSION_TS.read_text(encoding="utf-8")


def _body(name: str) -> str:
    return _extract_function_body(_source(), name)


def _squash(text: str) -> str:
    return re.sub(r"\s+", " ", text)


class TestTheOpeningStreamReadsTheTaskList:
    def test_the_accepted_stream_asks_for_a_poll_after_the_language_sync(self) -> None:
        connect = _body("_connectSSE")
        accepted = connect[
            connect.index("_sseConnected = true;") : connect.index(
                "const handleSseEvent"
            )
        ]
        assert accepted.index("syncHostLanguage();") < accepted.index(
            "pollOnStreamOpen();"
        )

    def test_nothing_else_asks_for_that_poll(self) -> None:
        assert _source().count("pollOnStreamOpen();") == 1

    def test_a_running_poll_is_joined_rather_than_doubled(self) -> None:
        body = _body("pollOnStreamOpen")
        assert "if (statusPollInFlight) {" in body
        assert body.index("statusPollAgain = true;") < body.index(
            "scheduleStatusPoll(0);"
        )
        assert "setTimeout" not in body

    def test_the_poll_that_ends_runs_the_one_asked_for_and_spends_the_request(
        self,
    ) -> None:
        body = _body("runStatusPoll")
        final = body[body.index("} finally {") :]
        schedule = final.index(
            "scheduleStatusPoll(statusPollAgain ? 0 : computeNextDelayMs());"
        )
        assert schedule < final.index("statusPollAgain = false;")
        assert _source().count("statusPollAgain = true;") == 1


class TestTheStreamKeepsItsBackoff:
    def test_a_successful_poll_opens_the_stream_only_when_no_retry_is_scheduled(
        self,
    ) -> None:
        body = _body("runStatusPoll")
        assert (
            "if (!_sseConnected && !_sseReq && !_sseReconnectTimer) _connectSSE();"
            in body
        )
        assert body.count("_connectSSE()") == 1

    def test_an_unreachable_server_is_retried_within_five_seconds(self) -> None:
        source = _source()
        assert "const SSE_RECONNECT_BASE_MS = 1000;" in source
        assert "const SSE_RECONNECT_MAX_MS = 5000;" in source
        assert "const SSE_RECONNECT_MAX_AFTER_DROP_MS = 30000;" in source
        assert "const SSE_STABLE_CONNECTION_MS = 10000;" in source
        handler = _squash(_body("_handleSSEError"))
        assert handler.index(
            "const streamOpened = _sseConnectedAtMs > 0;"
        ) < handler.index("_sseConnectedAtMs = 0;")
        assert (
            "Math.min( streamOpened ? SSE_RECONNECT_MAX_AFTER_DROP_MS : SSE_RECONNECT_MAX_MS, "
            "_sseReconnectDelay * 2, )"
        ) in handler

    def test_the_status_poll_backoff_is_unchanged(self) -> None:
        source = _source()
        assert "const STATUS_POLL_FAST_MS = 3000;" in source
        assert "const STATUS_POLL_MAX_MS = 60000;" in source
        assert "Math.round(statusPollBackoffMs * 1.7)" in source


class TestTheFirstSnapshotAfterAnOutage:
    def test_a_poll_without_an_answer_marks_the_outage_and_a_stale_one_does_not(
        self,
    ) -> None:
        body = _body("updateStatusBar")
        fetch_idx = body.index("await fetch(")
        assert body.index("answered = true;", fetch_idx) < body.index(
            "if (!resp.ok) {", fetch_idx
        )
        catch = body[body.index("catch (e: unknown)") :]
        assert catch.index("if (isStaleStatusPoll())") < catch.index(
            "if (!answered) extServerWasUnreachable = true;"
        )

    def test_a_stream_request_that_failed_marks_the_outage(self) -> None:
        connect = _body("_connectSSE")
        handler = connect[connect.index('req.on("error"') :]
        stale = handler.index("if (_sseReq !== req) return;")
        mark = handler.index("extServerWasUnreachable = true;")
        assert stale < mark < handler.index("_handleSSEError();")

    def test_the_mark_is_written_at_the_two_failures_and_cleared_with_the_address(
        self,
    ) -> None:
        writes = re.findall(r"extServerWasUnreachable = (true|false);", _source())
        assert sorted(writes) == ["false", "false", "true", "true"]
        handler = _extract_config_change_handler(_source())
        reset = handler.index("extServerWasUnreachable = false;")
        assert handler.index("extTaskTrackingInitialized = false;") < reset
        assert reset < handler.index("_connectSSE();")
        assert reset < handler.index("scheduleStatusPoll(0);")

    def test_unfinished_unknown_tasks_of_that_snapshot_count_as_new(self) -> None:
        body = _squash(_body("updateStatusBar"))
        assert (
            "const isNew = !extKnownTaskIds.has(taskId) && "
            't.status !== "completed" && '
            "(extTaskTrackingInitialized || extServerWasUnreachable);"
        ) in body
        assert "if (newTaskData.length > 0) {" in body
        assert "if (newTaskData.length > 0 && extTaskTrackingInitialized)" not in body

    def test_the_panel_in_view_still_keeps_the_host_quiet(self) -> None:
        body = _body("updateStatusBar")
        dispatch = body[body.index("if (newTaskData.length > 0) {") :]
        assert (
            dispatch.index("if (isViewVisible) {")
            < dispatch.index('"ext.skip_dispatch_webview_visible"')
            < dispatch.index("dispatchNewTaskNotification(newTaskData)")
        )

    def test_the_log_says_whether_tracking_started_after_an_outage(self) -> None:
        body = _squash(_body("updateStatusBar"))
        assert (
            '"ext.tracking_initialized", { knownCount: currentIds.size, '
            "afterOutage: extServerWasUnreachable, }"
        ) in body
