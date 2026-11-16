"""R1092: the request a route documents is the request the route reads, in both directions.

R378 asks one question of the write routes: is every parameter the docstring names read by the handler?
Nothing asked the other one: is every key the handler reads named by the docstring? Whoever writes a client
from the OpenAPI document (Swagger UI, ``AI_AGENT_ENABLE_SWAGGER=1``) can only use what it names. Seven
routes read keys it did not name:

* ``POST /api/update-notification-config`` reads 18 settings and the schema named 10. ``webIcon``,
  ``webTimeout``, ``autoRequestPermission``, ``soundFile``, ``soundMute``, ``mobileOptimized``,
  ``mobileVibrate`` and ``barkUrlTemplate`` were missing, and nothing said that every key can also be written
  in snake_case (the spelling of the configuration file), that camelCase wins when both are given, and that
  a body with no key it knows changes nothing and still answers ``200``.
* ``POST /api/test-bark`` reads ``bark_url_template`` and ``POST /api/notify-new-tasks`` reads ``task_ids``
  (an alias of ``taskIds``): neither was named.
* ``POST /api/tasks`` reads ``id``, ``message``, ``options`` and ``timeout`` as older names of ``task_id``,
  ``prompt``, ``predefined_options`` and ``auto_resubmit_timeout``. The error texts said "task_id (or id)", the
  schema did not.
* ``POST /api/submit`` takes a form *or* a JSON body. Swagger 2.0 cannot put both in one operation, so only
  the form fields were described; the JSON keys (``user_input``, ``images``, ...) were nowhere. They are named
  in the description of the operation now.
* ``GET /api/events`` reads the query parameter ``last_event_id`` and the header ``Last-Event-ID``: the way a
  client resumes the stream after a dropped connection (the VS Code extension uses both). Neither was named.
* ``GET /api/get-notification-config`` answered with a ``config`` object that had no ``properties``, so the
  response walk of R1091 had nothing to compare. It names its 23 settings now.

Three sentences were wrong, not missing: the ``barkAction`` text sent the reader to the Bark documentation for
values (``url``, ``copy``, a full address) that are this project's own; the ``barkUrl`` text said the default is
the day.app address, which is only the placeholder of the settings page (the default is the empty string); and a
debug line of ``/api/notify-new-tasks`` was labelled ``/api/test-bark``.

The rule, on a real Web UI (the Flask test client, the OpenAPI document served at ``/apispec_1.json``):

* **JSON bodies, at run time.** ``Request.get_json`` is replaced by a version that hands the handler a dict that
  writes down every name asked of it (``get``, ``[]``, ``in``, ``pop``, ``setdefault``). Each of the 12 routes
  that read a JSON body is called once with a body that reaches the code which reads it, and the names it
  asked for must be the properties of its body schema, and every property of the schema must have been
  asked for (R378's question, answered by running the route instead of searching its text for the string:
  R1071 showed that a string can be in the function for another reason). A route that walks its whole
  body (``items()``, iteration) reads keys the recorder cannot name, and fails.
* **Query parameters, headers and form fields, from the source.** A route function's ``request.args`` /
  ``request.headers`` / ``request.form`` / ``request.files`` reads with a literal name, found with ``ast``, are
  the ``in: query`` / ``in: header`` / ``in: formData`` parameters of its docstring, and each such parameter is
  read.
* **No route escapes the scan.** The write routes that call a JSON reader are exactly the routes of the
  table; every other write route is named in ``READS_NO_JSON_BODY``, so a new route has to be classified.
* **Enums.** The four request properties that list an ``enum`` (``language``, ``level``, ``provider``,
  ``reason``) are sent each listed value, which the route must accept (``200``), and a value that is not
  listed, which it must refuse (``400``: a route that takes anything lists nothing). A request enum that is
  not in the table fails, so a new one has to be checked. The calls change the interface language and the
  log level of the process; both are put back.

Two spellings: ``POST /api/update-notification-config`` takes ``webEnabled`` and ``web_enabled`` for the same
setting. The schema names the camelCase keys and the description says every key can also be written in
snake_case; the scan accepts the snake_case twin of a named key for that route only, and checks the description
says so.
"""

from __future__ import annotations

import ast
import logging
import re
import subprocess
from collections.abc import Callable, Iterator
from contextlib import AbstractContextManager, contextmanager, nullcontext
from pathlib import Path
from typing import Any, ClassVar, NamedTuple
from unittest.mock import MagicMock, patch

import pytest
import yaml
from flask import Flask, jsonify, request
from flask.testing import FlaskClient
from werkzeug.wrappers import Request as WerkzeugRequest

from ai_intervention_agent.config_manager import get_config
from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI

REPO = Path(__file__).resolve().parent.parent
SOURCE = REPO / "src" / "ai_intervention_agent"
ROUTE_FILES = [SOURCE / "web_ui.py", *sorted((SOURCE / "web_ui_routes").glob("*.py"))]
LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
TASK_ID = "r1092-task"

# functions a route calls to read the JSON body
JSON_READERS = {"require_json_object", "optional_json_object", "get_json"}

# routes that take the same setting under two names: camelCase and snake_case
TWO_SPELLINGS = {("POST", "/api/update-notification-config")}

