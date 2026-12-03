"""Record vectors for the pure parts of the small routes.

Five sets:

- `config_page`: `GET /api/config`, answered by the real Flask app. A case says which task the
  queue holds, the one question of the process, the setting `feedback.frontend_countdown`, the
  language and the two clock readings. The record holds the body text, the ids that the route made
  active and the countdown that the route stored on the single question. The queue is a stand-in
  with the four calls that the route makes, so that a state the real queue never reaches (a task
  waits and none is active) can be played too. The tasks are real `Task` objects.
- `capabilities`: `get_capabilities` through `jsonify`, as `[version, build_id, extra, text]`.
- `clock`: `get_server_clock` through `jsonify`, with `time.time()` and `time.monotonic()` fixed,
  as `[time, monotonic, text]`.
- `swagger_switch`: `_is_swagger_enabled_via_env`, as `[value or null, enabled]`. `null` means
  that the variable is not set.
- `apidocs_page`: the page that `/apidocs` and `/apidocs/` answer while the switch is off.

The replay in `crates/ai-intervention-agent/tests/vectors_misc_routes.rs` runs the Rust code on
the same inputs.
"""

from __future__ import annotations

import os
import random
import sys
import time
from datetime import UTC, datetime, timedelta, timezone
from pathlib import Path
from typing import Any, Literal

sys.path.insert(0, str(Path(__file__).parent))

from _util import SPACES, TRICKY_CHARS, isolate_config, write_vectors

isolate_config()

from flask import jsonify  # noqa: E402

from ai_intervention_agent import web_ui  # noqa: E402
from ai_intervention_agent.task_queue import Task  # noqa: E402

PORT = 8081
BASE_URL = f"http://127.0.0.1:{PORT}"
SWITCH = "AI_AGENT_ENABLE_SWAGGER"

rng = random.Random(2021)

Status = Literal["active", "pending", "completed"]


def tricky(max_len: int = 12) -> str:
    return "".join(rng.choice(TRICKY_CHARS) for _ in range(rng.randint(0, max_len)))


def maybe_text() -> str | None:
    return None if rng.random() < 0.4 else tricky()


class FrozenTime:
    """Stands in for the `time` module of `web_ui`: two readings that the recorder sets."""

    def __init__(self) -> None:
        self.unix = 0.0
        self.mono = 0.0

    def time(self) -> float:
        return self.unix

    def monotonic(self) -> float:
        return self.mono

    def __getattr__(self, name: str) -> Any:
        return getattr(time, name)


class FakeQueue:
    """The four calls that `get_api_config` makes on the queue."""

    def __init__(self, spec: dict[str, Any]) -> None:
        self.active = make_task(spec["active"])
        self.first = make_task(spec["first"])
        self.has = bool(spec["has_tasks"])
        self.activated: list[str] = []

    def get_active_task(self) -> Task | None:
        return self.active

    def get_first_incomplete_task(self) -> Task | None:
        return self.first

    def set_active_task(self, task_id: str) -> bool:
        self.activated.append(task_id)
        return True

    def has_tasks(self) -> bool:
        return self.has


class FakeConfig:
    """`get_config()` with the two sections that the route reads."""

    def __init__(self, language: str, setting: int) -> None:
        self.sections: dict[str, dict[str, Any]] = {
            "web_ui": {"language": language},
            "feedback": {"frontend_countdown": setting},
        }

    def get_section(self, name: str) -> dict[str, Any]:
        return self.sections.get(name, {})

    def register_config_change_callback(self, callback: Any) -> None:
        return None


def make_task(spec: dict[str, Any] | None) -> Task | None:
    if spec is None:
        return None
    return Task(
        task_id=spec["task_id"],
        prompt=spec["prompt"],
        predefined_options=spec["options"],
        predefined_options_defaults=spec["defaults"],
        auto_resubmit_timeout=spec["timeout"],
        created_at=datetime.fromisoformat(spec["created_at"]),
        created_at_monotonic=spec["created_at_monotonic"],
        status=spec["status"],
        feedback_placeholder=spec["feedback_placeholder"],
        header_label=spec["header_label"],
        loop_id=spec["loop_id"],
        loop_objective=spec["loop_objective"],
        loop_phase=spec["loop_phase"],
        success_criteria=spec["success_criteria"],
        iteration_label=spec["iteration_label"],
    )


