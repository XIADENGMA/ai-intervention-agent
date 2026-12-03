"""Record what the task read routes answer, from the real Flask app.

A scenario is a script. A queue step is a step of `_tasks_harness` (`add`, `activate`,
`complete`, `remove`, `advance`, `cleanup`, `clear_completed`). A `request` step sends one request
to the `WebFeedbackUI` app and records the status, the headers that the routes set and the body.
The routes read the queue of the harness, and the harness clock stands in for `time.time()`,
`time.monotonic()` and `datetime.now()` inside `web_ui_routes/task.py`, so a body holds the same
numbers on every run.

The rate limiter is off, unless a scenario sets `limiter`, so a request counts nowhere. Flask
sorts the keys of a `jsonify` body. The export is not sorted. The replay compares the body text,
so both orders are checked.

`OPTIONS` is not recorded. Flask lists the allowed methods of an automatic `OPTIONS` answer in
set order, and that order changes from one process to the next. The web core answers `OPTIONS`.

`crates/ai-intervention-agent/tests/tasks_read_routes.rs` plays the same scripts on the Rust
router.
"""

from __future__ import annotations

import base64
import sys
import types
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

import _tasks_harness as harness
from _util import write_vectors

from ai_intervention_agent import web_ui
from ai_intervention_agent.web_ui_routes import task as task_routes

START = 1_700_000_000.25
PORT = 8081
BASE_URL = f"http://127.0.0.1:{PORT}"
KEPT_HEADERS = (
    "content-type",
    "content-disposition",
    "cache-control",
    "allow",
)
LIMIT_HEADERS = ("x-ratelimit-limit", "x-ratelimit-remaining")

PNG = {"mime": "image/png", "size": 5}
JPEG = {"mime": "image/jpeg", "size": 3}
WEBP = {"mime": "image/webp", "size": 4}
SVG = {"mime": "image/svg+xml", "size": 6}
BMP = {"mime": "image/bmp", "size": 2}

ANSWER = {
    "user_input": "looks good \u4e2d\u6587 \U0001f600",
    "selected_options": ["alpha", "gamma"],
    "images": [
        {
            "data": "QUJD",
            "filename": "shot.png",
            "size": 3,
            "content_type": "image/png",
        },
        {"data": "REVG", "filename": "b.jpg", "size": 3, "mimeType": "image/jpeg"},
    ],
}


def add(task_id: str, prompt: str = "", **fields: Any) -> dict[str, Any]:
    return {"op": "add", "task_id": task_id, "prompt": prompt, **fields}


def complete(task_id: str, result: dict[str, Any]) -> dict[str, Any]:
    return {"op": "complete", "task_id": task_id, "result": result}


def advance(seconds: float) -> dict[str, Any]:
    return {"op": "advance", "seconds": seconds}


def get(request_id: str, path: str, **fields: Any) -> dict[str, Any]:
    return {"op": "request", "id": request_id, "path": path, **fields}


def reads(label: str, task_ids: list[str] | None = None) -> list[dict[str, Any]]:
    """The list, the ledger, both exports and one detail per task id."""
    steps = [
        get(f"{label} list", "/api/tasks"),
        get(f"{label} loops", "/api/loops"),
        get(f"{label} export", "/api/tasks/export"),
        get(f"{label} export markdown", "/api/tasks/export?format=markdown"),
    ]
    for task_id in task_ids or []:
        steps.append(get(f"{label} detail {task_id}", f"/api/tasks/{task_id}"))
    return steps


def scenario(name: str, steps: list[dict[str, Any]], **fields: Any) -> dict[str, Any]:
    return {
        "name": name,
        "start": START,
        "max_tasks": 10,
        "steps": steps,
        **fields,
    }