# the write routes that read no JSON body, and why (they are not driven: some stop the server)
READS_NO_JSON_BODY = {
    ("POST", "/api/close"): "no body; shuts the server down",
    ("POST", "/api/reset-feedback-config"): "no body",
    ("POST", "/api/system/ios-a2hs-dismiss"): "no body",
    ("POST", "/api/system/rotate-api-token"): "no body; replaces the API token",
    ("POST", "/api/tasks/{task_id}/activate"): "no body",
    ("POST", "/api/tasks/{task_id}/close"): "no body",
    ("POST", "/api/tasks/{task_id}/freeze"): "no body",
    ("POST", "/api/tasks/{task_id}/submit"): "a form, checked by the source scan",
}

# reads that are not inputs of the route
NOT_AN_INPUT = {
    ("header", "user-agent"): "only written to a log line",
    ("header", "referer"): "only written to a log line",
}

SOURCES = {
    "args": "query",
    "headers": "header",
    "form": "formData",
    "files": "formData",
}


# --------------------------------------------------------------------------------------------------
# JSON bodies, at run time
# --------------------------------------------------------------------------------------------------
class Body(dict[str, Any]):
    """A JSON object that writes down every name it is asked for.

    ``asked`` collects the names given to ``get`` / ``[]`` / ``in`` / ``pop`` / ``setdefault``. ``walked``
    is appended to when the whole body is read without a name (iteration, ``keys``, ``items``, ``values``,
    ``copy``): a route that does that reads keys the recorder cannot name.
    """

    asked: ClassVar[list[str]] = []
    walked: ClassVar[list[str]] = []

    def get(self, key: Any, default: Any = None) -> Any:
        Body.asked.append(str(key))
        return super().get(key, default)

    def __getitem__(self, key: Any) -> Any:
        Body.asked.append(str(key))
        return super().__getitem__(key)

    def __contains__(self, key: object) -> bool:
        Body.asked.append(str(key))
        return super().__contains__(key)

    def pop(self, key: Any, *default: Any) -> Any:
        Body.asked.append(str(key))
        return super().pop(key, *default)

    def setdefault(self, key: Any, default: Any = None) -> Any:
        Body.asked.append(str(key))
        return super().setdefault(key, default)

    def __iter__(self) -> Iterator[str]:
        Body.walked.append("__iter__")
        return super().__iter__()

    def keys(self) -> Any:
        Body.walked.append("keys")
        return super().keys()

    def items(self) -> Any:
        Body.walked.append("items")
        return super().items()

    def values(self) -> Any:
        Body.walked.append("values")
        return super().values()

    def copy(self) -> Any:
        Body.walked.append("copy")
        return super().copy()


class Case(NamedTuple):
    """One call of a write route that reads a JSON body."""

    method: str
    path: str  # as the OpenAPI document spells it: ``{task_id}`` for the id
    body: dict[str, Any]
    stub: Callable[[], AbstractContextManager[Any]] | None = None


class Asked(NamedTuple):
    names: frozenset[str]
    walked: bool
    status: int


FULL_TASK: dict[str, Any] = {
    "task_id": TASK_ID,
    "prompt": "r1092 prompt",
    "predefined_options": ["A", "B"],
    "predefined_options_defaults": [True, False],
    "auto_resubmit_timeout": 240,
    "feedback_placeholder": "r1092 placeholder",
    "header_label": "r1092",
    "loop_id": "r1092-loop",
    "loop_objective": "keep the docs true",
    "loop_phase": "verify",
    "success_criteria": "every key a route reads is named",
    "iteration_label": "iter-1",
    "prompt_images": [],
}


def stub_the_notification_manager() -> AbstractContextManager[Any]:
    """A manager that dispatches nothing, so the self-test route can run to the end."""
    from ai_intervention_agent.notification_models import NotificationType

    manager = MagicMock()
    manager.config.enabled = True
    manager.config.bark_enabled = True
    manager.config.web_enabled = True
    manager.config.sound_enabled = True
    manager.config.sound_mute = False
    manager.config.system_enabled = True
    manager.send_notification.return_value = "r1092-event"
    return patch.multiple(
        "ai_intervention_agent.web_ui_routes.notification",
        notification_manager=manager,
        NotificationType=NotificationType,
    )


@contextmanager
def stub_the_notification_settings() -> Iterator[None]:
    """The route runs to the end, and neither the manager nor the configuration file is changed.

    ``barkLevel=critical`` would otherwise stay in the manager of this process and in the file, and
    the next test that builds a Bark push would see it.
    """
    config = MagicMock()
    config.get_section.return_value = {}
    with (
        stub_the_notification_manager(),
        patch(
            "ai_intervention_agent.web_ui_routes.notification.get_config",
            return_value=config,
        ),
    ):
        yield


@contextmanager
def stub_the_bark_push() -> Iterator[None]:
    """The route runs to the end, and no push leaves the machine."""
    provider = MagicMock()
    provider.return_value.send.return_value = True
    with (
        stub_the_notification_manager(),
        patch(
            "ai_intervention_agent.web_ui_routes.notification.BarkNotificationProvider",
            provider,
        ),
    ):
        yield


