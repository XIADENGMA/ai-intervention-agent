"""Record the loopback rules of `tests/test_bark_loopback_pwa_redirect_r42.py`.

A phone cannot open a link to `127.0.0.1`: it would open itself. The file tests the helpers that
keep such a link out of a Bark push and the settings diagnostics that say so. This recorder runs
the Python baseline on the inputs of the file and on a few that sit next to them. Four sets:

- `loopback`: `server_config.is_loopback_url` on the URL literals of section 1.
- `resolve`: `resolve_external_base_url(own, for_external_use=...)` on the six sections of
  section 2, each with the flag off and on. The config is the stand-in that the tests use: a
  `get_section` that gives the section a case holds and `{}` for the rest.
- `suggest`: `suggest_lan_base_url(port)` for the ports of section 3 and for a network that has a
  LAN card, none, or a card list that cannot be read. The tests mock `detect_best_publish_ipv4`
  for the three outcomes. The recorder lets the real detection run on a scripted network, which
  gives the same three answers, and it keeps the reads that the detection made.
- `bark`: `BarkNotificationProvider.send` on the events of sections 4, 8 and 10: the `url` field
  of the push, whether the push went, and which of the three loopback warnings were logged. The
  session is a stand-in that keeps the body, as in the tests.

The tests also call these functions with a value that is not text (`None`, `12345`, `"not-an-int"`).
Those inputs are recorded as `{"$value": ...}` with their answers, and a typed port has no way to
take them.

Run from the repository root:

    PYTHONPATH=src python tools/golden/vectors/gap_page_c_loopback.py
"""

from __future__ import annotations

import copy
import logging
import re
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

from _mdns import Net, card  # noqa: E402

from ai_intervention_agent import notification_providers, server_config  # noqa: E402
from ai_intervention_agent.notification_models import (  # noqa: E402
    NotificationEvent,
    NotificationTrigger,
    NotificationType,
)
from ai_intervention_agent.notification_providers import (  # noqa: E402
    BarkNotificationProvider,
)

LOOPBACK_URLS: list[Any] = [
    # TestIsLoopbackUrl
    "http://localhost:8080",
    "http://LOCALHOST:8080",
    "https://localhost/",
    "http://127.0.0.1:8080",
    "http://127.0.0.1",
    "http://127.123.45.67:1234",
    "http://[::1]:8080",
    "http://[::1]/",
    "http://192.168.1.10:8080",
    "http://10.0.0.5:8080",
    "http://172.16.20.30/",
    "https://ai.example.com",
    "http://ai.local:8080",
    "",
    "not-a-url",
    "://no-scheme",
    {"$value": None},
    {"$value": 12345},
    # What the Bark and the status tests feed it.
    "http://127.0.0.1:8080/page",
    "http://localhost:8080/page",
    "http://127.0.0.1:8080/dashboard",
    "http://192.168.1.42:8080",
    "http://192.168.1.42:8080/?task_id=task-xyz",
    "http://localhost:8080/?task_id=task-abc",
    "http://192.168.1.42:8080/dashboard",
    "http://[::1]:80/",
    "http://localhost/x",
    "http://0.0.0.0:8080",
    "http://127.0.0.2/",
]


def fake_config(sections: dict[str, dict[str, Any]]) -> SimpleNamespace:
    """The stand-in of the tests: the section that the case holds, `{}` for any other."""

    def get_section(name: str) -> dict[str, Any]:
        return copy.deepcopy(sections.get(name, {}))

    return SimpleNamespace(get_section=get_section)


def loopback_cases() -> list[dict[str, Any]]:
    cases = []
    for item in LOOPBACK_URLS:
        value = item["$value"] if isinstance(item, dict) else item
        cases.append({"in": item, "out": server_config.is_loopback_url(value)})
    return cases


def section(
    web_ui: dict[str, Any],
    mdns: dict[str, Any],
    network_security: dict[str, Any],
) -> dict[str, dict[str, Any]]:
    return {"web_ui": web_ui, "mdns": mdns, "network_security": network_security}


