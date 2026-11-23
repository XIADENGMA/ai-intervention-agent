"""The MCP server shows the API token to a Web UI that is not on this computer, and to no other.

The hooks read the token for each request. A real Web UI (Flask, through ``httpx.WSGITransport``)
answers the integration tests.
"""

from __future__ import annotations

import ast
import asyncio
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import httpx
import pytest

import ai_intervention_agent.config_manager as config_manager_module
import ai_intervention_agent.server as server
import ai_intervention_agent.service_manager as service_manager
from ai_intervention_agent.server_config import WebUIConfig
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_auth import (
    TOKEN_HEADER,
    add_token_to_request,
    add_token_to_request_async,
    token_header_for_host,
)
from ai_intervention_agent.web_ui_lease_keeper import _web_ui_client

_REAL_CLIENT_SEND = httpx.Client.send
_REAL_ASYNC_CLIENT_SEND = httpx.AsyncClient.send

TOKEN = "mcp-token-0123456789-abcdefghi"
NEW_TOKEN = "new-token-0123456789-abcdefghi"
LAN = "192.168.10.6"
PORT = 19194


class Settings:
    """The configuration manager with a token that a test sets. It gives the rest to the real one."""

    def __init__(self, real: Any, token: str = TOKEN) -> None:
        self._real = real
        self.token = token

    def get_network_security_config(self) -> dict[str, str]:
        return {"api_token": self.token}

    def __getattr__(self, name: str) -> Any:
        return getattr(self._real, name)


@pytest.fixture
def settings(monkeypatch: pytest.MonkeyPatch) -> Settings:
    settings = Settings(config_manager_module.get_config())
    monkeypatch.setattr(config_manager_module, "get_config", lambda: settings)
    return settings


def header_after_hook(url: str) -> str | None:
    request = httpx.Request("GET", url)
    add_token_to_request(request)
    return request.headers.get(TOKEN_HEADER)


