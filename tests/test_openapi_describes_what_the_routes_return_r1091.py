"""R1091: the response a route documents is the response it gives, and the request it documents is the request the product sends.

The OpenAPI schemas live in the docstrings of the routes, and they are the only description the REST
API has: Swagger UI (``AI_AGENT_ENABLE_SWAGGER=1``) renders them and a generated client reads them.
The suites of the schemas (R392, R398, R404, R412, R418, R426) check how a schema is *written*: every
property has a type and a description. None of them asks whether the schema is *true*. Four routes
answered with fields their schema did not know:

* ``GET /api/config`` returns 20 fields and the schema listed 8: ``language``, ``persistent``,
  ``remaining_time``, and, for a task of the queue, ``server_time``, ``deadline`` and the seven labels
  the agent can attach to a task (``feedback_placeholder``, ``header_label``, ``loop_id``,
  ``loop_objective``, ``loop_phase``, ``success_criteria``, ``iteration_label``);
* ``GET /api/system/sse-stats`` returned five counters (``heartbeat_total``, ``oversize_drops``,
  ``emit_by_type``, ``schema_validate_mode``, ``schema_violation_total``) its schema and its
  description did not list;
* ``GET /api/tasks`` had ``stats.max`` (the room of the queue) and ``GET
  /api/system/open-config-file/info`` had ``primary_path``, both undocumented.

The request side had the same hole: the MCP server sends seven keys to ``POST /api/tasks`` that the
request schema did not name, and the handler reads all seven. And the prose of ``/api/capabilities``
said that ``build_id`` "is the git short SHA when it can be had": it is the value of the environment
variable ``AIIA_BUILD_ID`` and nothing computes a SHA for it (the prose is checked by the docs, not here;
the schema is, below).

The rule, for every ``GET`` operation whose ``200`` schema declares ``properties``, on a real Web UI (the
Flask test client, the OpenAPI document the route serves at ``/apispec_1.json``):

* **no field is returned that the schema does not declare**, at any depth (an object inside an object,
  an object in an array);
* **no field is declared that is never returned**, unless its description says it is conditional (it
  appears only when something holds: ``仅在`` / ``才出现`` / "only when").

Every route is asked twice, because some fields exist only in one state: with an empty queue, and with
one task that carries every optional field. The answers are summed per object, so a field that exists
in either state counts. An array that is empty in both states says nothing about its items, and none is
declared missing.

The request side: every key the MCP server puts in the body of ``POST /api/tasks`` (read from the dict in
``server_feedback.py`` with ``ast``, so adding a key there is seen) is a property of the request schema.

Two things the first full run of the suite showed, and the rule that keeps them from coming back:

* ``GET /api/tasks/export`` had no schema for its JSON answer at all ("a snapshot file"), so nothing could be
  compared. ``completed_at`` was "documented" for ``GET /api/tasks``, which never returns it, and that
  satisfied R368 (every field of the task model is in the docstring of a task route) while the one route that
  does return it said nothing. The export has its schema now, ``completed_at`` is in it, and the list lost the
  field it never had; the scan covers the export from then on.
* ``enum: [off, warn, strict]`` is published as ``[false, "warn", "strict"]``: YAML 1.1 reads an unquoted
  ``off`` / ``on`` / ``yes`` / ``no`` as a boolean. Quote the word. A schema of ``type: string`` lists only
  strings in its ``enum``.
"""

from __future__ import annotations

import ast
from collections.abc import Iterator
from pathlib import Path
from typing import Any, NamedTuple

import pytest
from flask.testing import FlaskClient

from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI

REPO = Path(__file__).resolve().parent.parent
SERVER_FEEDBACK = REPO / "src" / "ai_intervention_agent" / "server_feedback.py"
LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}

# a description that says the field is not always there
CONDITIONAL = ("仅在", "才出现", "only when", "only if")

# every optional field of a task, as the MCP server sends them
LABELS = {
    "feedback_placeholder": "r1091 placeholder",
    "header_label": "r1091",
    "loop_id": "r1091-loop",
    "loop_objective": "check the schemas",
    "loop_phase": "verify",
    "success_criteria": "every route answers as documented",
    "iteration_label": "iter-1",
}


def resolve(spec: dict[str, Any], schema: Any) -> dict[str, Any]:
    """The schema a ``$ref`` points at (the schema itself when it is not one)."""
    if isinstance(schema, dict) and "$ref" in schema:
        name = str(schema["$ref"]).rsplit("/", 1)[-1]
        return resolve(spec, spec.get("definitions", {}).get(name, {}))
    return schema if isinstance(schema, dict) else {}