RESOLVE_SCENARIOS: list[tuple[str, tuple[str, int] | None, dict[str, Any]]] = [
    (
        "an explicit loopback external_base_url",
        ("127.0.0.1", 9090),
        section({"external_base_url": "http://127.0.0.1:9090"}, {"enabled": False}, {}),
    ),
    (
        "the default loopback address",
        None,
        section({"host": "127.0.0.1", "port": 8080}, {"enabled": False}, {}),
    ),
    (
        "a zero bind and no mDNS",
        ("0.0.0.0", 8080),
        section({}, {"enabled": False}, {"bind_interface": "0.0.0.0"}),
    ),
    (
        "a LAN bind",
        ("192.168.1.10", 8080),
        section({}, {"enabled": False}, {"bind_interface": "192.168.1.10"}),
    ),
    (
        "a zero bind and mDNS on auto",
        ("0.0.0.0", 8080),
        section(
            {},
            {"enabled": "auto", "hostname": "ai.local"},
            {"bind_interface": "0.0.0.0"},
        ),
    ),
    (
        "an mDNS name on a LAN bind",
        ("192.168.1.10", 8080),
        section(
            {},
            {"enabled": True, "hostname": "ai.local"},
            {"bind_interface": "192.168.1.10"},
        ),
    ),
    # Next to the tests: an explicit external address that is not loopback, and a name.
    (
        "an explicit public external_base_url",
        ("127.0.0.1", 9090),
        section(
            {"external_base_url": "https://ai.example.com/"}, {"enabled": False}, {}
        ),
    ),
    (
        "localhost as the host",
        ("localhost", 8080),
        section({}, {"enabled": False}, {}),
    ),
]


def resolve_cases() -> list[dict[str, Any]]:
    cases = []
    for name, address, sections in RESOLVE_SCENARIOS:
        own = None
        config = None
        if address is not None:
            config = server_config.WebUIConfig(host=address[0], port=address[1])
            own = {
                "host": config.host,
                "port": config.port,
                "external_base_url": config.external_base_url,
            }
        for for_external_use in (False, True):
            with mock.patch.object(
                server_config, "get_config", lambda s=sections: fake_config(s)
            ):
                if config is None and not for_external_use:
                    answer = server_config.resolve_external_base_url()
                elif config is None:
                    answer = server_config.resolve_external_base_url(
                        for_external_use=True
                    )
                elif for_external_use:
                    answer = server_config.resolve_external_base_url(
                        config, for_external_use=True
                    )
                else:
                    answer = server_config.resolve_external_base_url(config)
            cases.append(
                {
                    "name": name,
                    "in": {
                        "own": own,
                        "sections": sections,
                        "for_external_use": for_external_use,
                    },
                    "out": answer,
                }
            )
    return cases


LAN = [card("eth0", "192.168.1.42")]
EMPTY_SECTIONS = section({}, {}, {})


def suggest_cases() -> list[dict[str, Any]]:
    cases = []
    networks: list[tuple[str, dict[str, Any], int | None]] = [
        ("a LAN card", {"cards": LAN, "route": None}, None),
        ("no card", {"cards": [], "route": None}, None),
        ("a card list that cannot be read", {"cards": LAN, "route": None}, 1),
    ]
    probes: list[tuple[Any, str, dict[str, Any], int | None]] = [
        (0, *networks[0]),
        (-1, *networks[0]),
        (70000, *networks[0]),
        (8080, *networks[0]),
        (8080, *networks[1]),
        (8080, *networks[2]),
        (1, *networks[0]),
        (65535, *networks[0]),
        (65536, *networks[0]),
    ]
    for port, name, network, fail_from in probes:
        net = Net(copy.deepcopy(network["cards"]), network["route"], fail_from)
        with (
            mock.patch.object(
                server_config, "get_config", lambda: fake_config(EMPTY_SECTIONS)
            ),
            net.installed(),
        ):
            answer = server_config.suggest_lan_base_url(port)
        cases.append(
            {
                "name": name,
                "in": {
                    "port": port,
                    "sections": EMPTY_SECTIONS,
                    "network": network,
                    "fail_from": fail_from,
                },
                "out": answer,
                "reads": net.log,
            }
        )
    # A port that is not a number: the function turns it with `int()` and gives up.
    with mock.patch.object(
        server_config, "get_config", lambda: fake_config(EMPTY_SECTIONS)
    ):
        cases.append(
            {
                "name": "a port that is not a number",
                "in": {"port": {"$value": "not-an-int"}},
                "out": server_config.suggest_lan_base_url("not-an-int"),  # ty: ignore[invalid-argument-type]
            }
        )
    return cases


LAN_URL = "http://192.168.1.42:8080"
TEMPLATE = "{base_url}/?task_id={task_id}"

