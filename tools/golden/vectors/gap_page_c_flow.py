"""Record what the AI reads from `interactive_feedback`, for `tests/test_prompt_switching_r1099.py`.

Section C of that test drives one MCP session: each round is a call of `interactive_feedback`
whose wait ends with a result that the test chooses. The text of the reply depends on the
streak of rounds that nobody answered, on the three reply settings and on the phase and the
label of the task. This recorder plays the 34 cases of that section on the Python server, and
then 150 scripts that a seeded generator makes from the same pieces. A script is a list of events:

    {"op": "timeout"}                       the wait ran out or the task was lost
    {"op": "answer", "result": <value>}     the wait returned this answer
    {"op": "change", "settings": {...}}     the settings are replaced between two rounds

An event may carry `task`, the phase and the label that the call passes. The settings are the five
keys that the section tests set: `prompt`, `suffix`, `followups`, `mode` and `presets`. The output
of a script is the text of the reply of each round. `crates/ai-intervention-agent/tests/
gap_page_c_flow.rs` plays the same scripts on the Rust service against a stand-in Web UI.

The harness is the one of `tests/test_notification_off_event_loop_r776.py` and of `_Flow` in the
test: the Web UI is never started, the wait is replaced, and the two streaks are reset before
each script, as the autouse fixtures of `tests/conftest.py` do.

Run from the repository root:

    PYTHONPATH=src python tools/golden/vectors/gap_page_c_flow.py
"""

from __future__ import annotations

import asyncio
import logging
import random
import sys
from contextlib import ExitStack
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

import ai_intervention_agent.server_config as server_config  # noqa: E402
import ai_intervention_agent.server_feedback as server  # noqa: E402
from ai_intervention_agent.server_config import WebUIConfig  # noqa: E402

TASK_ID = "t-notify"
FOLLOWUPS = ["F2", "F3"]
REVIEW_TABLE = [
    {"phase": "review", "label": "", "suffix": "\nREVIEW"},
    {"phase": "", "label": "Auth", "suffix": ""},
]


def settings(**fields: Any) -> dict[str, Any]:
    """The settings of a session. A key that is not given has the default of the test."""
    return {
        "prompt": fields.get("prompt", "FIRST"),
        "suffix": fields.get("suffix", "\nSUFFIX"),
        "followups": fields.get("followups", []),
        "mode": fields.get("mode", "escalate"),
        "presets": fields.get("presets", []),
    }


def timeout(**task: str) -> dict[str, Any]:
    event: dict[str, Any] = {"op": "timeout"}
    if task:
        event["task"] = task
    return event


def answer(result: Any, **task: str) -> dict[str, Any]:
    event: dict[str, Any] = {"op": "answer", "result": result}
    if task:
        event["task"] = task
    return event


def countdown(text: str = "FIRST", **task: str) -> dict[str, Any]:
    """The answer that the countdown of the page or the panel submits."""
    return answer(
        {"user_input": text, "selected_options": [], "auto_resubmit": True}, **task
    )


def person(text: str = "hello", **task: str) -> dict[str, Any]:
    return answer({"user_input": text, "selected_options": []}, **task)


def change(**fields: Any) -> dict[str, Any]:
    return {"op": "change", "settings": settings(**fields)}


class _Client:
    """Stands in for the HTTP client: the task is created, nothing is sent."""

    async def post(self, url: str, **_kwargs: Any) -> mock.MagicMock:
        await asyncio.sleep(0)
        return mock.MagicMock(status_code=200)


