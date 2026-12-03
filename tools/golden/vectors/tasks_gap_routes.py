"""Record the routes of the task API as the Python tests with a Flask client call them.

The scenarios copy the requests of these test files, with their values: the typing extension
(`test_typing_extension_keeps_the_task_alive_r883.py`), the ids the pages can address
(`test_task_ids_the_pages_can_address_r1006.py`), the loop fields and the loop text that carries
over (`test_feat_loop_engineering_p1.py`, `test_loop_context_carries_over_r803.py`), the header
label (`test_feat_mining3_header_chip.py`), the options (`test_http_task_options_match_the_mcp_path_r930.py`,
`test_predefined_options_dual_path_parity_cr10_f3.py`), the placeholder warning
(`test_feat_cr36_placeholder_truncated_warning.py`), the explicit timeout
(`test_task_timeout_explicit_guard_r702.py`) and the extension route
(`test_feat_countdown_extend.py`).

`_tasks_write_play` plays a scenario on the Flask app, with the queue and the clocks of the
recorder. `tests/tasks_gap_routes.rs` plays the same scenarios on the router of the crate.
"""

from __future__ import annotations

import sys
import types
from pathlib import Path
from typing import Any
from urllib.parse import quote, urljoin, urlsplit

sys.path.insert(0, str(Path(__file__).parent))

import _tasks_harness as harness
import _tasks_write_play as play_module
from _tasks_write_steps import form_request, json_request, request
from _util import write_vectors
from tasks_gap_options import CUT, LONG, PARITY, through_mcp

from ai_intervention_agent import server_config, web_ui
from ai_intervention_agent.web_ui_routes import task as task_routes

TASK = "r883-task"
TYPING = task_routes.COUNTDOWN_TYPING_EXTENDS_MAX
MAX_EXTENDS = task_routes.COUNTDOWN_EXTENDS_MAX
FIXED_UUID = "01234567-89ab-4cde-8f01-234567890abc"
#: What `encodeURIComponent` leaves alone besides letters and digits.
JS_URI_COMPONENT_SAFE = "-_.!~*'()"


def add(task_id: str, prompt: str = "", **fields: Any) -> dict[str, Any]:
    return {"op": "add", "task_id": task_id, "prompt": prompt, **fields}


def complete(task_id: str, result: dict[str, Any]) -> dict[str, Any]:
    return {"op": "complete", "task_id": task_id, "result": result}


def advance(seconds: float) -> dict[str, Any]:
    return {"op": "advance", "seconds": seconds}


def cleanup(age: int = 0) -> dict[str, Any]:
    return {"op": "cleanup", "age": age}


def create(request_id: str, value: Any, **fields: Any) -> dict[str, Any]:
    return json_request(request_id, "/api/tasks", value, **fields)


def get(request_id: str, path: str, **fields: Any) -> dict[str, Any]:
    return request(request_id, path, method="GET", **fields)


def scenario(name: str, steps: list[dict[str, Any]], **fields: Any) -> dict[str, Any]:
    return play_module.scenario(name, steps, **fields)


def answer(text: str = "ok", options: list[str] | None = None) -> dict[str, Any]:
    return {"user_input": text, "selected_options": options or [], "images": []}


# ----------------------------------------------------------------------------- r883: the typing reason


def extend_call(
    request_id: str, task_id: str, body: Any, **fields: Any
) -> dict[str, Any]:
    """`_extend`: a body of `...` sends none, which is a POST with no content type."""
    path = f"/api/tasks/{task_id}/extend"
    if body is ...:
        return request(request_id, path, **fields)
    return json_request(request_id, path, body, **fields)


