"""Record the helpers that start the Web UI process.

Before the manager starts the Web UI it builds the environment of the child
(`_web_ui_child_env`), picks the log file for its standard error (`_get_web_ui_log_path`), decides
how to cut it loose from this process (`_detached_spawn_kwargs`) and asks whether the port can be
bound (`_is_port_available`).

The log path runs against real directories. Each case names a state of the file system, the
recorder builds it in a temp directory and calls the baseline. The text of an operating system
error is the one of the platform that records, which is also the one that replays (macOS and
Linux give the same words). The port probe uses real sockets: a case says whether the port is
held by a listener or free, and the number of the port is not recorded.
"""

from __future__ import annotations

import contextlib
import os
import random
import shutil
import socket
import tempfile
from pathlib import Path
from typing import Any
from unittest import mock

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import service_manager as sm  # noqa: E402

LIMIT = 5 * 1024 * 1024
"""The size above which a log is emptied."""


class Lines:
    """A stand-in for the logger of `service_manager` that keeps level, text and once-key."""

    def __init__(self) -> None:
        self.calls: list[list[str]] = []

    def warning_once(self, key: str, message: str, *args: object) -> None:
        self.calls.append(["warning", message % args if args else message, key])

    def __getattr__(self, level: str) -> Any:
        def log(message: str, *args: object, **_kwargs: object) -> None:
            self.calls.append([level, message % args if args else message])

        return log


def clean(text: str, root: Path) -> str:
    """Name the temp directory `{dir}`, so that the vector does not hold a machine path."""
    return text.replace(str(root), "{dir}")


def safe_text(text: str) -> bool:
    """Can `os.environ` hold it? No NUL and no lone surrogate."""
    return "\0" not in text and not any(0xD800 <= ord(char) <= 0xDFFF for char in text)


# ----------------------------------------------------------------------------- the environment

ENV_NAMES = [
    "PATH",
    "HOME",
    "LANG",
    "LC_ALL",
    "PYTHONIOENCODING",
    "pythonioencoding",
    "PythonIOEncoding",
    "PYTHONIOENCODING2",
    "PYTHONUTF8",
    "AIIA_X",
    "中文",
    "A",
    "_",
    "a b",
    "with-dash",
    "emoji😀",
]
ENV_VALUES = [
    "",
    "utf-8",
    "utf-8:backslashreplace",
    "latin-1",
    "ascii:strict",
    "/usr/bin:/bin",
    "中文",
    "😀",
    "a=b",
    " padded ",
    "x" * 300,
]


def env_case(parent: list[list[str]]) -> dict[str, Any]:
    with mock.patch.dict(os.environ, dict(parent), clear=True):
        out = sm._web_ui_child_env()
    return {"parent": parent, "out": [[key, value] for key, value in out.items()]}


def envs() -> list[dict[str, Any]]:
    rng = random.Random(61)
    extra = [text for text in tricky_strings(62, 60, 12) if safe_text(text)]
    values = ENV_VALUES + extra
    cases: list[list[list[str]]] = [
        [],
        [["A", "1"]],
        [["PYTHONIOENCODING", "latin-1"]],
        [["PYTHONIOENCODING", "utf-8:backslashreplace"]],
        [["PYTHONIOENCODING", ""]],
        [["PYTHONIOENCODING", "latin-1"], ["B", "2"]],
        [["B", "2"], ["PYTHONIOENCODING", "latin-1"]],
        [["B", "2"], ["PYTHONIOENCODING", "latin-1"], ["C", "3"]],
        [["pythonioencoding", "latin-1"]],
        [["PythonIOEncoding", "latin-1"], ["PYTHONIOENCODING2", "x"]],
        [["PATH", "/usr/bin:/bin"], ["HOME", "/root"], ["LANG", "C"]],
        [["中文", "值"], ["emoji😀", "😀"]],
    ]
    for _ in range(120):
        names = rng.sample(ENV_NAMES, rng.randint(0, 8))
        cases.append([[name, rng.choice(values)] for name in names])
    return [env_case(parent) for parent in cases]


# ----------------------------------------------------------------------------- the log path


def build(root: Path, case: dict[str, Any]) -> Path:
    """Make the file system state that a case names. Returns the directory to pass."""
    script_dir = root / "app"
    logs_state = case["logs"]
    if logs_state == "parent_missing":
        return script_dir
    script_dir.mkdir()
    logs = script_dir / "logs"
    if logs_state in ("dir", "symlink_dir"):
        if logs_state == "dir":
            logs.mkdir()
        else:
            (script_dir / "real").mkdir()
            logs.symlink_to("real", target_is_directory=True)
        log = logs / "web_ui.log"
        spec = case.get("log")
        if spec is not None and "size" in spec:
            log.write_bytes(b"x" * spec["size"])
        elif spec is not None and spec.get("dir"):
            log.mkdir()
    elif logs_state == "file":
        logs.write_text("a file", encoding="utf-8")
    elif logs_state == "dangling":
        logs.symlink_to("nowhere")
    return script_dir