def is_conditional(schema: dict[str, Any]) -> bool:
    description = str(schema.get("description", "")).lower()
    return any(marker in description for marker in CONDITIONAL)


class Walk:
    """What the answers have, against what the schema declares, summed per object."""

    def __init__(self, spec: dict[str, Any]) -> None:
        self.spec = spec
        self.declared: dict[str, set[str]] = {}
        self.conditional: dict[str, set[str]] = {}
        self.returned: dict[str, set[str]] = {}

    def add(self, where: str, schema: Any, value: Any) -> None:
        schema = resolve(self.spec, schema)
        properties = schema.get("properties")
        if isinstance(properties, dict) and isinstance(value, dict):
            self.declared.setdefault(where, set()).update(properties)
            self.returned.setdefault(where, set()).update(value)
            for key, sub in properties.items():
                if is_conditional(resolve(self.spec, sub)):
                    self.conditional.setdefault(where, set()).add(key)
            for key in properties.keys() & value.keys():
                self.add(f"{where}.{key}", properties[key], value[key])
        elif schema.get("type") == "array" and isinstance(value, list):
            for item in value:
                self.add(f"{where}[]", schema.get("items"), item)

    def undocumented(self) -> dict[str, list[str]]:
        """``{object: the fields it returned that its schema does not declare}``."""
        found = {
            where: sorted(self.returned[where] - self.declared[where])
            for where in self.declared
        }
        return {where: keys for where, keys in found.items() if keys}

    def unreturned(self) -> dict[str, list[str]]:
        """``{object: the declared fields it never returned and did not call conditional}``."""
        found = {
            where: sorted(
                self.declared[where]
                - self.returned[where]
                - self.conditional.get(where, set())
            )
            for where in self.declared
        }
        return {where: keys for where, keys in found.items() if keys}


class Scan(NamedTuple):
    walk: Walk
    operations: (
        int  # GET operations that declare properties and answered 200 with an object
    )
    skipped: list[str]


def json_get_operations(spec: dict[str, Any]) -> list[tuple[str, dict[str, Any]]]:
    """``(path, schema)`` of every GET operation whose ``200`` response declares ``properties``."""
    found = []
    for path, operations in sorted(spec["paths"].items()):
        get = operations.get("get")
        if not isinstance(get, dict):
            continue
        schema = resolve(
            spec, (get.get("responses", {}).get("200") or {}).get("schema")
        )
        if schema.get("properties"):
            found.append((path, schema))
    return found


def mcp_task_payload_keys() -> set[str]:
    """The keys of the body the MCP server posts to ``/api/tasks``, from its source."""
    tree = ast.parse(SERVER_FEEDBACK.read_text(encoding="utf-8"))
    keys: set[str] = set()
    for node in ast.walk(tree):
        if (
            isinstance(node, ast.AnnAssign)
            and isinstance(node.target, ast.Name)
            and node.target.id == "task_payload"
            and isinstance(node.value, ast.Dict)
        ):
            keys.update(
                key.value
                for key in node.value.keys
                if isinstance(key, ast.Constant) and isinstance(key.value, str)
            )
        elif isinstance(node, ast.Assign):
            for target in node.targets:
                if (
                    isinstance(target, ast.Subscript)
                    and isinstance(target.value, ast.Name)
                    and target.value.id == "task_payload"
                    and isinstance(target.slice, ast.Constant)
                    and isinstance(target.slice.value, str)
                ):
                    keys.add(target.slice.value)
    return keys


def string_enums_with_other_values(spec: Any) -> list[str]:
    """Where a schema of ``type: string`` lists an ``enum`` value that is not a string."""
    found: list[str] = []

    def walk(node: Any, where: str) -> None:
        if isinstance(node, dict):
            kinds = node.get("type")
            values = node.get("enum")
            if isinstance(values, list) and "string" in (
                kinds if isinstance(kinds, list) else [kinds]
            ):
                other = [value for value in values if not isinstance(value, str)]
                if other:
                    found.append(f"{where or '/'}: enum {values!r} holds {other!r}")
            for key, child in node.items():
                walk(child, f"{where}/{key}")
        elif isinstance(node, list):
            for index, child in enumerate(node):
                walk(child, f"{where}[{index}]")

    walk(spec, "")
    return found


def count_string_enums(spec: Any) -> int:
    if isinstance(spec, dict):
        kinds = spec.get("type")
        own = int(
            isinstance(spec.get("enum"), list)
            and "string" in (kinds if isinstance(kinds, list) else [kinds])
        )
        return own + sum(count_string_enums(child) for child in spec.values())
    if isinstance(spec, list):
        return sum(count_string_enums(child) for child in spec)
    return 0


