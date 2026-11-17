"""VS Code host must announce the first question after Web UI starts.

Poll once when SSE opens (``pollOnStreamOpen``). Unreachable servers reconnect within 5 s.
``extServerWasUnreachable`` treats the first snapshot as new tasks after an outage.
``packages/vscode/test/host-first-question.test.js`` runs integration tests; this file pins source.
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
