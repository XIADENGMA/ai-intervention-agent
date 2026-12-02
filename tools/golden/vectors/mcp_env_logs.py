"""Record the log lines that the environment overrides of the Web UI address write.

`get_web_ui_config` reads three variables. It logs an info line for each override that it
applies and a warning for an integer that it cannot use. The warnings reach the info resource
of the MCP process, so their text is part of what a client sees. This recorder calls the
function with a logger that keeps every call, and records the lines about the environment, in
the order they were written. The sections and the variables are those of `mcp_settings`.
"""

from __future__ import annotations

import os
import random
from typing import Any
from unittest import mock

from _util import write_vectors
from mcp_settings import (
    ENV_HOSTS,
    ENV_LANGUAGES,
    ENV_NAMES,
    ENV_PORTS,
    HOSTS,
    LANGUAGES,
    PORTS,
    StubConfig,
    sc,
    sm,
)

# Texts that `repr` writes in different ways: both kinds of quote, escapes and wide characters.
REPR_TEXTS = [
    "it's",
    'say "hi"',
    "both ' and \"",
    "tab\there",
    "new\nline",
    "back\\slash",
    "é",
    "中",
    "😀",
    "\x7f",
    "\u200b",
    "\xa0",
    "\u2028",
    "\ue000",
]
MARK = "环境变量"


class Lines:
    """A stand-in for the logger of `service_manager` that keeps the level and the text."""

    def __init__(self) -> None:
        self.calls: list[list[str]] = []

    def __getattr__(self, level: str) -> Any:
        def log(message: str, *args: object, **_kwargs: object) -> None:
            self.calls.append([level, message % args if args else message])

        return log


def sections_for(bind: str, port: int, language: str) -> dict[str, dict[str, Any]]:
    return {
        "web_ui": {
            "host": "10.9.9.9",
            "port": port,
            "language": language,
            "http_request_timeout": 30,
            "http_max_retries": 3,
            "http_retry_delay": 1.0,
            "external_base_url": "",
            "replace_older_web_ui": True,
        },
        "network_security": {"bind_interface": bind, "trusted_hosts": []},
        "mdns": {"hostname": "ai.local"},
        "feedback": {"frontend_countdown": 240},
    }


def lines_for(
    sections: dict[str, dict[str, Any]], env: dict[str, str]
) -> list[list[str]]:
    lines = Lines()
    sm.invalidate_web_ui_config_cache()
    with mock.patch.dict(os.environ):
        for name in ENV_NAMES:
            os.environ.pop(name, None)
        os.environ.update(env)
        with (
            mock.patch.object(sm, "get_config", return_value=StubConfig(sections)),
            mock.patch.object(sm, "logger", lines),
            mock.patch.object(sc, "logger", Lines()),
        ):
            try:
                sm.get_web_ui_config()
            except ValueError:
                pass
    return [call for call in lines.calls if MARK in call[1]]


def cases() -> list[dict[str, Any]]:
    rng = random.Random(61)
    out: list[dict[str, Any]] = []

    def add(
        env: dict[str, str],
        bind: str = "127.0.0.1",
        port: int = 8080,
        lang: str = "auto",
    ) -> None:
        lines = lines_for(sections_for(bind, port, lang), env)
        out.append(
            {
                "in": {"bind": bind, "port": port, "language": lang, "env": env},
                "lines": lines,
            }
        )

    for host in [*ENV_HOSTS, *REPR_TEXTS]:
        for bind in ("127.0.0.1", "0.0.0.0", "it's"):
            add({ENV_NAMES[0]: host} if host is not None else {}, bind=bind)
    for port in ENV_PORTS:
        for base in (8080, 80):
            add({ENV_NAMES[1]: port} if port is not None else {}, port=base)
    for language in [*ENV_LANGUAGES, *REPR_TEXTS]:
        for base in ("auto", "zh-CN", "xx"):
            add({ENV_NAMES[2]: language} if language is not None else {}, lang=base)
    pools = (
        [*ENV_HOSTS, *REPR_TEXTS],
        ENV_PORTS,
        [*ENV_LANGUAGES, *REPR_TEXTS],
    )
    for _ in range(150):
        env: dict[str, str] = {}
        for name, pool in zip(ENV_NAMES, pools, strict=True):
            value = rng.choice(pool)
            if value is not None and rng.random() < 0.6:
                env[name] = value
        add(
            env,
            bind=rng.choice(HOSTS),
            port=rng.choice(PORTS),
            lang=rng.choice(LANGUAGES),
        )
    return out


def main() -> None:
    write_vectors("mcp_env_logs", {"cases": cases()})


if __name__ == "__main__":
    main()