def empty_queue() -> dict[str, Any]:
    steps = reads("empty", ["nope", "..", "%E4%BB%BB%E5%8A%A1", "a%20b"])
    steps += [
        get("export since", "/api/tasks/export?since=2024-01-15T00:00:00Z"),
        get(
            "export since offset", "/api/tasks/export?since=2024-01-15T08:00:00%2B08:00"
        ),
        get("image of nothing", "/api/tasks/nope/images/0"),
        get("head list", "/api/tasks", method="HEAD"),
        get("head loops", "/api/loops", method="HEAD"),
        get("head export", "/api/tasks/export", method="HEAD"),
        get("head export markdown", "/api/tasks/export?format=markdown", method="HEAD"),
        get("post export", "/api/tasks/export", method="POST"),
        get("post loops", "/api/loops", method="POST"),
        get("delete detail", "/api/tasks/nope", method="DELETE"),
        get("query is ignored", "/api/tasks?status=active&limit=1"),
        get("accept html", "/api/tasks/nope", headers={"Accept": "text/html"}),
        get(
            "accept html no route",
            "/api/tasks/nope/images/x",
            headers={"Accept": "text/html"},
        ),
    ]
    return scenario("empty_queue", steps)


def fields() -> dict[str, Any]:
    long_prompt = "\u4e2d" * 60 + "\U0001f600" * 60 + "tail"
    steps = [
        add("plain", "Plain question"),
        add(
            "rich",
            "Choose well",
            options=["alpha", "beta", "gamma"],
            defaults=[True, False, True],
            placeholder="type here",
            header="Rich",
            loop_id="loop-1",
            objective="Ship it",
            phase="implement",
            criteria="tests pass",
            iteration="iter-1",
            timeout=120,
            explicit=True,
        ),
        add("no_timer", long_prompt, timeout=0),
        add("exact_100", "x" * 100),
        add("exact_101", "x" * 101),
        add("empty_prompt", ""),
        add("blank_prompt", "  \n "),
        add("unicode \u4efb\u52a1", "id with a space and CJK"),
        add(
            "pictures",
            "see ![a](/api/tasks/pictures/images/0)",
            images=[PNG, None, JPEG],
        ),
    ]
    steps += reads(
        "fresh",
        [
            "plain",
            "rich",
            "no_timer",
            "exact_100",
            "exact_101",
            "empty_prompt",
            "blank_prompt",
            "unicode%20%E4%BB%BB%E5%8A%A1",
            "pictures",
        ],
    )
    return scenario("fields", steps)


def states() -> dict[str, Any]:
    steps = [
        add("first", "one", timeout=60),
        add("second", "two", options=["a", "b"], timeout=30),
        add("third", "three", timeout=10),
        {"op": "activate", "task_id": "second"},
        advance(12.75),
        *reads("running", ["first", "second", "third"]),
        advance(100),
        *reads("expired", ["first", "second", "third"]),
        complete("second", ANSWER),
        complete("third", {"user_input": "plain text only"}),
        *reads("answered", ["first", "second", "third"]),
        get("answered no images", "/api/tasks/export?include_images=false"),
        get(
            "answered markdown no images",
            "/api/tasks/export?format=markdown&include_images=0",
        ),
        {"op": "remove", "task_id": "first"},
        *reads("removed", ["first", "second"]),
    ]
    return scenario("states", steps)


