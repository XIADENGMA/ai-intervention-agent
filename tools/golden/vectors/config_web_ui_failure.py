"""Record the answer of `GET /api/config` when the work of the route raises.

Two cases of `tests/test_web_ui_config.py` make `get_task_queue` raise and read the answer:
`TestAPIRouteBranches::test_config_exception_returns_500` and
`TestApiConfigBranches::test_config_error_includes_empty_option_defaults`. The recorder does the
same on the Flask app and stores the status, the content type and the whole body.
`tests/config_web_ui_failure.rs` makes the work of the Rust route panic and compares.
"""

from __future__ import annotations

import json
import logging
import sys
from pathlib import Path
from typing import Any
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402


def failing_page_config(error: Exception) -> dict[str, Any]:
    ui = WebFeedbackUI(prompt="route test", task_id="rt-001", port=18903)
    ui.app.config["TESTING"] = True
    client = ui.app.test_client()
    with patch("ai_intervention_agent.web_ui.get_task_queue", side_effect=error):
        response = client.get("/api/config")
    return {
        "raises": repr(error),
        "status": response.status_code,
        "content_type": response.content_type,
        "body": json.loads(response.data),
    }


def main() -> None:
    cases = [
        failing_page_config(RuntimeError("boom")),
        failing_page_config(ValueError("secret path /Users/someone/x")),
    ]
    write_vectors("config_web_ui_failure", {"page_config": cases})


if __name__ == "__main__":
    main()