def log_case(case: dict[str, Any]) -> dict[str, Any]:
    root = Path(tempfile.mkdtemp(prefix="aiia-spawn-"))
    try:
        script_dir = build(root, case)
        stub = Lines()
        with mock.patch.object(sm, "logger", stub):
            path = sm._get_web_ui_log_path(script_dir)
        log = script_dir / "logs" / "web_ui.log"
        kind = None
        size = None
        if log.is_dir():
            kind = "dir"
        elif log.is_file():
            kind = "file"
            size = log.stat().st_size
        return {
            **case,
            "out": {
                "path": None if path is None else str(path.relative_to(script_dir)),
                "kind": kind,
                "size": size,
                "lines": [[clean(part, root) for part in line] for line in stub.calls],
            },
        }
    finally:
        shutil.rmtree(root, ignore_errors=True)


def logs() -> list[dict[str, Any]]:
    rng = random.Random(63)
    sizes = [0, 1, 1000, LIMIT - 1, LIMIT, LIMIT + 1, LIMIT + 2, 6 * 1024 * 1024]
    cases: list[dict[str, Any]] = [{"logs": "absent"}]
    for state in ("dir", "symlink_dir"):
        cases.append({"logs": state})
        cases.append({"logs": state, "log": {"dir": True}})
        cases.extend({"logs": state, "log": {"size": size}} for size in sizes)
    cases.extend({"logs": state} for state in ("file", "dangling", "parent_missing"))
    # Mixed states in a random order, so that no case relies on the one before it.
    states = ["absent", "dir", "symlink_dir", "file", "dangling", "parent_missing"]
    for _ in range(24):
        state = rng.choice(states)
        case: dict[str, Any] = {"logs": state}
        if state in ("dir", "symlink_dir") and rng.random() < 0.8:
            case["log"] = {"size": rng.choice([*sizes, rng.randint(0, LIMIT * 2)])}
        cases.append(case)
    return [log_case(case) for case in cases]


# ----------------------------------------------------------------------------- the detachment

PLATFORMS = [
    "win32",
    "linux",
    "darwin",
    "cygwin",
    "msys",
    "freebsd14",
    "openbsd7",
    "netbsd9",
    "aix",
    "sunos5",
    "emscripten",
    "wasi",
    "android",
    "ios",
    "",
    "WIN32",
    "Win32",
    "win32 ",
    " win32",
    "windows",
    "nt",
    "posix",
    "win64",
    "linux2",
]


def detaches() -> list[dict[str, Any]]:
    return [
        {"platform": platform, "out": sm._detached_spawn_kwargs(platform)}
        for platform in PLATFORMS
    ]


# ----------------------------------------------------------------------------- the port probe


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.bind(("127.0.0.1", 0))
        return int(probe.getsockname()[1])


PROBE_HOSTS = [
    "127.0.0.1",
    "localhost",
    "0.0.0.0",
    "",
    "256.256.256.256",
    "8.8.8.8",
    "192.0.2.1",
]


# A failure to bind has the same words in the baseline and in the Rust resolver. A failed name
# lookup does not, so the log lines are compared for the bind failures only.
BIND_FAILURES = {
    ("127.0.0.1", True),
    ("localhost", True),
    ("8.8.8.8", False),
    ("192.0.2.1", False),
}


def probe_case(host: str, held: bool) -> dict[str, Any]:
    stub = Lines()
    with contextlib.ExitStack() as stack:
        if held:
            server = stack.enter_context(
                socket.create_server(("127.0.0.1", 0), family=socket.AF_INET)
            )
            port = int(server.getsockname()[1])
        else:
            port = free_port()
        with mock.patch.object(sm, "logger", stub):
            out = sm._is_port_available(host, port)
    lines = [
        [level, text.replace(f":{port},", ":{port},")] for level, text in stub.calls
    ]
    return {
        "host": host,
        "held": held,
        "out": out,
        "lines": lines if (host, held) in BIND_FAILURES else None,
    }


def probes() -> list[dict[str, Any]]:
    cases = []
    for host in PROBE_HOSTS:
        cases.append(probe_case(host, held=False))
    # A listener on the loopback holds the port for the names that mean the loopback only. The
    # wildcard against a listener on one address depends on the system, so it is not a case.
    for host in ("127.0.0.1", "localhost"):
        cases.append(probe_case(host, held=True))
    return cases


def main() -> None:
    write_vectors(
        "service_spawn",
        {
            "constants": {"limit": LIMIT},
            "env": envs(),
            "log": logs(),
            "detach": detaches(),
            "probe": probes(),
        },
    )


if __name__ == "__main__":
    main()
