"""Capture the fixed text of the MCP handshake from the Python server.

The Rust server answers `tools/list`, `resources/list` and `initialize` with text that FastMCP
builds from the docstring and the signature of the tool. A client reads that text as the
contract, so the port copies it from the running oracle instead of retyping it.

Run from the repository root:

    PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/gen_mcp_assets.py

It writes `crates/ai-intervention-agent/src/mcp/handshake/`: `tool.json` (the entry of
`tools/list`), `resource.json` (the entry of `resources/list`), `instructions.txt` and the
four icon files that `serverInfo.icons` embeds. The Rust code patches the version into the
tool entry at start-up, so a release bump needs no new capture.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path
from typing import Any

REPO = Path(__file__).resolve().parents[2]
DATA = REPO / "crates" / "ai-intervention-agent" / "src" / "mcp" / "handshake"
ICON_FILES = ("favicon-32.png", "icon-192.png", "icon-512.png", "icon.svg")
TIMEOUT_SECONDS = 120.0


def _exchange(requests: list[dict[str, Any]]) -> dict[Any, dict[str, Any]]:
    """Send the requests to a fresh server on stdio and return the answers by id."""
    state = Path(tempfile.mkdtemp(prefix="aiia-assets-", dir="/private/tmp"))
    try:
        for sub in ("home", "tmp"):
            (state / sub).mkdir()
        shutil.copy(REPO / "config.toml.default", state / "config.toml")
        env = {
            "PATH": os.environ.get("PATH", ""),
            "HOME": str(state / "home"),
            "TMPDIR": str(state / "tmp"),
            "LANG": "en_US.UTF-8",
            "NO_COLOR": "1",
            "PYTHONPATH": str(REPO / "src"),
            "PYTHONDONTWRITEBYTECODE": "1",
            "AI_INTERVENTION_AGENT_CONFIG_FILE": str(state / "config.toml"),
        }
        server = subprocess.Popen(
            [sys.executable, "-m", "ai_intervention_agent.server"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env=env,
            cwd=state,
        )
        watchdog = threading.Timer(TIMEOUT_SECONDS, server.kill)
        watchdog.start()
        try:
            wanted = {r["id"] for r in requests if "id" in r}
            assert server.stdin is not None and server.stdout is not None
            for request in requests:
                server.stdin.write((json.dumps(request) + "\n").encode())
            server.stdin.flush()
            answers: dict[Any, dict[str, Any]] = {}
            while wanted - answers.keys():
                line = server.stdout.readline()
                if not line:
                    raise SystemExit("the server closed its output early")
                message = json.loads(line)
                if "id" in message:
                    answers[message["id"]] = message
            return answers
        finally:
            watchdog.cancel()
            server.kill()
            server.wait()
    finally:
        shutil.rmtree(state, ignore_errors=True)


def main() -> None:
    hello = {
        "protocolVersion": "2025-11-25",
        "capabilities": {},
        "clientInfo": {"name": "gen-mcp-assets", "version": "0"},
    }
    answers = _exchange(
        [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": hello},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
            {"jsonrpc": "2.0", "id": 3, "method": "resources/list"},
        ]
    )
    tools = answers[2]["result"]["tools"]
    resources = answers[3]["result"]["resources"]
    if len(tools) != 1 or len(resources) != 1:
        raise SystemExit("expected one tool and one resource")
    DATA.mkdir(parents=True, exist_ok=True)
    (DATA / "tool.json").write_text(
        json.dumps(tools[0], ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    (DATA / "resource.json").write_text(
        json.dumps(resources[0], ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    # The text has no final newline. The file gets one, because the repository's hooks add one
    # to every text file, and the Rust side removes it again.
    (DATA / "instructions.txt").write_text(
        answers[1]["result"]["instructions"] + "\n", encoding="utf-8"
    )
    icons = DATA / "icons"
    icons.mkdir(exist_ok=True)
    source = REPO / "src" / "ai_intervention_agent" / "icons"
    for name in ICON_FILES:
        shutil.copyfile(source / name, icons / name)


if __name__ == "__main__":
    main()