def stub_the_editor_launch() -> AbstractContextManager[Any]:
    """No editor is started when the route runs to the end."""
    return patch.object(subprocess, "Popen", MagicMock())


CASES = [
    Case("POST", "/api/tasks", FULL_TASK),
    Case(
        "POST",
        "/api/update",
        {
            "task_id": TASK_ID,
            "prompt": "r1092 updated",
            "predefined_options": ["C"],
            "auto_resubmit_timeout": 240,
        },
    ),
    Case("POST", "/api/tasks/{task_id}/extend", {"seconds": 30, "reason": "manual"}),
    # a task that does not exist: the keys are read before the lookup, and nothing is changed
    Case(
        "POST",
        "/api/submit",
        {
            "task_id": "r1092-missing",
            "feedback_text": "x",
            "user_input": "y",
            "selected_options": [],
            "images": [],
        },
    ),
    # an empty body reaches every read of these routes and changes nothing
    Case("POST", "/api/update-language", {}),
    Case("POST", "/api/update-feedback-config", {}),
    Case("POST", "/api/update-notification-config", {}),
    Case("POST", "/api/test-bark", {}),
    Case("POST", "/api/notify-new-tasks", {}),
    Case("POST", "/api/system/log-level", {}),
    Case(
        "POST",
        "/api/system/notifications/test",
        {"provider": "web", "title": "r1092", "message": "r1092"},
        stub_the_notification_manager,
    ),
    Case(
        "POST",
        "/api/system/open-config-file",
        {"editor": "system"},
        stub_the_editor_launch,
    ),
]


def snake(name: str) -> str:
    """``webEnabled`` -> ``web_enabled``."""
    return re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()


def names_in_backticks(text: str) -> set[str]:
    """The identifiers a text puts in backticks (the inner pair of a double backtick matches too)."""
    return set(re.findall(r"`([A-Za-z_][A-Za-z0-9_]*)`", text))


def unnamed(asked: set[str], named: set[str], two_spellings: bool) -> set[str]:
    """What the route asked for that the docs do not name (a snake_case twin counts when the route has two)."""
    allowed = set(named)
    if two_spellings:
        allowed |= {snake(name) for name in named}
    return asked - allowed


def unread(named: set[str], asked: set[str]) -> set[str]:
    """What the docs name that the route never asked for."""
    return named - asked


def resolve(spec: dict[str, Any], schema: Any) -> dict[str, Any]:
    if isinstance(schema, dict) and "$ref" in schema:
        name = str(schema["$ref"]).rsplit("/", 1)[-1]
        return resolve(spec, spec.get("definitions", {}).get(name, {}))
    return schema if isinstance(schema, dict) else {}


def named_json_keys(spec: dict[str, Any], method: str, path: str) -> set[str]:
    """The JSON keys the docs of an operation name.

    The properties of the ``in: body`` schema. An operation that takes a JSON body *and* a form cannot
    have both in Swagger 2.0, so its JSON keys are the identifiers its description puts in backticks.
    """
    operation = spec["paths"][path][method.lower()]
    keys: set[str] = set()
    for parameter in operation.get("parameters", []):
        if parameter.get("in") == "body":
            keys |= set(resolve(spec, parameter.get("schema")).get("properties", {}))
    consumes = operation.get("consumes") or []
    if "application/json" in consumes and len(consumes) > 1:
        keys |= names_in_backticks(str(operation.get("description", "")))
    return keys


def url_of(path: str) -> str:
    return path.replace("{task_id}", TASK_ID)


@pytest.fixture
def client() -> Iterator[FlaskClient]:
    with pytest.MonkeyPatch.context() as patcher:
        patcher.setenv("AI_AGENT_ENABLE_SWAGGER", "1")
        instance = WebFeedbackUI(prompt="", auto_resubmit_timeout=0, port=19882)
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    queue = get_task_queue()
    queue.clear_all_tasks()
    try:
        yield instance.app.test_client()
    finally:
        queue.clear_all_tasks()


@pytest.fixture
def bodies(monkeypatch: pytest.MonkeyPatch) -> type[Body]:
    """Every JSON body a route reads from now on is a ``Body``."""
    original = WerkzeugRequest.get_json

    def get_json(self: WerkzeugRequest, *args: Any, **kwargs: Any) -> Any:
        value = original(self, *args, **kwargs)
        return Body(value) if isinstance(value, dict) else value

    monkeypatch.setattr(WerkzeugRequest, "get_json", get_json)
    Body.asked.clear()
    Body.walked.clear()
    return Body


def spec_of(client: FlaskClient) -> dict[str, Any]:
    response = client.get("/apispec_1.json", environ_base=LOOPBACK)
    assert response.status_code == 200
    spec = response.get_json()
    assert isinstance(spec, dict)
    return spec


def call_every_case(client: FlaskClient) -> dict[tuple[str, str], Asked]:
    """Call each route of the table once, in order (the task is made first), and note what it asked for."""
    answered: dict[tuple[str, str], Asked] = {}
    for case in CASES:
        Body.asked.clear()
        Body.walked.clear()
        stubbed = case.stub() if case.stub else None
        try:
            if stubbed is not None:
                stubbed.__enter__()
            response = client.open(
                url_of(case.path),
                method=case.method,
                json=case.body,
                environ_base=LOOPBACK,
            )
        finally:
            if stubbed is not None:
                stubbed.__exit__(None, None, None)
        answered[(case.method, case.path)] = Asked(
            frozenset(Body.asked), bool(Body.walked), response.status_code
        )
    return answered


