"""Record vectors for `logging::engine`: what a run of log calls writes to stderr and to the ring.

A scenario is a list of operations on the logging of `enhanced_logging.py`, run with a fake
`time.time()`, a fake `time.monotonic()` and a fake clock inside loguru. The recorder swaps the
stderr sink of loguru for a buffer that has the same format and writes down, for each operation,
the lines that it wrote. The operations are:

- `app`: `EnhancedLogger(logger).log(level, message)`.
- `once`: `EnhancedLogger(logger).warning_once(cause, message)`.
- `library`: `logging.getLogger(logger).log(level, message)`, which reaches loguru through the
  `InterceptHandler` on the root logger, as a message of a library does.
- `set_level`, `configure`, `snapshot`: `apply_runtime_log_level`, `configure_logging_from_config`
  and `get_current_log_level`.
- `logger_level`: `Logger.setLevel` on one logger, or `NOTSET` when the level is absent.
- `ring`, `stats`, `clear_ring`: `get_recent_logs`, `get_recent_error_stats`, `clear_recent_logs`.
- `advance`: moves both fake clocks.

The module logs its own lines under `ai_intervention_agent.enhanced_logging`. The Rust module
uses `ai_intervention_agent.logging`, so the recorder writes that name instead.
"""

from __future__ import annotations

import io
import logging
import os
import random
import sys
import time
from datetime import timedelta, timezone
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

import loguru._datetime as loguru_datetime  # noqa: E402

from ai_intervention_agent import enhanced_logging as el  # noqa: E402
from ai_intervention_agent.config_manager import config_manager  # noqa: E402

SELF_NAME_PYTHON = "ai_intervention_agent.enhanced_logging"
SELF_NAME_RUST = "ai_intervention_agent.logging"
LINE_FORMAT = (
    "{time:YYYY-MM-DD HH:mm:ss,SSS} - {extra[logger_name]} - {level} - {message}"
)

NAMESPACE = "ai_intervention_agent"
# The loggers of the application live under the namespace, as module loggers do, so that a level
# set on the namespace reaches them. Scenarios write the short names.
APP_NAMES = ["app", "app.web", "app.web.routes", "svc"]
APP_LOGGERS = [f"{NAMESPACE}.{name}" for name in APP_NAMES]
LIBRARY_LOGGERS = ["lib", "lib.client", "lib.client.pool", "hyper.util"]
OTHER_LOGGERS = [NAMESPACE, SELF_NAME_PYTHON]


def full(name: str) -> str:
    return f"{NAMESPACE}.{name}" if name in APP_NAMES else name


NO_VALUE = object()

buffer = io.StringIO()
el._loguru_logger.remove()
el._loguru_logger.add(
    buffer,
    format=LINE_FORMAT,
    level="DEBUG",
    enqueue=False,
    colorize=False,
    diagnose=False,
)


def lines_written() -> list[str]:
    """Take the lines that loguru wrote since the last call."""
    text = buffer.getvalue()
    buffer.seek(0)
    buffer.truncate()
    lines = text.split("\n")
    assert lines.pop() == "", "a line must end with a line feed"
    return [
        line.replace(f" - {SELF_NAME_PYTHON} - ", f" - {SELF_NAME_RUST} - ", 1)
        for line in lines
    ]


def rename_entry(entry: dict[str, Any]) -> dict[str, Any]:
    if entry["logger_name"] == SELF_NAME_PYTHON:
        return {**entry, "logger_name": SELF_NAME_RUST}
    return entry


def reset_baseline() -> dict[str, el.EnhancedLogger]:
    """Put the logging of the baseline in the state of a process that has just started."""
    for name in [*APP_LOGGERS, *LIBRARY_LOGGERS, *OTHER_LOGGERS]:
        logging.getLogger(name).setLevel(logging.NOTSET)
    root = logging.getLogger()
    root.setLevel(logging.WARNING)
    for handler in root.handlers:
        handler.setLevel(logging.NOTSET)
    el.clear_recent_logs()
    el.enhanced_logger.deduplicator = el.LogDeduplicator(
        time_window=5.0, max_cache_size=1000
    )
    el.enhanced_logger._once_causes = set()
    lines_written()
    return {name: el.EnhancedLogger(name) for name in APP_LOGGERS}