def r883_routes() -> list[dict[str, Any]]:
    reasons: list[Any] = [
        "TYPING",
        "Typing",
        "",
        " typing",
        "auto",
        None,
        5,
        True,
        ["typing"],
        {"a": 1},
    ]
    start = [add(TASK, "p", timeout=300)]
    quota = [
        *start,
        *[
            extend_call(f"manual_{n}", TASK, {"seconds": 60})
            for n in range(MAX_EXTENDS)
        ],
        extend_call("refused", TASK, {"seconds": 60}),
        extend_call(
            "typing_after_quota",
            TASK,
            {"seconds": 60, "reason": "typing"},
            watch=[TASK],
        ),
    ]
    cap = [
        *start,
        *[
            extend_call(f"typing_{n}", TASK, {"seconds": 60, "reason": "typing"})
            for n in range(TYPING)
        ],
        extend_call(
            "typing_over_the_cap",
            TASK,
            {"seconds": 60, "reason": "typing"},
            watch=[TASK],
        ),
        *[
            extend_call(f"manual_{n}", TASK, {"seconds": 60})
            for n in range(MAX_EXTENDS)
        ],
        extend_call("manual_over_the_cap", TASK, {"seconds": 60}, watch=[TASK]),
    ]
    scenarios = [
        scenario("r883_typing_after_the_manual_quota", quota),
        scenario("r883_the_typing_cap", cap),
        scenario(
            "r883_any_other_reason",
            [
                *start,
                *[
                    extend_call(f"reason_{n}", TASK, {"seconds": 60, "reason": value})
                    for n, value in enumerate(reasons)
                ],
                get("task", f"/api/tasks/{TASK}"),
            ],
        ),
    ]
    for index, body in enumerate([..., {}, {"seconds": 60}, {"reason": "manual"}]):
        scenarios.append(
            scenario(
                f"r883_manual_body_{index}",
                [*start, extend_call("extend", TASK, body, watch=[TASK])],
            )
        )
    return scenarios


# ----------------------------------------------------------------------------- r1006: the ids


REFUSED = {
    "dot": ".",
    "dot dot": "..",
    "dot dot with spaces": "  ..  ",
    "slash": "a/b",
    "path": "../../etc/passwd",
    "only a slash": "/",
    "nul": "a\x00b",
    "newline": "a\nINFO forged",
    "tab": "a\tb",
    "del": "a\x7fb",
    "c1 control": "a\x85b",
    "too long": "x" * 513,
}
ACCEPTED = {
    "question mark": "a?b",
    "hash": "a#b",
    "colon": "session:42",
    "space": "my task",
    "chinese": "任务-1",
    "backslash": "a\\b",
    "encoded dot dot": "%2e%2e",
    "encoded slash": "a%2Fb",
    "three dots": "...",
    "leading dot": ".hidden",
    "trailing dot": "end.",
    "accent": "café",
    "longest": "x" * 512,
}
DIRECTORIES = [
    "my project #1",
    "..",
    ".",
    "日本語のプロジェクト",
    "x" * 255,
    "",
    "emoji 😀 dir",
    "a\\b",
]


def page_path(task_id: str, action: str = "") -> str:
    """The path the page and the panel request for a task, after the browser resolved it."""
    path = f"/api/tasks/{quote(task_id, safe=JS_URI_COMPONENT_SAFE)}"
    if action:
        path += f"/{action}"
    return urlsplit(urljoin("http://127.0.0.1/", path)).path


def generated_id(directory: str) -> str:
    """The id `_generate_task_id` makes in a project directory, with a fixed random part."""
    original = server_config.safe_cwd
    server_config.safe_cwd = lambda: Path("/tmp") / directory if directory else None  # ty: ignore[invalid-assignment]
    try:
        task_id = f"{server_config._task_id_prefix()}-{FIXED_UUID}"
    finally:
        server_config.safe_cwd = original
    assert task_routes._task_id_unusable_reason(task_id) is None, task_id
    assert len(task_id) <= task_routes.TASK_ID_MAX_LENGTH
    return task_id


def create_id(request_id: str, task_id: str, **fields: Any) -> dict[str, Any]:
    return create(
        request_id,
        {"task_id": task_id, "prompt": "p", "auto_resubmit_timeout": 600},
        **fields,
    )


