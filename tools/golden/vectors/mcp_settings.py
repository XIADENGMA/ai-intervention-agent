"""Record the settings views that the MCP process builds from the configuration.

`FeedbackConfig` clamps the waits, cuts the prompts and reads the resubmit rules.
`calculate_backend_timeout` turns the countdown into the wait of the backend. `get_web_ui_config`
reads the address of the Web UI, with three environment overrides, and `WebUIConfig` checks it.
`_task_id_prefix` makes the readable start of a task id from the name of the working directory.
The sections are given in the shape that the typed configuration has, so that a replay can build
the same input.
"""

from __future__ import annotations

import os
import random
from pathlib import PurePosixPath
from typing import Any
from unittest import mock

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import server_config as sc  # noqa: E402
from ai_intervention_agent import service_manager as sm  # noqa: E402

ENV_NAMES = (
    "AI_INTERVENTION_AGENT_WEB_UI_HOST",
    "AI_INTERVENTION_AGENT_WEB_UI_PORT",
    "AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE",
)

WAITS = [
    -5,
    0,
    1,
    9,
    10,
    11,
    259,
    260,
    599,
    600,
    3599,
    3600,
    3601,
    7199,
    7200,
    7201,
    10**6,
]
PROMPTS = [
    "",
    " ",
    "\n\t",
    "\u3000",
    "ok",
    " ok ",
    "请继续",
    "\n" + "y" * 40,
]
FOLLOWUPS: list[list[str]] = [
    [],
    ["a"],
    ["a", "b", "c"],
    ["", "a", "  ", "b"],
    [" padded ", "x" * 40],
    [f"step {i}" for i in range(25)],
    ["dup", "dup", "dup"],
    ["中文", "\u00df", "\u212a"],
]
MODES = [
    "escalate",
    "rotate",
    "ROTATE",
    " Escalate ",
    "",
    "  ",
    "zigzag",
    "rotate\n",
    "\u212aotate",
]
PRESETS: list[list[dict[str, Any]]] = [
    [],
    [{"phase": "a", "label": "b", "suffix": "\nsuffix"}],
    [{"phase": "", "label": "", "suffix": ""}],
    [{"phase": "  Plan ", "label": "X" * 40, "suffix": "s"}],
    [{"suffix": 5}, {"phase": 7, "label": None, "suffix": "t"}],
    [{"phase": "p" * 40, "label": "l" * 40, "suffix": "z" * 40}],
    [{"phase": f"p{i}", "suffix": f"s{i}"} for i in range(25)],
    [{"phase": "\u00df", "suffix": "sharp"}, {"phase": "SS", "suffix": "double"}],
    [{"phase": [], "label": {}, "suffix": []}],
]


def feedback_cases() -> list[dict[str, Any]]:
    rng = random.Random(41)
    cases = []

    def add(**fields: Any) -> None:
        feedback = {
            "backend_max_wait": 600,
            "frontend_countdown": 240,
            "resubmit_prompt": "again",
            "resubmit_followups": [],
            "resubmit_mode": "escalate",
            "prompt_suffix": "\nplease",
            "prompt_suffix_presets": [],
        }
        feedback.update(fields)
        model = sc.FeedbackConfig(
            timeout=feedback["backend_max_wait"],
            auto_resubmit_timeout=feedback["frontend_countdown"],
            resubmit_prompt=feedback["resubmit_prompt"],
            prompt_suffix=feedback["prompt_suffix"],
            resubmit_followups=feedback["resubmit_followups"],
            resubmit_mode=feedback["resubmit_mode"],
            prompt_suffix_presets=feedback["prompt_suffix_presets"],
        )
        cases.append({"feedback": feedback, "out": model.model_dump()})

    for wait in WAITS:
        add(backend_max_wait=wait)
        add(frontend_countdown=wait)
    for prompt in PROMPTS:
        add(resubmit_prompt=prompt)
        add(prompt_suffix=prompt)
    for followups in FOLLOWUPS:
        add(resubmit_followups=followups)
    for mode in MODES:
        add(resubmit_mode=mode)
    for presets in PRESETS:
        add(prompt_suffix_presets=presets)
    for _ in range(120):
        add(
            backend_max_wait=rng.choice(WAITS),
            frontend_countdown=rng.choice(WAITS),
            resubmit_prompt=rng.choice(PROMPTS),
            prompt_suffix=rng.choice(PROMPTS),
            resubmit_followups=rng.choice(FOLLOWUPS),
            resubmit_mode=rng.choice(MODES),
            prompt_suffix_presets=rng.choice(PRESETS),
        )
    return cases


LIMIT_UNITS = ["x", "\u4e2d", "\U0001f600", " "]
LIMIT_COUNTS = [99_999, 100_000, 100_001, 200_000]