class Session:
    """One MCP session: every `round` is a call whose wait ends with the given result."""

    def __init__(self, start: dict[str, Any]) -> None:
        self.stack = ExitStack()
        self.results: list[Any] = []
        self.config = self.config_of(start)
        sm = server.service_manager
        web_ui = WebUIConfig(host="127.0.0.1", port=18998)
        client = _Client()

        async def noop(*_args: Any, **_kwargs: Any) -> None:
            return None

        async def wait(_task_id: str, **_kwargs: Any) -> Any:
            return self.results.pop(0)

        patches = [
            (sm, "get_web_ui_config", lambda: (web_ui, 30)),
            (sm, "get_async_client", lambda _config: client),
            (sm, "ensure_web_ui_running", noop),
            (server, "wait_for_task_completion", wait),
            (server, "NOTIFICATION_AVAILABLE", True),
            (server, "notification_manager", mock.MagicMock()),
            (server_config, "_generate_task_id", lambda: TASK_ID),
            (server_config, "get_feedback_config", lambda: self.config),
        ]
        for target, name, value in patches:
            self.stack.enter_context(mock.patch.object(target, name, value))
        server.reset_failure_streak_for_testing()
        server.reset_unanswered_streak_for_testing()
        server.reset_inflight_tasks_for_testing()

    @staticmethod
    def config_of(values: dict[str, Any]) -> server_config.FeedbackConfig:
        return server_config.FeedbackConfig(
            timeout=600,
            auto_resubmit_timeout=240,
            resubmit_prompt=values["prompt"],
            prompt_suffix=values["suffix"],
            resubmit_followups=values["followups"],
            resubmit_mode=values["mode"],
            prompt_suffix_presets=values["presets"],
        )

    def close(self) -> None:
        self.stack.close()
        server.reset_failure_streak_for_testing()
        server.reset_unanswered_streak_for_testing()
        server.reset_inflight_tasks_for_testing()

    def play(self, event: dict[str, Any]) -> str | None:
        if event["op"] == "change":
            self.config = self.config_of(event["settings"])
            return None
        if event["op"] == "timeout":
            # What the wait returns when it ran out or the task was lost: the resubmit prompt.
            self.results.append({"text": self.config.resubmit_prompt})
        else:
            self.results.append(event["result"])
        task = event.get("task", {})

        async def run() -> list[Any]:
            return await server.interactive_feedback(
                message="hello",
                predefined_options=None,
                feedback_placeholder=None,
                header_label=task.get("header_label"),
                loop_id=None,
                loop_objective=None,
                loop_phase=task.get("loop_phase"),
                success_criteria=None,
                iteration_label=None,
                ctx=None,
            )

        blocks = asyncio.run(run())
        assert len(blocks) == 1
        return str(blocks[0].text)


def run_script(start: dict[str, Any], events: list[dict[str, Any]]) -> list[str]:
    session = Session(start)
    try:
        replies = [session.play(event) for event in events]
    finally:
        session.close()
    return [reply for reply in replies if reply is not None]


