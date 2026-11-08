"""R1085: what the docs and the descriptions of the diagnostics surface say is what exists.

Two sets of statements had stopped being true.

1. ``docs/mcp_tools.md`` and its zh-CN twin described ``aiia://server/info`` with a ``task_queue``
   of "initialized + size + pending".  R989 (the user's 20A) replaced that block by ``held_by``
   and the counts ``total`` / ``pending`` / ``active``; the docs were not touched.  Five blocks
   (``build``, ``process``, ``interactive_feedback``, ``sse_bus``, ``recent_logs``) were never in
   them, and the description the resource gives to MCP clients named only some of its keys.

2. The OpenAPI text of ``GET /api/system/sse-stats`` said it serves the VS Code status bar and a
   Web UI status panel, and that of ``GET /api/system/recent-logs`` said a "PWA / VS Code status
   panel" can pull the log through it.  No page, panel or extension of this project calls either
   (the activity panel that did was removed by feat-remove-test).  The caller they have is the MCP
   server: ``aiia://server/info`` takes its ``sse_bus`` and the Web UI's part of ``recent_logs``
   from them.

What the tests pin:

* the table in each language lists exactly the top-level keys of the resource's answer, both
  languages list the same keys, and the keys the table names inside a block are the keys that block
  has (exactly, for the blocks whose shape is fixed; as a subset for ``sse_bus``, whose counters it
  leaves to the endpoint).  The answer is the real one: a Web UI behind the Flask test client
  answers the resource's own requests, in three states (the Web UI not running, running, running
  and answering from the one-second cache);
* the description the resource gives to MCP clients names every top-level key;
* the resource really asks the Web UI for both endpoints, and no client file (the page's scripts and
  templates, the panel's and the extension host's sources) names either of them; while that holds,
  the OpenAPI text of both says the project's own clients do not call them, and it says the
  resource does; the first client that calls one has to change the text and this test together;
* the scanners' own cases, so that they cannot go quiet.
"""

from __future__ import annotations

import asyncio
import inspect
import re
import sys
from collections.abc import Iterator
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import patch
from urllib.parse import urlsplit

import pytest
import yaml
from flask.testing import FlaskClient

import ai_intervention_agent.server as server
import ai_intervention_agent.task_queue_singleton as tq_singleton
from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI

ROOT = Path(__file__).resolve().parent.parent
PACKAGE = ROOT / "src" / "ai_intervention_agent"
LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}

DOCS = {
    "docs/mcp_tools.md": "#### Server self-info resource",
    "docs/mcp_tools.zh-CN.md": "#### Server 自检 resource",
}
IDENTIFIER = re.compile(r"`([a-z][a-z0-9_]*)`")
# The blocks whose keys are all the same in every answer (a block that failed says so in an
# ``error`` key instead; that is not an answer this test asks for).
FIXED_BLOCKS = frozenset(
    {
        "build",
        "runtime",
        "process",
        "fastmcp",
        "web_ui",
        "task_queue",
        "interactive_feedback",
        "recent_logs",
    }
)
SERVER_INFO_URI = "aiia://server/info"
DIAGNOSTIC_ENDPOINTS = ("/api/system/sse-stats", "/api/system/recent-logs")
NOT_CALLED = "不调用它"


# --------------------------------------------------------------------------- the scanners


def table_rows(markdown: str, heading: str) -> list[tuple[list[str], list[str]]]:
    """``(names in backticks of the first cell, of the second cell)`` of each table row under
    ``heading`` (up to the next ``####``).  Only a lower-case identifier counts as a name: a
    backticked URL or a command in a cell is prose."""
    section = markdown.split(heading, 1)[1].split("\n#### ", 1)[0]
    rows: list[tuple[list[str], list[str]]] = []
    for line in section.splitlines():
        if not line.startswith("| `"):
            continue
        first, second = (cell.strip() for cell in line.strip().strip("|").split("|", 1))
        rows.append((IDENTIFIER.findall(first), IDENTIFIER.findall(second)))
    return rows


def client_files(root: Path) -> list[Path]:
    """The files of the project's own clients: the page's scripts and templates, the panel's and
    the extension host's sources (the minified copies say the same as their sources)."""
    sources = [
        path
        for path in (root / "src" / "ai_intervention_agent" / "static").rglob("*.js")
        if not path.name.endswith(".min.js")
    ]
    sources += (root / "src" / "ai_intervention_agent" / "templates").glob("*.html")
    for pattern in ("*.ts", "*.js"):
        sources += [
            path
            for path in (root / "packages" / "vscode").glob(pattern)
            if not path.name.endswith(".min.js")
        ]
    return sorted(sources)