def random_created_at() -> str:
    zone = rng.choice(
        [
            UTC,
            UTC,
            timezone(timedelta(hours=8)),
            timezone(timedelta(hours=-5, minutes=-30)),
            timezone(timedelta(seconds=45)),
        ]
    )
    seconds = rng.randint(946_684_800, 2_145_916_800)
    moment = datetime.fromtimestamp(seconds, zone).replace(
        microsecond=rng.choice([0, 1, 999_999, rng.randint(0, 999_999)])
    )
    return moment.isoformat()


def task_spec(task_id: str, **fields: Any) -> dict[str, Any]:
    """A task with the fields of a plain one, and the fields of `fields` on top."""
    spec: dict[str, Any] = {
        "task_id": task_id,
        "prompt": "A question",
        "options": None,
        "defaults": None,
        "timeout": 240,
        "created_at": "2023-11-14T22:13:20+00:00",
        "created_at_monotonic": 100.0,
        "status": "active",
        "feedback_placeholder": None,
        "header_label": None,
        "loop_id": None,
        "loop_objective": None,
        "loop_phase": None,
        "success_criteria": None,
        "iteration_label": None,
    }
    spec.update(fields)
    return spec


def random_task(status: Status) -> dict[str, Any]:
    count = rng.randint(0, 4)
    options = rng.choice([None, [], [tricky() for _ in range(count)]])
    defaults = rng.choice([None, [], [rng.random() < 0.5 for _ in range(count)]])
    return task_spec(
        f"task-{rng.randint(0, 9999)}-{tricky(4)}",
        prompt=tricky(30),
        options=options,
        defaults=defaults,
        timeout=rng.choice([0, 10, 59, 240, 3600, rng.randint(1, 5000)]),
        created_at=random_created_at(),
        created_at_monotonic=rng.choice(
            [0.0, 12.5, rng.uniform(0, 100_000), rng.uniform(-50, 50)]
        ),
        status=status,
        feedback_placeholder=maybe_text(),
        header_label=maybe_text(),
        loop_id=maybe_text(),
        loop_objective=maybe_text(),
        loop_phase=maybe_text(),
        success_criteria=maybe_text(),
        iteration_label=maybe_text(),
    )


def single_spec(**fields: Any) -> dict[str, Any]:
    spec: dict[str, Any] = {
        "prompt": "",
        "options": [],
        "defaults": [],
        "task_id": None,
        "timeout": 240,
        "explicit": False,
        "has_content": False,
        "initial_empty": True,
    }
    spec.update(fields)
    return spec


def case(
    name: str,
    *,
    active: dict[str, Any] | None = None,
    first: dict[str, Any] | None = None,
    has_tasks: bool = False,
    single: dict[str, Any] | None = None,
    language: str = "auto",
    setting: int = 240,
    unix: float = 1_700_000_000.5,
    mono: float = 130.25,
) -> dict[str, Any]:
    return {
        "name": name,
        "active": active,
        "first": first,
        "has_tasks": has_tasks,
        "single": single or single_spec(),
        "language": language,
        "setting": setting,
        "unix": unix,
        "mono": mono,
    }


