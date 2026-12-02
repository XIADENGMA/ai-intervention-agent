"""Record the version rules of the service manager.

A Web UI that another MCP process started can be older than the process that finds it.
`_release_numbers` reads the release part of a version text. `_is_older_than_this_process`
compares it with the version of the package, which a recorder fixes with a patch.
`_warn_if_other_version` writes one WARNING for each `(host, port, kind)` through
`_note_health_once`, and the memory of that lives as long as the process. Every case starts with an
empty memory. The logger is a stand-in that keeps the level and the text of each call.
"""

from __future__ import annotations

import inspect
import random
from typing import Any
from unittest import mock

from _util import SPACES, isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import service_manager as sm  # noqa: E402

ASCII_DIGITS = "0123456789"
OTHER_DIGITS = [
    "\u0660\u0661\u0662\u0663\u0664\u0665\u0666\u0667\u0668\u0669",
    "\uff10\uff11\uff12\uff13\uff14\uff15\uff16\uff17\uff18\uff19",
    "\u0966\u0967\u0968\u0969\u096a\u096b\u096c\u096d\u096e\u096f",
]

# Versions that a Web UI or this process can report, and texts that look a little like them.
VERSIONS = [
    "1.9.2",
    "1.9.1",
    "1.9.3",
    "1.10.0",
    "1.10",
    "2.0",
    "2.0.0.0",
    "0.9",
    "0",
    "0.0.0",
    "1.0.0",
    "1",
    "10.0",
    "1.9.2rc1",
    "1.9.2.dev0",
    "1.9.2+local",
    "1.9.2-beta.1",
    "1.9.2.post3",
    "v1.9.2",
    "V1.9.2",
    "v 1.9.2",
    " 1.9.2",
    "1.9.2 ",
    "\t1.9.2",
    "\x1c1.9.2",
    "\xa01.9.2",
    "\u30001.9.2",
    "\ufeff1.9.2",
    "1..2",
    "1.2.",
    "1.2..3",
    ".5",
    "-1.2",
    "1_0.2",
    "1.2.3.4.5.6",
    "001.002",
    "\u0661.\u0662",
    "\uff11.\uff19.\uff12",
    "1.\u0669",
    "99999999999999999999.1",
    "1" + "0" * 60,
    "",
    " ",
    "v",
    "unknown",
    "Unknown",
    "0.0.0+local",
    "0.0.0+local ",
    "dev",
    "abc",
    "latest",
    "\u00bd",
    "\u2460",
]
NOT_TEXT: list[Any] = [
    None,
    True,
    False,
    0,
    1,
    -1,
    1.5,
    [],
    ["1.9.2"],
    {},
    {"v": "1.9.2"},
]
OURS = [
    "1.9.2",
    "1.10.0",
    "2.0",
    "1.9.2rc1",
    "v1.9",
    " 1.9.2 ",
    "1.0.0",
    "0",
    "",
    "unknown",
    "0.0.0+local",
    "dev",
    "\u0661.\u0662",
    "99999999999999999999.1",
]
DEFAULT_KEPT = inspect.signature(sm._warn_if_other_version).parameters["kept"].default
KEPT_TEXTS: list[str | None] = [None, sm._REPLACE_BUSY, sm._REPLACE_OFF, "kept it", ""]
HOSTS = ["127.0.0.1", "0.0.0.0", "localhost", "::1", "10.1.2.3", "it's", ""]
PORTS = [80, 8080, 8081, 65535]


class Lines:
    """A stand-in for the logger of `service_manager` that keeps the level and the text."""

    def __init__(self) -> None:
        self.calls: list[list[str]] = []

    def __getattr__(self, level: str) -> Any:
        def log(message: str, *args: object, **_kwargs: object) -> None:
            self.calls.append([level, message % args if args else message])

        return log


def number_text(rng: random.Random) -> str:
    """One part of a version: mostly ASCII digits, sometimes the digits of another script."""
    digits = ASCII_DIGITS if rng.random() < 0.8 else rng.choice(OTHER_DIGITS)
    shape = rng.random()
    if shape < 0.1:
        return "0" * rng.randint(1, 3)
    if shape < 0.2:
        return "0" + "".join(rng.choice(digits) for _ in range(rng.randint(1, 3)))
    if shape < 0.25:
        return "".join(rng.choice(digits) for _ in range(rng.randint(20, 60)))
    return "".join(rng.choice(digits) for _ in range(rng.randint(1, 3)))


def version_text(rng: random.Random) -> str:
    """A version text built in the shapes that the pattern cares about."""
    prefix = "".join(rng.choice(SPACES) for _ in range(rng.choice([0, 0, 1, 2])))
    prefix += rng.choice(["", "", "", "v", "V", "v ", "x"])
    parts = [number_text(rng) for _ in range(rng.randint(1, 5))]
    out = prefix + parts[0]
    for part in parts[1:]:
        out += rng.choice([".", ".", ".", ".", "..", "._", ". ", ",", "-"]) + part
    out += rng.choice(
        ["", "", "", "rc1", ".dev0", "+local", "-beta.2", ".post1", ".", "..", ".x"]
    )
    out += rng.choice(["", "", "", " ", "\n", "a", "\u0663"])
    return out


