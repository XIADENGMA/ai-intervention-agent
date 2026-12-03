"""Shared pieces of the recorders for the routes that send a notification.

The recorders run the real Flask routes of the oracle through a test client. A recorder imports
this module after `isolate_config()`, because the baseline reads its configuration on import.
"""

from __future__ import annotations

import base64
import json
import logging
from contextlib import AbstractContextManager
from typing import Any
from unittest import mock

from flask.testing import FlaskClient

from ai_intervention_agent import server_config
from ai_intervention_agent.web_ui import WebFeedbackUI

logging.disable(logging.CRITICAL)

LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}

# The clock that the routes read: 2023-11-14 22:13:20 UTC plus half a second.
FIXED_NOW = 1700000000.5

DEFAULT_SETTINGS: dict[str, Any] = {
    "external_base_url": "",
    "bind_interface": "127.0.0.1",
    "port": 8080,
    "mdns_enabled": "auto",
    "mdns_hostname": "ai.local",
}


class FakeConfig:
    """The part of the config manager that `resolve_external_base_url` reads."""

    def __init__(self, sections: dict[str, dict[str, Any]]) -> None:
        self.sections = sections

    def get_section(self, name: str) -> dict[str, Any]:
        return dict(self.sections.get(name, {}))


def sections_of(settings: dict[str, Any]) -> dict[str, dict[str, Any]]:
    merged = {**DEFAULT_SETTINGS, **settings}
    return {
        "web_ui": {
            "host": "web-host-is-not-read",
            "port": merged["port"],
            "external_base_url": merged["external_base_url"],
        },
        "mdns": {
            "enabled": merged["mdns_enabled"],
            "hostname": merged["mdns_hostname"],
        },
        "network_security": {"bind_interface": merged["bind_interface"]},
    }


def with_settings(settings: dict[str, Any]) -> AbstractContextManager[Any]:
    """Make `resolve_external_base_url()` read `settings` laid over the defaults."""
    fake = FakeConfig(sections_of(settings))
    return mock.patch.object(server_config, "get_config", lambda: fake)


def make_client(port: int) -> FlaskClient:
    ui = WebFeedbackUI(prompt="send", task_id="send", port=port)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    return ui.app.test_client()


def post(client: FlaskClient, path: str, case: dict[str, Any]) -> dict[str, Any]:
    """POST the body of `case` and return what a browser would see.

    A case has either `body`, any JSON value, or `raw_b64` with an optional `content_type`, for
    the bodies that are not JSON. Its `headers` are sent as they are.
    """
    if "raw_b64" in case:
        data = base64.b64decode(case["raw_b64"])
        content_type = case.get("content_type")
    else:
        data = json.dumps(case["body"], ensure_ascii=False).encode("utf-8")
        content_type = "application/json"
    response = client.post(
        path,
        data=data,
        content_type=content_type,
        headers=dict(case.get("headers", {})),
        environ_base=LOOPBACK,
    )
    return {
        "status": response.status_code,
        "type": response.headers.get("Content-Type"),
        "text": response.get_data(as_text=True),
    }
