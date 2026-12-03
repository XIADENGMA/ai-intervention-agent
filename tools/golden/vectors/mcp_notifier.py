"""Record vectors for the notification of a new task: `_dispatch_new_task_notification`.

When the tool creates a task, the MCP process tells the notification manager. This recorder runs
the real function of `server_feedback.py` with a manager that only writes down what it is asked,
so no push, sound or desktop notification leaves the process. It records the arguments of
`send_notification`: the title (in the language of `web_ui.language`, `auto` following the
system), the message cut at 100 characters, the metadata (`task_id`, `source`, the full prompt
when `bark_markdown` is on, the base URL when it is not a loopback one) and how the send is
asked for (trigger, channels, `skip_unavailable`).

Sets:

- `title`: every language setting against every system language.
- `message`: prompts around the two cuts, 100 characters for the message and 4000 for the full
  prompt, in alphabets whose characters are one, two, three and four bytes, and with marks.
- `random`: random prompts, task ids, addresses and config sections.

The system language is faked, and so are the config sections that the base URL reads. The
settings that reach the function (host, port, language, external base URL) are whatever a
`WebUIConfig` built without its checks can hold.
"""

from __future__ import annotations

import copy
import logging
import random
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import TRICKY_CHARS, isolate_config, tricky_strings, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

from ai_intervention_agent import (  # noqa: E402
    i18n,
    server_config,
    server_feedback,
)
from ai_intervention_agent.bark_options import BARK_FULL_MESSAGE_MAX  # noqa: E402

LANGUAGES = [
    "auto",
    "en",
    "zh-CN",
    "zh-TW",
    "",
    " ",
    "AUTO",
    " auto ",
    "Auto",
    "auto\n",
    "zh",
    "ZH-cn",
    "zh-HK",
    "zh-MO",
    "zh-Hant",
    "zh-hant-TW",
    "zh-Hans",
    "zh_CN",
    "EN",
    "en-US",
    "fr",
    "de-DE",
    "ja",
    "xx",
    "中文",
]
SYSTEM_LANGUAGES: list[str | None] = [None, "en", "zh-CN", "zh-TW"]

HOSTS = [
    "127.0.0.1",
    "0.0.0.0",
    "::",
    "::1",
    "localhost",
    "192.168.1.5",
    "10.0.0.2",
    "example.com",
    "",
    "fe80::1",
]
PORTS = [8080, 1, 80, 443, 8081, 65535, 0, -1]
EXTERNALS = [
    "",
    "",
    "",
    " ",
    "https://ui.example",
    "https://ui.example/",
    "http://ui.example//",
    " https://ui.example/a/ ",
    "ui.example",
    "ftp://x",
    "http://127.0.0.1:8080",
    "http://localhost:3000/",
    "https://[::1]:8443",
]
SECTION_EXTERNALS: list[Any] = [*EXTERNALS, 5, None, [], True]
MDNS_ENABLED: list[Any] = [True, False, "auto", "off", "yes", "", None, 1]
MDNS_HOSTNAMES: list[Any] = [
    "ai.local",
    "box",
    "AI.Local",
    " /box/ ",
    "",
    None,
    "a.b.c",
]
BINDS: list[Any] = ["127.0.0.1", "0.0.0.0", "192.168.1.9", "::", "", "10.0.0.5", None]

ALPHABETS = {
    "ascii": ["a", "B", "7", " ", "-"],
    "latin": ["é", "ñ", "ü", "ß"],
    "cjk": ["字", "中", "文", "日", "本", "한"],
    "emoji": ["😀", "🙂", "👍", "\U0010ffff"],
    "marks": ["e\u0301", "\u200b", "\u200d", "\u0301", "👨\u200d👩\u200d👧"],
    "lines": ["\n", "\r\n", "\t", "x", "\u2028", "\x85"],
}


class Recorder:
    """The notification manager, as far as the function uses it."""

    def __init__(self, bark_markdown: bool) -> None:
        self.config = SimpleNamespace(bark_markdown=bark_markdown)
        self.calls: list[dict[str, Any]] = []
        self.refreshed = 0

    def refresh_config_from_file(self) -> None:
        self.refreshed += 1

    def send_notification(self, **kwargs: Any) -> str:
        self.calls.append(kwargs)
        return "event-1"


def fake_config(sections: dict[str, dict[str, Any]]) -> SimpleNamespace:
    def get_section(name: str) -> dict[str, Any]:
        return copy.deepcopy(sections.get(name, {}))

    return SimpleNamespace(get_section=get_section)


def run_case(
    task_id: str,
    message: str,
    web_ui: dict[str, Any],
    sections: dict[str, dict[str, Any]],
    bark_markdown: bool,
    system_lang: str | None,
) -> dict[str, Any]:
    recorder = Recorder(bark_markdown)
    web_ui_config = server_config.WebUIConfig.model_construct(**web_ui)
    with (
        mock.patch.object(server_feedback, "notification_manager", recorder),
        mock.patch.object(i18n, "detect_system_lang", lambda: system_lang),
        mock.patch.object(
            server_config, "get_config", lambda s=sections: fake_config(s)
        ),
    ):
        server_feedback._dispatch_new_task_notification(task_id, message, web_ui_config)
    if len(recorder.calls) != 1:
        raise SystemExit(f"expected one send, got {len(recorder.calls)}")
    # The settings are read from the file once for each task, before the send.
    if recorder.refreshed != 1:
        raise SystemExit(f"expected one refresh, got {recorder.refreshed}")
    kwargs = recorder.calls[0]
    expected = {"title", "message", "trigger", "types", "metadata", "skip_unavailable"}
    if set(kwargs) != expected:
        raise SystemExit(f"send_notification got {sorted(kwargs)}")
    return {
        "title": kwargs["title"],
        "message": kwargs["message"],
        "metadata": kwargs["metadata"],
        "trigger": kwargs["trigger"].value,
        "types": [kind.value for kind in kwargs["types"]],
        "skip_unavailable": kwargs["skip_unavailable"],
    }