def run(scenario: dict[str, Any]) -> list[dict[str, Any]]:
    """Run one scenario on the baseline and return what each operation wrote."""
    app_loggers = reset_baseline()
    clock = {"unix": scenario["unix"], "mono": scenario["mono"]}
    zone = timezone(timedelta(seconds=scenario["offset"]))

    def loguru_now() -> Any:
        return loguru_datetime.datetime.fromtimestamp(clock["unix"], tz=zone)

    out: list[dict[str, Any]] = []
    with (
        mock.patch.object(time, "time", lambda: clock["unix"]),
        mock.patch.object(time, "monotonic", lambda: clock["mono"]),
        mock.patch("loguru._logger.aware_now", loguru_now),
    ):
        for op in scenario["ops"]:
            value: Any = NO_VALUE
            kind = op["op"]
            if kind == "advance":
                clock["unix"] += op["seconds"]
                clock["mono"] += op["seconds"]
            elif kind == "at":
                clock["unix"] = op["unix"]
            elif kind == "app":
                app_loggers[op["logger"]].log(op["level"], op["message"])
            elif kind == "once":
                app_loggers[op["logger"]].warning_once(op["cause"], op["message"])
            elif kind == "library":
                logging.getLogger(op["logger"]).log(op["level"], op["message"])
            elif kind == "set_level":
                try:
                    value = {"ok": el.apply_runtime_log_level(op["level"])}
                except ValueError as exc:
                    value = {"error": str(exc)}
            elif kind == "configure":
                environ = (
                    {el._LOG_LEVEL_ENV_VAR: op["env"]} if op["env"] is not None else {}
                )
                with (
                    mock.patch.dict(os.environ, environ),
                    mock.patch.object(
                        config_manager,
                        "get",
                        lambda key, default=None, c=op["config"]: {"log_level": c},
                    ),
                ):
                    if op["env"] is None:
                        os.environ.pop(el._LOG_LEVEL_ENV_VAR, None)
                    el.configure_logging_from_config()
            elif kind == "logger_level":
                logging.getLogger(op["logger"]).setLevel(op["level"] or 0)
            elif kind == "snapshot":
                value = el.get_current_log_level()
            elif kind == "ring":
                value = [
                    rename_entry(entry) for entry in el.get_recent_logs(op["limit"])
                ]
            elif kind == "stats":
                value = list(el.get_recent_error_stats(op["cutoff"]))
            else:
                assert kind == "clear_ring", kind
                el.clear_recent_logs()
            result: dict[str, Any] = {"lines": lines_written()}
            if value is not NO_VALUE:
                result["value"] = value
            out.append(result)
    return out


def advance(seconds: float) -> dict[str, Any]:
    return {"op": "advance", "seconds": seconds}


def at(unix: float) -> dict[str, Any]:
    """Set the wall clock and leave the monotonic clock where it is."""
    return {"op": "at", "unix": unix}


def app(logger: str, level: int, message: str) -> dict[str, Any]:
    return {"op": "app", "logger": full(logger), "level": level, "message": message}


def once(logger: str, cause: str, message: str) -> dict[str, Any]:
    return {"op": "once", "logger": full(logger), "cause": cause, "message": message}


def library(logger: str, level: int, message: str) -> dict[str, Any]:
    return {"op": "library", "logger": logger, "level": level, "message": message}


def set_level(level: str) -> dict[str, Any]:
    return {"op": "set_level", "level": level}


def configure(env: str | None, config: str) -> dict[str, Any]:
    return {"op": "configure", "env": env, "config": config}


def logger_level(logger: str, level: int | None) -> dict[str, Any]:
    return {"op": "logger_level", "logger": full(logger), "level": level}


SNAPSHOT = {"op": "snapshot"}
CLEAR_RING = {"op": "clear_ring"}