def r1006_routes() -> list[dict[str, Any]]:
    refused: list[dict[str, Any]] = []
    for name, task_id in REFUSED.items():
        refused.append(
            create_id(f"refused {name}", task_id, watch=[task_id, task_id.strip()])
        )
    scenarios = [
        scenario("r1006_refused", [*refused, get("nothing_created", "/api/tasks")])
    ]
    for name, task_id in ACCEPTED.items():
        scenarios.append(
            scenario(
                f"r1006_accepted_{name.replace(' ', '_')}",
                [
                    create_id("other", "r1006-other"),
                    create_id("task", task_id),
                    get("details", page_path(task_id)),
                    form_request(
                        "answer",
                        page_path(task_id, "submit"),
                        [("feedback_text", "for this one"), ("selected_options", "[]")],
                        watch=[task_id, "r1006-other"],
                    ),
                ],
            )
        )
    generated = [generated_id(directory) for directory in DIRECTORIES]
    scenarios.append(
        scenario(
            "r1006_generated_ids",
            [
                step
                for index, task_id in enumerate(generated)
                for step in (
                    create_id(f"create {index}", task_id),
                    get(f"details {index}", page_path(task_id)),
                )
            ],
            max_tasks=20,
        )
    )
    scenarios.append(
        scenario(
            "r1006_why_the_rule_is_there",
            [
                create_id("active", "r1006-active"),
                form_request(
                    "dot_dot_answers_the_active_task",
                    page_path("..", "submit"),
                    [("feedback_text", "x"), ("selected_options", "[]")],
                    watch=["r1006-active"],
                ),
                form_request(
                    "dot_answers_nothing",
                    page_path(".", "submit"),
                    [("feedback_text", "x"), ("selected_options", "[]")],
                ),
                form_request(
                    "a_slash_cannot_be_routed",
                    "/api/tasks/a/b/submit",
                    [("feedback_text", "x")],
                ),
            ],
        )
    )
    return scenarios


# ----------------------------------------------------------------------------- p1, r803: the loop fields

LOOP_PAYLOAD = {
    "task_id": "loop-task-1",
    "prompt": "round 3 evidence",
    "loop_id": "auth-refactor",
    "loop_objective": "migrate auth to PyJWT 2.x",
    "loop_phase": "verify",
    "success_criteria": "pytest all green",
    "iteration_label": "iter-3",
}


def loop_routes() -> list[dict[str, Any]]:
    http_r2 = {
        "task_id": "http-r2",
        "prompt": "round two",
        "loop_id": "http-loop",
        "loop_phase": "verify",
        "iteration_label": "iter 2",
    }
    return [
        scenario(
            "p1_http_round_trip",
            [
                create("create", LOOP_PAYLOAD),
                get("listing", "/api/tasks"),
                get("detail", "/api/tasks/loop-task-1"),
                get("config", "/api/config"),
                get("export", "/api/tasks/export?format=json"),
            ],
        ),
        scenario(
            "p1_http_without_loop_fields",
            [
                create("create", {"task_id": "plain-1", "prompt": "no loop"}),
                get("detail", "/api/tasks/plain-1"),
            ],
        ),
        scenario(
            "p1_http_loops_ledger_and_live",
            [
                add(
                    "lr1",
                    "p",
                    loop_id="api-loop",
                    objective="obj",
                    iteration="iter-1",
                ),
                complete("lr1", answer("approve it", ["approve"])),
                advance(0.01),
                cleanup(),
                add("lr2", "p", loop_id="api-loop", iteration="iter-2"),
                get("loops", "/api/loops"),
            ],
        ),
        scenario("p1_http_loops_empty", [get("loops", "/api/loops")]),
        scenario(
            "r803_http_rows_carry_the_objective",
            [
                create(
                    "first",
                    {
                        "task_id": "http-r1",
                        "prompt": "round one",
                        "loop_id": "http-loop",
                        "loop_objective": "migrate auth",
                        "success_criteria": "pytest green",
                        "loop_phase": "build",
                        "iteration_label": "iter 1",
                    },
                ),
                complete("http-r1", answer("go on")),
                advance(0.01),
                create("second", http_r2),
                get("rows", "/api/tasks"),
                get("detail", "/api/tasks/http-r2"),
                get("config", "/api/config"),
                get("loops", "/api/loops"),
            ],
        ),
    ]