@pytest.fixture
def asked_by_route(
    client: FlaskClient, bodies: type[Body]
) -> dict[tuple[str, str], Asked]:
    return call_every_case(client)


class TestEveryJsonKeyAWriteRouteReadsIsNamed:
    def test_no_route_reads_a_key_the_docs_do_not_name(
        self,
        client: FlaskClient,
        asked_by_route: dict[tuple[str, str], Asked],
        subtests: pytest.Subtests,
    ) -> None:
        spec = spec_of(client)
        for (method, path), asked in asked_by_route.items():
            with subtests.test(route=f"{method} {path}"):
                missing = unnamed(
                    set(asked.names),
                    named_json_keys(spec, method, path),
                    (method, path) in TWO_SPELLINGS,
                )
                assert missing == set(), (
                    f"{method} {path} reads {sorted(missing)} and its OpenAPI docstring does not name "
                    "them: add each as a property of the body schema (type, description), or for a "
                    "route that takes a form as well, name it in backticks in the description"
                )

    def test_every_key_the_docs_name_is_read(
        self,
        client: FlaskClient,
        asked_by_route: dict[tuple[str, str], Asked],
        subtests: pytest.Subtests,
    ) -> None:
        spec = spec_of(client)
        for (method, path), asked in asked_by_route.items():
            with subtests.test(route=f"{method} {path}"):
                never_read = unread(
                    named_json_keys(spec, method, path), set(asked.names)
                )
                assert never_read == set(), (
                    f"{method} {path} names {sorted(never_read)} and the route never asked for them "
                    "when it ran to the end: remove them from the docstring, or the call in CASES no "
                    "longer reaches the code that reads them"
                )

    def test_no_route_walks_its_whole_body(
        self, asked_by_route: dict[tuple[str, str], Asked]
    ) -> None:
        walkers = sorted(
            f"{method} {path}"
            for (method, path), asked in asked_by_route.items()
            if asked.walked
        )
        assert walkers == [], (
            f"{walkers} read the whole body (iteration, items(), keys() ...): the keys they use "
            "cannot be named by the recorder; read each key by name"
        )

    def test_every_call_reached_a_read(
        self, asked_by_route: dict[tuple[str, str], Asked]
    ) -> None:
        silent = sorted(
            f"{method} {path} -> {asked.status}"
            for (method, path), asked in asked_by_route.items()
            if not asked.names
        )
        assert silent == [], f"these calls read no key at all: {silent}"

    def test_the_table_reached_the_routes_it_means_to(
        self, asked_by_route: dict[tuple[str, str], Asked]
    ) -> None:
        """The first three calls make a task, change it and extend it: they must succeed."""
        for key in (
            ("POST", "/api/tasks"),
            ("POST", "/api/update"),
            ("POST", "/api/tasks/{task_id}/extend"),
        ):
            assert asked_by_route[key].status == 200, (key, asked_by_route[key])
        assert len(asked_by_route) == len(CASES)
        every_name = set().union(*(asked.names for asked in asked_by_route.values()))
        assert len(every_name) >= 60, sorted(every_name)

    def test_the_route_with_two_spellings_says_so(self, client: FlaskClient) -> None:
        spec = spec_of(client)
        for method, path in sorted(TWO_SPELLINGS):
            description = str(
                spec["paths"][path][method.lower()].get("description", "")
            )
            assert "snake_case" in description, (
                f"{method} {path} takes every key in two spellings; its description must say so "
                "(it names the camelCase one and mentions snake_case)"
            )


# --------------------------------------------------------------------------------------------------
# No route escapes the scan
# --------------------------------------------------------------------------------------------------
class Route(NamedTuple):
    file: str
    methods: tuple[str, ...]
    path: str  # ``{task_id}`` for ``<task_id>``
    function: ast.FunctionDef


def route_registration(decorator: ast.expr) -> tuple[tuple[str, ...], str] | None:
    """``(methods, path)`` of an ``@x.route("/path", methods=[...])`` decorator."""
    if not (
        isinstance(decorator, ast.Call)
        and isinstance(decorator.func, ast.Attribute)
        and decorator.func.attr == "route"
        and decorator.args
        and isinstance(decorator.args[0], ast.Constant)
        and isinstance(decorator.args[0].value, str)
    ):
        return None
    methods = ("GET",)
    for keyword in decorator.keywords:
        if keyword.arg == "methods" and isinstance(keyword.value, ast.List):
            methods = tuple(
                element.value
                for element in keyword.value.elts
                if isinstance(element, ast.Constant) and isinstance(element.value, str)
            )
    path = re.sub(r"<(?:[^:>]+:)?([^>]+)>", r"{\1}", decorator.args[0].value)
    return methods, path


