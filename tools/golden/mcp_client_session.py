"""Drive an MCP server with the official Python client, for the end-to-end tests.

Usage: mcp_client_session.py SPEC.json

SPEC.json holds the command that starts the server, its arguments, its whole environment and its
working directory, the connection mode (`legacy` or `auto`), the arguments of the
`interactive_feedback` calls to make one after the other, and two time limits in seconds.

The script runs initialize, tools/list, resources/read and the calls. It does not answer the
tasks that the calls create. The test does that over HTTP, so the same answers serve every
client. The script prints one JSON object with what the client saw, in the form that goes over
the wire: the keys are the ones of the protocol and a field that the server left out is absent.
"""

from __future__ import annotations

import asyncio
import json
import sys
from pathlib import Path
from typing import Any

from mcp import Client, StdioServerParameters


def wire(model: Any) -> Any:
    """The form of a result object on the wire. The client library adds defaults for fields that
    the server did not send, `resultType` for one, so only the fields that were set are dumped."""
    return model.model_dump(
        mode="json", by_alias=True, exclude_unset=True, exclude_none=True
    )


async def session(spec: dict[str, Any]) -> dict[str, Any]:
    params = StdioServerParameters(
        command=spec["command"],
        args=spec["args"],
        env=spec["env"],
        cwd=Path(spec["cwd"]),
    )
    async with Client(params, mode=spec["mode"]) as client:
        info = client.server_info
        tools = await client.list_tools()
        resource = await client.read_resource("aiia://server/info")
        calls = []
        for arguments in spec["calls"]:
            result = await asyncio.wait_for(
                client.call_tool("interactive_feedback", arguments),
                timeout=spec["call_seconds"],
            )
            calls.append(wire(result))
        # The first call started the Web UI, so the same resource tells another story now.
        resource_after = await client.read_resource("aiia://server/info")
        return {
            "protocol_version": client.protocol_version,
            "server_info": wire(info) if info else None,
            "instructions": client.instructions,
            "tools": [wire(tool) for tool in tools.tools],
            "resource": wire(resource),
            "calls": calls,
            "resource_after": wire(resource_after),
        }


async def main(argv: list[str]) -> int:
    if len(argv) != 1:
        print(__doc__, file=sys.stderr)
        return 2
    spec = json.loads(Path(argv[0]).read_text(encoding="utf-8"))
    report = await asyncio.wait_for(session(spec), timeout=spec["total_seconds"])
    print(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main(sys.argv[1:])))