def hand_cases() -> list[dict[str, Any]]:
    plain = task_spec("t1")
    rich = task_spec(
        "t-rich",
        prompt="Pick **one**\n\n- a\n- b",
        options=["a", "b", "\u4e2d\u6587"],
        defaults=[True, False, True],
        timeout=100,
        created_at="2023-11-14T22:13:20.123456+00:00",
        created_at_monotonic=100.5,
        feedback_placeholder="Type here",
        header_label="Step 1",
        loop_id="loop-a",
        loop_objective="Finish",
        loop_phase="plan",
        success_criteria="Tests pass",
        iteration_label="1/3",
    )
    cases = [
        case("active plain", active=plain),
        case("active rich", active=rich, language="zh-CN"),
        case(
            "active with options but no defaults", active=task_spec("t2", options=["x"])
        ),
        case(
            "active with empty options", active=task_spec("t3", options=[], defaults=[])
        ),
        case("active no countdown", active=task_spec("t4", timeout=0)),
        case(
            "active expired",
            active=task_spec("t5", timeout=10, created_at_monotonic=0.0),
            mono=500.0,
        ),
        case("active completed", active=task_spec("t6", status="completed")),
        case("active wins over first", active=plain, first=rich, has_tasks=True),
        case("first waits", first=rich, language="zh-TW"),
        case("first waits, tasks exist", first=plain, has_tasks=True),
        case("all done", has_tasks=True, language="en"),
        case("all done, other language", has_tasks=True, language="fr"),
        case("single default"),
        case(
            "single with content",
            single=single_spec(
                prompt="One question",
                options=["a", "b"],
                defaults=[True, False],
                task_id="single-1",
                timeout=77,
                has_content=True,
                initial_empty=False,
            ),
        ),
        case(
            "single explicit keeps its countdown",
            single=single_spec(timeout=500, explicit=True),
            setting=60,
        ),
        case("single follows the setting", single=single_spec(timeout=500), setting=60),
    ]
    for setting in [-100, -1, 0, 1, 9, 10, 11, 239, 240, 241, 3599, 3600, 3601, 10**6]:
        cases.append(case(f"single setting {setting}", setting=setting))
    for language in ["auto", "en", "zh-CN", "zh-TW", "", "x y"]:
        cases.append(case(f"single language {language!r}", language=language))
    for unix, mono in [
        (0.0, 0.0),
        (1.0, 1.5),
        (1_700_000_000.0, 0.0),
        (1_700_000_000.123456, 99.99),
        (4_102_444_800.999999, 1e9),
    ]:
        cases.append(case(f"clock {unix} {mono}", active=plain, unix=unix, mono=mono))
    return cases


def random_cases(count: int) -> list[dict[str, Any]]:
    cases = []
    for index in range(count):
        shape = rng.choice(["active", "active", "first", "done", "single", "single"])
        mono = rng.choice([rng.uniform(0, 100_000), rng.uniform(0, 300), 0.0])
        unix = rng.choice([rng.uniform(1e9, 2e9), 1_700_000_000.0 + rng.random()])
        kwargs: dict[str, Any] = {
            "language": rng.choice(["auto", "en", "zh-CN", "zh-TW", tricky(6)]),
            "setting": rng.choice([0, 10, 240, 3600, rng.randint(-50, 5000)]),
            "unix": unix,
            "mono": mono,
        }
        status: Status = rng.choice(["active", "pending", "completed"])
        if shape == "active":
            kwargs["active"] = random_task(status)
        elif shape == "first":
            kwargs["first"] = random_task("pending")
            kwargs["has_tasks"] = rng.random() < 0.5
        elif shape == "done":
            kwargs["has_tasks"] = True
        else:
            count_options = rng.randint(0, 3)
            has_content = rng.random() < 0.6
            kwargs["single"] = single_spec(
                prompt=tricky(30) if has_content else "",
                options=[tricky() for _ in range(count_options)],
                defaults=[rng.random() < 0.5 for _ in range(rng.randint(0, 3))],
                task_id=rng.choice([None, "single-" + tricky(5)]),
                timeout=rng.choice([0, 10, 240, rng.randint(-5, 4000)]),
                explicit=rng.random() < 0.5,
                has_content=has_content,
                initial_empty=rng.random() < 0.5,
            )
        cases.append(case(f"random {index} {shape}", **kwargs))
    return cases


def play_config(cases: list[dict[str, Any]]) -> list[dict[str, Any]]:
    frozen = FrozenTime()
    web_ui.time = frozen  # ty: ignore[invalid-assignment]
    ui = web_ui.WebFeedbackUI(prompt="routes", task_id="routes", port=PORT)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    client = ui.app.test_client()
    out = []
    for spec in cases:
        queue = FakeQueue(spec)
        fake = FakeConfig(spec["language"], spec["setting"])
        web_ui.get_task_queue = lambda queue=queue: queue  # ty: ignore[invalid-assignment]
        web_ui.get_config = lambda fake=fake: fake  # ty: ignore[invalid-assignment]
        frozen.unix = spec["unix"]
        frozen.mono = spec["mono"]
        single = spec["single"]
        ui.current_prompt = single["prompt"]
        ui.current_options = list(single["options"])
        ui.current_options_defaults = list(single["defaults"])
        ui.current_task_id = single["task_id"]
        ui.current_auto_resubmit_timeout = single["timeout"]
        ui._single_task_timeout_explicit = single["explicit"]
        ui.has_content = single["has_content"]
        ui.initial_empty = single["initial_empty"]
        response = client.get("/api/config", base_url=BASE_URL)
        out.append(
            {
                "status": response.status_code,
                "body": response.get_data(as_text=True),
                "activated": queue.activated,
                "stored_timeout": ui.current_auto_resubmit_timeout,
            }
        )
    return out