def callers_of(endpoint: str, root: Path) -> list[str]:
    """The client files, relative to ``root``, whose text names ``endpoint``."""
    return [
        str(path.relative_to(root))
        for path in client_files(root)
        if endpoint in path.read_text(encoding="utf-8")
    ]


def description_of(app: Any, path: str) -> str:
    """The ``description`` of the OpenAPI text (the YAML after the ``---``) of the view of ``path``."""
    for rule in app.url_map.iter_rules():
        if rule.rule == path:
            doc = inspect.getdoc(app.view_functions[rule.endpoint]) or ""
            spec = (
                (yaml.safe_load(doc.split("---", 1)[1]) or {}) if "---" in doc else {}
            )
            return str(spec.get("description", ""))
    raise AssertionError(f"no route {path}")


# --------------------------------------------------------------------------- the real answer


class Bridge:
    """What the resource asks (``httpx.get`` and the HTTP session), answered by the Flask test
    client of a Web UI; the paths it was asked for are kept."""

    def __init__(self, client: FlaskClient) -> None:
        self.client = client
        self.paths: list[str] = []

    def get(self, url: str, **_kwargs: Any) -> Any:
        parts = urlsplit(url)
        path = parts.path + (f"?{parts.query}" if parts.query else "")
        self.paths.append(path)
        response = self.client.get(path, environ_base=LOOPBACK)
        return SimpleNamespace(status_code=response.status_code, json=response.get_json)


@pytest.fixture
def client() -> Iterator[FlaskClient]:
    instance = WebFeedbackUI(prompt="", auto_resubmit_timeout=0, port=19868)
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    queue = get_task_queue()
    queue.clear_all_tasks()
    try:
        yield instance.app.test_client()
    finally:
        queue.clear_all_tasks()


def real_answers(client: FlaskClient) -> tuple[list[dict[str, Any]], Bridge]:
    """The answer of ``aiia://server/info`` with the Web UI not running, running, and running a
    second time inside the one-second cache; and what the resource asked the Web UI for."""
    bridge = Bridge(client)
    server.reset_sse_stats_cache_for_testing()
    server.reset_recent_logs_cache_for_testing()
    answers: list[dict[str, Any]] = []
    try:
        with (
            patch.object(tq_singleton, "_global_task_queue", None),
            patch.object(server, "create_http_session", return_value=bridge),
            patch.object(server, "_SSE_STATS_CACHE_TTL_S", 3600.0),
            patch.object(server, "_RECENT_LOGS_CACHE_TTL_S", 3600.0),
            patch("httpx.get", side_effect=lambda url, **kwargs: bridge.get(url)),
        ):
            for running in (False, True, True):
                with patch.object(
                    server, "is_web_service_running", return_value=running
                ):
                    answers.append(dict(server.server_info_resource()))
    finally:
        server.reset_sse_stats_cache_for_testing()
        server.reset_recent_logs_cache_for_testing()
    return answers, bridge


def nested_keys(answers: list[dict[str, Any]]) -> dict[str, set[str]]:
    """``{block: the keys it has in any of the answers}`` for every top-level key that holds an
    object."""
    found: dict[str, set[str]] = {}
    for answer in answers:
        for block, value in answer.items():
            if isinstance(value, dict):
                found.setdefault(block, set()).update(value)
    return found


# --------------------------------------------------------------------------- the docs


