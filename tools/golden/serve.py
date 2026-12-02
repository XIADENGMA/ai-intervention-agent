"""Start the Python Web UI as the oracle for contract recording.

Usage: serve.py STATE_DIR [web_ui arguments...]

STATE_DIR holds config.toml and data/tasks.json, so a recording never touches the user's own
files. The arguments after STATE_DIR go to `python -m ai_intervention_agent.web_ui` unchanged.
This tool only serves the migration. It goes away together with the Python code.
"""

from __future__ import annotations

import os
import runpy
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]


def main() -> None:
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    state_dir = Path(sys.argv[1]).resolve()
    state_dir.mkdir(parents=True, exist_ok=True)
    (state_dir / "data").mkdir(exist_ok=True)

    os.environ["AI_INTERVENTION_AGENT_CONFIG_FILE"] = str(state_dir / "config.toml")
    sys.path.insert(0, os.environ.get("AIIA_ORACLE_SRC") or str(REPO / "src"))

    from ai_intervention_agent import task_queue_singleton

    tasks_file = state_dir / "data" / "tasks.json"
    task_queue_singleton._default_persist_path = lambda: tasks_file  # ty: ignore[invalid-assignment]

    sys.argv = ["web_ui", *sys.argv[2:]]
    runpy.run_module(
        "ai_intervention_agent.web_ui", run_name="__main__", alter_sys=True
    )


if __name__ == "__main__":
    main()