# ----------------------------------------------------------------------------- mining3, r702, cr36


def header_routes() -> list[dict[str, Any]]:
    labels: list[tuple[str, Any]] = [
        ("short", "Auth"),
        ("sixteen", "x" * 16),
        ("seventeen", "x" * 17),
        ("empty", ""),
        ("blank", "   "),
        ("twenty_five", "x" * 25),
        ("number", 12),
        ("list", ["a"]),
    ]
    steps: list[dict[str, Any]] = [
        create(
            f"create {name}",
            {"task_id": f"t-{name}", "prompt": "p", "header_label": value},
        )
        for name, value in labels
    ]
    steps.append(create("create omitted", {"task_id": "t-omitted", "prompt": "p"}))
    steps.append(get("listing", "/api/tasks"))
    steps.extend(get(f"detail {name}", f"/api/tasks/t-{name}") for name, _ in labels)
    return [scenario("mining3_header_label_over_http", steps, max_tasks=20)]


def explicit_routes() -> list[dict[str, Any]]:
    return [
        scenario(
            "r702_http_marks_an_explicit_timeout",
            [
                create(
                    "timeout", {"task_id": "by-timeout", "prompt": "p", "timeout": 3600}
                ),
                create(
                    "auto_resubmit_timeout",
                    {
                        "task_id": "by-auto-resubmit-timeout",
                        "prompt": "p",
                        "auto_resubmit_timeout": 3600,
                    },
                ),
                create("neither", {"task_id": "by-neither", "prompt": "p"}),
                get("listing", "/api/tasks"),
            ],
        )
    ]


def placeholder_routes() -> list[dict[str, Any]]:
    bodies = [
        (
            "short",
            {
                "task_id": "t-short",
                "prompt": "hi",
                "feedback_placeholder": "short hint",
            },
        ),
        (
            "boundary",
            {
                "task_id": "t-boundary",
                "prompt": "hi",
                "feedback_placeholder": "x" * 200,
            },
        ),
        ("missing", {"task_id": "t-none", "prompt": "hi"}),
        (
            "long",
            {"task_id": "t-long", "prompt": "hi", "feedback_placeholder": "y" * 300},
        ),
        (
            "one_over",
            {"task_id": "t-201", "prompt": "hi", "feedback_placeholder": "z" * 201},
        ),
        (
            "padded",
            {
                "task_id": "t-pad",
                "prompt": "hi",
                "feedback_placeholder": "   short   " + "\n" * 500,
            },
        ),
    ]
    return [
        scenario(
            "cr36_placeholder_truncation",
            [create(name, body) for name, body in bodies],
        )
    ]


# ----------------------------------------------------------------------------- r930: the options


