"""Record what `test_task_id_url_safe_r780.py` asserts about task ids.

A task id is `<prefix>-<uuid4>`. The prefix comes from the name of the working directory, and the
id goes into URL paths, queries, CSS selectors and HTML attributes. The recorder calls the real
`_generate_task_id` with a patched working directory (the way the tests do), once for every name
that the tests use and for a few hundred more that mix every kind of character. It records the
prefix and the facts that the tests check on the whole id: no character that could break a URL,
`quote(id, safe="")` leaves it as it is, it is ASCII, it ends in a UUID.

The same ids go through `wait_for_task_completion` and `_close_orphan_task_best_effort` with a
client that records URLs, which gives the path that the MCP process asks the Web UI for.

Run from the repository root:

    PYTHONPATH=src python tools/golden/vectors/tasks_gap_ids.py
"""

from __future__ import annotations

import asyncio
import logging
import random
import re
import sys
from pathlib import Path, PurePosixPath
from typing import Any
from unittest import mock
from urllib.parse import quote

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

import ai_intervention_agent.server_feedback as server  # noqa: E402
from ai_intervention_agent.server_config import (  # noqa: E402
    WebUIConfig,
    _generate_task_id,
)

logging.disable(logging.CRITICAL)

UUID_RE = r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"
# Characters that could break a URL path, a query, an HTML attribute or a CSS selector.
UNSAFE = set("#?%/\\\"'<>&+;=[]{}()|^`~*!@$,:") | set(" \t\r\n\x00\x1b")
ORIGIN = "http://127.0.0.1:18998"
FIXED_UUID = "01234567-89ab-4cde-8f01-234567890abc"

# `test_each_kind_of_character`
EXPECTED_NAMES = [
    "plain",
    "with.dots_and-dashes",
    "my project",
    "a   b",
    "C#-demo",
    "what?",
    "100%",
    "R&D+tools",
    'say "hi"',
    "a<b>c'd",
    "tab\there\nnewline\x00nul",
    "\U0001f680 launch",
    "emoji \u2764\ufe0f here",
    "-edge-",
    "###",
    "",
    "\u6211\u7684\u9879\u76ee",
    "\u043f\u0440\u043e\u0435\u043a\u0442 \u21161",
    "Caf\u00e9",
    "Cafe\u0301",
]
# `test_nothing_that_could_break_a_url_or_an_attribute_survives`
UNSAFE_NAMES = [
    "C#-demo",
    "what?",
    "100%",
    "a b",
    'q"uote',
    "a<b>",
    "x&y",
    "p+q",
    "back\\slash",
    "semi;colon",
    "[brackets]",
    "(parens)",
    "tab\tchar",
    "line\nbreak",
    "weird `~!@$^*|{}=,:",
]
OTHER_NAMES = [
    # `test_an_ascii_project_needs_no_encoding_at_all`
    "My Project (v2) #final?",
    # `test_no_character_is_dropped_silently_from_readable_names`
    "R\u00e9sum\u00e9 \u5c65\u6b74\u66f8 \u00fcber",
    # shapes that real projects have
    "ai-intervention-agent",
    "my_project.v2",
    "site (copy)",
    "\u00fcber \u6587\u4ef6 \u0434\u0430",
    "\u0e44\u0e17\u0e22",
    "\u0939\u093f\u0928\u094d\u0926\u0940",
    "x" * 255,
]

ODD_ID = "C#-my proj&x?y%41-0123456789ab"
ORDINARY_ID = "ai-intervention-agent-0e8a2b6c-1111-4222-8333-444455556666"


def usable(name: str) -> bool:
    """A single path component that `Path("/work") / name` keeps whole.

    The tests patch `Path.cwd`, so a NUL in the name is only a character here."""
    return not ("/" in name or name in (".", ".."))


def in_project(name: str) -> Any:
    folder = PurePosixPath("/work") / name if name else PurePosixPath("/")
    return mock.patch.object(Path, "cwd", classmethod(lambda _cls: folder))


def name_pool() -> list[str]:
    names: list[str] = []
    for name in [*EXPECTED_NAMES, *UNSAFE_NAMES, *OTHER_NAMES]:
        if name not in names:
            names.append(name)
    rng = random.Random(780)
    alphabet = (
        list("abcXYZ019 _-.#?%&+;=<>'\"\\[](){}|^`~*!@$,:\t\n")
        + list("\u4e2d\u6587\u65e5\u672c\ud55c\u05d0\u0627\u0e01\u0905")
        + list("\u00e9\u00fc\u00df\u0151\u0430\u044f\u03b1\u03a3")
        + ["\u0301", "\u0308", "\u200d", "\u200b", "\ufeff", "\u20e3", "\u0300"]
        + ["\U0001f600", "\u2764", "\ufe0f", "\U0001f468", "\u00b2", "\u2460", "\u0661"]
    )
    for _ in range(400):
        length = rng.randint(0, 14)
        names.append("".join(rng.choice(alphabet) for _ in range(length)))
    names += tricky_strings(7800, 300, 16)
    seen: set[str] = set()
    out: list[str] = []
    for name in names:
        if usable(name) and name not in seen:
            seen.add(name)
            out.append(name)
    return out