def make_case(
    task_id: str,
    message: str,
    web_ui: dict[str, Any],
    sections: dict[str, dict[str, Any]],
    bark_markdown: bool,
    system_lang: str | None,
) -> dict[str, Any]:
    return {
        "in": {
            "task_id": task_id,
            "message": message,
            "web_ui": web_ui,
            "sections": sections,
            "bark_markdown": bark_markdown,
            "system_lang": system_lang,
        },
        "out": run_case(task_id, message, web_ui, sections, bark_markdown, system_lang),
    }


def plain_web_ui(language: str = "en") -> dict[str, Any]:
    return {
        "host": "127.0.0.1",
        "port": 8080,
        "language": language,
        "external_base_url": "",
    }


def empty_sections() -> dict[str, dict[str, Any]]:
    return {"web_ui": {}, "mdns": {}, "network_security": {}}


def title_cases() -> list[dict[str, Any]]:
    cases = []
    for language in LANGUAGES:
        for system_lang in SYSTEM_LANGUAGES:
            cases.append(
                make_case(
                    "task-1",
                    "Ship it?",
                    plain_web_ui(language),
                    empty_sections(),
                    False,
                    system_lang,
                )
            )
    return cases


def text_of(rng: random.Random, alphabet: list[str], length: int) -> str:
    return "".join(rng.choice(alphabet) for _ in range(length))


def message_cases() -> list[dict[str, Any]]:
    rng = random.Random(27)
    cases = []
    for name, alphabet in ALPHABETS.items():
        for length in [0, 1, 2, 50, 98, 99, 100, 101, 102, 103, 150, 300]:
            message = text_of(rng, alphabet, length)
            for markdown in (False, True):
                cases.append(
                    make_case(
                        f"{name}-{length}",
                        message,
                        plain_web_ui(),
                        empty_sections(),
                        markdown,
                        None,
                    )
                )
        # The full prompt only exists with markdown on, so the long prompts are asked for that.
        # One alphabet for each width of a character is enough: 1, 3 and 4 bytes.
        if name not in ("ascii", "cjk", "emoji"):
            continue
        for length in [
            BARK_FULL_MESSAGE_MAX - 1,
            BARK_FULL_MESSAGE_MAX,
            BARK_FULL_MESSAGE_MAX + 1,
            BARK_FULL_MESSAGE_MAX + 2,
        ]:
            cases.append(
                make_case(
                    f"{name}-{length}",
                    text_of(rng, alphabet, length),
                    plain_web_ui(),
                    empty_sections(),
                    True,
                    None,
                )
            )
    return cases


def pick(rng: random.Random, values: list[Any], absent: float) -> tuple[bool, Any]:
    if rng.random() < absent:
        return False, None
    return True, rng.choice(values)


def random_sections(rng: random.Random) -> dict[str, dict[str, Any]]:
    web_ui: dict[str, Any] = {}
    for key, values, absent in [
        ("external_base_url", SECTION_EXTERNALS, 0.6),
        ("host", HOSTS, 0.6),
        ("port", [8080, "9090", "abc", None, 0], 0.6),
    ]:
        present, value = pick(rng, values, absent)
        if present:
            web_ui[key] = value
    mdns: dict[str, Any] = {}
    for key, values, absent in [
        ("enabled", MDNS_ENABLED, 0.3),
        ("hostname", MDNS_HOSTNAMES, 0.3),
    ]:
        present, value = pick(rng, values, absent)
        if present:
            mdns[key] = value
    netsec: dict[str, Any] = {}
    present, value = pick(rng, BINDS, 0.4)
    if present:
        netsec["bind_interface"] = value
    return {"web_ui": web_ui, "mdns": mdns, "network_security": netsec}


def random_message(rng: random.Random, strings: list[str]) -> str:
    kind = rng.random()
    if kind < 0.3:
        return rng.choice(strings)
    if kind < 0.6:
        alphabet = rng.choice(list(ALPHABETS.values()))
        return text_of(rng, alphabet, rng.randint(0, 260))
    if kind < 0.99:
        return text_of(rng, TRICKY_CHARS, rng.randint(0, 260))
    return text_of(rng, TRICKY_CHARS, rng.randint(3980, 4040))


def random_cases() -> list[dict[str, Any]]:
    rng = random.Random(2701)
    strings = tricky_strings(2702, 400, 140)
    cases = []
    for _ in range(600):
        web_ui = {
            "host": rng.choice(HOSTS),
            "port": rng.choice(PORTS),
            "language": rng.choice(LANGUAGES),
            "external_base_url": rng.choice(EXTERNALS),
        }
        cases.append(
            make_case(
                rng.choice(strings)[:60],
                random_message(rng, strings),
                web_ui,
                random_sections(rng),
                rng.random() < 0.5,
                rng.choice(SYSTEM_LANGUAGES),
            )
        )
    return cases


def main() -> None:
    write_vectors(
        "mcp_notifier",
        {
            "title": title_cases(),
            "message": message_cases(),
            "random": random_cases(),
        },
    )


if __name__ == "__main__":
    main()