@pytest.mark.skipif(
    sys.platform == "win32", reason="the process block reads the resource module"
)
class TestTheDocsSayWhatTheResourceAnswers:
    @pytest.mark.parametrize("doc", DOCS)
    def test_the_table_lists_exactly_the_top_level_keys(
        self, client: FlaskClient, doc: str
    ) -> None:
        answers, _bridge = real_answers(client)
        real = set(answers[0])
        assert all(set(answer) == real for answer in answers), (
            "the top-level keys differ between the states, so the table cannot be held "
            "to one list"
        )
        rows = table_rows((ROOT / doc).read_text(encoding="utf-8"), DOCS[doc])
        listed = [key for keys, _nested in rows for key in keys]
        assert len(listed) == len(set(listed)), (
            f"{doc}: a key is listed twice: {listed}"
        )
        documented = set(listed)
        assert documented == real, (
            f"{doc} lists {sorted(documented)}; the resource answers {sorted(real)}.  "
            f"Missing from the doc: {sorted(real - documented)}; "
            f"named in the doc but not answered: {sorted(documented - real)}"
        )

    @pytest.mark.parametrize("doc", DOCS)
    def test_the_keys_named_inside_a_block_are_the_keys_the_block_has(
        self, client: FlaskClient, doc: str
    ) -> None:
        answers, _bridge = real_answers(client)
        real = nested_keys(answers)
        rows = table_rows((ROOT / doc).read_text(encoding="utf-8"), DOCS[doc])
        has_row = {keys[0] for keys, _nested in rows if len(keys) == 1}
        assert has_row >= FIXED_BLOCKS, (
            f"{doc}: no row for {sorted(FIXED_BLOCKS - has_row)}, so their keys are not checked"
        )
        for keys, nested in rows:
            if len(keys) != 1:
                assert nested == [], (
                    f"{doc}: {keys} are plain values, they have no keys"
                )
                continue
            block = keys[0]
            if block in FIXED_BLOCKS:
                assert set(nested) == real[block], (
                    f"{doc}: `{block}` names {sorted(nested)}; the block answers "
                    f"{sorted(real[block])}"
                )
            else:
                assert set(nested) <= real.get(block, set()), (
                    f"{doc}: `{block}` names {sorted(set(nested) - real.get(block, set()))}, "
                    f"which the block does not have (it has {sorted(real.get(block, set()))})"
                )

    @pytest.mark.parametrize("doc", DOCS)
    def test_the_loose_block_still_names_some_of_its_keys(self, doc: str) -> None:
        """The subset check above passes for an emptied cell; the fixed blocks are held by equality."""
        rows = table_rows((ROOT / doc).read_text(encoding="utf-8"), DOCS[doc])
        by_block = {keys[0]: nested for keys, nested in rows if len(keys) == 1}
        loose = set(by_block) - FIXED_BLOCKS - {"error_stats", "middleware"}
        assert loose == {"sse_bus"}, (
            f"{doc}: the blocks held loosely are {sorted(loose)}"
        )
        assert by_block["sse_bus"], f"{doc}: `sse_bus` names none of its keys"

    def test_both_languages_document_the_same_keys(self) -> None:
        """The same keys in each row (the order of the rows is each language's own)."""
        tables = {
            doc: {
                tuple(keys): sorted(nested)
                for keys, nested in table_rows(
                    (ROOT / doc).read_text(encoding="utf-8"), heading
                )
            }
            for doc, heading in DOCS.items()
        }
        english, chinese = tables.values()
        assert english == chinese, "the two tables differ in the keys they name"


@pytest.mark.skipif(
    sys.platform == "win32", reason="the process block reads the resource module"
)
class TestTheResourceDescriptionNamesTheKeys:
    def test_every_top_level_key_is_named(self, client: FlaskClient) -> None:
        answers, _bridge = real_answers(client)
        resource = asyncio.run(server.mcp.get_resource(SERVER_INFO_URI))
        assert resource is not None
        description = resource.description or ""
        missing = [
            key for key in answers[0] if not re.search(rf"\b{key}\b", description)
        ]
        assert missing == [], (
            f"the description of {SERVER_INFO_URI} does not name {missing}: {description!r}"
        )


# --------------------------------------------------------------------------- the endpoints


class TestTheDiagnosticEndpointsAreForTheServerAndOutsideTools:
    @pytest.mark.parametrize("endpoint", DIAGNOSTIC_ENDPOINTS)
    def test_no_client_of_this_project_names_it(self, endpoint: str) -> None:
        assert callers_of(endpoint, ROOT) == [], (
            f"a client now calls {endpoint}: change its OpenAPI text (the one that says the "
            f"project's own clients do not call it) and DIAGNOSTIC_ENDPOINTS in this test together"
        )

    @pytest.mark.skipif(
        sys.platform == "win32", reason="the process block reads the resource module"
    )
    def test_the_resource_asks_the_web_ui_for_both(self, client: FlaskClient) -> None:
        _answers, bridge = real_answers(client)
        for endpoint in DIAGNOSTIC_ENDPOINTS:
            assert any(path.startswith(endpoint) for path in bridge.paths), (
                f"the resource never asked for {endpoint}; asked for {bridge.paths}"
            )

    @pytest.mark.parametrize("endpoint", DIAGNOSTIC_ENDPOINTS)
    def test_the_openapi_text_says_who_calls_it(self, endpoint: str) -> None:
        instance = WebFeedbackUI(prompt="", auto_resubmit_timeout=0, port=19868)
        text = description_of(instance.app, endpoint)
        assert SERVER_INFO_URI in text, (
            f"{endpoint}: the text does not name the resource"
        )
        if callers_of(endpoint, ROOT):
            assert NOT_CALLED not in text
        else:
            assert NOT_CALLED in text, (
                f"{endpoint}: no client of this project calls it, and the text no longer says so"
            )