def ring(limit: int | None = None) -> dict[str, Any]:
    return {"op": "ring", "limit": limit}


def stats(cutoff: float) -> dict[str, Any]:
    return {"op": "stats", "cutoff": cutoff}


scenarios: list[dict[str, Any]] = []


def add(
    name: str,
    ops: list[dict[str, Any]],
    *,
    unix: float = 1_700_000_000.25,
    mono: float = 1000.0,
    offset: int = 0,
) -> None:
    scenario = {
        "name": name,
        "unix": unix,
        "mono": mono,
        "offset": offset,
        "tracing": all(
            op["level"] in TRACING_LEVELS
            for op in ops
            if op["op"] in ("app", "library")
        ),
        "ops": ops,
    }
    scenarios.append({**scenario, "out": run(scenario)})


LEVELS = [10, 20, 30, 40, 50, 25, 35]
# The levels that a `tracing` event can have. The layer replays the scenarios that use only these.
TRACING_LEVELS = (10, 20, 30, 40)
PHRASES = [phrase for phrase, _ in el.EnhancedLogger("phrases").level_mapping.items()]

# The line format, the names of levels, and the time zone of the line.
for offset in (0, 28800, -18000, 19800, -12600, 3600, 86399, -86399):
    for family, levels in (("", LEVELS), (" with tracing levels", TRACING_LEVELS)):
        add(
            f"line format{family} at {offset}",
            [
                set_level("debug"),
                *[app("app", level, f"message at {level}") for level in levels],
                *[library("lib", level, f"library at {level}") for level in levels],
            ],
            unix=1_700_000_000.123456 + offset,
            offset=offset,
        )

# A time that is a rounding case, and a time on either side of a day, a year and a leap day.
for index, moment in enumerate(
    [
        0.0,
        1.0,
        0.5,
        -1.5,
        -0.000001,
        1_700_000_000.9996,
        1_700_000_000.999999,
        1_700_000_000.9999995,
        1_700_000_000.0004,
        1_700_000_000.0005,
        1_700_000_000.0000005,
        1_700_000_000.0000015,
        1_709_164_799.9999,
        1_709_164_800.0,
        1_709_251_199.5,
        1_735_689_599.9999996,
        1_735_689_600.0,
        951_782_400.25,
        4_102_444_799.75,
        32_503_679_999.5,
    ]
):
    add(
        f"time {index}",
        [set_level("info"), app("app", 30, "a"), library("lib", 30, "b")],
        unix=moment,
        offset=[0, 28800, -18000][index % 3],
    )

# Times just before and after a millisecond. A float has about a quarter of a microsecond of
# resolution at today's time, so the way the fraction is rounded decides the millisecond here.
edge_rng = random.Random(1109)
edge_ops: list[dict[str, Any]] = []
for number in range(240):
    whole = edge_rng.choice([500_000_000, 1_000_000_000, 1_700_000_000, 2_000_000_000])
    whole += edge_rng.randint(0, 86_399)
    millis = edge_rng.randint(0, 999)
    part = edge_rng.choice(
        [0.9995, 0.99949, 0.99951, 0.9999, 0.999, 0.5, 0.0, 0.0005, 0.0001]
    )
    moment = whole + (millis + part) / 1000
    edge_ops += [
        at(-moment if number % 5 == 0 else moment),
        app("app", 30, f"edge {number}"),
    ]
add("times at the edge of a millisecond", edge_ops, offset=28800)

# The root level against the level of a line, for lines of the application and of libraries.
for root in ("DEBUG", "INFO", "WARNING", "ERROR", "CRITICAL"):
    for family, levels in (("", LEVELS), (" with tracing levels", TRACING_LEVELS)):
        add(
            f"root level {root}{family}",
            [
                set_level(root),
                *[app("app", level, f"app {level}") for level in levels],
                *[library("lib", level, f"lib {level}") for level in levels],
                ring(),
            ],
        )