def literal_scripts() -> list[dict[str, Any]]:
    """The 34 cases of `TestWhatTheAgentReadsWhenNobodyAnswers`,
    `TestWhichAnswersStartTheCountOver` and `TestTheSuffixOfAnAnswer`."""
    scripts: list[tuple[str, dict[str, Any], list[dict[str, Any]]]] = []

    def add(name: str, start: dict[str, Any], *events: dict[str, Any]) -> None:
        scripts.append((name, start, list(events)))

    # TestWhatTheAgentReadsWhenNobodyAnswers
    add("no follow-ups, five timeouts", settings(), *[timeout()] * 5)
    add(
        "no follow-ups, countdown answers are left as sent",
        settings(),
        countdown("OLD SENTENCE"),
        countdown("FIRST"),
        countdown("x"),
    )
    add(
        "escalate goes through the follow-ups and keeps the last",
        settings(followups=FOLLOWUPS),
        *[timeout()] * 5,
    )
    add(
        "rotate comes back to the first sentence",
        settings(followups=FOLLOWUPS, mode="rotate"),
        *[timeout()] * 7,
    )
    add(
        "a countdown answer is a round nobody answered",
        settings(followups=FOLLOWUPS),
        *[countdown()] * 4,
    )
    add(
        "timeouts and countdown answers count together",
        settings(followups=["F2", "F3", "F4"]),
        timeout(),
        countdown(),
        timeout(),
        countdown(),
    )
    add(
        "a countdown answer keeps what else it holds",
        settings(followups=FOLLOWUPS),
        timeout(),
        answer(
            {"user_input": "FIRST", "selected_options": ["a"], "auto_resubmit": True}
        ),
    )
    add(
        "the settings are read at every round",
        settings(),
        timeout(),
        change(followups=["NEW"]),
        timeout(),
    )

    # TestWhichAnswersStartTheCountOver
    add(
        "a person's answer clears the count",
        settings(followups=FOLLOWUPS),
        timeout(),
        timeout(),
        person("hi"),
        timeout(),
        timeout(),
    )
    add(
        "a person who types the resubmit prompt is a person",
        settings(followups=FOLLOWUPS),
        timeout(),
        person("FIRST"),
        timeout(),
    )
    add(
        "a person who types a follow-up is a person",
        settings(followups=FOLLOWUPS),
        timeout(),
        timeout(),
        timeout(),
        person("F2"),
        timeout(),
    )
    for marker in ["true", "True", "1", 1, "yes", "on", None, False, 0, "", [], {}]:
        add(
            f"only the boolean true is the marker, not {marker!r}",
            settings(followups=FOLLOWUPS),
            timeout(),
            answer(
                {"user_input": "FIRST", "selected_options": [], "auto_resubmit": marker}
            ),
            timeout(),
        )
    add(
        "a legacy answer clears the count",
        settings(followups=FOLLOWUPS),
        timeout(),
        timeout(),
        answer({"interactive_feedback": "legacy"}),
        timeout(),
    )
    add(
        "a failure neither counts nor clears",
        settings(followups=FOLLOWUPS),
        timeout(),
        answer({"error": "the Web UI went away"}),
        timeout(),
        answer({"error": "again"}),
        timeout(),
    )
    add(
        "the count is one for the whole process",
        settings(followups=FOLLOWUPS),
        timeout(header_label="one"),
        timeout(header_label="two"),
    )

    # TestTheSuffixOfAnAnswer
    add(
        "without presets the suffix is the one it was",
        settings(),
        person(loop_phase="review", header_label="Auth"),
    )
    add(
        "the phase of the task picks the suffix",
        settings(presets=REVIEW_TABLE),
        person(loop_phase="review"),
        person(loop_phase=" REVIEW "),
    )
    add(
        "the label of the task can switch the suffix off",
        settings(presets=REVIEW_TABLE),
        person(header_label="Auth"),
    )
    add(
        "a task that fits nothing gets the default",
        settings(presets=REVIEW_TABLE),
        person(),
        person(loop_phase="deploy", header_label="Billing"),
    )
    add(
        "a legacy answer gets the task suffix too",
        settings(presets=REVIEW_TABLE),
        answer({"interactive_feedback": "legacy"}, loop_phase="review"),
    )
    add(
        "an answer of another shape gets the task suffix too",
        settings(presets=REVIEW_TABLE),
        answer({"unexpected": 1}, loop_phase="review"),
        answer("plain text", loop_phase="review"),
        answer("plain text", header_label="Auth"),
    )
    add(
        "a countdown answer gets the task suffix too",
        settings(presets=REVIEW_TABLE, followups=FOLLOWUPS),
        countdown(loop_phase="review"),
        countdown(loop_phase="review"),
    )
    add(
        "the timeout text has no suffix",
        settings(presets=REVIEW_TABLE, followups=FOLLOWUPS),
        timeout(loop_phase="review"),
        timeout(loop_phase="review"),
    )
    return [
        {"name": name, "settings": start, "events": events}
        for name, start, events in scripts
    ]


