#!/usr/bin/env python3
"""A real MCP client of a second family against the Rust binary: the official Python SDK.

The end-to-end tests drive the binary with `rmcp`, the Rust SDK. This script does the same with
`mcp`, the Python SDK. The server is then checked against two client libraries that nobody wrote
for it. It needs a Python that can `import mcp`. The environment of the oracle
(`AIIA_ORACLE_PYTHON`) has it. The environment of the tools (`uv run`) does not.

usage: $AIIA_ORACLE_PYTHON tools/mcp-clients/python_sdk.py [BINARY]

BINARY is the binary to start. The default is `release/ai-intervention-agent` under
`CARGO_TARGET_DIR` (or `target/` of the workspace), and then the debug build.

The script starts the binary in a scratch room (its own HOME, its own config file, a free port).
Then it
  1. runs `initialize` and checks the server name;
  2. lists the tools and checks that the one tool has its main parameters;
  3. reads the server info resource;
  4. calls the tool with an empty message and expects the error that names the repair;
  5. calls the tool for real, answers it with the route that the page uses
     (`POST /api/tasks/<id>/submit`), and checks the text of the result.

The server writes its log lines (the boot line, the refusal of the empty message) to stderr. The
script keeps them in a file of the scratch room and prints them only when a check fails or the
client raises, so that the output of a good run holds no warning.

The exit code is 0 when every check holds.
"""

from __future__ import annotations

import asyncio
import json
import os
import re
import socket
import sys
import tempfile
import threading
import time
import urllib.parse
import urllib.request
from pathlib import Path
from typing import TextIO

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
from mcp.shared.exceptions import MCPError

ROOT = Path(__file__).resolve().parents[2]
QUESTION = "Python SDK question"
ANSWER = "typed in the page"
INVALID_PARAMS = -32602


def find_binary(argument: str | None) -> Path:
    if argument:
        return Path(argument)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    for profile in ("release", "debug"):
        candidate = target / profile / "ai-intervention-agent"
        if candidate.exists():
            return candidate
    raise SystemExit(f"no binary under {target}; build one or name it")


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return int(probe.getsockname()[1])


def write_config(room: Path, port: int) -> Path:
    template = (ROOT / "config.toml.default").read_text(encoding="utf-8")
    if "\nport = 8080\n" not in template:
        raise SystemExit("config.toml.default has no `port = 8080` line to change")
    config = room / "config.toml"
    config.write_text(template.replace("\nport = 8080\n", f"\nport = {port}\n", 1))
    return config


def answer_when_the_task_comes(port: int, notes: list[str]) -> None:
    """What a person does in the page: find the task and submit text for it."""
    base = f"http://127.0.0.1:{port}"
    deadline = time.monotonic() + 90
    while time.monotonic() < deadline:
        try:
            with urllib.request.urlopen(f"{base}/api/tasks", timeout=2) as reply:
                tasks = json.load(reply).get("tasks", [])
        except (OSError, ValueError):
            time.sleep(0.3)
            continue
        for task in tasks:
            if task.get("prompt") == QUESTION and task.get("status") != "completed":
                form = urllib.parse.urlencode({"feedback_text": ANSWER}).encode()
                url = f"{base}/api/tasks/{task['task_id']}/submit"
                request = urllib.request.Request(url, data=form, method="POST")
                with urllib.request.urlopen(request, timeout=5) as reply:
                    notes.append(f"answered with status {reply.status}")
                return
        time.sleep(0.3)
    notes.append("the task never showed up")


def check(failures: list[str], name: str, holds: bool, detail: str) -> None:
    print(f"{'ok  ' if holds else 'FAIL'} {name}: {detail}")
    if not holds:
        failures.append(name)


