"""Record the API docs switch and the fallback page, with the inputs of the Python tests.

`tests/test_lazy_swagger_optin_r23_3.py` calls `_is_swagger_enabled_via_env` with eighteen values
and reads the page that `GET /apidocs/` and `GET /apidocs` give while the switch is off. The
recorder makes the same calls, so the replay sees the exact values and the exact checks of those
tests. The page itself is in `contract/vectors/misc_routes.json` and in the scenario
`misc_apidocs`. What is recorded here are the facts that the tests read from it: the status, the
content type, the words, the size, and that setting the variable later changes nothing.

`crates/ai-intervention-agent/tests/vectors_routes_swagger.rs` replays this file.
"""

from __future__ import annotations

import os
import sys
from pathlib import Path
from typing import Any
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent.web_ui import (  # noqa: E402
    WebFeedbackUI,
    _is_swagger_enabled_via_env,
)

SWITCH = "AI_AGENT_ENABLE_SWAGGER"
#: Every value that the Python tests pass, in the order of the test file.
VALUES: list[str | None] = [
    None,
    "",
    "0",
    "false",
    "FALSE",
    "1",
    "true",
    "TRUE",
    "True",
    "yes",
    "YES",
    "on",
    "ON",
    "  1  ",
    "\t true \n",
    "enabled",
    "yep",
    "y",
]
PATHS = ["/apidocs/", "/apidocs"]


def environment(value: str | None) -> dict[str, str]:
    env = {**os.environ}
    env.pop(SWITCH, None)
    if value is not None:
        env[SWITCH] = value
    return env


def switch(value: str | None) -> bool:
    with patch.dict(os.environ, environment(value), clear=True):
        return _is_swagger_enabled_via_env()


def facts(client: Any, path: str) -> dict[str, Any]:
    response = client.get(path)
    raw = response.get_data()
    text = raw.decode("utf-8")
    return {
        "status": response.status_code,
        "content_type": response.headers.get("Content-Type"),
        "names_the_variable": SWITCH in text,
        "shows_the_value_one": "=1" in text,
        "says_restart": "restart" in text,
        "says_reload": "reload" in text,
        "links_to_github": "github.com/XIADENGMA/ai-intervention-agent" in text,
        "bytes": len(raw),
        "under_two_kilobytes": len(raw) < 2048,
    }


def page() -> dict[str, Any]:
    with patch.dict(os.environ, environment(None), clear=True):
        ui = WebFeedbackUI(prompt="r23.3 test", host="127.0.0.1", port=18097)
    client = ui.app.test_client()
    recorded: dict[str, Any] = {path: facts(client, path) for path in PATHS}
    before = client.get("/apidocs/").get_data(as_text=True)
    with patch.dict(os.environ, {SWITCH: "1"}):
        after = client.get("/apidocs/").get_data(as_text=True)
    recorded["same_after_the_variable_is_set"] = before == after
    return recorded


def main() -> None:
    data = {
        "python": sys.version.split()[0],
        "switch": [[value, switch(value)] for value in VALUES],
        "page": page(),
    }
    write_vectors("routes_swagger", data)


if __name__ == "__main__":
    main()