PROMPTS = ["FIRST", "GO ON", "请继续"]
SUFFIXES = ["\nSUFFIX", "", "\nS2", " tail"]
FOLLOWUP_LISTS: list[list[str]] = [
    [],
    ["F2"],
    ["F2", "F3"],
    ["F2", "F3", "F4"],
    ["F2", "", "F3"],
    ["  F2  ", "F3"],
]
PRESET_LISTS: list[list[dict[str, str]]] = [
    [],
    REVIEW_TABLE,
    [{"phase": "plan", "label": "Auth", "suffix": "\nPLAN-AUTH"}],
    [{"phase": "", "label": "", "suffix": "\nCATCH-ALL"}],
    [{"phase": "review", "label": "", "suffix": ""}],
]
TASKS: list[dict[str, str]] = [
    {},
    {},
    {"loop_phase": "review"},
    {"loop_phase": " REVIEW "},
    {"header_label": "Auth"},
    {"loop_phase": "plan", "header_label": "Auth"},
    {"loop_phase": "deploy", "header_label": "Billing"},
]
MARKERS: list[Any] = [True, True, True, "true", 1, "yes", None, False, 0, "", [], {}]


def random_settings(rng: random.Random) -> dict[str, Any]:
    return settings(
        prompt=rng.choice(PROMPTS),
        suffix=rng.choice(SUFFIXES),
        followups=rng.choice(FOLLOWUP_LISTS),
        mode=rng.choice(["escalate", "rotate", " ROTATE ", "Escalate"]),
        presets=rng.choice(PRESET_LISTS),
    )


def random_event(rng: random.Random, current: dict[str, Any]) -> dict[str, Any]:
    task = dict(rng.choice(TASKS))
    kinds = [
        "timeout",
        "timeout",
        "timeout",
        "countdown",
        "countdown",
        "countdown",
        "person",
        "person",
        "legacy",
        "error",
        "marker",
        "options",
        "other",
        "plain",
        "change",
    ]
    kind = rng.choice(kinds)
    if kind == "timeout":
        return timeout(**task)
    if kind == "countdown":
        text = rng.choice([current["prompt"], "F2", "F3", "OLD SENTENCE", "x", "FIRST"])
        return countdown(text, **task)
    if kind == "person":
        return person(
            rng.choice(["hi", "FIRST", "F2", "  padded  ", "多行\n文本"]), **task
        )
    if kind == "legacy":
        return answer(
            {"interactive_feedback": rng.choice(["legacy", "  ", ""])}, **task
        )
    if kind == "error":
        return answer({"error": rng.choice(["gone", "again"])}, **task)
    if kind == "marker":
        marker = rng.choice(MARKERS)
        return answer(
            {
                "user_input": rng.choice(["FIRST", "F2"]),
                "selected_options": [],
                "auto_resubmit": marker,
            },
            **task,
        )
    if kind == "options":
        return answer(
            {
                "user_input": rng.choice(["FIRST", "F2", ""]),
                "selected_options": rng.choice([["a"], ["a", "b"], []]),
                "auto_resubmit": rng.choice([True, True, False]),
            },
            **task,
        )
    if kind == "other":
        # A result that is false (`{}`, `""`) never ends a real wait, so it is not a case.
        shapes = [
            {"unexpected": 1},
            {"text": "late"},
            {"user_input": "", "selected_options": []},
        ]
        return answer(rng.choice(shapes), **task)
    if kind == "plain":
        return answer(rng.choice(["plain text", "x"]), **task)
    return {"op": "change", "settings": random_settings(rng)}


def random_scripts(count: int) -> list[dict[str, Any]]:
    rng = random.Random(1099)
    scripts = []
    for number in range(count):
        start = random_settings(rng)
        current = start
        events = []
        for _ in range(rng.randint(3, 9)):
            event = random_event(rng, current)
            if event["op"] == "change":
                current = event["settings"]
            events.append(event)
        scripts.append(
            {"name": f"generated {number}", "settings": start, "events": events}
        )
    return scripts


def main() -> None:
    scripts = [*literal_scripts(), *random_scripts(150)]
    cases = [
        {**script, "out": run_script(script["settings"], script["events"])}
        for script in scripts
    ]
    write_vectors(
        "gap_page_c_flow", {"scripts": cases, "literals": len(literal_scripts())}
    )


if __name__ == "__main__":
    main()