def limit_cases() -> list[dict[str, Any]]:
    """The cut of long texts. Only the length and the end of each result are kept."""
    cases = []
    for field in ("resubmit_prompt", "prompt_suffix", "followup", "preset_suffix"):
        for unit in LIMIT_UNITS:
            for count in LIMIT_COUNTS:
                text = unit * count
                fields: dict[str, Any] = {
                    "resubmit_prompt": "again",
                    "prompt_suffix": "",
                    "resubmit_followups": [],
                    "prompt_suffix_presets": [],
                }
                if field == "followup":
                    fields["resubmit_followups"] = [text]
                elif field == "preset_suffix":
                    fields["prompt_suffix_presets"] = [{"phase": "p", "suffix": text}]
                else:
                    fields[field] = text
                model = sc.FeedbackConfig(
                    timeout=600, auto_resubmit_timeout=240, **fields
                )
                if field == "followup":
                    kept = model.resubmit_followups
                    got = kept[0] if kept else None
                elif field == "preset_suffix":
                    presets = model.prompt_suffix_presets
                    got = presets[0]["suffix"] if presets else None
                else:
                    got = getattr(model, field)
                if got is None:
                    cases.append({"field": field, "unit": unit, "count": count})
                    continue
                cases.append(
                    {
                        "field": field,
                        "unit": unit,
                        "count": count,
                        "length": len(got),
                        "head": got[:2],
                        "tail": got[-2:],
                    }
                )
    return cases


def timeout_cases() -> list[dict[str, Any]]:
    cases = []
    for configured in (10, 100, 259, 260, 261, 600, 7200):
        feedback = sc.FeedbackConfig(
            timeout=configured,
            auto_resubmit_timeout=240,
            resubmit_prompt="again",
            prompt_suffix="",
        )
        with mock.patch.object(sc, "get_feedback_config", return_value=feedback):
            for auto in (-5, 0, 1, 10, 100, 219, 220, 221, 239, 240, 3600, 5000):
                for ceiling in (-1, 0, 1, 100, 259, 260, 300, 600, 7200, 10**6):
                    for infinite in (False, True):
                        cases.append(
                            {
                                "in": [auto, ceiling, infinite, configured],
                                "out": sc.calculate_backend_timeout(
                                    auto, ceiling, infinite
                                ),
                            }
                        )
    return cases


class StubConfig:
    def __init__(self, sections: dict[str, dict[str, Any]]) -> None:
        self.sections = sections

    def get_section(self, name: str) -> dict[str, Any]:
        return dict(self.sections.get(name, {}))


HOSTS = [
    "127.0.0.1",
    "0.0.0.0",
    "::",
    "::1",
    "localhost",
    " 192.168.1.5 ",
    "",
    "ai.local",
]
ENV_HOSTS = [
    None,
    "10.0.0.1",
    " 10.0.0.2 ",
    "   ",
    "",
    "[::1]",
    "\u3000host\u3000",
    "\x1c\x1f",
    "\x1chost\x1d",
]
PORTS = [8080, 1, 80, 1023, 1024, 65535, 0, -1, 65536, 70000]
ENV_PORTS = [
    None,
    "8181",
    " 9000 ",
    "abc",
    "0",
    "1",
    "65535",
    "65536",
    "-1",
    "",
    "  ",
    "1e3",
    "0x10",
    "1_000",
    "1__0",
    "_1",
    "+80",
    "\uff18\uff10\uff18\uff11",
    "\u0663\u0660\u0660\u0660",
    "0080",
    "99999999999999999999999",
    "8080.0",
    "\x1c8081\x1f",
    "\x85\xa09001\u2003",
]
LANGUAGES = ["auto", "en", "zh-CN", "zh-TW", "fr", "", "EN", "zh-cn", " en "]
ENV_LANGUAGES = [None, "en", "  zh-TW ", "xx", "", "   ", "auto"]
INTS = [-1, 0, 1, 5, 30, 599, 600, 601, 10**6]
RETRIES = [-1, 0, 3, 19, 20, 21, 1000]
DELAYS = [-1.0, 0.0, 0.5, 1.0, 59.9, 60.0, 60.5, 1e9]
TRUSTED: list[list[str]] = [
    [],
    ["\x1c", "\x1chost\x1c"],
    ["ai.local"],
    ["a", "", "  ", "b"],
    ["\u3000", "x\u3000", "\n"],
    ["dup", "dup"],
]
MDNS = ["ai.local", "", "x.local", "\u4e2d.local"]
EXTERNAL = ["", "https://example.com", "  ", "not a url"]
COUNTDOWNS = [-5, 0, 5, 10, 240, 3600, 10**6]


def web_ui_case(sections: dict[str, dict[str, Any]], env: dict[str, str]) -> Any:
    sm.invalidate_web_ui_config_cache()
    with mock.patch.dict(os.environ):
        for name in ENV_NAMES:
            os.environ.pop(name, None)
        os.environ.update(env)
        with mock.patch.object(sm, "get_config", return_value=StubConfig(sections)):
            try:
                config, auto = sm.get_web_ui_config()
            except ValueError as err:
                return {"error": str(err)}
    return {
        "ok": {
            "host": config.host,
            "port": config.port,
            "language": config.language,
            "timeout": config.timeout,
            "max_retries": config.max_retries,
            "retry_delay": config.retry_delay,
            "external_base_url": config.external_base_url,
            "mdns_hostname": config.mdns_hostname,
            "trusted_hosts": config.trusted_hosts,
            "replace_older_web_ui": config.replace_older_web_ui,
            "auto_resubmit_timeout": auto,
        }
    }