# --------------------------------------------------------------------------- the scanners


class TestTheScannersFindWhatIsThere:
    def test_table_rows_reads_names_in_backticks_of_each_cell(self) -> None:
        markdown = "\n".join(
            [
                "intro",
                "#### The section",
                "",
                "| Key | What it holds |",
                "| --- | --- |",
                "| `a`, `b` | plain, with `GET /x` and `Not_An_Identifier` |",
                '| `block` | `one`, `two`, "value" |',
                "#### The next section",
                "| `late` | `row` |",
            ]
        )
        assert table_rows(markdown, "#### The section") == [
            (["a", "b"], []),
            (["block"], ["one", "two"]),
        ]

    def test_table_rows_keeps_a_pipe_inside_the_second_cell(self) -> None:
        rows = table_rows("#### S\n| `k` | `x` | `y` |", "#### S")
        assert rows == [(["k"], ["x", "y"])]

    def test_client_files_leave_out_minified_copies_and_vendored_folders(
        self, tmp_path: Path
    ) -> None:
        static = tmp_path / "src" / "ai_intervention_agent" / "static" / "js"
        static.mkdir(parents=True)
        (static / "app.js").write_text("a", encoding="utf-8")
        (static / "app.min.js").write_text("a", encoding="utf-8")
        (static / "app.js.gz").write_text("a", encoding="utf-8")
        templates = tmp_path / "src" / "ai_intervention_agent" / "templates"
        templates.mkdir(parents=True)
        (templates / "web_ui.html").write_text("h", encoding="utf-8")
        panel = tmp_path / "packages" / "vscode"
        (panel / "node_modules" / "dep").mkdir(parents=True)
        (panel / "extension.ts").write_text("e", encoding="utf-8")
        (panel / "webview-ui.js").write_text("w", encoding="utf-8")
        (panel / "marked.min.js").write_text("m", encoding="utf-8")
        (panel / "node_modules" / "dep" / "index.js").write_text("d", encoding="utf-8")
        found = [str(p.relative_to(tmp_path)) for p in client_files(tmp_path)]
        assert found == [
            "packages/vscode/extension.ts",
            "packages/vscode/webview-ui.js",
            "src/ai_intervention_agent/static/js/app.js",
            "src/ai_intervention_agent/templates/web_ui.html",
        ]

    def test_callers_of_finds_the_file_that_names_the_endpoint(
        self, tmp_path: Path
    ) -> None:
        static = tmp_path / "src" / "ai_intervention_agent" / "static" / "js"
        static.mkdir(parents=True)
        (static / "app.js").write_text(
            "fetch('/api/system/sse-stats')", encoding="utf-8"
        )
        (static / "other.js").write_text(
            "fetch('/api/system/health')", encoding="utf-8"
        )
        panel = tmp_path / "packages" / "vscode"
        panel.mkdir(parents=True)
        (panel / "extension.ts").write_text("'/api/system/sse-stats'", encoding="utf-8")
        assert callers_of("/api/system/sse-stats", tmp_path) == [
            "packages/vscode/extension.ts",
            "src/ai_intervention_agent/static/js/app.js",
        ]
        assert callers_of("/api/system/recent-logs", tmp_path) == []

    def test_description_of_reads_the_yaml_after_the_dashes(self) -> None:
        def documented_view() -> None:
            """Summary.

            ---
            description: |
                first line
                second line
            """

        def plain_view() -> None:
            """Only a summary, no OpenAPI section."""

        app = SimpleNamespace(
            url_map=SimpleNamespace(
                iter_rules=lambda: [
                    SimpleNamespace(rule="/api/x", endpoint="x"),
                    SimpleNamespace(rule="/api/y", endpoint="y"),
                ]
            ),
            view_functions={"x": documented_view, "y": plain_view},
        )
        assert description_of(app, "/api/x") == "first line\nsecond line"
        assert description_of(app, "/api/y") == ""
        with pytest.raises(AssertionError):
            description_of(app, "/api/missing")