def request_properties(spec: dict[str, Any], path: str, method: str) -> set[str]:
    """The properties of the body schema of an operation."""
    operation = spec["paths"][path][method]
    for parameter in operation.get("parameters", []):
        if parameter.get("in") == "body":
            return set(resolve(spec, parameter.get("schema")).get("properties", {}))
    return set()


@pytest.fixture
def client() -> Iterator[FlaskClient]:
    with pytest.MonkeyPatch.context() as patch:
        patch.setenv("AI_AGENT_ENABLE_SWAGGER", "1")
        instance = WebFeedbackUI(prompt="", auto_resubmit_timeout=0, port=19869)
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    queue = get_task_queue()
    queue.clear_all_tasks()
    try:
        yield instance.app.test_client()
    finally:
        queue.clear_all_tasks()


def spec_of(client: FlaskClient) -> dict[str, Any]:
    response = client.get("/apispec_1.json", environ_base=LOOPBACK)
    assert response.status_code == 200
    spec = response.get_json()
    assert isinstance(spec, dict)
    return spec


def ask_every_route(client: FlaskClient, spec: dict[str, Any]) -> Scan:
    """Ask every documented GET route with an empty queue and with one full task, and sum the answers."""
    walk = Walk(spec)
    answered: set[str] = set()
    skipped: list[str] = []
    operations = json_get_operations(spec)
    task_id = "r1091-task"

    def ask(task: str | None) -> None:
        for path, schema in operations:
            if "{task_id}" in path and task is None:
                continue
            url = path.replace("{task_id}", task or "")
            response = client.get(url, environ_base=LOOPBACK)
            body = response.get_json(silent=True)
            if response.status_code != 200 or not isinstance(body, dict):
                skipped.append(f"{url} -> {response.status_code}")
                continue
            answered.add(path)
            walk.add(f"GET {path}", schema, body)

    ask(None)
    created = client.post(
        "/api/tasks",
        json={
            "task_id": task_id,
            "prompt": "r1091 prompt",
            "predefined_options": ["A", "B"],
            "auto_resubmit_timeout": 240,
            **LABELS,
        },
        environ_base=LOOPBACK,
    )
    assert created.status_code == 200, created.get_data(as_text=True)
    ask(task_id)
    return Scan(walk, len(answered), skipped)


@pytest.fixture
def scan(client: FlaskClient) -> Scan:
    return ask_every_route(client, spec_of(client))


class TestEveryGetRouteAnswersAsItsSchemaSays:
    def test_no_route_returns_a_field_its_schema_does_not_declare(
        self, scan: Scan
    ) -> None:
        assert scan.walk.undocumented() == {}, (
            "a route returned a field that the OpenAPI schema in its docstring does not "
            "declare; add the property (type, description) to that docstring"
        )

    def test_no_schema_declares_a_field_the_route_never_returns(
        self, scan: Scan
    ) -> None:
        assert scan.walk.unreturned() == {}, (
            "a schema declares a field that the route never returned, with an empty queue "
            "or with a full task; remove it, or say in its description that it appears "
            "only when something holds (仅在 ... 时出现)"
        )

    def test_the_scan_is_not_empty(self, scan: Scan) -> None:
        assert scan.operations >= 14, scan.skipped
        assert len(scan.walk.declared) >= 20
        assert sum(len(keys) for keys in scan.walk.declared.values()) >= 120

    def test_the_export_is_part_of_the_scan(self, scan: Scan) -> None:
        """The route that returns ``completed_at`` has a schema, and the scan reads its tasks."""
        declared = scan.walk.declared
        assert "GET /api/tasks/export" in declared, sorted(declared)
        assert "completed_at" in declared["GET /api/tasks/export.tasks[]"]
        assert "completed_at" not in declared["GET /api/tasks.tasks[]"]

    def test_the_task_of_the_queue_shows_every_label_in_config(
        self, client: FlaskClient
    ) -> None:
        """The state the second round of questions needs: the labels reach ``/api/config``."""
        spec = spec_of(client)
        ask_every_route(client, spec)
        body = client.get("/api/config", environ_base=LOOPBACK).get_json()
        for key, value in LABELS.items():
            assert body[key] == value