def web_ui_cases() -> list[dict[str, Any]]:
    rng = random.Random(43)
    cases = []

    def add(env: dict[str, str] | None = None, **fields: Any) -> None:
        values: dict[str, Any] = {
            "bind": "127.0.0.1",
            "port": 8080,
            "language": "auto",
            "timeout": 30,
            "retries": 3,
            "delay": 1.0,
            "external": "",
            "replace": True,
            "mdns": "ai.local",
            "trusted": [],
            "countdown": 240,
        }
        values.update(fields)
        sections = {
            "web_ui": {
                "host": "10.9.9.9",
                "port": values["port"],
                "language": values["language"],
                "http_request_timeout": values["timeout"],
                "http_max_retries": values["retries"],
                "http_retry_delay": values["delay"],
                "external_base_url": values["external"],
                "replace_older_web_ui": values["replace"],
            },
            "network_security": {
                "bind_interface": values["bind"],
                "trusted_hosts": values["trusted"],
            },
            "mdns": {"hostname": values["mdns"]},
            "feedback": {"frontend_countdown": values["countdown"]},
        }
        env = env or {}
        cases.append(
            {"sections": sections, "env": env, "out": web_ui_case(sections, env)}
        )

    add()
    for host in HOSTS:
        add(bind=host)
    for host in ENV_HOSTS:
        add(env={ENV_NAMES[0]: host} if host is not None else {})
    for port in PORTS:
        add(port=port)
    for port in ENV_PORTS:
        add(env={ENV_NAMES[1]: port} if port is not None else {})
    for language in LANGUAGES:
        add(language=language)
    for language in ENV_LANGUAGES:
        add(env={ENV_NAMES[2]: language} if language is not None else {})
    for value in INTS:
        add(timeout=value)
    for value in RETRIES:
        add(retries=value)
    for value in DELAYS:
        add(delay=value)
    for hosts in TRUSTED:
        add(trusted=hosts)
    for name in MDNS:
        add(mdns=name)
    for url in EXTERNAL:
        add(external=url)
    for value in COUNTDOWNS:
        add(countdown=value)
    for flag in (True, False):
        add(replace=flag)
    for _ in range(200):
        env: dict[str, str] = {}
        for name, pool in zip(
            ENV_NAMES, (ENV_HOSTS, ENV_PORTS, ENV_LANGUAGES), strict=True
        ):
            value = rng.choice(pool)
            if value is not None and rng.random() < 0.5:
                env[name] = value
        add(
            env=env,
            bind=rng.choice(HOSTS),
            port=rng.choice(PORTS),
            language=rng.choice(LANGUAGES),
            timeout=rng.choice(INTS),
            retries=rng.choice(RETRIES),
            delay=rng.choice(DELAYS),
            trusted=rng.choice(TRUSTED),
            mdns=rng.choice(MDNS),
            external=rng.choice(EXTERNAL),
            countdown=rng.choice(COUNTDOWNS),
            replace=rng.choice([True, False]),
        )
    return cases


NAMES = [
    "",
    "project",
    "my project",
    "my  project",
    "--x--",
    "a.b_c-d",
    "###",
    "a#b?c%d",
    "e\u0301cole",
    "\u0301lone",
    "a\u0301\u0302b",
    "-\u0301x",
    "\u4e2d\u6587",
    "\u0661\u0662",
    "\u00b2",
    "\u2460",
    "\u2160",
    "\u3007",
    "\u00aa",
    "\u02b0",
    "\u01c5",
    "a\u200db",
    "a\u200bb",
    "a\ufeffb",
    "emoji \U0001f600 x",
    "tab\there",
    "new\nline",
    "quote'\"x",
    "<b>x</b>",
    "\u05d0\u05d1",
    "\u0627\u0644",
    "\uff21\uff22",
    "x" * 300,
    "a" + "\u0301" * 40,
    "\U0010ffff",
    "\ud7ff",
    "\ue000",
    "\u0378",
    ".hidden",
    "..",
    ".",
    "_",
    "a--b---c",
    "-a-",
    "\u00dfx",
    "\u212a",
]


def prefix_cases() -> list[dict[str, Any]]:
    names = NAMES + tricky_strings(47, 300, 8)
    cases = []
    for name in names:
        if "/" in name or "\x00" in name or name in (".", ".."):
            continue
        cwd = PurePosixPath("/work") / name if name else PurePosixPath("/")
        with mock.patch.object(sc, "safe_cwd", return_value=cwd):
            cases.append({"name": cwd.name, "out": sc._task_id_prefix()})
    return cases


def main() -> None:
    write_vectors(
        "mcp_settings",
        {
            "feedback": feedback_cases(),
            "limits": limit_cases(),
            "timeouts": timeout_cases(),
            "web_ui": web_ui_cases(),
            "prefixes": prefix_cases(),
        },
    )


if __name__ == "__main__":
    main()
