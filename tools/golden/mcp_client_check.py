"""Drive an MCP server with the official Python client, as a check of the Rust binary.

Usage: mcp_client_check.py WEB_URL STATE_DIR CONFIG_FILE COMMAND [ARGS...]

COMMAND starts a stdio MCP server. The script connects to it once in each connection mode of
the `mcp` package: `legacy` (the initialize handshake, protocol 2025-11-25) and `auto` (probe
with `server/discover`, and fall back to initialize when the server does not answer it). A
server that answers the probe keeps the client in the 2026-07-28 era, and `protocol_version` in
the report says which era each connection ended in. Each connection lists the tools, reads the
info resource and makes one tools/call of `interactive_feedback`. The script plays the user: it
finds the task on the Web UI at WEB_URL and answers it over HTTP. It prints one JSON object that
holds what the client saw, so a test can compare the Rust binary with the Python server.

STATE_DIR holds the home directory of the server, and CONFIG_FILE is its configuration. The
server runs with a clean environment, as the contract harness starts it.
"""

from __future__ import annotations

import asyncio
import json
import sys
import urllib.parse
import urllib.request
import uuid
from pathlib import Path
from typing import Any

from mcp import Client, StdioServerParameters

MODES = ("legacy", "auto")
ANSWER = "Yes, go."
FIND_TASK_SECONDS = 30.0

# The environment variables of the Web UI host never reach a proxy, whatever the user set.
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def http_json(url: str, form: dict[str, str] | None = None) -> Any:
    data = urllib.parse.urlencode(form).encode() if form is not None else None
    request = urllib.request.Request(url, data=data)
    with OPENER.open(request, timeout=10) as response:
        return json.loads(response.read())


async def answer_task(web_url: str, prompt: str) -> str:
    """Wait until the task with this prompt exists, answer it and return its id."""
    loop = asyncio.get_running_loop()
    deadline = loop.time() + FIND_TASK_SECONDS
    while loop.time() < deadline:
        body = await asyncio.to_thread(http_json, f"{web_url}/api/tasks")
        for task in body.get("tasks", []):
            if task.get("prompt") == prompt:
                task_id = task["task_id"]
                quoted = urllib.parse.quote(task_id, safe="")
                await asyncio.to_thread(
                    http_json,
                    f"{web_url}/api/tasks/{quoted}/submit",
                    {"feedback_text": ANSWER},
                )
                return task_id
        await asyncio.sleep(0.1)
    raise TimeoutError(f"no task with the prompt {prompt!r} appeared on {web_url}")


def describe_tool(tool: Any) -> dict[str, Any]:
    annotations = tool.annotations
    return {
        "name": tool.name,
        "title": getattr(tool, "title", None),
        "required": sorted(tool.input_schema.get("required", [])),
        "properties": sorted(tool.input_schema.get("properties", {})),
        "read_only": annotations.read_only_hint if annotations else None,
        "destructive": annotations.destructive_hint if annotations else None,
        "idempotent": annotations.idempotent_hint if annotations else None,
        "open_world": annotations.open_world_hint if annotations else None,
    }


async def run_mode(
    mode: str,
    command: str,
    args: list[str],
    env: dict[str, str],
    state: Path,
    web_url: str,
) -> dict[str, Any]:
    params = StdioServerParameters(command=command, args=args, env=env, cwd=state)
    # A run that follows another one against the same Web UI must not meet the old task.
    prompt = f"Ship it? ({mode} {uuid.uuid4().hex[:8]})"
    async with Client(params, mode=mode) as client:
        info = client.server_info
        tools = await client.list_tools()
        resource = await client.read_resource("aiia://server/info")
        call = asyncio.create_task(
            client.call_tool("interactive_feedback", {"message": prompt})
        )
        try:
            task_id = await answer_task(web_url, prompt)
            result = await asyncio.wait_for(call, timeout=60)
        finally:
            if not call.done():
                call.cancel()
        info_text = getattr(resource.contents[0], "text", None)
        server_info = json.loads(info_text) if isinstance(info_text, str) else {}
        return {
            "protocol_version": client.protocol_version,
            "server_name": info.name if info else None,
            "server_version": info.version if info else None,
            "instructions_mention_tool": "interactive_feedback"
            in (client.instructions or ""),
            "tools": [describe_tool(tool) for tool in tools.tools],
            "resource_uri": str(resource.contents[0].uri),
            "resource_mime": resource.contents[0].mime_type,
            "info_name": server_info.get("name"),
            "info_transport": server_info.get("transport"),
            "info_middleware": server_info.get("middleware"),
            "info_web_ui_running": server_info.get("web_ui", {}).get("running"),
            "task_answered": bool(task_id),
            "is_error": result.is_error,
            "content": [
                {"type": block.type, "text": getattr(block, "text", None)}
                for block in result.content
            ],
        }


async def main(argv: list[str]) -> int:
    if len(argv) < 4:
        print(__doc__, file=sys.stderr)
        return 2
    web_url, state_dir, config_file, command, *args = argv
    state = Path(state_dir)
    env = {
        "HOME": str(state / "home"),
        "TMPDIR": str(state / "tmp"),
        "LANG": "en_US.UTF-8",
        "NO_COLOR": "1",
        "AI_INTERVENTION_AGENT_CONFIG_FILE": config_file,
    }
    report = {}
    for mode in MODES:
        report[mode] = await run_mode(mode, command, args, env, state, web_url)
    print(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main(sys.argv[1:])))