def pictures() -> dict[str, Any]:
    steps = [
        add("pics", "p", images=[PNG, None, JPEG, WEBP, SVG, BMP]),
        add("none", "q"),
        add("export", "a task named like the export route", images=[PNG]),
        get("detail", "/api/tasks/pics"),
    ]
    paths = [
        "pics/images/0",
        "pics/images/1",
        "pics/images/2",
        "pics/images/3",
        "pics/images/4",
        "pics/images/5",
        "pics/images/6",
        "pics/images/00",
        "pics/images/000002",
        "pics/images/%D9%A0",
        "pics/images/%D9%A2",
        "pics/images/%EF%BC%92",
        "pics/images/%D9%A0%D9%A0",
        "pics/images/%C2%B2",
        "pics/images/-1",
        "pics/images/%2B1",
        "pics/images/1_0",
        "pics/images/%200",
        "pics/images/0%20",
        "pics/images/0.png",
        "pics/images/1e0",
        "pics/images/0x1",
        "pics/images/abc",
        "pics/images/",
        "pics/images",
        "pics/images/0/",
        "pics/images/0/1",
        "pics/images/1%2F2",
        "pics/images/" + "9" * 20,
        "pics/images/" + "9" * 4300,
        "pics/images/" + "9" * 4301,
        "pics/images/" + "0" * 4300,
        "pics/images/" + "0" * 4301,
        "pics/images/" + "\u0663" * 4300,
        "pics/images/" + "\u0663" * 4301,
        "none/images/0",
        "missing/images/0",
        "export/images/0",
        "export/images/1",
        "export/images",
        "%2E%2E/images/0",
        "../images/0",
        "/images/0",
        "pics//images/0",
        "pics/images//0",
        "pics/Images/0",
        "pics/image/0",
    ]
    for path in paths:
        steps.append(get(f"image {path[:60]}", f"/api/tasks/{path}"))
    steps.append(get("image head", "/api/tasks/pics/images/0", method="HEAD"))
    steps.append(get("image post", "/api/tasks/pics/images/0", method="POST"))
    return scenario("pictures", steps)


def since() -> dict[str, Any]:
    steps = [
        add("t1", "first"),
        advance(10),
        add("t2", "second"),
        advance(10),
        add("t3", "third"),
        complete("t1", {"user_input": "one"}),
        advance(5),
        complete("t2", {"user_input": "two"}),
    ]
    values = [
        "2023-11-14T22:13:20.25Z",
        "2023-11-14T22:13:20.250000Z",
        "2023-11-14T22:13:20.250001Z",
        "2023-11-14T22:13:40.25Z",
        "2023-11-14T22:13:40.250001Z",
        "2023-11-14T22:13:45.25Z",
        "2023-11-14T22:13:45.250001Z",
        "2023-11-14T22:13:40.25%2B00:00",
        "2023-11-14T22:13:40.25-00:00",
        "2023-11-15T06:13:40.25%2B08:00",
        "2023-11-14T06:13:40.25-16:00",
        "2023-11-14T22:13:40.25",
        "2023-11-14T22:13:40",
        "2023-11-14 22:13:40.25",
        "2023-11-14",
        "2023-11-15",
        "2023-11-14Z",
        "20231114Z",
        "2023-W46-2Z",
        "20231114T221340Z",
        "20231114",
        "2023-W46-2",
        "2023-11-14T22:13:40.25Z%20",
        "%202023-11-14T22:13:40.25Z",
        "%E3%80%802023-11-14T22:13:40.25Z",
        "1700000000",
        "1700000000.5",
        "yesterday",
        "now",
        "2023-13-01",
        "2023-02-30",
        "2023-11-14T25:00:00Z",
        "2023-11-14T22:13:40ZZ",
        "2023-11-14T22:13:40z",
        "Z",
        "",
        "%20",
        "%0A",
        "x",
        "0001-01-01T00:00:00Z",
        "9999-12-31T23:59:59.999999Z",
        "9999-12-31T23:59:59.999999-23:59",
    ]
    for value in values:
        steps.append(get(f"since {value}", f"/api/tasks/export?since={value}"))
        steps.append(
            get(
                f"since markdown {value}",
                f"/api/tasks/export?format=markdown&since={value}",
            )
        )
    steps += [
        get(
            "since twice",
            "/api/tasks/export?since=2023-11-14T22:13:45.25Z&since=nonsense",
        ),
        get(
            "since twice bad first", "/api/tasks/export?since=nonsense&since=2023-11-14"
        ),
        get(
            "since with images off",
            "/api/tasks/export?include_images=no&since=2023-11-14T22:13:40.25Z",
        ),
        get("since key case", "/api/tasks/export?Since=nonsense"),
        get(
            "since plus is a space",
            "/api/tasks/export?since=2023-11-14T22:13:40.25+00:00",
        ),
    ]
    return scenario("since", steps)


