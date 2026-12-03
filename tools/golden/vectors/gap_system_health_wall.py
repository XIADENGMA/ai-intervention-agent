"""Record the visitors of the open health route, as the test of that route calls it.

`tests/test_the_open_health_route_keeps_this_computers_details_back.py` builds a Web UI behind
the token wall (it listens on `0.0.0.0` and has an API token), sends `GET /api/system/health` from
many addresses with many header sets, and reads three fields of the answer: `config_file_path`,
`web_ui_env_overrides` and `build`. A visitor on this computer, or one that shows the token, must
see them. Every other visitor must get `null`, and the rest of the answer must not change.

This recorder runs the same visits on the real Flask app and keeps what Python answered:

- `rows`: one visit each. `host` is the address the Web UI listens on, `token` the API token in
  the config (`""` for none), `cards` the addresses of this computer's network cards, `peer` the
  address of the connection, `headers` what the client sent and `path` the route. The answer is
  `status`. A health answer adds `keys`, `details` (`null`, `text` or `object` for each of the
  three fields), `rest` (what a monitor reads: the status text, the names of the checks, the
  version and whether there is an uptime) and `build_keys`. `leaks` says whether the text of the
  answer holds the config path, the word `config.toml` or the key `git_commit`. Another route
  keeps its whole `body`.
- `pairs`: the rows that the test compares with each other: the same status, the same `rest` and
  the same top-level keys for every visitor.

The Python test patches the token that the routes read. This recorder writes the token into the
config, which is where the Web UI reads it. The cards of the computer are fixed, so that the
answers do not depend on the machine. `LAN` is another device, as it is in the token-wall tests.
Rows marked "not in the Python test" pin edges that the test leaves out.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import config_manager as cm  # noqa: E402
from ai_intervention_agent import web_ui_security  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402

PORT = 8081
TOKEN = "wall-token-0123456789-abcdefgh"
LAN = "192.168.10.6"
PROXY_VISITOR = "192.168.10.99"
HEALTH = "/api/system/health"
OTHER = "/api/system/api-token-info"
DETAILS = ("config_file_path", "web_ui_env_overrides", "build")
HOST = f"ai.local:{PORT}"


def kind(value: object) -> str:
    if value is None:
        return "null"
    if isinstance(value, str):
        return "text"
    if isinstance(value, dict):
        return "object"
    return type(value).__name__


def set_token(token: str) -> None:
    cm.get_config().update_network_security_config(
        {"api_token": token, "api_token_rotated_at": ""}
    )


class Machine:
    """One Web UI on `host`, with a token in its config and the cards of the computer."""

    def __init__(self, host: str, token: str, cards: list[str]) -> None:
        set_token(token)
        self.cards = cards
        self.ui = WebFeedbackUI(
            prompt="health wall", task_id="health-wall", host=host, port=PORT
        )
        self.ui.app.config["TESTING"] = True
        self.ui.limiter.enabled = False

    def visit(self, path: str, peer: str, headers: dict[str, str]) -> Any:
        sent = {"Host": HOST, **headers}
        with patch.object(web_ui_security, "this_computer_hosts", lambda: self.cards):
            return self.ui.app.test_client().get(
                path,
                headers=sent,
                environ_overrides={"REMOTE_ADDR": peer},
            )


def summarize(response: Any, local_path: str | None) -> dict[str, Any]:
    """What the test reads of an answer, in a form that a Rust test can compute too."""
    out: dict[str, Any] = {"status": response.status_code}
    body = response.get_json(silent=True)
    if not (isinstance(body, dict) and "checks" in body):
        out["body"] = body
        return out
    text = response.get_data(as_text=True)
    out["keys"] = sorted(body)
    out["details"] = {name: kind(body[name]) for name in DETAILS}
    out["rest"] = {
        "status": body["status"],
        "checks": sorted(body["checks"]),
        "version": body["version"],
        "has_uptime": body["uptime_seconds"] is not None,
    }
    build = body["build"]
    out["build_keys"] = sorted(build) if isinstance(build, dict) else None
    out["leaks"] = {
        "config_path": bool(local_path) and local_path in text,
        "config_toml": "config.toml" in text,
        "git_commit_key": "git_commit" in text,
    }
    return out


# id, test of the Python file, host, token, cards, peer, headers, path
Visit = tuple[str, str, str, str, list[str], str, dict[str, str], str]
WALL = "0.0.0.0"
NONE: list[str] = []
BEARER = {"Authorization": f"Bearer {TOKEN}"}
X_TOKEN = {"X-API-Token": TOKEN}
PROXY = {"X-Forwarded-For": PROXY_VISITOR}
NOT_NAMED = {"X-Forwarded-Proto": "https"}

VISITS: list[Visit] = [
    (
        "local_ipv4",
        "TestWhoSeesTheDetails.test_a_program_on_this_computer_sees_them[127.0.0.1]",
        WALL,
        TOKEN,
        NONE,
        "127.0.0.1",
        {},
        HEALTH,
    ),
    (
        "local_ipv6",
        "TestWhoSeesTheDetails.test_a_program_on_this_computer_sees_them[::1]",
        WALL,
        TOKEN,
        NONE,
        "::1",
        {},
        HEALTH,
    ),
    (
        "local_mapped",
        "(not in the Python test) IPv4 loopback written as an IPv6 address",
        WALL,
        TOKEN,
        NONE,
        "::ffff:127.0.0.1",
        {},
        HEALTH,
    ),
    (
        "lan_no_token",
        "TestWhoSeesTheDetails.test_another_device_without_the_token_does_not",
        WALL,
        TOKEN,
        NONE,
        LAN,
        {},
        HEALTH,
    ),
    (
        "lan_bearer",
        "TestWhoSeesTheDetails.test_another_device_with_the_token_does[bearer]",
        WALL,
        TOKEN,
        NONE,
        LAN,
        BEARER,
        HEALTH,
    ),
    (
        "lan_x_api_token",
        "TestWhoSeesTheDetails.test_another_device_with_the_token_does[x-api-token]",
        WALL,
        TOKEN,
        NONE,
        LAN,
        X_TOKEN,
        HEALTH,
    ),
    (
        "lan_wrong_token",
        "TestWhoSeesTheDetails.test_a_wrong_token_does_not_help",
        WALL,
        TOKEN,
        NONE,
        LAN,
        {"X-API-Token": "x" * 24},
        HEALTH,
    ),
    (
        "proxy_visitor_no_token",
        "TestWhoSeesTheDetails.test_a_visitor_of_a_local_proxy_without_the_token_does_not",
        WALL,
        TOKEN,
        NONE,
        "127.0.0.1",
        PROXY,
        HEALTH,
    ),
    (
        "proxy_visitor_not_named",
        "TestWhoSeesTheDetails.test_a_visitor_that_a_local_proxy_does_not_name_does_not",
        WALL,
        TOKEN,
        NONE,
        "127.0.0.1",
        NOT_NAMED,
        HEALTH,
    ),
    (
        "proxy_visitor_with_token",
        "TestWhoSeesTheDetails.test_a_visitor_of_a_local_proxy_with_the_token_does",
        WALL,
        TOKEN,
        NONE,
        "127.0.0.1",
        {**PROXY, **X_TOKEN},
        HEALTH,
    ),
    (
        "no_token_local",
        "TestWhoSeesTheDetails.test_a_web_ui_with_no_token_set_shows_them_to_this_computer_only (this computer)",
        WALL,
        "",
        NONE,
        "127.0.0.1",
        {},
        HEALTH,
    ),
    (
        "no_token_lan",
        "TestWhoSeesTheDetails.test_a_web_ui_with_no_token_set_shows_them_to_this_computer_only (a stranger)",
        WALL,
        "",
        NONE,
        LAN,
        {},
        HEALTH,
    ),
    (
        "loopback_web_ui_local",
        "TestWhoSeesTheDetails.test_a_web_ui_on_loopback_shows_them_to_this_computer",
        "127.0.0.1",
        TOKEN,
        NONE,
        "127.0.0.1",
        {},
        HEALTH,
    ),
    (
        "other_route_lan",
        "TestMonitorsLoseNothing.test_the_other_routes_are_still_behind_the_wall",
        WALL,
        TOKEN,
        NONE,
        LAN,
        {},
        OTHER,
    ),
    (
        "card_address_no_token",
        "(not in the Python test) a browser on this computer that opens the page by the address of its own network card",
        WALL,
        TOKEN,
        [LAN],
        LAN,
        {},
        HEALTH,
    ),
    (
        "card_address_other_route",
        "(not in the Python test) the same visitor on a route behind the wall",
        WALL,
        TOKEN,
        [LAN],
        LAN,
        {},
        OTHER,
    ),
    (
        "lan_bearer_lower_case",
        "(not in the Python test) the word Bearer in lower case",
        WALL,
        TOKEN,
        NONE,
        LAN,
        {"Authorization": f"bearer {TOKEN}"},
        HEALTH,
    ),
    (
        "lan_bearer_wins",
        "(not in the Python test) a wrong bearer value next to the right X-API-Token",
        WALL,
        TOKEN,
        NONE,
        LAN,
        {"Authorization": "Bearer nope-nope-nope-nope-nope", **X_TOKEN},
        HEALTH,
    ),
    (
        "lan_padded_token",
        "(not in the Python test) the token with white space around it",
        WALL,
        TOKEN,
        NONE,
        LAN,
        {"X-API-Token": f"  {TOKEN}\t"},
        HEALTH,
    ),
    (
        "lan_empty_bearer",
        "(not in the Python test) an empty bearer value",
        WALL,
        TOKEN,
        NONE,
        LAN,
        {"Authorization": "Bearer "},
        HEALTH,
    ),
]


def local_path_of(machine: Machine) -> str | None:
    """The config path that a visitor on this computer reads, for the leak checks."""
    response = machine.visit(HEALTH, "127.0.0.1", {})
    body = response.get_json()
    path = body["config_file_path"]
    assert isinstance(path, str), body
    return path


def main() -> None:
    rows: list[dict[str, Any]] = []
    machines: dict[tuple[str, str, tuple[str, ...]], Machine] = {}
    local_paths: dict[tuple[str, str, tuple[str, ...]], str | None] = {}
    for vid, test, host, token, cards, peer, headers, path in VISITS:
        key = (host, token, tuple(cards))
        if key not in machines:
            machines[key] = Machine(host, token, cards)
            local_paths[key] = local_path_of(machines[key])
        machine = machines[key]
        set_token(token)
        response = machine.visit(path, peer, headers)
        row: dict[str, Any] = {
            "id": vid,
            "test": test,
            "host": host,
            "token": token,
            "cards": cards,
            "peer": peer,
            "headers": headers,
            "path": path,
        }
        row.update(summarize(response, local_paths[key]))
        rows.append(row)

    by_id = {row["id"]: row for row in rows}
    pairs = [
        {
            "test": "TestMonitorsLoseNothing.test_the_status_code_and_the_checks_are_the_same_for_everybody",
            "inside": "local_ipv4",
            "outside": "lan_no_token",
            "same_status": by_id["local_ipv4"]["status"]
            == by_id["lan_no_token"]["status"],
            "same_rest": by_id["local_ipv4"]["rest"] == by_id["lan_no_token"]["rest"],
        },
        {
            "test": "TestMonitorsLoseNothing.test_the_answer_has_every_field_for_everybody",
            "inside": "local_ipv4",
            "outside": "lan_no_token",
            "same_keys": by_id["local_ipv4"]["keys"] == by_id["lan_no_token"]["keys"],
        },
    ]
    for pair in pairs:
        assert all(v is True for k, v in pair.items() if k.startswith("same_")), pair
    set_token("")
    write_vectors(
        "gap_system_health_wall",
        {
            "token": TOKEN,
            "lan": LAN,
            "port": PORT,
            "details": list(DETAILS),
            "rows": rows,
            "pairs": pairs,
        },
    )
    print(f"{len(rows)} visits, {len(pairs)} pairs")


if __name__ == "__main__":
    main()
