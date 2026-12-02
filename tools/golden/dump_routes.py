"""Dump the route table of the Python Web UI to contract/routes.json.

Usage: dump_routes.py [OUT_FILE]

The table is the contract's inventory: every (method, path) pair that the Rust server must serve,
and that a scenario must cover or explicitly waive. Run it with the repository's Python, after
`PYTHONPATH=<worktree>/src` points at the baseline source.
"""

from __future__ import annotations

import json
import os
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]


def main() -> None:
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else REPO / "contract" / "routes.json"
    state = Path(tempfile.mkdtemp(prefix="aiia-routes-"))
    (state / "data").mkdir()
    os.environ["AI_INTERVENTION_AGENT_CONFIG_FILE"] = str(state / "config.toml")
    sys.path.insert(0, str(REPO / "src"))

    from ai_intervention_agent import task_queue_singleton
    from ai_intervention_agent.web_ui import WebFeedbackUI

    tasks_file = state / "data" / "tasks.json"
    task_queue_singleton._default_persist_path = lambda: tasks_file  # ty: ignore[invalid-assignment]

    ui = WebFeedbackUI(prompt="", port=0)
    routes = []
    for rule in ui.app.url_map.iter_rules():
        methods = sorted(
            m for m in (rule.methods or set()) if m not in ("HEAD", "OPTIONS")
        )
        routes.append(
            {
                "path": rule.rule,
                "methods": methods,
                "endpoint": rule.endpoint,
            }
        )
    routes.sort(key=lambda r: (r["path"], r["methods"]))
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(
        json.dumps({"routes": routes}, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )
    print(f"{len(routes)} routes -> {out}")


if __name__ == "__main__":
    main()