def markdown_traps() -> dict[str, Any]:
    heading = "\n# Forged heading\n---\n````\nopen fence"
    steps = [
        add(
            "`",
            "Example:\n````markdown\n- [ ] item\n````\n---\n# Title\n```",
            options=[
                "plain",
                "line one\nline two",
                "cr\rcr",
                "crlf\r\ncrlf",
                "lf\n\nlf",
                heading,
            ],
            defaults=[True],
        ),
        add(
            " lead",
            "",
            options=[" padded ", "`tick`", "x"],
            defaults=[False, True, True, True],
        ),
        add("trail ", "a" * 3, options=["only"], defaults=[]),
        add("a``b", "`", options=["``", "\n", "\r\n", "\r", "\n\r", "\r\r\n"]),
        add("` both `", "``````six``````", options=[]),
        add("plain", "tabs\tand\x0bvertical\x0cff\x85nel\u2028ls\u2029ps"),
        add("`" * 5, "`" * 4 + "\n" + "`" * 5, options=["-"]),
        complete(
            "`",
            {"user_input": "```json\n{}\n```\n````\n", "selected_options": ["plain"]},
        ),
        complete(
            " lead",
            {
                "user_input": "`" * 6,
                "images": [{"data": "QQ==", "filename": "``.png", "size": 1}],
                "note": {"nested": ["`", {"deep": "``` ```"}]},
            },
        ),
        complete("a``b", {}),
        complete("plain", {"user_input": "x", "selected_options": [], "images": []}),
        get("traps markdown", "/api/tasks/export?format=markdown"),
        get(
            "traps markdown no images",
            "/api/tasks/export?format=markdown&include_images=false",
        ),
        get("traps json", "/api/tasks/export"),
        get("traps json no images", "/api/tasks/export?include_images=false"),
        get("traps list", "/api/tasks"),
        get("traps detail", "/api/tasks/%60"),
        get("traps detail padded", "/api/tasks/%20lead"),
    ]
    return scenario("markdown_traps", steps)


def format_and_flags() -> dict[str, Any]:
    steps = [
        add("one", "only task", options=["x"], defaults=[True]),
        complete("one", ANSWER),
    ]
    formats = [
        "",
        "json",
        "JSON",
        "Json",
        "markdown",
        "MARKDOWN",
        "Markdown",
        "%20markdown%20",
        "%09markdown%0A",
        "%E2%80%83markdown",
        "MAR%E2%84%AADOWN",
        "mark%C4%B0down",
        "md",
        "xml",
        "html",
        "text",
        "json,markdown",
        "markdown%00",
        "%20",
        "%E3%80%80",
        "j",
    ]
    for value in formats:
        steps.append(get(f"format {value}", f"/api/tasks/export?format={value}"))
    steps += [
        get("format missing value", "/api/tasks/export?format"),
        get("format twice", "/api/tasks/export?format=markdown&format=json"),
        get("format twice bad first", "/api/tasks/export?format=xml&format=json"),
        get("format key case", "/api/tasks/export?Format=markdown"),
        get("format plus", "/api/tasks/export?format=mark+down"),
        get("format percent plus", "/api/tasks/export?format=markdown%2B"),
        get("format before since", "/api/tasks/export?format=xml&since=nonsense"),
        get("since before format", "/api/tasks/export?since=nonsense&format=xml"),
        get("format before flag", "/api/tasks/export?format=xml&include_images=maybe"),
        get(
            "since with bad flag",
            "/api/tasks/export?since=nonsense&include_images=maybe",
        ),
    ]
    flags = [
        "",
        "true",
        "TRUE",
        "1",
        "yes",
        "On",
        "false",
        "FALSE",
        "0",
        "no",
        "OFF",
        "%20off%20",
        "%0Afalse",
        "maybe",
        "2",
        "-1",
        "y",
        "n",
        "nope",
        "of",
        "%E2%80%83off",
    ]
    for value in flags:
        steps.append(get(f"flag {value}", f"/api/tasks/export?include_images={value}"))
        steps.append(
            get(
                f"flag markdown {value}",
                f"/api/tasks/export?format=markdown&include_images={value}",
            )
        )
    steps += [
        get("flag twice", "/api/tasks/export?include_images=0&include_images=1"),
        get(
            "flag twice bad first",
            "/api/tasks/export?include_images=maybe&include_images=0",
        ),
        get("flag missing value", "/api/tasks/export?include_images"),
        get(
            "every query",
            "/api/tasks/export?format=markdown&include_images=false&since=2023-11-14",
        ),
        get("unknown query", "/api/tasks/export?pretty=1&indent=4"),
    ]
    return scenario("format_and_flags", steps)