def options_routes() -> list[dict[str, Any]]:
    def created(task_id: str, **body: Any) -> list[dict[str, Any]]:
        return [
            create("create", {"task_id": task_id, "prompt": "p", **body}),
            get("stored", f"/api/tasks/{task_id}"),
        ]

    scenarios = [
        scenario(
            f"r930_parity_{name}",
            created(
                "r930-parity",
                predefined_options=labels,
                predefined_options_defaults=defaults,
            ),
        )
        for name, labels, defaults in PARITY
    ]
    scenarios.append(
        scenario(
            "r930_blank_label_takes_its_recommendation",
            created(
                "r930-blank",
                predefined_options=[" ", "Run the tests", "Roll back"],
                predefined_options_defaults=[True, False, True],
            ),
        )
    )
    scenarios.append(
        scenario(
            "r930_without_recommendations",
            created("r930-plain", predefined_options=[" A ", "", "B"]),
        )
    )
    scenarios.append(
        scenario(
            "r930_a_non_string_option",
            [
                create(
                    "refused",
                    {
                        "task_id": "r930-bad",
                        "prompt": "p",
                        "predefined_options": ["A", 3],
                    },
                    watch=["r930-bad"],
                )
            ],
        )
    )
    scenarios.append(
        scenario(
            "r930_a_tick_on_a_cut_label",
            [
                *created("r930-long", predefined_options=[LONG, "short"]),
                json_request(
                    "old_submit",
                    "/api/submit",
                    {"feedback_text": "", "selected_options": [CUT, "short"]},
                    watch=["r930-long"],
                ),
            ],
        )
    )
    return scenarios


# ----------------------------------------------------------------------------- countdown_extend


def extend_routes() -> list[dict[str, Any]]:
    return [
        scenario(
            "extend_route_answers",
            [
                add("t1", "hello", timeout=120),
                extend_call("unknown_task", "nothing", {"seconds": 60}),
                extend_call("a_bool_is_not_seconds", "t1", {"seconds": True}),
                extend_call("false_is_not_seconds", "t1", {"seconds": False}),
                get("before", "/api/tasks"),
                *[
                    extend_call(f"extend_{n}", "t1", {"seconds": 60})
                    for n in range(MAX_EXTENDS)
                ],
                extend_call("over_the_limit", "t1", {"seconds": 60}),
                get("after", "/api/tasks"),
                get("export", "/api/tasks/export?format=json"),
            ],
        ),
        scenario(
            "extend_route_rate_limit",
            [
                add("t1", "hello", timeout=120),
                *[extend_call(f"extend_{n}", "t1", {"seconds": 10}) for n in range(12)],
            ],
            limiter=True,
        ),
    ]


def all_scenarios() -> list[dict[str, Any]]:
    return [
        *r883_routes(),
        *r1006_routes(),
        *loop_routes(),
        *header_routes(),
        *explicit_routes(),
        *placeholder_routes(),
        *options_routes(),
        *extend_routes(),
    ]


def check_parity(scenarios: list[dict[str, Any]]) -> None:
    """The r930 test: what the HTTP path stores is what the MCP path makes of the same labels."""
    by_name = {item["name"]: item for item in scenarios}
    for name, labels, defaults in PARITY:
        created = by_name[f"r930_parity_{name}"]["output"][0]
        assert created["status"] == 200, name
        stored = created["changed"][0][1]
        assert [
            stored["predefined_options"],
            stored["predefined_options_defaults"],
        ] == play_module.shrink(through_mcp(labels, defaults)), name


def pin_the_config_route() -> None:
    """`GET /api/config` is in `web_ui.py`, which `_tasks_write_play` leaves alone. Two of the
    tests read the loop fields there, so it reads the queue and the clock of the scenario."""
    web_ui.get_task_queue = lambda: task_routes.get_task_queue()  # ty: ignore[invalid-assignment]
    web_ui.time = types.SimpleNamespace(  # ty: ignore[invalid-assignment]
        time=lambda: harness.CLOCK.unix,
        monotonic=lambda: harness.CLOCK.mono,
        sleep=lambda seconds: None,
    )


def main() -> None:
    ui = play_module.new_ui()
    pin_the_config_route()
    scenarios = [
        {"name": item["name"], "input": item, "output": play_module.play(ui, item)}
        for item in all_scenarios()
    ]
    check_parity(scenarios)
    data: dict[str, Any] = {"python": sys.version.split()[0], "scenarios": scenarios}
    print({item["name"]: len(item["output"]) for item in scenarios}, file=sys.stderr)
    write_vectors("tasks_gap_routes", data)


if __name__ == "__main__":
    main()
