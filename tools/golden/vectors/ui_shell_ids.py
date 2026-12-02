"""Record the element ids of the HTML shell that the Python baseline serves at `/`.

The WASM page binds typed handles to these ids (`Els::bind`). The recorder renders the page in
two states, with a task and without one, and keeps every id with its tag and, for an `input`, its
type. The Rust test compares that list with the table in `aiia-ui-web/src/els.rs`, so a template
that gains, loses or retypes an id fails the build of the page and not a user's browser.
"""

from __future__ import annotations

import logging
import sys
from html.parser import HTMLParser
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402


class IdCollector(HTMLParser):
    """Collect `id`, tag and input type of every element, in document order."""

    def __init__(self) -> None:
        super().__init__()
        self.rows: list[dict[str, str]] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        values = dict(attrs)
        element_id = values.get("id")
        if element_id is None:
            return
        self.rows.append(
            {"id": element_id, "tag": tag, "type": values.get("type") or ""}
        )


def shell_ids(prompt: str, options: list[str]) -> list[dict[str, str]]:
    ui = WebFeedbackUI(
        prompt=prompt, predefined_options=options, task_id="shell-1", port=19377
    )
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    response = ui.app.test_client().get("/")
    if response.status_code != 200:
        raise SystemExit(f"GET / answered {response.status_code}")
    collector = IdCollector()
    collector.feed(response.get_data(as_text=True))
    return collector.rows


def main() -> None:
    states: list[dict[str, Any]] = [
        {"state": "task", "ids": shell_ids("# Hello", ["Option A", "Option B"])},
        {"state": "no task", "ids": shell_ids("", [])},
    ]
    write_vectors("ui_shell_ids", {"states": states})


if __name__ == "__main__":
    main()