def call(function: Any, *args: Any) -> dict[str, Any]:
    """The result of a call, or the name of the exception that it raised."""
    try:
        result = function(*args)
    except Exception as exc:
        return {"error": type(exc).__name__}
    return {"out": result}


def releases() -> list[dict[str, Any]]:
    rng = random.Random(1901)
    texts: list[Any] = [*VERSIONS, *NOT_TEXT]
    # Both sides of the limit of `int()`: the digits of one number, with leading zeros counted.
    texts += ["9" * 4300, "9" * 4301, "1." + "9" * 4300, "1." + "9" * 4301]
    texts += ["0" * 4300 + "1", "\u0661" * 4300, "\u0661" * 4301, "1." + "0" * 4301]
    texts += [version_text(rng) for _ in range(1200)]
    out = []
    for text in texts:
        got = call(sm._release_numbers, text)
        if "out" in got and got["out"] is not None:
            got["out"] = [str(number) for number in got["out"]]
        out.append({"in": text, **got})
    return out


def older_cases() -> list[dict[str, Any]]:
    rng = random.Random(1902)
    theirs_pool: list[Any] = [*VERSIONS, *NOT_TEXT]
    pairs = [(ours, theirs) for ours in OURS for theirs in theirs_pool]
    pairs += [(rng.choice(OURS), version_text(rng)) for _ in range(300)]
    pairs += [(version_text(rng), version_text(rng)) for _ in range(300)]
    pairs += [("1.9.2", "9" * 4301), ("9" * 4301, "1.9.2"), ("9" * 4300, "9" * 4300)]
    out = []
    for ours, theirs in pairs:
        with mock.patch.object(sm, "_own_version", return_value=ours):
            got = call(sm._is_older_than_this_process, theirs)
        out.append({"ours": ours, "theirs": theirs, **got})
    return out


def note_cases() -> list[dict[str, Any]]:
    """Runs of `_warn_if_other_version` calls, with the lines that they wrote."""
    rng = random.Random(1903)
    runs: list[tuple[str, list[dict[str, Any]]]] = []

    def step(host: str, port: int, theirs: Any, kept: str | None) -> dict[str, Any]:
        return {"host": host, "port": port, "theirs": theirs, "kept": kept}

    for ours in ("1.9.2", "1.10.0", "", "unknown", "0.0.0+local"):
        for theirs in ("1.9.1", "1.9.2", "1.9.3", "unknown", "", "dev", 5, None):
            for kept in KEPT_TEXTS:
                runs.append((ours, [step("127.0.0.1", 8080, theirs, kept)]))
    # The same problem asked for again, then a different host, port, version and reason.
    runs.append(
        (
            "1.9.2",
            [
                step("127.0.0.1", 8080, "1.8.0", None),
                step("127.0.0.1", 8080, "1.8.0", None),
                step("127.0.0.1", 8080, "1.8.0", sm._REPLACE_BUSY),
                step("0.0.0.0", 8080, "1.8.0", None),
                step("127.0.0.1", 8081, "1.8.0", None),
                step("127.0.0.1", 8080, "1.7.0", None),
                step("127.0.0.1", 8080, "1.8.0", None),
                step("127.0.0.1", 8080, "1.8.0rc1", None),
            ],
        )
    )
    for _ in range(160):
        # Small pools, so that a run asks for the same problem more than once.
        hosts = rng.sample(HOSTS, 2)
        ports = rng.sample(PORTS, 2)
        found = rng.sample(["1.8.0", "1.9.0", "1.9.2", "2.0", "unknown", 3], 3)
        calls = []
        for _ in range(rng.randint(2, 10)):
            calls.append(
                step(
                    rng.choice(hosts),
                    rng.choice(ports),
                    rng.choice(found),
                    rng.choice(KEPT_TEXTS),
                )
            )
        runs.append((rng.choice(["1.9.2", "1.9.2", "2.1", ""]), calls))

    out = []
    for ours, calls in runs:
        lines = Lines()
        sm.reset_web_ui_check_memory_for_testing()
        with (
            mock.patch.object(sm, "_own_version", return_value=ours),
            mock.patch.object(sm, "logger", lines),
        ):
            for item in calls:
                config = sm.WebUIConfig.model_construct(
                    host=item["host"], port=item["port"]
                )
                if item["kept"] is None:
                    sm._warn_if_other_version(config, item["theirs"])
                else:
                    sm._warn_if_other_version(config, item["theirs"], kept=item["kept"])
        sm.reset_web_ui_check_memory_for_testing()
        out.append({"ours": ours, "calls": calls, "lines": lines.calls})
    return out


def main() -> None:
    write_vectors(
        "service_version",
        {
            "constants": {
                "unknown_versions": sorted(sm._UNKNOWN_VERSIONS),
                "replace_exit_wait_seconds": sm._REPLACE_EXIT_WAIT_SECONDS,
                "replace_busy": sm._REPLACE_BUSY,
                "replace_off": sm._REPLACE_OFF,
                "default_kept": DEFAULT_KEPT,
            },
            "release": releases(),
            "older": older_cases(),
            "notes": note_cases(),
        },
    )


if __name__ == "__main__":
    main()