# A library line has to pass the level of its logger and the level of the root handler. The
# handler keeps NOTSET until a level has been applied for the first time.
add(
    "handler level before the first level",
    [
        logger_level("lib", 10),
        library("lib", 10, "debug before"),
        library("lib.client", 10, "debug of a child"),
        library("lib", 20, "info before"),
        set_level("warning"),
        library("lib", 10, "debug after"),
        library("lib", 30, "warning after"),
        library("hyper.util", 30, "warning elsewhere"),
        set_level("debug"),
        library("lib", 10, "debug at debug"),
        library("hyper.util", 10, "debug elsewhere at debug"),
    ],
)
add(
    "logger level above the root level",
    [
        set_level("debug"),
        logger_level("lib", 40),
        library("lib", 30, "warning below the logger"),
        library("lib", 40, "error at the logger"),
        library("lib.client.pool", 30, "warning in a child"),
        library("lib.client.pool", 50, "critical in a child"),
        library("hyper.util", 10, "debug elsewhere"),
        logger_level("lib", None),
        library("lib", 10, "debug again"),
    ],
)

# Levels on single loggers reach the loggers below them, and a nearer level wins.
add(
    "logger levels for the application",
    [
        set_level("error"),
        app("app", 30, "warning at the root"),
        logger_level("app", 10),
        app("app", 10, "debug of app"),
        app("app.web", 10, "debug of a child"),
        app("app.web.routes", 10, "debug of a grandchild"),
        app("svc", 10, "debug of another tree"),
        logger_level("app.web", 40),
        app("app.web", 30, "warning below the child level"),
        app("app.web.routes", 30, "warning below the child level, deeper"),
        app("app.web.routes", 40, "error at the child level"),
        app("app", 10, "debug of app again"),
        logger_level("app.web", None),
        app("app.web.routes", 10, "debug through app"),
        logger_level("app", None),
        app("app.web.routes", 10, "debug through the root"),
        SNAPSHOT,
        logger_level("ai_intervention_agent", 10),
        SNAPSHOT,
        set_level("error"),
        SNAPSHOT,
        logger_level("ai_intervention_agent", 50),
        set_level("debug"),
        SNAPSHOT,
        logger_level("ai_intervention_agent", None),
        SNAPSHOT,
    ],
)

# Duplicates are by logger and by message, not by level, and the window is five seconds.
add(
    "duplicates",
    [
        set_level("debug"),
        app("app", 30, "same"),
        app("app", 30, "same"),
        app("app.web", 30, "same"),
        app("app", 40, "same"),
        app("app", 30, "other"),
        advance(4.9),
        app("app", 30, "same"),
        advance(0.1),
        app("app", 30, "same"),
        advance(0.0001),
        app("app", 30, "same"),
        advance(5.0),
        app("app", 30, "same"),
        advance(5.0001),
        app("app", 30, "same"),
        app("app", 30, "other"),
        advance(31),
        app("app", 30, "same"),
        app("app", 30, "same"),
        ring(),
    ],
)
add(
    "duplicates and the level",
    [
        app("app", 10, "hidden twice"),
        app("app", 10, "hidden twice"),
        set_level("debug"),
        app("app", 10, "shown"),
        set_level("warning"),
        app("app", 10, "shown"),
        set_level("debug"),
        app("app", 10, "shown"),
        advance(6),
        app("app", 10, "shown"),
    ],
)
add(
    "library lines repeat",
    [
        set_level("debug"),
        *[library("lib", 30, "same") for _ in range(4)],
        *[library("lib", 10, "same") for _ in range(2)],
        app("app", 30, "same"),
        app("app", 30, "same"),
        ring(),
    ],
)
add(
    "many different lines",
    [
        set_level("debug"),
        *[app("app", 30, f"line {i}") for i in range(1200)],
        advance(2),
        *[app("app", 30, f"line {i}") for i in range(1100, 1300)],
        advance(40),
        *[app("app", 30, f"line {i}") for i in range(1250, 1300)],
        ring(5),
        stats(0.0),
    ],
)