class TestTheHook:
    @pytest.mark.parametrize(
        "url",
        [
            f"http://{LAN}:8080/api/tasks",
            "http://10.0.0.5:8080/api/tasks",
            "http://ai.local:8080/api/tasks",
            "http://example.com/api/tasks",
            "https://example.com:8443/api/tasks",
            "http://[fe80::1]:8080/api/tasks",
        ],
    )
    def test_a_web_ui_that_is_not_on_this_computer_gets_the_token(
        self, settings: Settings, url: str
    ) -> None:
        assert header_after_hook(url) == TOKEN

    @pytest.mark.parametrize(
        "url",
        [
            "http://127.0.0.1:8080/api/tasks",
            "http://127.0.0.2:8080/api/tasks",
            "http://localhost:8080/api/tasks",
            "http://LOCALHOST:8080/api/tasks",
            "http://[::1]:8080/api/tasks",
            "http://0.0.0.0:8080/api/tasks",
            "http://[::]:8080/api/tasks",
        ],
    )
    def test_a_web_ui_on_this_computer_never_gets_it(
        self, settings: Settings, url: str
    ) -> None:
        assert header_after_hook(url) is None

    def test_without_a_token_the_request_is_left_alone(
        self, settings: Settings
    ) -> None:
        settings.token = ""

        assert header_after_hook(f"http://{LAN}:8080/api/tasks") is None

    def test_a_request_keeps_the_headers_it_had(self, settings: Settings) -> None:
        request = httpx.Request(
            "POST",
            f"http://{LAN}:8080/api/tasks",
            headers={"Content-Type": "application/json", "X-Other": "1"},
        )

        add_token_to_request(request)

        assert request.headers["Content-Type"] == "application/json"
        assert request.headers["X-Other"] == "1"
        assert request.headers[TOKEN_HEADER] == TOKEN

    def test_a_token_that_was_rotated_is_used_by_the_next_request(
        self, settings: Settings
    ) -> None:
        url = f"http://{LAN}:8080/api/tasks"
        assert header_after_hook(url) == TOKEN

        settings.token = NEW_TOKEN

        assert header_after_hook(url) == NEW_TOKEN

    def test_a_configuration_that_cannot_be_read_does_not_break_the_request(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        def broken() -> Settings:
            raise RuntimeError("no configuration today")

        monkeypatch.setattr(config_manager_module, "get_config", broken)

        assert header_after_hook(f"http://{LAN}:8080/api/tasks") is None

    def test_the_async_hook_does_the_same(self, settings: Settings) -> None:
        async def run(url: str) -> str | None:
            request = httpx.Request("GET", url)
            await add_token_to_request_async(request)
            return request.headers.get(TOKEN_HEADER)

        assert asyncio.run(run(f"http://{LAN}:8080/x")) == TOKEN
        assert asyncio.run(run("http://127.0.0.1:8080/x")) is None


class TestTheClientsOfTheMcpServer:
    @pytest.fixture(autouse=True)
    def fresh_clients(self) -> Iterator[None]:
        service_manager.cleanup_http_clients()
        yield
        service_manager.cleanup_http_clients()

    def config(self) -> WebUIConfig:
        return WebUIConfig(host=LAN, port=PORT)

    def test_the_sync_client_carries_the_hook(self) -> None:
        client = service_manager.get_sync_client(self.config())

        assert client.event_hooks["request"] == [add_token_to_request]

    def test_the_async_client_carries_the_hook(self) -> None:
        async def run() -> list[Any]:
            client = service_manager.get_async_client(self.config())
            return client.event_hooks["request"]

        assert asyncio.run(run()) == [add_token_to_request_async]

    def test_the_session_helper_gives_the_same_client(self) -> None:
        assert service_manager.create_http_session(
            self.config()
        ) is service_manager.get_sync_client(self.config())

    def test_the_lease_keeper_client_carries_the_hook(self) -> None:
        client = _web_ui_client()
        try:
            assert client.event_hooks["request"] == [add_token_to_request]
        finally:
            client.close()

    def test_the_client_that_closes_waiting_tasks_at_exit_carries_the_hook(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        import ai_intervention_agent.server_feedback as server_feedback

        made: list[dict[str, Any]] = []

        class Recorder:
            def __init__(self, **kwargs: Any) -> None:
                made.append(kwargs)

            def __enter__(self) -> Recorder:
                return self

            def __exit__(self, *exc: object) -> None:
                return None

            def post(self, *args: Any, **kwargs: Any) -> Any:
                return httpx.Response(200, json={})

        monkeypatch.setattr(httpx, "Client", Recorder)
        monkeypatch.setattr(
            server_feedback, "_retract_pushes_at_exit", lambda ids: None
        )
        monkeypatch.setitem(
            server_feedback._INFLIGHT_TASKS, "task-1", f"http://{LAN}:{PORT}"
        )

        server_feedback._close_inflight_tasks_sync()

        assert made
        assert made[0]["event_hooks"] == {"request": [add_token_to_request]}


def real_web_ui(monkeypatch: pytest.MonkeyPatch, settings: Settings) -> WebFeedbackUI:
    """A real Web UI on one LAN address. ``httpx`` may send through ``WSGITransport`` again."""
    monkeypatch.setattr(httpx.Client, "send", _REAL_CLIENT_SEND)
    monkeypatch.setattr(httpx.AsyncClient, "send", _REAL_ASYNC_CLIENT_SEND)
    ui = WebFeedbackUI(prompt="mcp", task_id="mcp", host=LAN, port=PORT)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    monkeypatch.setattr(ui, "_configured_api_token", lambda: settings.token)
    return ui


class TestAnMcpClientAndARealWebUI:
    """The MCP server reaches the Web UI that listens on one LAN address."""

    @pytest.fixture
    def web_ui(
        self, monkeypatch: pytest.MonkeyPatch, settings: Settings
    ) -> WebFeedbackUI:
        return real_web_ui(monkeypatch, settings)

    def client(self, ui: WebFeedbackUI, *, hooks: bool = True) -> httpx.Client:
        return httpx.Client(
            transport=httpx.WSGITransport(app=ui.app, remote_addr=LAN),
            base_url=f"http://{LAN}:{PORT}",
            event_hooks={"request": [add_token_to_request]} if hooks else {},
        )

    def test_the_client_with_the_hook_is_let_in(self, web_ui: WebFeedbackUI) -> None:
        with self.client(web_ui) as client:
            assert client.get("/api/tasks").status_code == 200

    def test_the_client_without_the_hook_is_refused(
        self, web_ui: WebFeedbackUI
    ) -> None:
        with self.client(web_ui, hooks=False) as client:
            response = client.get("/api/tasks")

        assert response.status_code == 401
        assert response.json()["error"] == "token_required"

    def test_the_client_makes_a_task_and_reads_it_back(
        self, web_ui: WebFeedbackUI
    ) -> None:
        with self.client(web_ui) as client:
            created = client.post(
                "/api/tasks",
                json={
                    "task_id": "mcp-task-1",
                    "prompt": "A question",
                    "predefined_options": [],
                    "auto_resubmit_timeout": 0,
                },
            )
            read = client.get("/api/tasks/mcp-task-1")
            closed = client.post("/api/tasks/mcp-task-1/close", json={})

        assert created.status_code in (200, 201)
        assert read.status_code == 200
        assert closed.status_code == 200

    def test_the_client_renews_its_lease_and_gives_it_back(
        self, web_ui: WebFeedbackUI
    ) -> None:
        with self.client(web_ui) as client:
            renewed = client.post("/api/lease", json={"holder": "holder-aaaa"})
            released = client.post("/api/lease/release", json={"holder": "holder-aaaa"})

        assert renewed.status_code == 200
        assert released.status_code == 200

    def test_the_client_follows_a_token_that_was_rotated(
        self, web_ui: WebFeedbackUI, settings: Settings
    ) -> None:
        with self.client(web_ui) as client:
            assert client.get("/api/tasks").status_code == 200

            settings.token = NEW_TOKEN

            assert client.get("/api/tasks").status_code == 200

    def test_a_web_ui_without_a_token_refuses_the_client_with_the_reason(
        self, web_ui: WebFeedbackUI, settings: Settings
    ) -> None:
        settings.token = ""

        with self.client(web_ui) as client:
            response = client.get("/api/tasks")

        assert response.status_code == 401
        assert response.json()["error"] == "token_not_configured"

    def test_the_health_check_needs_no_token(self, web_ui: WebFeedbackUI) -> None:
        with self.client(web_ui, hooks=False) as client:
            assert client.get("/api/health").status_code == 200


class TestTheHeaderOfAPlainCall:
    @pytest.mark.parametrize(
        "host", [LAN, "10.0.0.5", "ai.local", "[fe80::1]", "example.com"]
    )
    def test_a_web_ui_that_is_not_on_this_computer_gets_the_token(
        self, settings: Settings, host: str
    ) -> None:
        assert token_header_for_host(host) == {TOKEN_HEADER: TOKEN}

    @pytest.mark.parametrize(
        "host", ["127.0.0.1", "localhost", "::1", "[::1]", "0.0.0.0", "::", ""]
    )
    def test_a_web_ui_on_this_computer_never_gets_it(
        self, settings: Settings, host: str
    ) -> None:
        assert token_header_for_host(host) == {}

    def test_without_a_token_nothing_is_sent(self, settings: Settings) -> None:
        settings.token = ""

        assert token_header_for_host(LAN) == {}


def forget_the_caches(monkeypatch: pytest.MonkeyPatch) -> None:
    """The two fetches keep their last answer for one second. Start each test without it."""
    monkeypatch.setattr(server, "_sse_stats_cache", {})
    monkeypatch.setattr(server, "_sse_stats_cache_ts", 0.0)
    monkeypatch.setattr(server, "_recent_logs_cache", {})
    monkeypatch.setattr(server, "_recent_logs_cache_key", "")
    monkeypatch.setattr(server, "_recent_logs_cache_ts", 0.0)


class TestTheDiagnosticFetchesOfTheMcpServer:
    """The MCP server asks the Web UI for its event counters and its latest log lines."""

    @pytest.fixture(autouse=True)
    def fresh_caches(self, monkeypatch: pytest.MonkeyPatch) -> None:
        forget_the_caches(monkeypatch)

    @pytest.fixture
    def web_ui(
        self, monkeypatch: pytest.MonkeyPatch, settings: Settings
    ) -> WebFeedbackUI:
        ui = real_web_ui(monkeypatch, settings)

        def get(url: str, **kwargs: Any) -> httpx.Response:
            transport = httpx.WSGITransport(app=ui.app, remote_addr=LAN)
            with httpx.Client(transport=transport) as client:
                return client.get(url, headers=kwargs.get("headers"))

        monkeypatch.setattr(httpx, "get", get)
        return ui

    def test_a_web_ui_on_a_lan_address_gives_its_event_counters(
        self, web_ui: WebFeedbackUI
    ) -> None:
        result = server._fetch_sse_stats_cached(LAN, PORT)

        assert "error" not in result
        assert "emit_total" in result

    def test_a_web_ui_on_a_lan_address_gives_its_latest_log_lines(
        self, web_ui: WebFeedbackUI
    ) -> None:
        result = server._fetch_recent_logs_cached(LAN, PORT, limit=3)

        assert "error" not in result
        assert "entries" in result

    def test_a_web_ui_that_has_no_token_refuses_both(
        self, web_ui: WebFeedbackUI, settings: Settings
    ) -> None:
        settings.token = ""

        assert server._fetch_sse_stats_cached(LAN, PORT) == {
            "error": "sse-stats HTTP 401"
        }
        assert server._fetch_recent_logs_cached(LAN, PORT) == {
            "error": "recent-logs HTTP 401"
        }

    @pytest.mark.parametrize(
        ("host", "sent"),
        [
            ("127.0.0.1", {}),
            ("localhost", {}),
            ("0.0.0.0", {}),
            (LAN, {TOKEN_HEADER: TOKEN}),
        ],
    )
    def test_both_fetches_send_the_token_only_beyond_this_computer(
        self,
        monkeypatch: pytest.MonkeyPatch,
        settings: Settings,
        host: str,
        sent: dict[str, str],
    ) -> None:
        calls: list[dict[str, str]] = []

        def get(url: str, **kwargs: Any) -> httpx.Response:
            calls.append(dict(kwargs.get("headers") or {}))
            return httpx.Response(200, json={"success": True})

        monkeypatch.setattr(httpx, "get", get)

        server._fetch_sse_stats_cached(host, PORT)
        server._fetch_recent_logs_cached(host, PORT)

        assert calls == [sent, sent]


PACKAGE = Path(server.__file__).parent
SENDS_NOTHING_TO_THE_WEB_UI = {
    # Bark and the other push services are other programs. The token must not go to them.
    "notification_providers.py",
}
HTTPX_VERBS = {
    "get",
    "post",
    "put",
    "patch",
    "delete",
    "head",
    "options",
    "request",
    "stream",
}


def httpx_calls() -> list[tuple[str, int, str, ast.Call]]:
    """Every ``httpx.<name>(...)`` call in the package: file, line, name, the call."""
    found = []
    for path in sorted(PACKAGE.rglob("*.py")):
        if path.name in SENDS_NOTHING_TO_THE_WEB_UI:
            continue
        for node in ast.walk(ast.parse(path.read_text(encoding="utf-8"))):
            if (
                isinstance(node, ast.Call)
                and isinstance(node.func, ast.Attribute)
                and isinstance(node.func.value, ast.Name)
                and node.func.value.id == "httpx"
            ):
                found.append((path.name, node.lineno, node.func.attr, node))
    return found


class TestEveryCallToTheWebUiShowsTheToken:
    """A new call to the Web UI must not forget the token: a Web UI on a LAN address refuses it."""

    def test_the_scan_finds_the_calls_that_we_know(self) -> None:
        names = {(file, name) for file, _, name, _ in httpx_calls()}

        assert ("service_manager.py", "Client") in names
        assert ("service_manager.py", "AsyncClient") in names
        assert ("server.py", "get") in names

    def test_every_client_has_the_hook_that_adds_the_token(self) -> None:
        clients = [
            (file, line, call)
            for file, line, name, call in httpx_calls()
            if name in ("Client", "AsyncClient")
        ]
        without = [
            f"{file}:{line}"
            for file, line, call in clients
            if "add_token_to_request"
            not in " ".join(
                ast.unparse(keyword.value)
                for keyword in call.keywords
                if keyword.arg == "event_hooks"
            )
        ]

        assert clients
        assert without == []

    def test_every_plain_call_sends_the_token_header(self) -> None:
        plain = [
            (file, line, call)
            for file, line, name, call in httpx_calls()
            if name in HTTPX_VERBS
        ]
        without = [
            f"{file}:{line}"
            for file, line, call in plain
            if "token_header_for_host"
            not in " ".join(
                ast.unparse(keyword.value)
                for keyword in call.keywords
                if keyword.arg == "headers"
            )
        ]

        assert plain
        assert without == []