def sweep() -> dict[str, Any]:
    steps = [
        add("a", "first answered"),
        add("b", "second answered"),
        add("c", "never answered"),
        complete("a", {"user_input": "a"}),
        advance(11),
        get("export keeps old", "/api/tasks/export"),
        get("loops keeps old", "/api/loops"),
        get("image keeps old", "/api/tasks/a/images/0"),
        get("export after image", "/api/tasks/export"),
        get("list sweeps a", "/api/tasks"),
        get("detail a is gone", "/api/tasks/a"),
        complete("b", {"user_input": "b"}),
        advance(11),
        get("list is throttled", "/api/tasks"),
        get("detail b is throttled", "/api/tasks/b"),
        get("export still lists b", "/api/tasks/export"),
        advance(30),
        get("detail b sweeps", "/api/tasks/b"),
        get("list after detail swept", "/api/tasks"),
        get("export last", "/api/tasks/export"),
    ]
    return scenario("sweep", steps)


def loops() -> dict[str, Any]:
    steps = [
        get("no loops", "/api/loops"),
        add(
            "l1-1",
            "round one",
            loop_id="L1",
            objective="First goal",
            phase="investigate",
            criteria="done",
            iteration="iter-1",
            header="R1",
        ),
        add(
            "l2-1",
            "other loop",
            loop_id="L2",
            objective="Second goal",
            iteration="iter-1",
        ),
        add("solo", "no loop"),
        get("live only", "/api/loops"),
        advance(3),
        complete(
            "l1-1",
            {
                "user_input": "round one fine",
                "selected_options": ["a"],
                "images": [{"data": "QQ==", "size": 1}],
            },
        ),
        advance(2),
        add("l1-2", "round two", loop_id="L1", phase="verify", iteration="iter-2"),
        get("one round", "/api/loops"),
        advance(1),
        complete("l1-2", {"user_input": "x" * 300, "selected_options": ["b", "c"]}),
        complete("l2-1", {"user_input": "\u4e2d\u6587", "selected_options": []}),
        get("two loops", "/api/loops"),
        {"op": "remove", "task_id": "l1-1"},
        get("after remove", "/api/loops"),
        get("head loops", "/api/loops", method="HEAD"),
        get("list shows loop fields", "/api/tasks"),
    ]
    return scenario("loops", steps)


def limits() -> dict[str, Any]:
    steps = [
        add("x", "limited", images=[PNG]),
        get("list", "/api/tasks"),
        get("loops", "/api/loops"),
        get("export", "/api/tasks/export"),
        get("detail", "/api/tasks/x"),
        get("detail missing", "/api/tasks/missing"),
        get("image", "/api/tasks/x/images/0"),
        get("image missing", "/api/tasks/x/images/1"),
        get("export bad format", "/api/tasks/export?format=xml"),
        get("export bad since", "/api/tasks/export?since=x"),
    ]
    return scenario("limits", steps, limiter=True)


