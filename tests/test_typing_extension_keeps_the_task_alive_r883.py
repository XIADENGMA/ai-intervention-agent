"""Typing while the countdown runs must not lose the task on the backend.

The UI can hold at zero and request typing extensions. Those used to share the manual
extend quota; the backend still closed idle tasks after ``BACKEND_BUFFER``, so long answers
could hit ``404`` after submit.

Pinned behavior: separate ``typing_extends_used`` from manual extends; ``POST .../extend``
accepts ``reason=typing``; front ends respect ``extends_limit_reached`` by submitting instead
of holding forever; typing cap plus hold window must stay within backend probe coverage.

The Rust cutover removed the Python code that this file tested. Only the VS Code panel tests stay:
the task model, the route, the page and the numbers that tie the page to the server are recorded
in the vectors and tested in Rust. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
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

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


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


# ---------------------------------------------------------------------------
# Numbers of the panel
# ---------------------------------------------------------------------------


def _int_from(source: str, pattern: str) -> int:
    """The number a constant is set to; ``6 * 1000`` style products are multiplied out."""
    match = re.search(pattern, source)
    assert match is not None, pattern
    product = 1
    for factor in match.group(1).split("*"):
        product *= int(factor)
    return product


def _vscode() -> str:
    return WEBVIEW_UI_JS.read_text(encoding="utf-8")


class TestNumbersOfThePanel:
    def test_it_sends_the_typing_extension(self) -> None:
        assert "JSON.stringify({ seconds: 60, reason: 'typing' })" in _vscode()

    def test_typing_counts_as_recent_for_ten_seconds(self) -> None:
        pattern = r"TYPING_HOLD_IDLE_MS = ([0-9 *]+)"
        assert _int_from(_vscode(), pattern) == 10_000

    def test_the_minimum_gap_fits_the_route_limit(self) -> None:
        gap = _int_from(_vscode(), r"TYPING_EXTEND_MIN_GAP_MS = ([0-9 *]+)")
        # the route says "10 per minute"
        assert 60_000 // gap <= 10


# ---------------------------------------------------------------------------
# VS Code panel (node vm, the real functions cut out of webview-ui.js)
# ---------------------------------------------------------------------------


def _js_function_source(source: str, name: str) -> str:
    """``function name(...) {...}`` as written in ``source`` (braces in strings/comments skipped)."""
    head = re.search(rf"function {re.escape(name)}\(", source)
    assert head is not None, name
    i = source.index("{", source.index(")", head.end()))
    depth = 0
    quote = ""
    while i < len(source):
        ch = source[i]
        if quote:
            if ch == "\\":
                i += 1
            elif ch == quote:
                quote = ""
        elif ch in "'\"`":
            quote = ch
        elif source.startswith("//", i):
            i = source.index("\n", i)
            continue
        elif source.startswith("/*", i):
            i = source.index("*/", i) + 1
        elif ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return source[head.start() : i + 1]
        i += 1
    raise AssertionError(f"unterminated function {name}")


def _declaration(source: str, name: str) -> str:
    match = re.search(rf"^[ \t]*(?:let|const) {re.escape(name)} = .*$", source, re.M)
    assert match is not None, name
    return match.group(0).strip()


def _vscode_script(case_js: str) -> str:
    source = _vscode()
    declarations = "\n".join(
        _declaration(source, name)
        for name in (
            "lastFeedbackTypingAtMs",
            "lastFeedbackTypingTaskId",
            "activeTaskId",
            "typingAutoExtendInFlight",
            "typingAutoExtendNextAtMs",
            "typingAutoExtendBlockedTasks",
            "TYPING_HOLD_IDLE_MS",
            "TYPING_HOLD_TRIGGER_S",
            "TYPING_EXTEND_MIN_GAP_MS",
        )
    )
    functions = "\n".join(
        _js_function_source(source, name)
        for name in (
            "isUserActivelyTyping",
            "maybeAutoExtendCountdownForTyping",
            "stopCountdown",
            "startCountdown",
        )
    )
    body = (
        declarations
        + textwrap.dedent(
            """
            let countdownTimer = null;
            let remainingSeconds = 0;
            let lastCountdownTaskId = null;
            const taskDeadlines = {};
            const SERVER_URL = 'http://127.0.0.1:8080';
            function log() {}
            let fake = 1700000000000;
            Date.now = () => fake;
            function getAdjustedNowSeconds() { return fake / 1000; }
            const autoSubmitted = [];
            function autoSubmit() { autoSubmitted.push(lastCountdownTaskId); }
            let tickFn = null;
            function setInterval(fn) { tickFn = fn; return 7; }
            function clearInterval() {}
            const fetchCalls = [];
            let reply = { ok: true, body: { success: true, new_remaining_time: 75 } };
            function fetch(url, options) {
              fetchCalls.push({ url: String(url), body: JSON.parse(options.body) });
              const r = reply;
              return Promise.resolve({ ok: r.ok, json: () => Promise.resolve(r.body) });
            }
            async function flush() { for (let i = 0; i < 25; i += 1) await Promise.resolve(); }
            function typeNow() { lastFeedbackTypingAtMs = fake; }
            """
        )
        + "\n"
        + functions
        + "\n(async () => {\n"
        + textwrap.indent(textwrap.dedent(case_js), "  ")
        + "\n})();\n"
    )
    return (
        "const vm = require('vm');\n"
        "const context = vm.createContext({ Promise, JSON, Math, Date, process, console });\n"
        f"vm.runInContext({json.dumps(body)}, context);\n"
    )


def _vscode_case(case_js: str) -> dict[str, Any]:
    parsed: dict[str, Any] = json.loads(_run_node(_vscode_script(case_js)))
    return parsed


@pytest.mark.skipif(not _node_available(), reason="node runtime unavailable")
class TestVscodePanel:
    def test_it_sends_the_typing_reason_with_no_manual_quota_in_sight(self) -> None:
        out = _vscode_case(
            """
            typeNow();
            maybeAutoExtendCountdownForTyping('t1', 10);
            await flush();
            process.stdout.write(JSON.stringify({ calls: fetchCalls }));
            """
        )
        assert [c["url"] for c in out["calls"]] == [
            "http://127.0.0.1:8080/api/tasks/t1/extend"
        ]
        assert out["calls"][0]["body"] == {"seconds": 60, "reason": "typing"}

    def test_it_also_asks_while_holding_at_zero_but_not_above_the_window(self) -> None:
        out = _vscode_case(
            """
            typeNow();
            const seen = [];
            for (const remaining of [0, 16, NaN, 15, 1000]) {
              typingAutoExtendNextAtMs = 0;
              const before = fetchCalls.length;
              maybeAutoExtendCountdownForTyping('t1', remaining);
              await flush();
              seen.push([String(remaining), fetchCalls.length - before]);
            }
            process.stdout.write(JSON.stringify({ seen }));
            """
        )
        assert out["seen"] == [
            ["0", 1],
            ["16", 0],
            ["NaN", 0],
            ["15", 1],
            ["1000", 0],
        ]

    def test_two_attempts_are_at_least_the_minimum_gap_apart(self) -> None:
        out = _vscode_case(
            """
            typeNow();
            maybeAutoExtendCountdownForTyping('t1', 10);
            await flush();
            const first = fetchCalls.length;
            fake += TYPING_EXTEND_MIN_GAP_MS - 1000; typeNow();
            maybeAutoExtendCountdownForTyping('t1', 10);
            await flush();
            const tooSoon = fetchCalls.length;
            fake += 1100; typeNow();
            maybeAutoExtendCountdownForTyping('t1', 10);
            await flush();
            process.stdout.write(JSON.stringify({ first, tooSoon, later: fetchCalls.length }));
            """
        )
        assert out == {"first": 1, "tooSoon": 1, "later": 2}

    def test_the_server_refusing_for_good_stops_the_asking_and_the_holding(
        self,
    ) -> None:
        out = _vscode_case(
            """
            reply = { ok: false, body: { success: false, code: 'extends_limit_reached' } };
            typeNow();
            startCountdown(240, 't1', 0, fake / 1000);   // at zero, still typing
            tickFn();                                   // asks; no answer yet: holds
            const heldWhileAsking = autoSubmitted.length === 0;
            await flush();
            const blocked = typingAutoExtendBlockedTasks['t1'] === true;
            fake += 1000; typeNow();
            tickFn();                                   // refused: submits what was typed
            process.stdout.write(JSON.stringify({
              heldWhileAsking, blocked, autoSubmitted, calls: fetchCalls.length }));
            """
        )
        assert out == {
            "heldWhileAsking": True,
            "blocked": True,
            "autoSubmitted": ["t1"],
            "calls": 1,
        }

    def test_a_failure_that_is_not_a_refusal_keeps_holding(self) -> None:
        out = _vscode_case(
            """
            reply = { ok: false, body: { success: false, code: 'boom' } };
            typeNow();
            startCountdown(240, 't1', 0, fake / 1000);
            for (let i = 0; i < 4; i += 1) {
              tickFn();
              await flush();
              fake += 1000; typeNow();
            }
            process.stdout.write(JSON.stringify({
              autoSubmitted, blocked: typingAutoExtendBlockedTasks['t1'] === true,
              calls: fetchCalls.length }));
            """
        )
        assert out == {"autoSubmitted": [], "blocked": False, "calls": 1}

    def test_it_still_submits_when_the_user_has_stopped_typing(self) -> None:
        out = _vscode_case(
            """
            typeNow();
            startCountdown(240, 't1', 0, fake / 1000);
            lastFeedbackTypingAtMs = fake - TYPING_HOLD_IDLE_MS - 1;
            tickFn();
            process.stdout.write(JSON.stringify({ autoSubmitted, calls: fetchCalls.length }));
            """
        )
        assert out == {"autoSubmitted": ["t1"], "calls": 0}

    def test_the_helpers_were_found_as_real_source(self) -> None:
        source = _vscode()
        for name in ("maybeAutoExtendCountdownForTyping", "startCountdown"):
            body = _js_function_source(source, name)
            assert body.startswith(f"function {name}(")
            assert body.rstrip().endswith("}")
        assert "reason: 'typing'" in _js_function_source(
            source, "maybeAutoExtendCountdownForTyping"
        )