def routes() -> list[Route]:
    found: list[Route] = []
    for file in ROUTE_FILES:
        tree = ast.parse(file.read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if not isinstance(node, ast.FunctionDef):
                continue
            for decorator in node.decorator_list:
                registered = route_registration(decorator)
                if registered:
                    found.append(Route(file.name, registered[0], registered[1], node))
    return found


def calls_a_json_reader(function: ast.FunctionDef) -> bool:
    for node in ast.walk(function):
        if isinstance(node, ast.Call):
            callee = node.func
            name = (
                callee.id
                if isinstance(callee, ast.Name)
                else callee.attr
                if isinstance(callee, ast.Attribute)
                else ""
            )
            if name in JSON_READERS:
                return True
    return False


class TestNoWriteRouteEscapesTheScan:
    def test_the_routes_that_read_a_json_body_are_the_routes_of_the_table(self) -> None:
        reading = {
            (method, route.path)
            for route in routes()
            for method in route.methods
            if method != "GET" and calls_a_json_reader(route.function)
        }
        driven = {(case.method, case.path) for case in CASES}
        assert reading == driven, (
            f"read a JSON body but have no call in CASES: {sorted(reading - driven)}; "
            f"in CASES but read no JSON body: {sorted(driven - reading)}"
        )

    def test_every_other_write_route_is_named_as_reading_no_json_body(
        self, client: FlaskClient
    ) -> None:
        registered = {
            (method, re.sub(r"<(?:[^:>]+:)?([^>]+)>", r"{\1}", rule.rule))
            for rule in client.application.url_map.iter_rules()
            for method in (rule.methods or set())
            if method not in {"GET", "HEAD", "OPTIONS"}
        }
        driven = {(case.method, case.path) for case in CASES}
        named = set(READS_NO_JSON_BODY)
        assert registered - driven - named == set(), (
            f"a write route is neither in CASES nor in READS_NO_JSON_BODY: "
            f"{sorted(registered - driven - named)}. Does it read a body? Drive it in CASES, or say why "
            "it reads none"
        )
        assert (named | driven) - registered == set(), (
            f"no such write route: {sorted((named | driven) - registered)}"
        )
        assert not (named & driven), sorted(named & driven)


# --------------------------------------------------------------------------------------------------
# The values a documented enum lists
# --------------------------------------------------------------------------------------------------
class EnumCall(NamedTuple):
    """A request property with an ``enum``, and a body that reaches the check of it."""

    path: str
    prop: str
    base: dict[str, Any]
    stub: Callable[[], AbstractContextManager[Any]] | None = None


ENUM_CALLS = [
    EnumCall("/api/update-language", "language", {}),
    EnumCall("/api/system/log-level", "level", {}),
    EnumCall(
        "/api/system/notifications/test",
        "provider",
        {},
        stub_the_notification_manager,
    ),
    EnumCall("/api/tasks/{task_id}/extend", "reason", {"seconds": 10}),
    # R1095: the two Bark settings that have a fixed list of values, on the route that saves them
    # and on the route that tests them. A value off the list is a 400 on both; a config file takes
    # the same typo and falls back to ``default`` (tests/test_bark_options_r1095.py).
    EnumCall(
        "/api/update-notification-config",
        "barkLevel",
        {},
        stub_the_notification_settings,
    ),
    EnumCall(
        "/api/update-notification-config",
        "barkIsArchive",
        {},
        stub_the_notification_settings,
    ),
    EnumCall(
        "/api/test-bark",
        "bark_level",
        {"bark_device_key": "r1092-key"},
        stub_the_bark_push,
    ),
    EnumCall(
        "/api/test-bark",
        "bark_is_archive",
        {"bark_device_key": "r1092-key"},
        stub_the_bark_push,
    ),
    # R1100: what the loop says after the last follow-up sentence. A word off the list is a 400; a
    # config file takes the same typo and falls back to ``escalate``
    # (tests/test_prompt_switching_page_r1100.py).
    EnumCall(
        "/api/update-feedback-config",
        "resubmit_mode",
        {},
        stub_the_notification_settings,
    ),
]


def documented_enum(spec: dict[str, Any], path: str, prop: str) -> list[str]:
    for parameter in spec["paths"][path]["post"].get("parameters", []):
        if parameter.get("in") == "body":
            schema = resolve(spec, parameter.get("schema"))
            values = schema.get("properties", {}).get(prop, {}).get("enum")
            if isinstance(values, list):
                return [str(value) for value in values]
    return []


@contextmanager
def language_and_log_levels_restored() -> Iterator[None]:
    """The enum calls change the interface language and the log level of the whole process."""
    language = get_config().get_section("web_ui").get("language", "auto")
    root = logging.getLogger()
    levels = [
        (target, target.level)
        for target in (root, logging.getLogger("werkzeug"), *root.handlers)
    ]
    try:
        yield
    finally:
        get_config().update_section("web_ui", {"language": language})
        for target, level in levels:
            target.setLevel(level)


@pytest.fixture
def one_task(client: FlaskClient) -> FlaskClient:
    created = client.post("/api/tasks", json=FULL_TASK, environ_base=LOOPBACK)
    assert created.status_code == 200, created.get_data(as_text=True)
    return client


class TestEveryValueADocumentedEnumListsIsAccepted:
    def post(self, client: FlaskClient, call: EnumCall, value: str) -> Any:
        with call.stub() if call.stub else nullcontext():
            return client.post(
                url_of(call.path),
                json={**call.base, call.prop: value},
                environ_base=LOOPBACK,
            )

    def test_every_listed_value_is_accepted(
        self, one_task: FlaskClient, subtests: pytest.Subtests
    ) -> None:
        spec = spec_of(one_task)
        with language_and_log_levels_restored():
            for call in ENUM_CALLS:
                for value in documented_enum(spec, call.path, call.prop):
                    with subtests.test(route=call.path, **{call.prop: value}):
                        response = self.post(one_task, call, value)
                        assert response.status_code == 200, (
                            f"{call.path} lists {call.prop}={value!r} in its schema and answered "
                            f"{response.status_code}: {response.get_data(as_text=True)[:200]}"
                        )

    def test_a_value_the_docs_do_not_list_is_refused(
        self, one_task: FlaskClient, subtests: pytest.Subtests
    ) -> None:
        """Without this the enum would say nothing: a route that takes any value lists none."""
        with language_and_log_levels_restored():
            for call in ENUM_CALLS:
                with subtests.test(route=call.path, prop=call.prop):
                    response = self.post(one_task, call, "r1092-not-a-value")
                    assert response.status_code == 400, (
                        f"{call.path} answered {response.status_code} to {call.prop}='r1092-not-a-value'"
                    )

    def test_the_calls_put_the_language_and_the_log_level_back(self) -> None:
        config = get_config()
        language = config.get_section("web_ui").get("language", "auto")
        root = logging.getLogger()
        level = root.level
        handlers = [(handler, handler.level) for handler in root.handlers]
        with language_and_log_levels_restored():
            config.update_section(
                "web_ui", {"language": "en" if language != "en" else "zh-CN"}
            )
            root.setLevel(
                logging.CRITICAL if level != logging.CRITICAL else logging.DEBUG
            )
            for handler, _ in handlers:
                handler.setLevel(logging.CRITICAL)
        assert config.get_section("web_ui").get("language", "auto") == language
        assert root.level == level
        assert [(handler, handler.level) for handler in root.handlers] == handlers

    def test_the_table_has_the_enums_it_means_to(self, client: FlaskClient) -> None:
        spec = spec_of(client)
        for call in ENUM_CALLS:
            assert len(documented_enum(spec, call.path, call.prop)) >= 2, call
        every_enum = sum(
            len(documented_enum(spec, call.path, call.prop)) for call in ENUM_CALLS
        )
        assert every_enum >= 12, every_enum

    def test_every_enum_of_a_request_body_is_in_the_table(
        self, client: FlaskClient
    ) -> None:
        """A request property with an ``enum`` that no call checks would go unseen."""
        spec = spec_of(client)
        found: set[tuple[str, str]] = set()
        for path, operations in spec["paths"].items():
            for method, operation in operations.items():
                if method != "post":
                    continue
                for parameter in operation.get("parameters", []):
                    if parameter.get("in") != "body":
                        continue
                    properties = resolve(spec, parameter.get("schema")).get(
                        "properties", {}
                    )
                    found |= {
                        (path, prop)
                        for prop, schema in properties.items()
                        if isinstance(schema, dict) and "enum" in schema
                    }
        assert found == {(call.path, call.prop) for call in ENUM_CALLS}


# --------------------------------------------------------------------------------------------------
# Query parameters, headers and form fields, from the source
# --------------------------------------------------------------------------------------------------
def request_source(node: ast.expr) -> str | None:
    """``query`` / ``header`` / ``formData`` for ``request.args`` / ``.headers`` / ``.form`` / ``.files``."""
    if (
        isinstance(node, ast.Attribute)
        and isinstance(node.value, ast.Name)
        and node.value.id == "request"
        and node.attr in SOURCES
    ):
        return SOURCES[node.attr]
    return None


def literal(node: ast.expr | None) -> str | None:
    if isinstance(node, ast.Constant) and isinstance(node.value, str):
        return node.value
    return None


def reads_of(function: ast.FunctionDef) -> set[tuple[str, str]]:
    """``(where, name)`` of the reads with a literal name: ``request.args.get("x")``, ``request.form["x"]``, ``"x" in request.args``."""
    found: set[tuple[str, str]] = set()
    for node in ast.walk(function):
        where: str | None = None
        name: str | None = None
        if (
            isinstance(node, ast.Call)
            and isinstance(node.func, ast.Attribute)
            and node.func.attr in {"get", "getlist"}
        ):
            where = request_source(node.func.value)
            name = literal(node.args[0]) if node.args else None
        elif isinstance(node, ast.Subscript):
            where = request_source(node.value)
            name = literal(node.slice)
        elif (
            isinstance(node, ast.Compare)
            and len(node.ops) == 1
            and isinstance(node.ops[0], ast.In | ast.NotIn)
        ):
            where = request_source(node.comparators[0])
            name = literal(node.left)
        if where and name:
            found.add((where, name))
    return found


def documented_parameters(function: ast.FunctionDef) -> list[tuple[str, str, str]]:
    """``(where, name, type)`` of the ``in: query`` / ``header`` / ``formData`` parameters of the docstring."""
    doc = ast.get_docstring(function) or ""
    if "---" not in doc:
        return []
    spec = yaml.safe_load(doc.split("---", 1)[1]) or {}
    found: list[tuple[str, str, str]] = []
    for parameter in spec.get("parameters") or []:
        if not isinstance(parameter, dict):
            continue
        where = str(parameter.get("in", ""))
        if where in {"query", "header", "formData"} and parameter.get("name"):
            found.append(
                (where, str(parameter["name"]), str(parameter.get("type", "")))
            )
    return found


def documented_routes() -> list[Route]:
    """The routes that have an OpenAPI block in their docstring."""
    return [
        route
        for route in routes()
        if "---" in (ast.get_docstring(route.function) or "")
    ]


def lowered(pairs: set[tuple[str, str]]) -> set[tuple[str, str]]:
    return {(where, name.lower()) for where, name in pairs}


class TestEveryQueryHeaderAndFormFieldIsNamed:
    def test_every_read_is_a_documented_parameter(
        self, subtests: pytest.Subtests
    ) -> None:
        for route in documented_routes():
            with subtests.test(file=route.file, route=route.path):
                documented = {
                    (where, name.lower())
                    for where, name, _ in documented_parameters(route.function)
                }
                unknown = (
                    lowered(reads_of(route.function)) - documented - set(NOT_AN_INPUT)
                )
                assert unknown == set(), (
                    f"{route.file}: {route.path} reads {sorted(unknown)} and its OpenAPI docstring has "
                    "no such parameter: add it under ``parameters:`` (in: query / header / formData), "
                    "or list it in NOT_AN_INPUT with the reason it is not an input"
                )

    def test_every_documented_parameter_is_read(
        self, subtests: pytest.Subtests
    ) -> None:
        for route in documented_routes():
            with subtests.test(file=route.file, route=route.path):
                read = lowered(reads_of(route.function))
                never_read = sorted(
                    (where, name)
                    for where, name, kind in documented_parameters(route.function)
                    if kind != "file" and (where, name.lower()) not in read
                )
                assert never_read == [], (
                    f"{route.file}: {route.path} documents {never_read} and the function never reads "
                    "a parameter of that name from the request"
                )

    def test_the_scan_sees_the_parameters_it_was_written_for(self) -> None:
        every_read: set[tuple[str, str]] = set()
        every_documented: set[tuple[str, str]] = set()
        for route in documented_routes():
            every_read |= lowered(reads_of(route.function))
            every_documented |= {
                (where, name.lower())
                for where, name, _ in documented_parameters(route.function)
            }
        for expected in (
            ("query", "last_event_id"),
            ("header", "last-event-id"),
            ("query", "since"),
            ("query", "limit"),
            ("formData", "feedback_text"),
        ):
            assert expected in every_read, expected
            assert expected in every_documented, expected
        assert len(every_read) >= 10, sorted(every_read)


# --------------------------------------------------------------------------------------------------
# The checkers understand the shapes
# --------------------------------------------------------------------------------------------------
class TestTheRecorderSeesEveryWayOfAsking:
    def test_every_way_of_naming_a_key_is_written_down(self) -> None:
        Body.asked.clear()
        Body.walked.clear()
        body = Body({"a": 1, "b": 2, "c": 3, "d": 4, "e": 5})
        body.get("a")
        body["b"]
        _ = "c" in body
        body.pop("d")
        body.setdefault("e", 0)
        body.get("absent")
        assert Body.asked == ["a", "b", "c", "d", "e", "absent"]
        assert Body.walked == []

    @pytest.mark.parametrize(
        "walk",
        [
            lambda body: list(body),
            lambda body: body.keys(),
            lambda body: body.items(),
            lambda body: body.values(),
            lambda body: body.copy(),
            lambda body: {**body},
        ],
        ids=["iter", "keys", "items", "values", "copy", "unpack"],
    )
    def test_reading_the_whole_body_is_noticed(
        self, walk: Callable[[Body], Any]
    ) -> None:
        Body.walked.clear()
        walk(Body({"a": 1}))
        assert Body.walked, "a read of the whole body was not noticed"

    def test_the_patch_reaches_a_handler_that_reads_through_a_helper(
        self, bodies: type[Body]
    ) -> None:
        app = Flask(__name__)

        def helper(data: dict[str, Any]) -> Any:
            return data.get("deep")

        @app.post("/x")
        def view() -> Any:
            data = request.get_json(silent=False)
            helper(data)
            return jsonify({"seen": "top" in data})

        response = app.test_client().post("/x", json={"top": 1, "deep": 2})
        assert response.status_code == 200
        assert bodies.asked == ["deep", "top"]

    def test_a_body_that_is_not_an_object_is_left_alone(
        self, bodies: type[Body]
    ) -> None:
        app = Flask(__name__)

        @app.post("/x")
        def view() -> Any:
            return jsonify({"kind": type(request.get_json(silent=False)).__name__})

        response = app.test_client().post("/x", json=[1, 2])
        assert response.get_json() == {"kind": "list"}
        assert bodies.asked == []


class TestTheCheckersUnderstandTheShapes:
    def test_snake_case_twin(self) -> None:
        assert snake("webEnabled") == "web_enabled"
        assert snake("autoRequestPermission") == "auto_request_permission"
        assert snake("barkUrlTemplate") == "bark_url_template"
        assert snake("enabled") == "enabled"
        assert snake("task_id") == "task_id"

    def test_names_in_backticks(self) -> None:
        text = (
            "keys ``task_id``, `feedback_text` (``user_input`` is old) and plain images"
        )
        assert names_in_backticks(text) == {"task_id", "feedback_text", "user_input"}
        assert names_in_backticks("a ``b-c`` and ``1x``") == set()

    def test_a_key_the_docs_lack_is_reported(self) -> None:
        assert unnamed({"a", "b"}, {"a"}, False) == {"b"}
        assert unnamed({"a"}, {"a", "b"}, False) == set()

    def test_the_snake_case_twin_is_accepted_only_for_a_route_with_two_spellings(
        self,
    ) -> None:
        assert unnamed({"web_enabled"}, {"webEnabled"}, True) == set()
        assert unnamed({"web_enabled"}, {"webEnabled"}, False) == {"web_enabled"}
        assert unnamed({"web_enable"}, {"webEnabled"}, True) == {"web_enable"}

    def test_a_documented_key_nobody_reads_is_reported(self) -> None:
        assert unread({"a", "b"}, {"a"}) == {"b"}
        assert unread({"a"}, {"a", "b"}) == set()

    def test_the_named_keys_of_a_route_with_a_form_and_a_json_body(self) -> None:
        spec = {
            "paths": {
                "/both": {
                    "post": {
                        "consumes": ["multipart/form-data", "application/json"],
                        "description": "JSON keys ``one`` and ``two``",
                        "parameters": [{"in": "formData", "name": "form_field"}],
                    }
                },
                "/json": {
                    "post": {
                        "consumes": ["application/json"],
                        "description": "mentions ``prose_only``",
                        "parameters": [
                            {
                                "in": "body",
                                "schema": {"properties": {"declared": {}}},
                            }
                        ],
                    }
                },
            }
        }
        assert named_json_keys(spec, "POST", "/both") == {"one", "two"}
        assert named_json_keys(spec, "POST", "/json") == {"declared"}

    def test_a_ref_is_followed(self) -> None:
        spec = {
            "definitions": {"Body": {"properties": {"x": {}, "y": {}}}},
            "paths": {
                "/p": {
                    "post": {
                        "parameters": [
                            {"in": "body", "schema": {"$ref": "#/definitions/Body"}}
                        ]
                    }
                }
            },
        }
        assert named_json_keys(spec, "POST", "/p") == {"x", "y"}


SNIPPET = """
def view():
    a = request.args.get("one")
    b = request.args["two"]
    c = "three" in request.args
    d = request.headers.get("Four")
    e = request.form.get("five", "")
    f = request.files["six"]
    g = request.args.get(name)
    h = other.args.get("seven")
    i = "eight" not in request.form
    j = request.args.getlist("nine")
    k = request.cookies.get("ten")
    return request.json
"""


class TestTheSourceScanUnderstandsTheShapes:
    def function(self, source: str) -> ast.FunctionDef:
        node = ast.parse(source).body[0]
        assert isinstance(node, ast.FunctionDef)
        return node

    def test_every_literal_read_is_found_and_nothing_else(self) -> None:
        assert reads_of(self.function(SNIPPET)) == {
            ("query", "one"),
            ("query", "two"),
            ("query", "three"),
            ("header", "Four"),
            ("formData", "five"),
            ("formData", "six"),
            ("formData", "eight"),
            ("query", "nine"),
        }

    def test_route_registration_reads_path_and_methods(self) -> None:
        def decorator(source: str) -> ast.expr:
            return self.function(f"{source}\ndef f(): pass").decorator_list[0]

        assert route_registration(
            decorator('@self.app.route("/api/a/<task_id>", methods=["POST", "GET"])')
        ) == (("POST", "GET"), "/api/a/{task_id}")
        assert route_registration(decorator('@app.route("/api/b")')) == (
            ("GET",),
            "/api/b",
        )
        assert route_registration(decorator('@app.route("/api/<int:n>/c")')) == (
            ("GET",),
            "/api/{n}/c",
        )
        assert route_registration(decorator("@staticmethod")) is None

    def test_documented_parameters_are_read_from_the_yaml(self) -> None:
        function = self.function(
            'def f():\n    """summary\n\n    ---\n    parameters:\n'
            "      - in: query\n        name: q\n        type: integer\n"
            "      - in: header\n        name: X-Thing\n        type: string\n"
            "      - in: path\n        name: task_id\n"
            "      - in: body\n        name: body\n"
            '    """\n'
        )
        assert documented_parameters(function) == [
            ("query", "q", "integer"),
            ("header", "X-Thing", "string"),
        ]
        assert documented_parameters(self.function("def f():\n    '''plain'''")) == []

    def test_a_json_reader_is_found_by_name_or_attribute(self) -> None:
        assert calls_a_json_reader(self.function("def f():\n    require_json_object()"))
        assert calls_a_json_reader(self.function("def f():\n    request.get_json()"))
        assert not calls_a_json_reader(
            self.function("def f():\n    request.form.get('a')")
        )