# Lines that carry a phrase go to the level of the phrase, whatever level the caller asked for.
add(
    "phrases",
    [
        *[
            app("app", level, phrase)
            for phrase in PHRASES
            for level in (10, 20, 30, 40)
        ],
        set_level("debug"),
        *[app("app", level, f"[{phrase}]") for phrase in PHRASES for level in (30, 50)],
        app("app", 30, f"{PHRASES[0]} and {PHRASES[7]}"),
        app("app", 30, f"{PHRASES[7]} and {PHRASES[0]}"),
        app("app", 30, f"{PHRASES[4]} and {PHRASES[3]}"),
        app("app", 20, "收到反馈"),
        library("lib", 10, PHRASES[0]),
        library("lib", 10, PHRASES[7]),
        ring(),
    ],
)

# Messages that try to forge a line or leak a secret.
FORGED = [
    "first\n2026-12-02 10:00:00,000 - app - ERROR - forged",
    "carriage\rreturn and \x00 nul",
    "line\r\nbreak",
    "\nsk-" + "a" * 30,
    "password=hunter22 and more",
    "https://user:pass@example.com/x",
    "ghp_" + "b" * 36,
    "ünïcode 中文 😀 \u2028 \u2029 \x85 \x0b \x0c \x1c",
    "%s %d {} {0} {name} <red>x</red>",
    "",
    " ",
    "a" * 3000,
]
add(
    "forged lines and secrets",
    [
        set_level("debug"),
        *[app("app", 30, message) for message in FORGED],
        *[library("lib", 30, message) for message in FORGED],
        ring(),
    ],
)

# The ring takes lines of the application at WARNING and above, written ones only.
add(
    "ring",
    [
        set_level("debug"),
        app("app", 10, "debug"),
        app("app", 20, "info"),
        app("app", 30, "warning"),
        app("app.web", 40, "error"),
        app("svc", 50, "critical"),
        app("svc", 35, "custom"),
        app("svc", 25, "below warning"),
        app("app", 30, "warning"),
        library("lib", 40, "from a library"),
        once("app", "cause", "once"),
        once("app", "cause", "once again"),
        app("app", 10, PHRASES[0]),
        app("app", 10, PHRASES[7]),
        app("app", 10, "password=hunter22"),
        ring(),
        ring(3),
        stats(0.0),
        advance(10),
        app("app", 40, "later error"),
        stats(1_700_000_005.0),
        stats(1_700_000_015.0),
        CLEAR_RING,
        ring(),
        stats(0.0),
    ],
)
add(
    "ring and the level",
    [
        set_level("error"),
        app("app", 30, "warning is below"),
        app("app", 40, "error"),
        set_level("debug"),
        app("app", 30, "warning is now in"),
        set_level("critical"),
        app("app", 40, "error is below"),
        ring(),
    ],
)

# `warning_once`: WARNING the first time a logger sees a cause, DEBUG after that.
add(
    "warning once",
    [
        set_level("debug"),
        once("app", "disk", "disk is read only"),
        advance(10),
        once("app", "disk", "disk is read only"),
        advance(10),
        once("app", "disk", "disk is still read only"),
        once("app", "log dir", "no log directory"),
        once("app.web", "disk", "disk is read only"),
        once("app", "", "empty cause"),
        once("app", "", "empty cause"),
        once("app", "disk ", "a cause with a space"),
        once("app", PHRASES[4], PHRASES[4]),
        once("app", "again", PHRASES[0]),
        once("app", "again", PHRASES[7]),
        ring(),
    ],
)
add(
    "warning once is used up by the level",
    [
        set_level("error"),
        once("app", "disk", "first, below the level"),
        set_level("debug"),
        advance(10),
        once("app", "disk", "second, at debug"),
        once("app", "other", "first of another cause"),
        advance(10),
        once("app", "other", "second of another cause"),
        ring(),
    ],
)
add(
    "warning once at each root level",
    [
        item
        for root in ("DEBUG", "INFO", "WARNING", "ERROR", "CRITICAL")
        for item in (
            set_level(root),
            once("svc", f"cause {root}", "first"),
            advance(10),
            once("svc", f"cause {root}", "second"),
            advance(10),
        )
    ],
)