# name, action, template, metadata
BARK_SCENARIOS: list[tuple[str, str, str, dict[str, Any]]] = [
    (
        "a loopback metadata url is skipped",
        "url",
        TEMPLATE,
        {"url": "http://127.0.0.1:8080/page"},
    ),
    (
        "a loopback metadata url falls back to the template",
        "url",
        TEMPLATE,
        {
            "url": "http://localhost:8080/page",
            "base_url": LAN_URL,
            "task_id": "task-xyz",
        },
    ),
    (
        "a template that renders a loopback url",
        "url",
        TEMPLATE,
        {"base_url": "http://localhost:8080", "task_id": "task-abc"},
    ),
    (
        "bark_action is a loopback url",
        "http://127.0.0.1:8080/dashboard",
        "",
        {"task_id": "task-direct"},
    ),
    (
        "a LAN url passes through",
        "url",
        TEMPLATE,
        {"base_url": LAN_URL, "task_id": "task-lan"},
    ),
    (
        "action none sets no url",
        "none",
        TEMPLATE,
        {"base_url": LAN_URL, "task_id": "x"},
    ),
    ("an unknown action is dropped", "???invalid???", "", {}),
    # Next to the tests.
    (
        "bark_action is a LAN url",
        "http://192.168.1.42:8080/dashboard",
        "",
        {"task_id": "task-direct"},
    ),
    (
        "a loopback web_ui_url is skipped",
        "url",
        "",
        {"web_ui_url": "http://localhost/x"},
    ),
    (
        "a loopback link is skipped and a template is not set",
        "url",
        "",
        {"link": "http://[::1]:80/"},
    ),
    (
        "the second key is used when the first is loopback",
        "url",
        "",
        {"url": "http://127.0.0.1/", "web_ui_url": "http://192.168.1.2/x"},
    ),
    (
        "a metadata url that is public wins over the template",
        "url",
        TEMPLATE,
        {"url": "https://ai.example.com/x", "base_url": LAN_URL, "task_id": "t"},
    ),
]

# The three warnings of the provider that name a loopback address. The test matches a looser
# `bark_url_template.*回环地址`, which also fits the hint for an empty base_url ("base_url 为空
# （监听地址 … 是回环地址 …"): that is wording of the Python hint, not a second warning.
METADATA_WARNING = re.compile(r"event\.metadata\['(\w+)'\]=.*是回环地址")
TEMPLATE_WARNING = re.compile(r"bark_url_template 渲染结果命中回环地址")
ACTION_WARNING = re.compile(r"bark_action 是回环地址")


def bark_config(action: str, template: str) -> mock.MagicMock:
    config = mock.MagicMock()
    config.bark_url = "https://api.day.app/push"
    config.bark_device_key = "device-key-stub"
    config.bark_icon = ""
    config.bark_action = action
    config.bark_url_template = template
    config.bark_timeout = 10
    return config


def recording_post(captured: dict[str, Any]) -> Any:
    """A `session.post` that keeps the body it was given and answers with a success."""

    def post(url: str, json: dict[str, Any], timeout: int) -> mock.MagicMock:
        captured["body"] = json
        reply = mock.MagicMock()
        reply.status_code = 200
        reply.json.return_value = {"code": 200}
        return reply

    return post


def bark_cases() -> list[dict[str, Any]]:
    cases = []
    for name, action, template, metadata in BARK_SCENARIOS:
        provider = BarkNotificationProvider(bark_config(action, template))
        captured: dict[str, Any] = {}
        provider.session = mock.MagicMock()
        provider.session.post.side_effect = recording_post(captured)
        event = NotificationEvent(
            id="evt",
            title="t",
            message="m",
            trigger=NotificationTrigger.IMMEDIATE,
            types=[NotificationType.BARK],
            metadata=copy.deepcopy(metadata),
        )
        with mock.patch.object(notification_providers, "logger") as logger:
            sent = provider.send(event)
        warnings = [
            str(call.args[0]) for call in logger.warning.call_args_list if call.args
        ]
        joined = "\n".join(warnings)
        found = METADATA_WARNING.search(joined)
        body = captured.get("body") or {}
        cases.append(
            {
                "name": name,
                "in": {"action": action, "template": template, "metadata": metadata},
                "out": {
                    "ok": bool(sent),
                    "url": body.get("url"),
                    "metadata_warning": found.group(1) if found else None,
                    "template_warning": bool(TEMPLATE_WARNING.search(joined)),
                    "action_warning": bool(ACTION_WARNING.search(joined)),
                },
            }
        )
    return cases


def main() -> None:
    write_vectors(
        "gap_page_c_loopback",
        {
            "loopback": loopback_cases(),
            "resolve": resolve_cases(),
            "suggest": suggest_cases(),
            "bark": bark_cases(),
        },
    )


if __name__ == "__main__":
    main()
