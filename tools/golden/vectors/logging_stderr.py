"""Record vectors for the stderr of the real logging, from a real process.

The recorder starts the baseline in a child process, with its real stderr sink, and has it make
a list of log calls: lines of the application, lines of libraries, a forged line break, secrets,
a repeated line, a `warning_once` and an `event`. It keeps what the child wrote to stderr, with
the time at the start of each line replaced by `<time>`. The Rust test starts the real
subscriber in a child process and compares the bytes.

Run without arguments to record. The child mode is `--child ops.json`.
"""

from __future__ import annotations

import json
import logging
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import REPO, isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import enhanced_logging as el  # noqa: E402

SELF_NAME_PYTHON = "ai_intervention_agent.enhanced_logging"
SELF_NAME_RUST = "ai_intervention_agent.logging"
CHILD = "ai_intervention_agent.child"


def untag(tagged: dict[str, Any]) -> Any:
    """The Python value of a tagged JSON value, as in `logging_event.py`."""
    ((tag, payload),) = tagged.items()
    if tag in ("s", "b"):
        return payload
    if tag == "i":
        return int(payload)
    if tag == "f":
        return float(payload)
    assert tag == "n", tag
    return None


OPS: list[dict[str, Any]] = [
    {"op": "level", "level": "debug"},
    {"op": "app", "logger": CHILD, "level": 20, "message": "plain line"},
    {
        "op": "app",
        "logger": CHILD,
        "level": 30,
        "message": "first\n2026-12-02 10:00:00,000 - ai_intervention_agent.child - ERROR - forged",
    },
    {"op": "app", "logger": CHILD, "level": 30, "message": "\nsk-" + "a" * 30},
    {
        "op": "app",
        "logger": CHILD,
        "level": 30,
        "message": "password=hunter22 carriage\rreturn nul\x00end",
    },
    {
        "op": "app",
        "logger": CHILD,
        "level": 40,
        "message": "token ghp_" + "b" * 36 + " and https://user:pass@example.com/x",
    },
    {"op": "app", "logger": CHILD, "level": 20, "message": "收到反馈请求"},
    {"op": "app", "logger": CHILD, "level": 20, "message": "服务启动失败"},
    {"op": "app", "logger": CHILD, "level": 30, "message": "twice"},
    {"op": "app", "logger": CHILD, "level": 30, "message": "twice"},
    {"op": "app", "logger": CHILD + ".sub", "level": 30, "message": "twice"},
    {"op": "once", "logger": CHILD, "cause": "disk", "message": "disk is read only"},
    {
        "op": "once",
        "logger": CHILD,
        "cause": "disk",
        "message": "disk is still read only",
    },
    {
        "op": "event",
        "logger": CHILD,
        "name": "task.created",
        "context": [
            ["task_id", {"s": "t 1"}],
            ["count", {"i": "3"}],
            ["ok", {"b": True}],
            ["ratio", {"f": "0.5"}],
            ["nothing", {"n": None}],
        ],
    },
    {
        "op": "library",
        "logger": "hyper.util",
        "level": 30,
        "message": "library warning\nwith newline and password=hunter22",
    },
    {"op": "library", "logger": "lib.client", "level": 10, "message": "library debug"},
    {
        "op": "library",
        "logger": "lib.client",
        "level": 20,
        "message": "unicode ü 中文 😀",
    },
    {"op": "level", "level": "error"},
    {"op": "app", "logger": CHILD, "level": 30, "message": "dropped warning"},
    {
        "op": "library",
        "logger": "hyper.util",
        "level": 30,
        "message": "dropped library warning",
    },
    {"op": "app", "logger": CHILD, "level": 40, "message": "shown error"},
    {"op": "level", "level": "bogus"},
    {"op": "level", "level": "warning"},
    {"op": "app", "logger": CHILD, "level": 20, "message": "dropped info"},
    {"op": "app", "logger": CHILD, "level": 30, "message": "shown warning"},
]


def child(ops_path: str) -> None:
    """Make the log calls of the scenario in this process, with the real stderr sink."""
    loggers: dict[str, el.EnhancedLogger] = {}

    def logger_for(name: str) -> el.EnhancedLogger:
        if name not in loggers:
            loggers[name] = el.EnhancedLogger(name)
        return loggers[name]

    for op in json.loads(Path(ops_path).read_text(encoding="utf-8")):
        kind = op["op"]
        if kind == "level":
            try:
                el.apply_runtime_log_level(op["level"])
            except ValueError:
                pass
        elif kind == "app":
            logger_for(op["logger"]).log(op["level"], op["message"])
        elif kind == "once":
            logger_for(op["logger"]).warning_once(op["cause"], op["message"])
        elif kind == "event":
            context = {key: untag(value) for key, value in op["context"]}
            logger_for(op["logger"]).event(op["name"], **context)
        else:
            assert kind == "library", kind
            logging.getLogger(op["logger"]).log(op["level"], op["message"])


def record() -> None:
    with tempfile.TemporaryDirectory(prefix="aiia-stderr-") as tmp:
        ops_path = Path(tmp) / "ops.json"
        ops_path.write_text(json.dumps(OPS, ensure_ascii=False), encoding="utf-8")
        env = {
            **os.environ,
            "PYTHONPATH": str(REPO / "src"),
            "PYTHONUTF8": "1",
            "AI_INTERVENTION_AGENT_CONFIG_FILE": str(Path(tmp) / "config.toml"),
            "TZ": "UTC",
        }
        env.pop("AI_INTERVENTION_AGENT_LOG_LEVEL", None)
        result = subprocess.run(
            [sys.executable, __file__, "--child", str(ops_path)],
            env=env,
            capture_output=True,
            check=True,
        )
    assert not result.stdout, result.stdout
    stderr = re.sub(
        rb"(?m)^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d,\d{3}", b"<time>", result.stderr
    ).decode("utf-8")
    stderr = stderr.replace(f" - {SELF_NAME_PYTHON} - ", f" - {SELF_NAME_RUST} - ")
    write_vectors(
        "logging_stderr",
        {
            "ops": OPS,
            "stderr": stderr,
            "self_logger": {"python": SELF_NAME_PYTHON, "rust": SELF_NAME_RUST},
        },
    )


if len(sys.argv) == 3 and sys.argv[1] == "--child":
    child(sys.argv[2])
else:
    record()