# The runtime level and the level from the environment and the config.
add(
    "set level",
    [
        set_level("info"),
        set_level("info"),
        set_level(" Warning "),
        set_level("bogus"),
        set_level(""),
        set_level("ſerror"),
        set_level("ınfo"),
        advance(6),
        set_level("debug"),
        set_level("error"),
        set_level("debug"),
        set_level("critical"),
        SNAPSHOT,
        ring(),
    ],
)
ENVS: list[str | None] = [None, "", " ", "debug", " Info ", "bogus", "ſerror", "ınfo"]
CONFIGS = ["WARNING", "debug", "Info ", "ERROR", "bogus", "", "critical"]
for env in ENVS:
    add(
        f"configure from {env!r}",
        [
            *[
                step
                for config in CONFIGS
                for step in (configure(env, config), SNAPSHOT, advance(1))
            ],
            ring(),
        ],
    )
add(
    "configure at each starting level",
    [
        step
        for start in ("debug", "info", "warning", "error", "critical")
        for step in (
            set_level(start),
            configure("bogus", "bogus"),
            SNAPSHOT,
            configure(None, "debug"),
            SNAPSHOT,
            advance(6),
        )
    ],
)

# Random scenarios.
rng = random.Random(109)
hot = ["same", "also same", "password=hunter22", "boom\nsk-" + "a" * 30]
pool = [
    *hot,
    *PHRASES,
    *tricky_strings(109, 50, 22),
    *[f"free text {i}" for i in range(20)],
]
causes = ["disk", "log dir", "", "path /a", "path /b"]
steps = [0.0, 0.0, 0.1, 1, 4.9, 5, 5.1, 31, 300]
for label, count, levels in (
    ("random", 150, LEVELS),
    ("random with tracing levels", 100, TRACING_LEVELS),
):
    for number in range(count):
        ops: list[dict[str, Any]] = []
        for _ in range(rng.randint(5, 45)):
            pick = rng.random()
            message = rng.choice(hot if rng.random() < 0.4 else pool)
            if pick < 0.36:
                ops.append(app(rng.choice(APP_LOGGERS), rng.choice(levels), message))
            elif pick < 0.54:
                ops.append(
                    library(rng.choice(LIBRARY_LOGGERS), rng.choice(levels), message)
                )
            elif pick < 0.62:
                ops.append(once(rng.choice(APP_LOGGERS), rng.choice(causes), message))
            elif pick < 0.80:
                ops.append(advance(rng.choice(steps)))
            elif pick < 0.85:
                ops.append(
                    set_level(rng.choice(["debug", "info", "warning", "error", "x"]))
                )
            elif pick < 0.90:
                ops.append(
                    logger_level(
                        rng.choice([*APP_LOGGERS, *LIBRARY_LOGGERS, NAMESPACE]),
                        rng.choice([None, 10, 20, 30, 40, 50]),
                    )
                )
            elif pick < 0.92:
                ops.append(configure(rng.choice(ENVS), rng.choice(CONFIGS)))
            elif pick < 0.95:
                ops.append(SNAPSHOT)
            elif pick < 0.98:
                ops.append(ring(rng.choice([None, 1, 3, 20])))
            elif pick < 0.99:
                ops.append(stats(1_700_000_000.0 + rng.choice([0, 10, 100, 1000])))
            else:
                ops.append(CLEAR_RING)
        ops.append(ring())
        add(
            f"{label} {number}",
            ops,
            unix=round(rng.uniform(1.5e9, 1.9e9), rng.choice([0, 3, 6])),
            mono=rng.choice([0.0, 1.0, 5.0, 100.0, 12345.678]),
            offset=rng.choice([0, 28800, -18000, 19800, 3600]),
        )

write_vectors(
    "logging_pipeline",
    {
        "self_logger": {"python": SELF_NAME_PYTHON, "rust": SELF_NAME_RUST},
        "scenarios": scenarios,
    },
)
