"""Drive an MCP server with the official Python client that answers `roots/list`.

Usage: mcp_client_roots.py WEB_URL STATE_DIR CONFIG_FILE COMMAND [ARGS...]

COMMAND starts a stdio MCP server. The script connects to it three times, once per case:

- `listed`: the client has a roots callback that names the folder `STATE_DIR/workspace`.
- `refused`: the client has a roots callback that answers with an error.
- `absent`: the client has no roots callback, so it never declares the capability.

Each connection makes one `tools/call` of `interactive_feedback` with a prompt that links an image
by a relative path. The image lies in the workspace folder only. The script plays the user: it
finds the task on the Web UI at WEB_URL, reads the first image the task holds, and answers it.
It prints one JSON object that holds what the client and the Web UI saw, so that a test can
compare the Rust binary with the Python server.
"""

from __future__ import annotations

import asyncio
import base64
import hashlib
import json
import sys
import urllib.error
import urllib.parse
import urllib.request
import uuid
from pathlib import Path
from typing import Any

from mcp import Client, StdioServerParameters
from mcp.client import ClientRequestContext
from mcp.types import INVALID_REQUEST, ErrorData, ListRootsResult, Root

ANSWER = "Seen."
FIND_TASK_SECONDS = 30.0
IMAGE_NAME = "aiia-client-pic.png"
# A PNG of one pixel.
IMAGE = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC"
)

# The Web UI is local, so the requests never go through a proxy.
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def fetch(
    url: str, form: dict[str, str] | None = None
) -> tuple[int, str | None, bytes]:
    """Status, content type and body of a request. An error status is an answer too."""
    data = urllib.parse.urlencode(form).encode() if form is not None else None
    request = urllib.request.Request(url, data=data)
    try:
        with OPENER.open(request, timeout=10) as response:
            return (
                response.status,
                response.headers.get("Content-Type"),
                response.read(),
            )
    except urllib.error.HTTPError as error:
        return error.code, error.headers.get("Content-Type"), error.read()


async def serve_task(web_url: str, marker: str) -> dict[str, Any]:
    """Wait for the task whose prompt holds `marker`, look at it and answer it."""
    loop = asyncio.get_running_loop()
    deadline = loop.time() + FIND_TASK_SECONDS
    while loop.time() < deadline:
        _, _, body = await asyncio.to_thread(fetch, f"{web_url}/api/tasks")
        for task in json.loads(body).get("tasks", []):
            if marker not in task.get("prompt", ""):
                continue
            task_id = task["task_id"]
            quoted = urllib.parse.quote(task_id, safe="")
            # The list shows a preview of the prompt. The task holds all of it.
            _, _, whole = await asyncio.to_thread(
                fetch, f"{web_url}/api/tasks/{quoted}"
            )
            prompt = json.loads(whole)["task"]["prompt"]
            status, content_type, image = await asyncio.to_thread(
                fetch, f"{web_url}/api/tasks/{quoted}/images/0"
            )
            await asyncio.to_thread(
                fetch, f"{web_url}/api/tasks/{quoted}/submit", {"feedback_text": ANSWER}
            )
            return {
                "prompt": prompt.replace(task_id, "<task_id>").replace(
                    marker, "<marker>"
                ),
                "image": {
                    "status": status,
                    "content_type": content_type if status == 200 else None,
                    "bytes": len(image) if status == 200 else None,
                    "sha256": hashlib.sha256(image).hexdigest()
                    if status == 200
                    else None,
                },
            }
        await asyncio.sleep(0.1)
    raise TimeoutError(f"no task with {marker!r} appeared on {web_url}")


async def run_case(
    case: str,
    command: str,
    args: list[str],
    env: dict[str, str],
    state: Path,
    web_url: str,
) -> dict[str, Any]:
    asked: list[str] = []
    workspace = (state / "workspace").resolve()

    async def listed(context: ClientRequestContext) -> ListRootsResult | ErrorData:
        asked.append(case)
        return ListRootsResult(roots=[Root(uri=workspace.as_uri(), name="workspace")])

    async def refused(context: ClientRequestContext) -> ListRootsResult | ErrorData:
        asked.append(case)
        return ErrorData(code=INVALID_REQUEST, message="no roots for you")

    callbacks = {"listed": listed, "refused": refused, "absent": None}
    params = StdioServerParameters(command=command, args=args, env=env, cwd=state)
    marker = f"{case} {uuid.uuid4().hex[:8]}"
    prompt = f"Roots {marker}: ![pic]({IMAGE_NAME})"
    async with Client(
        params, mode="legacy", list_roots_callback=callbacks[case]
    ) as client:
        call = asyncio.create_task(
            client.call_tool("interactive_feedback", {"message": prompt})
        )
        try:
            seen = await serve_task(web_url, marker)
            result = await asyncio.wait_for(call, timeout=60)
        finally:
            if not call.done():
                call.cancel()
    return {
        "roots_asked": len(asked),
        "task_prompt": seen["prompt"],
        "image": seen["image"],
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
    workspace = state / "workspace"
    workspace.mkdir(exist_ok=True)
    (workspace / IMAGE_NAME).write_bytes(IMAGE)
    env = {
        "HOME": str(state / "home"),
        "TMPDIR": str(state / "tmp"),
        "LANG": "en_US.UTF-8",
        "NO_COLOR": "1",
        "AI_INTERVENTION_AGENT_CONFIG_FILE": config_file,
    }
    report = {}
    for case in ("listed", "refused", "absent"):
        report[case] = await run_case(case, command, args, env, state, web_url)
    print(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main(sys.argv[1:])))