class TestNoEnumIsAYamlBoolean:
    def test_a_string_enum_lists_only_strings(self, client: FlaskClient) -> None:
        spec = spec_of(client)
        assert string_enums_with_other_values(spec) == [], (
            "YAML 1.1 reads an unquoted off / on / yes / no as a boolean, so the enum is "
            "published with false / true in it; quote the word in the docstring"
        )

    def test_the_scan_sees_the_enums(self, client: FlaskClient) -> None:
        assert count_string_enums(spec_of(client)) >= 20

    def test_a_boolean_in_a_string_enum_is_found(self) -> None:
        spec = {
            "a": {"type": "string", "enum": [False, "warn", "strict"]},
            "b": [{"type": ["string", "null"], "enum": ["x", 1]}],
            "c": {"type": "boolean", "enum": [False]},
            "d": {"type": "string", "enum": ["off", "on"]},
        }
        found = string_enums_with_other_values(spec)
        assert [item.split(":")[0] for item in found] == ["/a", "/b[0]"]
        assert count_string_enums(spec) == 3


class TestTheWalkCompares:
    SPEC: dict[str, Any] = {
        "definitions": {
            "Item": {
                "type": "object",
                "properties": {"name": {"type": "string"}},
            }
        }
    }

    def schema(self, **properties: Any) -> dict[str, Any]:
        return {"type": "object", "properties": properties}

    def test_a_returned_field_that_is_not_declared_is_found(self) -> None:
        walk = Walk(self.SPEC)
        walk.add("GET /x", self.schema(a={"type": "string"}), {"a": "1", "b": 2})
        assert walk.undocumented() == {"GET /x": ["b"]}
        assert walk.unreturned() == {}

    def test_a_declared_field_that_is_not_returned_is_found(self) -> None:
        walk = Walk(self.SPEC)
        walk.add(
            "GET /x",
            self.schema(a={"type": "string"}, b={"type": "string"}),
            {"a": "1"},
        )
        assert walk.unreturned() == {"GET /x": ["b"]}
        assert walk.undocumented() == {}

    def test_a_conditional_field_may_be_missing(self) -> None:
        walk = Walk(self.SPEC)
        walk.add(
            "GET /x",
            self.schema(
                a={"type": "string"},
                b={"type": "string", "description": "仅在出错时出现"},
                c={"type": "string", "description": "Only when set."},
            ),
            {"a": "1"},
        )
        assert walk.unreturned() == {}

    def test_the_union_over_two_answers_counts(self) -> None:
        walk = Walk(self.SPEC)
        schema = self.schema(a={"type": "string"}, b={"type": "string"})
        walk.add("GET /x", schema, {"a": "1"})
        walk.add("GET /x", schema, {"b": "2"})
        assert walk.unreturned() == {}
        assert walk.undocumented() == {}

    def test_a_nested_object_and_the_items_of_an_array_are_walked(self) -> None:
        walk = Walk(self.SPEC)
        schema = self.schema(
            inner=self.schema(x={"type": "integer"}),
            items={"type": "array", "items": {"$ref": "#/definitions/Item"}},
        )
        walk.add(
            "GET /x",
            schema,
            {"inner": {"x": 1, "y": 2}, "items": [{"name": "n", "extra": 1}]},
        )
        assert walk.undocumented() == {
            "GET /x.inner": ["y"],
            "GET /x.items[]": ["extra"],
        }

    def test_an_array_that_is_empty_says_nothing_about_its_items(self) -> None:
        walk = Walk(self.SPEC)
        schema = self.schema(
            items={"type": "array", "items": {"$ref": "#/definitions/Item"}}
        )
        walk.add("GET /x", schema, {"items": []})
        assert walk.undocumented() == {}
        assert walk.unreturned() == {}
        assert "GET /x.items[]" not in walk.declared

    def test_a_null_object_is_not_walked(self) -> None:
        walk = Walk(self.SPEC)
        schema = self.schema(inner=self.schema(x={"type": "integer"}))
        walk.add("GET /x", schema, {"inner": None})
        assert walk.unreturned() == {}


class TestTheRequestTheProductSendsIsDocumented:
    def test_the_mcp_server_sends_the_keys_the_scan_reads(self) -> None:
        keys = mcp_task_payload_keys()
        assert {"task_id", "prompt", "predefined_options", "loop_id"} <= keys
        assert "prompt_images" in keys  # added with a subscript assignment

    def test_every_key_the_mcp_server_sends_is_a_property_of_the_request_schema(
        self, client: FlaskClient
    ) -> None:
        documented = request_properties(spec_of(client), "/api/tasks", "post")
        unknown = sorted(mcp_task_payload_keys() - documented)
        assert unknown == [], (
            "the MCP server sends keys that the request schema of POST /api/tasks does not "
            "declare; add them to the docstring of create_task"
        )

    def test_the_labels_of_the_scan_are_the_labels_the_server_sends(self) -> None:
        sent = mcp_task_payload_keys() - {
            "task_id",
            "prompt",
            "predefined_options",
            "predefined_options_defaults",
            "prompt_images",
        }
        assert set(LABELS) == sent