def capabilities_cases(ui: Any) -> list[list[Any]]:
    from ai_intervention_agent.protocol import get_capabilities

    versions = ["", "1.9.2", "unknown", "\u00e9", "x" * 70, "1.0.0-rc.1"]
    build_ids: list[str | None] = [None, "", "abc1234", "\u4e2d\u6587 id", tricky(10)]
    extras: list[dict[str, Any] | None] = [
        None,
        {},
        {"sse": False},
        {"experiment_x": True},
        {"sse": None, "clock": 0},
        {"zeta": True, "alpha": 1.5, "mid": "text"},
        {"nested": {"b": [1, 2, {"c": None}], "a": "\u00e9"}},
        {"polling": "yes", "multi_task": 0, "capabilities_endpoint": []},
    ]
    out = []
    with ui.app.app_context():
        for version in versions:
            for build_id in build_ids:
                extra = rng.choice(extras)
                text = jsonify(
                    get_capabilities(version, build_id=build_id, extra_features=extra)
                ).get_data(as_text=True)
                out.append([version, build_id, extra, text])
        for extra in extras:
            text = jsonify(get_capabilities("1.9.2", extra_features=extra)).get_data(
                as_text=True
            )
            out.append(["1.9.2", None, extra, text])
    return out


def clock_cases(ui: Any) -> list[list[Any]]:
    from ai_intervention_agent import protocol

    frozen = FrozenTime()
    protocol.time = frozen  # ty: ignore[invalid-assignment]
    pairs: list[tuple[float, float]] = [
        (0.0, 0.0),
        (1.001, 0.0),
        (2.675, 4.35),
        (1_700_000_000.0, 12.3456),
        (1_700_000_000.1239, 0.9999),
        (0.0, 0.0005),
        (0.9999999999999999, 0.001),
        (1e12, 1e9),
        (1.7e9 + 0.001, 0.002),
    ]
    for _ in range(600):
        pairs.append(
            (
                rng.choice(
                    [
                        rng.uniform(1e9, 2e9),
                        1_700_000_000.0 + rng.randint(0, 999) / 1000,
                    ]
                ),
                rng.choice([rng.uniform(0, 1e6), rng.randint(0, 99999) / 1000, 0.0]),
            )
        )
    out = []
    with ui.app.app_context():
        for unix, mono in pairs:
            frozen.unix, frozen.mono = unix, mono
            text = jsonify(protocol.get_server_clock()).get_data(as_text=True)
            out.append([unix, mono, text])
    return out


def swagger_cases() -> list[list[Any]]:
    words = ["1", "true", "yes", "on", "0", "false", "no", "off", "", "2", "enable"]
    values: list[str | None] = [None]
    for word in words:
        values.append(word)
        values.append(word.upper())
        values.append(word.capitalize())
        for space in SPACES:
            values.append(f"{space}{word}{space}")
            values.append(f"{word}{space}")
    values += ["\uff4f\uff4e", "\u0131", "tru\u0435", "ON\u200b", "\u212aey", "y e s"]
    for _ in range(300):
        values.append(tricky(6))
    out = []
    saved = os.environ.get(SWITCH)
    try:
        for raw in values:
            if raw is None:
                os.environ.pop(SWITCH, None)
            else:
                os.environ[SWITCH] = raw
            out.append([raw, web_ui._is_swagger_enabled_via_env()])
    finally:
        if saved is None:
            os.environ.pop(SWITCH, None)
        else:
            os.environ[SWITCH] = saved
    return out


def main() -> None:
    cases = hand_cases() + random_cases(500)
    ui = web_ui.WebFeedbackUI(prompt="routes", task_id="routes", port=PORT)
    data: dict[str, Any] = {
        "config_page": [
            {"input": spec, "output": output}
            for spec, output in zip(cases, play_config(cases), strict=True)
        ],
        "capabilities": capabilities_cases(ui),
        "clock": clock_cases(ui),
        "swagger_switch": swagger_cases(),
        "apidocs_page": web_ui._SWAGGER_DISABLED_FALLBACK_HTML.format(
            github_url=web_ui.GITHUB_URL
        ),
    }
    print({name: len(value) for name, value in data.items()}, file=sys.stderr)
    write_vectors("misc_routes", data)


if __name__ == "__main__":
    main()
