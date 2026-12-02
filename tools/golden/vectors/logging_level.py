"""Record vectors for `logging::level`: level names, the phrase mapping, and the level rules.

Four sets. `level_name` is `logging.getLevelName`. `effective_level` is the phrase mapping of
`EnhancedLogger`. `resolve` is `get_log_level_from_config` for every pair of environment value and
config value, with the lines it logs. `runtime` is a run of `apply_runtime_log_level` and
`get_current_log_level` calls on the root logger.
"""

from __future__ import annotations

import logging
import os
import sys
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import enhanced_logging as el  # noqa: E402
from ai_intervention_agent.config_manager import config_manager  # noqa: E402

data: dict[str, Any] = {}
data["constants"] = {
    "valid_log_levels": list(el.VALID_LOG_LEVELS),
    "log_level_map": el.LOG_LEVEL_MAP,
    "env_var": el._LOG_LEVEL_ENV_VAR,
}
data["level_name"] = [{"in": n, "out": logging.getLevelName(n)} for n in range(-3, 130)]

logger = el.EnhancedLogger("vectors.level")
data["level_mapping"] = [[k, v] for k, v in logger.level_mapping.items()]
phrases = list(logger.level_mapping)
messages = [
    "",
    "nothing to see",
    "收到反馈",
    "反馈请求",
    "Web UI",
    "服务启动",
    *phrases,
    *[f"prefix {p} suffix" for p in phrases],
    *[f"{p}\n{p}" for p in phrases],
    *[f"{a} then {b}" for a in phrases for b in phrases if a != b],
    *tricky_strings(1109, 60, 16),
]
data["effective_level"] = [
    {"message": m, "level": level, "out": logger._get_effective_level(m, level)}
    for m in messages
    for level in (10, 20, 30, 40, 50, 25)
]

ENVS: list[str | None] = [
    None,
    "",
    " ",
    "\t\n",
    "debug",
    "INFO",
    " warning ",
    "Error\n",
    "critical",
    "\u2003info\u2003",
    "\u00a0info",
    "ınfo",
    "ſerror",
    "İnfo",
    "bogus",
    "warn",
    "10",
    "info please",
    "DEBUG'",
    "中文",
]
CONFIGS = [
    "WARNING",
    "warning",
    "Info",
    "DEBUG",
    "ERROR",
    "critical",
    " info",
    "info ",
    "ınfo",
    "ſerror",
    "İnfo",
    "bogus",
    "",
    "10",
    "warn",
    "中文",
]
captured: list[list[str]] = []


def recorder(level_name: str):
    def log(message: str, *args: object, **kwargs: object) -> None:
        captured.append([level_name, message])

    return log


resolve = []
with (
    mock.patch.object(el.enhanced_logger, "warning", recorder("WARNING")),
    mock.patch.object(el.enhanced_logger, "debug", recorder("DEBUG")),
):
    for env in ENVS:
        for config in CONFIGS:
            captured.clear()
            environ = {el._LOG_LEVEL_ENV_VAR: env} if env is not None else {}
            with (
                mock.patch.dict(os.environ, environ),
                mock.patch.object(
                    config_manager,
                    "get",
                    lambda key, default=None, c=config: {"log_level": c},
                ),
            ):
                if env is None:
                    os.environ.pop(el._LOG_LEVEL_ENV_VAR, None)
                level = el.get_log_level_from_config()
            resolve.append(
                {
                    "env": env,
                    "config": config,
                    "out": {
                        "level": logging.getLevelName(level),
                        "notices": [list(c) for c in captured],
                    },
                }
            )
data["resolve"] = resolve

NAMES = [
    "debug",
    "INFO",
    " warning ",
    "Error\n",
    "critical",
    "\u2003error\u2003",
    "ınfo",
    "ſerror",
    "WARNING",
    "DEBUG",
    "",
    " ",
    "verbose",
    "WARN",
    "10",
    "İNFO",
    "info please",
    "中文",
    "\x00",
]


def run(ops: list[dict[str, Any]]) -> list[Any]:
    """Run one sequence on the root logger of the baseline, which starts at WARNING."""
    el._apply_log_level(logging.WARNING)
    out: list[Any] = []
    with mock.patch.object(el.enhanced_logger, "info", lambda *a, **k: None):
        for op in ops:
            if "set" in op:
                try:
                    out.append({"ok": el.apply_runtime_log_level(op["set"])})
                except ValueError as exc:
                    out.append({"error": str(exc)})
            else:
                out.append(el.get_current_log_level())
    el._apply_log_level(logging.WARNING)
    return out


runtime = []
sequences = [
    [{"get": True}],
    *[[{"set": n}, {"get": True}] for n in NAMES],
    [
        {"set": "info"},
        {"set": "debug"},
        {"set": "error"},
        {"get": True},
        {"set": "warning"},
    ],
    [
        {"set": "bogus"},
        {"get": True},
        {"set": "ERROR"},
        {"set": "bogus"},
        {"get": True},
    ],
    [{"set": "CRITICAL"}, {"set": "critical"}, {"get": True}],
]
for ops in sequences:
    runtime.append({"ops": ops, "out": run(ops)})
data["runtime"] = runtime

write_vectors("logging_level", data)