async def run(binary: Path, room: Path, port: int, server_log: TextIO) -> list[str]:
    failures: list[str] = []
    environment = {
        "PATH": "/usr/bin:/bin",
        "HOME": str(room / "home"),
        "TMPDIR": str(room / "tmp"),
        "LANG": "en_US.UTF-8",
        "NO_COLOR": "1",
        "AI_INTERVENTION_AGENT_CONFIG_FILE": str(write_config(room, port)),
        "RUST_LOG": "warn",
    }
    (room / "home").mkdir()
    (room / "tmp").mkdir()
    parameters = StdioServerParameters(
        command=str(binary), args=[], env=environment, cwd=str(room)
    )
    async with stdio_client(parameters, errlog=server_log) as (read, write):
        async with ClientSession(read, write) as session:
            init = await session.initialize()
            info = init.server_info
            check(
                failures,
                "initialize",
                info.name == "AI Intervention Agent MCP"
                and re.fullmatch(r"\d+\.\d+\.\d+", info.version) is not None,
                f"protocol {init.protocol_version}, server {info.name} {info.version}",
            )

            listed = await session.list_tools()
            names = [tool.name for tool in listed.tools]
            properties = (
                listed.tools[0].input_schema.get("properties", {})
                if listed.tools
                else {}
            )
            check(
                failures,
                "tools/list",
                names == ["interactive_feedback"]
                and {"message", "predefined_options"} <= set(properties),
                f"{names}, {len(properties)} parameters",
            )

            resources = await session.list_resources()
            uris = [str(resource.uri) for resource in resources.resources]
            body = await session.read_resource(uris[0]) if uris else None
            text = getattr(body.contents[0], "text", "") if body else ""
            try:
                parsed = json.loads(text)
            except ValueError:
                parsed = {}
            check(
                failures,
                "resources/read",
                uris == ["aiia://server/info"]
                and {"name", "version", "transport"} <= set(parsed),
                f"{uris}, keys {sorted(parsed)[:5]}",
            )

            try:
                await session.call_tool("interactive_feedback", {"message": ""})
                check(failures, "empty message", False, "the call was accepted")
            except MCPError as error:
                check(
                    failures,
                    "empty message",
                    error.code == INVALID_PARAMS and "message is empty" in str(error),
                    f"code {error.code}: {str(error)[:70]}",
                )

            notes: list[str] = []
            person = threading.Thread(
                target=answer_when_the_task_comes, args=(port, notes)
            )
            person.start()
            result = await session.call_tool(
                "interactive_feedback",
                {
                    "message": QUESTION,
                    "predefined_options": ["Alpha", {"label": "Beta", "default": True}],
                },
            )
            person.join()
            blocks = [getattr(block, "text", "") for block in result.content]
            check(
                failures,
                "tools/call",
                not result.is_error
                and any(ANSWER in block for block in blocks)
                and notes == ["answered with status 200"],
                f"{notes}, {blocks[0][:50]!r}" if blocks else f"{notes}, no content",
            )
    return failures


def read_back(log: TextIO) -> str:
    log.seek(0)
    return log.read().rstrip()


def show_server_output(text: str) -> None:
    if text:
        print("--- what the server wrote to stderr:")
        print(text)


def main() -> int:
    binary = find_binary(sys.argv[1] if len(sys.argv) > 1 else None)
    print(f"binary {binary}")
    base = "/private/tmp" if Path("/private/tmp").is_dir() else None
    with tempfile.TemporaryDirectory(prefix="aiia-pysdk-", dir=base) as scratch:
        room = Path(scratch)
        with (room / "server-stderr.txt").open("w+", encoding="utf-8") as server_log:
            try:
                failures = asyncio.run(run(binary, room, free_port(), server_log))
            except BaseException:
                # A server that dies at the start, or breaks the handshake, makes the client
                # raise. What the server wrote is the clue, so print it before the error goes on.
                show_server_output(read_back(server_log))
                raise
            server_output = read_back(server_log)
    print("every check holds" if not failures else f"failed: {', '.join(failures)}")
    if failures:
        show_server_output(server_output)
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