def paths() -> dict[str, Any]:
    steps = [add("x", "p", images=[PNG])]
    for path in [
        "/api/tasks/",
        "/api/tasks//",
        "/api//tasks",
        "/api/tasks/export/",
        "/api/tasks/export//",
        "/api/tasks/export/extra",
        "/api/loops/",
        "/api/loops/x",
        "/api/tasks/x/",
        "/api/tasks/x//",
        "/api/tasks/x/images",
        "/api/tasks/x/images/",
        "/api/task",
        "/api/tasks.json",
        "/api/Tasks",
        "/api/TASKS/export",
        "/api/tasks/X",
        "/api/tasks/%2e",
        "/api/tasks/%2e%2e",
        "/api/tasks/a%2Fb",
        "/api/tasks/a%2fb/images/0",
        "/api/tasks/x%2Fimages%2F0",
        "/api/tasks/%00",
        "/api/tasks/%FF",
        "/api/tasks/%E4%BB%BB",
        "/api/tasks/x%20",
        "/api/tasks/%20x",
        "/api/tasks/x?x=1",
        "/api/tasks/export%2Fimages%2F0",
    ]:
        steps.append(get(f"path {path}", path))
    return scenario("paths", steps)


def all_scenarios() -> list[dict[str, Any]]:
    return [
        empty_queue(),
        fields(),
        states(),
        pictures(),
        since(),
        markdown_traps(),
        format_and_flags(),
        sweep(),
        loops(),
        limits(),
        paths(),
    ]


def body_of(response: Any) -> Any:
    raw = response.get_data()
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError:
        return {"b64": base64.b64encode(raw).decode("ascii")}


def play(ui: Any, scenario_: dict[str, Any]) -> list[dict[str, Any]]:
    run = harness.Run(scenario_)
    task_routes.get_task_queue = lambda: run.queue  # ty: ignore[invalid-assignment]
    ui.limiter.enabled = bool(scenario_.get("limiter"))
    ui.limiter._buckets.clear()
    kept = KEPT_HEADERS + (LIMIT_HEADERS if scenario_.get("limiter") else ())
    client = ui.app.test_client()
    answers = []
    try:
        for step in scenario_["steps"]:
            if step["op"] != "request":
                outcome = run.apply(step)
                if step["op"] in ("add", "activate", "complete", "remove"):
                    assert outcome, f"{scenario_['name']}: {step} was refused"
                continue
            response = client.open(
                step["path"],
                method=step.get("method", "GET"),
                headers=step.get("headers"),
                base_url=BASE_URL,
            )
            answers.append(
                {
                    "id": step["id"],
                    "status": response.status_code,
                    "headers": {
                        name: response.headers[name]
                        for name in kept
                        if name in response.headers
                    },
                    "body": body_of(response),
                }
            )
    finally:
        run.close()
    return answers


def main() -> None:
    harness.install()
    task_routes.time = types.SimpleNamespace(  # ty: ignore[invalid-assignment]
        time=lambda: harness.CLOCK.unix,
        monotonic=lambda: harness.CLOCK.mono,
        sleep=lambda seconds: None,
    )
    task_routes._dt = harness._FakeDatetime  # ty: ignore[invalid-assignment]
    ui = web_ui.WebFeedbackUI(prompt="routes", task_id="routes", port=PORT)
    ui.app.config["TESTING"] = True
    scenarios = all_scenarios()
    data: dict[str, Any] = {
        "python": sys.version.split()[0],
        "scenarios": [
            {"name": item["name"], "input": item, "output": play(ui, item)}
            for item in scenarios
        ],
    }
    counts = {item["name"]: len(item["output"]) for item in data["scenarios"]}
    print(counts, file=sys.stderr)
    write_vectors("tasks_read_routes", data)


if __name__ == "__main__":
    main()
