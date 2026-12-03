"""Record the numbers that the lease tests of Python lean on.

Three test files state a fact about numbers and not about calls:

- `test_web_ui_lease_book.py` says that three renewals fit into one lease, that the graces are
  positive, that a new Web UI waits at least one lease time, and that a book made without
  arguments uses the numbers of the runtime constants.
- `test_web_ui_lease_routes.py` says that the limit of the lease routes leaves room for a hundred
  MCP processes that renew every few seconds.
- `test_web_ui_lease_keeper.py` says that the client of the keeper ignores the proxy settings and
  waits half a second to connect and two seconds to read.

The values come from the modules, so a change in Python changes the vector. The `fit` entries are
the tests of the book and the routes, written as sums over those values.
"""

from __future__ import annotations

import inspect
from typing import Any

from _util import isolate_config, write_vectors

isolate_config()

import ai_intervention_agent.web_ui_routes.lease as lease_routes  # noqa: E402
from ai_intervention_agent import web_ui_lease_keeper as keeper  # noqa: E402
from ai_intervention_agent.runtime_constants import (  # noqa: E402
    WEB_UI_EXIT_GRACE_SECONDS,
    WEB_UI_LEASE_RENEW_SECONDS,
    WEB_UI_LEASE_TTL_SECONDS,
    WEB_UI_STARTUP_GRACE_SECONDS,
)
from ai_intervention_agent.web_ui_lease import LeaseBook  # noqa: E402


def default_of(function: Any, name: str) -> Any:
    return inspect.signature(function).parameters[name].default


def limit_per_minute() -> int:
    """`int(lease_routes._LIMIT.split()[0])`, as the tests of Python read it."""
    return int(lease_routes._LIMIT.split()[0])


def client_facts() -> dict[str, Any]:
    client = keeper._web_ui_client()
    try:
        return {
            "trust_env": client.trust_env,
            "connect_seconds": client.timeout.connect,
            "read_seconds": client.timeout.read,
        }
    finally:
        client.close()


def main() -> None:
    renew = WEB_UI_LEASE_RENEW_SECONDS
    ttl = WEB_UI_LEASE_TTL_SECONDS
    limit = limit_per_minute()
    data: dict[str, Any] = {
        "numbers": {
            "renew_seconds": renew,
            "ttl_seconds": ttl,
            "exit_grace_seconds": WEB_UI_EXIT_GRACE_SECONDS,
            "startup_grace_seconds": WEB_UI_STARTUP_GRACE_SECONDS,
            "exit_delay_seconds": lease_routes._EXIT_DELAY_SECONDS,
            "limit_per_minute": limit,
            "limit_text": lease_routes._LIMIT,
        },
        # `TestTheDefaults.test_the_numbers_fit_together` and
        # `TestTheRoutesAreDocumented.test_the_limit_leaves_room_for_a_hundred_mcp_processes`
        "fit": {
            "three_renewals_in_one_lease": ttl >= 3 * renew,
            "the_exit_grace_is_positive": WEB_UI_EXIT_GRACE_SECONDS > 0,
            "a_new_web_ui_waits_a_lease_time": ttl <= WEB_UI_STARTUP_GRACE_SECONDS,
            "room_for_a_hundred_processes": limit >= 100 * 60 / renew,
        },
        # `TestTheDefaults.test_a_book_made_without_arguments_uses_them`
        "book_defaults": {
            "ttl_seconds": default_of(LeaseBook.__init__, "ttl"),
            "exit_grace_seconds": default_of(LeaseBook.should_exit, "exit_grace"),
            "startup_grace_seconds": default_of(LeaseBook.should_exit, "startup_grace"),
        },
        # `TestTheDefaultClient.test_it_ignores_the_proxy_settings_and_waits_a_short_time`
        "client": client_facts(),
    }
    write_vectors("service_gap_lease_numbers", data)


if __name__ == "__main__":
    main()
