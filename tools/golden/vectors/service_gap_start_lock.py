"""Record the decisions of the start lock that Python makes and the Rust lock must repeat.

`test_two_mcp_processes_start_the_web_ui_one_by_one.py` tests the lock with threads, files and
mocks. Most of what it says is a behavior of the file system, and a Rust test locks that on the
real file system. Four things are plain values, and they are recorded here:

- where the lock file is (`_start_lock_file`) for a configuration file and a port, and that it is
  nowhere when the configuration file has no name;
- how long a process waits for the lock and how often it asks (`_START_LOCK_WAIT_SECONDS` and the
  sleep of `_take_file_lock`);
- the line that a process logs when the other start does not end (`warning_once`), for several
  waits, because the number is written with `:.0f` and a Rust format may round a half the other
  way;
- the line that a process logs when the file cannot be locked at all (`debug`), for a directory
  that cannot be made.

The values come from the module, so a change in Python changes the vector.
"""

from __future__ import annotations

import os
import tempfile
import time
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import MagicMock, patch

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import service_manager  # noqa: E402
from ai_intervention_agent.server_config import WebUIConfig  # noqa: E402

# Configuration files that a user may have and that expose how a path is cut and joined: an
# absolute one, a bare name, the root, a relative one with a dot, a doubled slash, a dot in the
# middle, text that is not ASCII, and a space.
CONFIG_FILES = [
    "/home/a/.config/ai-intervention-agent/config.toml",
    "config.toml",
    "/",
    "/config.toml",
    "relative/dir/config.toml",
    "./config.toml",
    "./sub/./config.toml",
    "sub//config.toml",
    "sub/../config.toml",
    "/tmp/with space/配置.toml",
    "/a/b/",
]
PORTS = [8080, 1024, 65535]

# The waits that the warning is recorded for: halves round to even in Python, and 20 is the one
# that a user sees.
WAITS = [0.0, 0.2, 0.5, 0.6, 1.0, 1.5, 2.5, 3.5, 20.0, 20.4, 20.5, 59.5]

# A directory that cannot be made on any system: the parent is a device, not a directory.
UNLOCKABLE = "/dev/null/sub/.web-ui-start-{port}.lock"


def lock_file_of(config_file: str | None, port: int) -> str | None:
    """`_start_lock_file` with the configuration of a user whose file is `config_file`."""
    holder = SimpleNamespace(config_file=config_file)
    with patch.object(service_manager, "get_config", return_value=holder):
        path = service_manager._start_lock_file(
            WebUIConfig(host="127.0.0.1", port=port)
        )
    return None if path is None else str(path)


def poll_seconds() -> list[float]:
    """The pauses of `_take_file_lock` while another file holds the lock."""
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "start.lock"
        holder = service_manager._take_file_lock(path, 1.0)
        assert holder is not None
        pauses: list[float] = []
        real_sleep = time.sleep

        def sleep(seconds: float) -> None:
            pauses.append(seconds)
            real_sleep(seconds)

        try:
            with patch.object(service_manager.time, "sleep", side_effect=sleep):
                assert service_manager._take_file_lock(path, 0.2) is None
        finally:
            service_manager._release_file_lock(holder)
    assert pauses
    return sorted(set(pauses))


def warning_for(wait: float, port: int) -> dict[str, Any]:
    """What the context manager logs when the lock is not free for `wait` seconds.

    The wait is not waited for: `_take_file_lock` answers "not free" at once, which is what it
    answers after the wait. Only the number in the text differs between the waits.
    """
    warned = MagicMock()
    with (
        patch.object(service_manager, "_START_LOCK_WAIT_SECONDS", wait),
        patch.object(service_manager, "_take_file_lock", return_value=None),
        patch.object(service_manager.logger, "warning_once", warned),
        patch.object(
            service_manager,
            "get_config",
            return_value=SimpleNamespace(config_file="/home/a/config.toml"),
        ),
        service_manager._one_mcp_process_starts_the_web_ui(
            WebUIConfig(host="127.0.0.1", port=port)
        ),
    ):
        pass
    warned.assert_called_once()
    cause, text = warned.call_args.args
    return {"wait": wait, "port": port, "cause": cause, "text": text}


def debug_for_unlockable(port: int) -> dict[str, Any]:
    """What the context manager logs when the lock file cannot be opened or made."""
    path = UNLOCKABLE.format(port=port)
    debugged = MagicMock()
    ran: list[str] = []
    with (
        patch.object(service_manager, "_start_lock_file", return_value=Path(path)),
        patch.object(service_manager.logger, "debug", debugged),
        service_manager._one_mcp_process_starts_the_web_ui(
            WebUIConfig(host="127.0.0.1", port=port)
        ),
    ):
        ran.append("block")
    assert ran == ["block"]
    debugged.assert_called_once()
    (text,) = debugged.call_args.args
    return {"path": path, "port": port, "text": text}


def main() -> None:
    assert not os.path.exists("/dev/null/sub")
    paths = [
        {
            "config_file": config_file,
            "port": port,
            "lock_file": lock_file_of(config_file, port),
        }
        for config_file in [*CONFIG_FILES, None]
        for port in PORTS
    ]
    data: dict[str, Any] = {
        "paths": paths,
        "numbers": {
            "wait_seconds": service_manager._START_LOCK_WAIT_SECONDS,
            "poll_seconds": poll_seconds(),
        },
        "warnings": [warning_for(wait, 18080) for wait in WAITS],
        "unlockable": [debug_for_unlockable(port) for port in (1024, 18080)],
    }
    write_vectors("service_gap_start_lock", data)


if __name__ == "__main__":
    main()
