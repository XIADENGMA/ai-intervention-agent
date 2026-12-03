"""Record the text of the `port_in_use` error that `start_web_service` raises.

`test_port_in_use_friendly_message.py` patches the port probe and the health check, so that the
start finds the port taken, and reads fragments of the message: the error code, the host and the
port, the environment variable that changes the port, `config.toml`, the `lsof` line with the
port, the link to the troubleshooting page, no new line, and an IPv6 host.

The message is a function of the host and the port. This recorder asks Python for the whole
message for each host and keeps it as a template with `{port}` where the port goes. It also checks
that the port enters the text only by that substitution, for ports of every length, so that the
Rust replay can fill the template with the port of a real socket.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any
from unittest.mock import patch

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import service_manager  # noqa: E402
from ai_intervention_agent.exceptions import ServiceUnavailableError  # noqa: E402
from ai_intervention_agent.server_config import WebUIConfig  # noqa: E402

# The hosts of the Python file (127.0.0.1, 0.0.0.0 and ::) and the other loopback and wildcard
# spellings that a configuration may hold. Each one can be bound on a computer, so the Rust replay
# can make the port taken for real.
HOSTS = ["127.0.0.1", "0.0.0.0", "::", "::1"]

# The ports of the file (18080, 18181, 12345 and 8443) and the ends of the range. A port that is
# a part of another number in the text (1, 80) would show a replace that is too wide.
PORTS = [1, 80, 8080, 8443, 12345, 18080, 18181, 65535]

# A port that no other number of the message contains.
MARKER = 54321


def raise_port_in_use(host: str, port: int) -> ServiceUnavailableError:
    """The error of a start that finds the port taken (`_raise_port_in_use` of the file)."""
    script_dir = Path(service_manager.__file__).resolve().parent
    with (
        patch.object(service_manager, "_is_port_available", return_value=False),
        patch.object(service_manager, "health_check_service", return_value=False),
        patch.object(service_manager, "NOTIFICATION_AVAILABLE", False),
    ):
        try:
            service_manager.start_web_service(
                WebUIConfig(host=host, port=port), script_dir
            )
        except ServiceUnavailableError as error:
            return error
    raise AssertionError("the start did not fail")


def record_host(host: str) -> dict[str, Any]:
    error = raise_port_in_use(host, MARKER)
    template = str(error).replace(str(MARKER), "{port}")
    assert template.count("{port}") == 2, template
    for port in PORTS:
        got = raise_port_in_use(host, port)
        assert str(got) == template.replace("{port}", str(port)), (host, port)
        assert got.code == error.code
    return {
        "host": host,
        "template": template,
        "code": error.code,
        "class": type(error).__name__,
        "args": len(error.args),
        "ports_checked": PORTS,
    }


def main() -> None:
    cases = [record_host(host) for host in HOSTS]
    write_vectors("service_gap_port_in_use", {"cases": cases})


if __name__ == "__main__":
    main()
