"""Record the answer of `GET /api/config` when the work fails, for the Markdown text tests.

`tests/test_server_sends_markdown_text_not_html.py` checks that every answer of the config route
carries `prompt_html` as an empty string, the error answer too. The other answers (the open task,
the active task, the single-task page and the page when every task is done) are in
`contract/vectors/misc_routes.json`. The error answer is the one that no state of the server can
make, so the recorder makes `get_task_queue` raise, as the Python test does.

`crates/ai-intervention-agent/tests/routes_markdown_text_server.rs` makes the Rust route fail with
a clock that panics and compares its answer with this file.
"""

from __future__ import annotations

import sys
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402

LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}


def error_answer() -> dict[str, object]:
    ui = WebFeedbackUI(prompt="", auto_resubmit_timeout=0, port=19873)
    ui.limiter.enabled = False
    with patch(
        "ai_intervention_agent.web_ui.get_task_queue",
        side_effect=RuntimeError("boom"),
    ):
        response = ui.app.test_client().get("/api/config", environ_base=LOOPBACK)
    return {
        "status": response.status_code,
        "content_type": response.headers.get("Content-Type"),
        "body": response.get_json(),
    }


def main() -> None:
    write_vectors(
        "routes_markdown_text",
        {"python": sys.version.split()[0], "config_error_answer": error_answer()},
    )


if __name__ == "__main__":
    main()