def facts_of(task_id: str) -> dict[str, Any]:
    match = re.fullmatch(rf"(.*)-({UUID_RE})", task_id)
    return {
        "prefix": match.group(1) if match else None,
        "unsafe_free": not (UNSAFE & set(task_id)),
        "quote_same": quote(task_id, safe="") == task_id,
        "ascii": task_id.isascii(),
    }


def prefix_cases() -> list[dict[str, Any]]:
    cases = []
    for name in name_pool():
        with in_project(name):
            task_id = _generate_task_id()
        cases.append({"name": name, **facts_of(task_id)})
    return cases


def fallback_cases() -> list[dict[str, Any]]:
    def gone(*_args: Any, **_kwargs: Any) -> Path:
        raise FileNotFoundError(2, "No such file or directory")

    def denied(*_args: Any, **_kwargs: Any) -> Path:
        raise PermissionError(13, "Permission denied")

    cases = []
    for label, raiser in [("FileNotFoundError", gone), ("PermissionError", denied)]:
        with mock.patch.object(Path, "cwd", classmethod(raiser)):
            cases.append({"cause": label, **facts_of(_generate_task_id())})
    return cases


def unique_ids() -> dict[str, Any]:
    with in_project("C#-demo"):
        ids = {_generate_task_id() for _ in range(200)}
    return {"name": "C#-demo", "asked": 200, "distinct": len(ids)}


class _Response:
    def __init__(self, status_code: int = 200, payload: dict[str, Any] | None = None):
        self.status_code = status_code
        self._payload = payload or {}

    def json(self) -> dict[str, Any]:
        return self._payload


class _UrlClient:
    """Records the URLs. A task is done at the first look, and the stream is not available."""

    def __init__(self) -> None:
        self.gets: list[str] = []
        self.posts: list[str] = []

    async def get(self, url: str, **_kwargs: Any) -> _Response:
        await asyncio.sleep(0)
        self.gets.append(url)
        return _Response(
            200,
            {
                "success": True,
                "task": {
                    "status": "completed",
                    "result": {"interactive_feedback": "ok"},
                },
            },
        )

    async def post(self, url: str, **_kwargs: Any) -> _Response:
        await asyncio.sleep(0)
        self.posts.append(url)
        return _Response(200)

    def stream(self, *_args: Any, **_kwargs: Any) -> Any:
        raise RuntimeError("SSE is not part of this recording")


def urls_of(task_id: str) -> dict[str, str]:
    client = _UrlClient()
    manager = server.service_manager
    with (
        mock.patch.object(
            manager,
            "get_web_ui_config",
            lambda: (WebUIConfig(host="127.0.0.1", port=18998), 30),
        ),
        mock.patch.object(manager, "get_async_client", lambda _config: client),
    ):

        async def main() -> None:
            await server.wait_for_task_completion(task_id, timeout=30)
            await server._close_orphan_task_best_effort(
                task_id, "127.0.0.1", 18998, client=client
            )

        asyncio.run(main())
    assert client.gets and client.posts, task_id
    return {
        "get": client.gets[0].removeprefix(ORIGIN),
        "close": client.posts[0].removeprefix(ORIGIN),
    }


def url_cases() -> list[dict[str, Any]]:
    ids = [ODD_ID, ORDINARY_ID]
    for name in name_pool()[:260]:
        with in_project(name):
            prefix = facts_of(_generate_task_id())["prefix"]
        ids.append(f"{prefix}-{FIXED_UUID}")
    rng = random.Random(7801)
    for text in tricky_strings(7802, 120, 20):
        if text not in (".", ".."):
            ids.append(text + str(rng.randint(0, 9)))
    cases = []
    seen: set[str] = set()
    for task_id in ids:
        if task_id in seen:
            continue
        seen.add(task_id)
        cases.append({"task_id": task_id, **urls_of(task_id)})
    return cases


def main() -> None:
    write_vectors(
        "tasks_gap_ids",
        {
            "prefixes": prefix_cases(),
            "fallbacks": fallback_cases(),
            "unique": unique_ids(),
            "urls": url_cases(),
        },
    )


if __name__ == "__main__":
    main()
