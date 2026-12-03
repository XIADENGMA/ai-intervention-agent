"""Record vectors for how the Web UI process starts and ends (`web_ui.py`, `remote_environment.py`).

Three sets.

`remote`: `detect_remote_environment` over the four environment variables that it reads and the
text of `/proc/version`, which a case gives as bytes, as a missing file or as a directory.

`runs`: the `__main__` block of `web_ui.py`, run the way `python -m ai_intervention_agent.web_ui`
runs it, with the server itself replaced by a stub. The stub hands the UI an answer chosen by the
case and returns at once. A case records what the process printed, its exit code, the values that
the UI started with, the address that Flask was told to serve, and the text of the output file.

`timeouts`: `_get_default_auto_resubmit_timeout_from_config` over the `[feedback]` table of a real
config file.

`sections`: the same function over a `[feedback]` table that a test hands over as it is. The
manager validates a table before it gives it out, so a real config file never shows these values
to the function. The cases pin down what the function itself does with them.

`binds`: the real `Flask.run` on a port that another socket holds. A case records what it wrote to
standard error and how it ended. The port is written as `{PORT}`.

`refused`: the same text for a bind that a stand-in refuses with "Address already in use", on a
platform and a port that the case names. Werkzeug adds a line about AirPlay on macOS for port 5000,
and no real run can show that on every machine.

Run from the repository root:

    PYTHONPATH=src python tools/golden/vectors/service_web_run.py
"""

from __future__ import annotations

import contextlib
import errno
import io
import logging
import os
import runpy
import shutil
import signal
import socket
import socketserver
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

from flask import Flask  # noqa: E402
from werkzeug.serving import BaseWSGIServer  # noqa: E402

import ai_intervention_agent.web_ui as web_ui  # noqa: E402
from ai_intervention_agent import remote_environment, task_queue_singleton  # noqa: E402
from ai_intervention_agent.config_manager import ConfigManager  # noqa: E402
from ai_intervention_agent.web_ui_mdns import MdnsMixin  # noqa: E402
from ai_intervention_agent.web_ui_routes.lease import LeaseRoutesMixin  # noqa: E402

REMOTE_VARIABLES = ("SSH_CONNECTION", "SSH_CLIENT", "WSL_DISTRO_NAME", "WSL_INTEROP")
SOURCE_ADDRESS = "203.0.113.5 51234 192.0.2.1 22"
NO_REMOTE = {
    "is_ssh": False,
    "is_wsl": False,
    "ssh_source": None,
    "wsl_source": None,
}


def remote_case(env: dict[str, str], proc: dict[str, Any] | None) -> dict[str, Any]:
    """`proc` is None for a missing file, `{"dir": true}` or `{"hex": "..."}`."""
    return {"env": env, "proc": proc}


def record_remote(case: dict[str, Any]) -> dict[str, Any]:
    root = Path(tempfile.mkdtemp(prefix="aiia-remote-"))
    try:
        proc = case["proc"]
        path = root / "version"
        if proc is None:
            pass
        elif proc.get("dir"):
            path.mkdir()
        else:
            path.write_bytes(bytes.fromhex(proc["hex"]))
        saved = {name: os.environ.pop(name, None) for name in REMOTE_VARIABLES}
        try:
            os.environ.update(case["env"])
            with mock.patch.object(remote_environment, "_PROC_VERSION_PATH", str(path)):
                found = remote_environment.detect_remote_environment()
        finally:
            for name in REMOTE_VARIABLES:
                os.environ.pop(name, None)
            for name, old in saved.items():
                if old is not None:
                    os.environ[name] = old
    finally:
        shutil.rmtree(root, ignore_errors=True)
    # The file is the source of the answer, and its path is a temp path. `{PROC}` stands for it.
    output = {
        key: "{PROC}" if value == str(path) else value
        for key, value in dict(found).items()
    }
    return {"input": case, "output": output}


def hex_of(text: str) -> str:
    return text.encode("utf-8").hex()


def remote_cases() -> list[dict[str, Any]]:
    absent = None
    cases = [remote_case({}, absent)]
    # One variable at a time, with values that are, or are not, more than white space.
    values = [
        SOURCE_ADDRESS,
        "x",
        "",
        " ",
        "\t\n",
        "\x1c",
        "\x1f",
        "\x85",
        "\xa0",
        "\u3000",
        "\u200b",
        " x ",
        "Ubuntu-22.04",
        "/run/WSL/1_interop",
    ]
    for name in REMOTE_VARIABLES:
        for value in values:
            cases.append(remote_case({name: value}, absent))
    for first, second in [
        ("SSH_CONNECTION", "SSH_CLIENT"),
        ("WSL_DISTRO_NAME", "WSL_INTEROP"),
        ("SSH_CONNECTION", "WSL_DISTRO_NAME"),
        ("SSH_CLIENT", "WSL_INTEROP"),
    ]:
        cases.append(remote_case({first: SOURCE_ADDRESS, second: "Debian"}, absent))
        cases.append(remote_case({first: " ", second: "Debian"}, absent))
        cases.append(remote_case({first: SOURCE_ADDRESS, second: ""}, absent))
    cases.append(remote_case(dict.fromkeys(REMOTE_VARIABLES, "x"), absent))

    kernels = [
        "Linux version 5.15.0-microsoft-standard (oe-user@oe-host) (x86_64-msft-linux-gcc)",
        "Linux version 4.4.0-19041-Microsoft (Microsoft@Microsoft.com)",
        "Linux version 6.5.0-generic (build@host)",
        "MICROSOFT",
        "microsoft",
        "MiCrOsOfT",
        "micro soft",
        "microsof",
        "",
        "\n",
        "microsoft\n",
        "\ufeffmicrosoft",
        "\u0130microsoft",
        "m\u0130crosoft",
        "MICROSOFT\u212a",
        "Linux version 5.10.0-wsl2 (microsoft)",
        "x" * 5000 + "microsoft",
    ]
    for text in kernels:
        cases.append(remote_case({}, {"hex": hex_of(text)}))
    for raw in [
        "ff",
        "fffe",
        "6d6963726f736f6674ff",
        "ff6d6963726f736f6674",
        "c0af",
        "eda080",
    ]:
        cases.append(remote_case({}, {"hex": raw}))
    cases.append(remote_case({}, {"dir": True}))
    cases.append(
        remote_case({"WSL_DISTRO_NAME": "Ubuntu"}, {"hex": hex_of("microsoft")})
    )
    cases.append(remote_case({"SSH_CLIENT": "a"}, {"hex": hex_of("microsoft")}))
    cases.append(remote_case({"WSL_DISTRO_NAME": " "}, {"hex": hex_of("microsoft")}))
    return cases


# ---------------------------------------------------------------------------------------------


def run_main(
    argv: list[str],
    answer: Any,
    remote: dict[str, Any] | None,
) -> dict[str, Any]:
    """Run `python -m ai_intervention_agent.web_ui <argv>` with a stub in place of the server."""
    root = Path(tempfile.mkdtemp(prefix="aiia-run-"))
    seen: dict[str, Any] = {}

    def start_lease_monitor(self: Any) -> None:
        seen["ui"] = {
            "prompt": self.current_prompt,
            "options": list(self.current_options),
            "task_id": self.current_task_id,
            "auto_resubmit_timeout": self.current_auto_resubmit_timeout,
            "has_content": self.has_content,
            "initial_empty": self.initial_empty,
            "host": self.host,
            "port": self.port,
            "external_base_url": self.external_base_url,
            "mdns_hostname": self.mdns_hostname,
            "trusted_hosts": list(self.trusted_hosts),
            "exit_when_unused": self.exit_when_unused,
        }
        self.feedback_result = answer

    def serve(self: Any, host: Any = None, port: Any = None, **options: Any) -> None:
        seen["served"] = {
            "host": host,
            "port": port,
            "debug": options.get("debug"),
            "use_reloader": options.get("use_reloader"),
            "load_dotenv": options.get("load_dotenv"),
        }

    real_argv = [
        str(root / part[len("{OUT}/") :]) if part.startswith("{OUT}/") else part
        for part in argv
    ]
    stdout = io.StringIO()
    code: Any = None
    previous_main = sys.modules.get("__main__")
    previous_alias = sys.modules.get("ai_intervention_agent.web_ui")
    previous_argv = sys.argv
    task_queue_singleton._global_task_queue = None
    task_queue_singleton._bound_port = None
    home = os.environ.get("HOME")
    os.environ["HOME"] = str(root)
    try:
        with contextlib.ExitStack() as stack:
            stack.enter_context(
                mock.patch.object(
                    remote_environment,
                    "detect_remote_environment",
                    lambda: dict(remote if remote is not None else NO_REMOTE),
                )
            )
            stack.enter_context(mock.patch.object(Flask, "run", serve))
            stack.enter_context(
                mock.patch.object(
                    LeaseRoutesMixin, "_start_lease_monitor", start_lease_monitor
                )
            )
            stack.enter_context(
                mock.patch.object(
                    LeaseRoutesMixin, "_stop_lease_monitor", lambda self: None
                )
            )
            stack.enter_context(
                mock.patch.object(MdnsMixin, "_start_mdns_if_needed", lambda self: None)
            )
            stack.enter_context(
                mock.patch.object(
                    MdnsMixin, "_start_mdns_auto_refresh", lambda self: None
                )
            )
            stack.enter_context(
                mock.patch.object(MdnsMixin, "_stop_mdns", lambda self: None)
            )
            stack.enter_context(
                mock.patch.object(signal, "signal", lambda *a, **k: None)
            )
            stack.enter_context(
                mock.patch.object(
                    task_queue_singleton,
                    "_default_persist_path",
                    lambda: root / "data" / "tasks.json",
                )
            )
            sys.argv = ["web_ui.py", *real_argv]
            try:
                with (
                    contextlib.redirect_stdout(stdout),
                    contextlib.redirect_stderr(io.StringIO()),
                ):
                    runpy.run_module(
                        "ai_intervention_agent.web_ui",
                        run_name="__main__",
                        alter_sys=True,
                    )
            except SystemExit as exit_:
                code = exit_.code
    finally:
        sys.argv = previous_argv
        if previous_main is not None:
            sys.modules["__main__"] = previous_main
        if previous_alias is not None:
            sys.modules["ai_intervention_agent.web_ui"] = previous_alias
        if home is None:
            os.environ.pop("HOME", None)
        else:
            os.environ["HOME"] = home
    files = {
        str(path.relative_to(root)): path.read_text(encoding="utf-8")
        for path in sorted(root.rglob("*.json"))
        if "data" not in path.relative_to(root).parts
    }
    shutil.rmtree(root, ignore_errors=True)
    return {
        "input": {"argv": argv, "answer": answer, "remote": remote},
        "output": {
            "stdout": stdout.getvalue(),
            "code": code,
            "ui": seen.get("ui"),
            "served": seen.get("served"),
            "files": files,
        },
    }


def run_cases() -> list[dict[str, Any]]:
    cases: list[tuple[list[str], Any, dict[str, Any] | None]] = []
    spawn = [
        "--prompt",
        "",
        "--predefined-options",
        "",
        "--host",
        "127.0.0.1",
        "--port",
        "8081",
        "--external-base-url",
        "",
        "--mdns-hostname",
        "ai.local",
        "--trusted-hosts",
        "",
        "--exit-when-unused",
    ]
    cases.append((spawn, None, None))
    cases.append(([], None, None))
    cases.append((["--exit-when-unused"], None, None))
    cases.append(
        (
            [
                "--prompt",
                "pick one",
                "--predefined-options",
                "a|||b|||c",
                "--task-id",
                "t-1",
                "--auto-resubmit-timeout",
                "60",
                "--host",
                "0.0.0.0",
                "--port",
                "9000",
                "--external-base-url",
                "https://ai.example.com",
                "--mdns-hostname",
                "desk.local",
                "--trusted-hosts",
                "ai.example.com, 10.0.0.5 ,,",
            ],
            None,
            None,
        )
    )

    # What the banner says for each address, with and without a remote session.
    ssh = {**NO_REMOTE, "is_ssh": True, "ssh_source": "SSH_CONNECTION"}
    ssh_client = {**NO_REMOTE, "is_ssh": True, "ssh_source": "SSH_CLIENT"}
    wsl = {**NO_REMOTE, "is_wsl": True, "wsl_source": "WSL_DISTRO_NAME"}
    wsl_proc = {**NO_REMOTE, "is_wsl": True, "wsl_source": "/proc/version"}
    both = {**ssh, "is_wsl": True, "wsl_source": "WSL_INTEROP"}
    hosts = [
        "127.0.0.1",
        "localhost",
        "0.0.0.0",
        "192.168.1.5",
        "::1",
        "::",
        "ai.example.com",
        "LOCALHOST",
        "127.0.0.2",
        "",
    ]
    for host in hosts:
        for port in ["8080", "1", "65535"]:
            for remote in [None, ssh, wsl]:
                cases.append((["--host", host, "--port", port], None, remote))
    for host in ["127.0.0.1", "localhost"]:
        for remote in [ssh_client, wsl_proc, both]:
            cases.append((["--host", host, "--port", "18080"], None, remote))
    for remote in [ssh, wsl]:
        cases.append((["--host", "0.0.0.0", "--port", "18080"], None, remote))

    # The separators that split the options and the trusted hosts.
    for options in [
        "a|||b",
        "a|||b|||",
        "|||a",
        "|||",
        "||||||",
        "a||b",
        "a|b",
        " a ||| b ",
        "a|||||b",
        "a||||b",
        "中文|||😀|||x y",
        "one",
        "a\nb|||c",
    ]:
        cases.append((["--prompt", "p", "--predefined-options", options], None, None))
    for trusted in [
        "a,b",
        " a , b ",
        ",,,",
        "a,,b",
        "\u3000a\u3000,\x1cb\x1c",
        "\xa0a\xa0",
        "a, ,b",
        "ai.example.com,10.0.0.5",
        "a",
        " ",
        "[::1],b",
    ]:
        cases.append((["--trusted-hosts", trusted], None, None))

    # The countdown is clamped, and zero turns it off.
    for timeout in [
        "0",
        "-1",
        "-100",
        "1",
        "5",
        "9",
        "10",
        "11",
        "240",
        "3599",
        "3600",
        "3601",
        "99999",
        "+30",
        " 30 ",
        "1_0",
        "007",
    ]:
        cases.append((["--auto-resubmit-timeout", timeout], None, None))

    # The first task and the empty one.
    for prompt in ["", "hello", "# Title\n\n- a\n- b", "中文提示 😀", " ", "\n"]:
        cases.append((["--prompt", prompt], None, None))
    for task_id in ["", "t", "任务-1", "a" * 200]:
        cases.append((["--prompt", "p", "--task-id", task_id], None, None))

    # Arguments that argparse refuses, and the form `--name=value`.
    for bad in [
        ["--port", "abc"],
        ["--port", ""],
        ["--port"],
        ["--auto-resubmit-timeout", "x"],
        ["--bogus"],
        ["--exit-when-unused=1"],
        ["positional"],
    ]:
        cases.append((bad, None, None))
    cases.append((["--port=8082", "--prompt=eq", "--host=0.0.0.0"], None, None))

    # A flag that is given twice keeps its last value. The contract harness depends on it: it
    # starts the server with `--prompt ""` and appends the flags of the scenario.
    for repeated in [
        ["--prompt", "first", "--prompt", "second"],
        ["--prompt=first", "--prompt", "second"],
        ["--port", "9000", "--port", "9001"],
        ["--host", "0.0.0.0", "--host", "localhost"],
        ["--auto-resubmit-timeout", "5", "--auto-resubmit-timeout", "60"],
        ["--predefined-options", "a|||b", "--predefined-options", "c"],
        ["--task-id", "one", "--task-id", "two"],
        ["--exit-when-unused", "--exit-when-unused"],
        [
            *spawn,
            "--prompt",
            "later",
            "--predefined-options",
            "x|||y",
            "--task-id",
            "t-9",
        ],
        [*spawn, "--auto-resubmit-timeout", "77"],
        ["--port", "9000", "--port", "abc"],
    ]:
        cases.append((repeated, None, None))

    # argparse takes the start of a long name when no other name starts the same way, and
    # refuses it when two do.
    for short in [
        ["--prom", "hi"],
        ["--pro=hi"],
        ["--pred", "a|||b"],
        ["--task", "t-2"],
        ["--auto", "30"],
        ["--auto-resubmit", "-5"],
        ["--ho", "0.0.0.0", "--po", "9100"],
        ["--ext", "https://ai.example.com"],
        ["--exi"],
        ["--m", "desk.local"],
        ["--tr", "a,b"],
        ["--ex"],
        ["--t", "x"],
        ["--p", "x"],
        ["--pr", "x"],
        ["--port-"],
        ["--prompts", "x"],
    ]:
        cases.append((short, None, None))
    cases.append((["--ou", "{OUT}/short.json"], {"user_input": "x"}, None))

    # The summary that follows the answer.
    base = ["--prompt", "p"]
    answers: list[Any] = [
        {},
        {"user_input": ""},
        {"user_input": "hello"},
        {"user_input": "line one\nline two"},
        {"user_input": "中文 😀"},
        {"user_input": "hello", "selected_options": ["a", "b"], "images": []},
        {"user_input": "", "selected_options": ["a"], "images": [{"data": "x"}]},
        {
            "user_input": "",
            "selected_options": [],
            "images": [{"data": "x"}, {"data": "y"}],
        },
        {"selected_options": ["multi\nline", "second"]},
        {"selected_options": "a"},
        {"selected_options": None},
        {"selected_options": {"a": 1}},
        {"selected_options": []},
        {"images": "x"},
        {"images": None},
        {"images": {"a": 1}},
        {"images": [1, 2, 3]},
        {"user_input": 5},
        {"user_input": 0},
        {"user_input": True},
        {"user_input": False},
        {"user_input": None},
        {"user_input": 1.5},
        {"user_input": ["a", "b"]},
        {"user_input": {"k": "v"}},
        {"user_input": "x", "extra": 1},
        {"extra": 1},
        {"user_input": "  "},
        {"user_input": "a" * 3000},
        {"user_input": "tab\there", "selected_options": ["- already dashed"]},
    ]
    for answer in answers:
        cases.append((base, answer, None))
    for text in tricky_strings(7, 12, 30):
        cases.append((base, {"user_input": text, "selected_options": [text]}, None))

    # The file that holds the answer.
    for answer in [
        None,
        {},
        {"user_input": "hello", "selected_options": ["a"], "images": []},
        {
            "user_input": '中文 \U0001f600 "quoted" \\ back',
            "selected_options": [],
            "images": [{"data": "x"}],
        },
        {"user_input": "line\nbreak", "extra": [1, 2, {"a": None}]},
        {"user_input": 1.5, "n": 10**12, "f": 0.1},
    ]:
        cases.append((["--output-file", "{OUT}/out.json"], answer, None))
    cases.append(
        (["--output-file", "{OUT}/deep/er/out.json"], {"user_input": "x"}, None)
    )
    cases.append((["--output-file", "~/home-out.json"], {"user_input": "x"}, None))
    cases.append((["--output-file", ""], {"user_input": "x"}, None))
    cases.append((["--output-file", "{OUT}/a b/ü.json"], {"user_input": "x"}, None))

    return [run_main(argv, answer, remote) for argv, answer, remote in cases]


# ---------------------------------------------------------------------------------------------


def timeout_cases() -> list[str]:
    """The text of a config file. Most cases hold a `[feedback]` table."""
    keys = ["frontend_countdown", "auto_resubmit_timeout"]
    values = [
        "300",
        "0",
        "-5",
        "1",
        "5",
        "9",
        "10",
        "11",
        "239",
        "3600",
        "3601",
        "99999999999",
        "-99999999999",
        "0x10",
        "0o17",
        "0b101",
        "1_000",
        '"120"',
        '" 120 "',
        '"1_0"',
        '"abc"',
        '""',
        '"0"',
        '"-7"',
        '"1e3"',
        '"12.5"',
        "true",
        "false",
        "59.9",
        "-0.5",
        "0.5",
        "1e3",
        "1e30",
        "-1e30",
        "inf",
        "-inf",
        "nan",
        "[1]",
        "[]",
        "{ a = 1 }",
        "2024-01-01",
        "08:30:00",
        "1979-05-27T07:32:00Z",
    ]
    cases = ["", "[feedback]\n", "[web_ui]\nport = 8080\n"]
    for key in keys:
        for value in values:
            cases.append(f"[feedback]\n{key} = {value}\n")
    for first, second in [
        ("300", "60"),
        ("0", "60"),
        ('"abc"', "60"),
        ("[1]", "60"),
        ("true", "60"),
    ]:
        cases.append(
            f"[feedback]\nfrontend_countdown = {first}\nauto_resubmit_timeout = {second}\n"
        )
        cases.append(
            f"[feedback]\nauto_resubmit_timeout = {second}\nfrontend_countdown = {first}\n"
        )
    cases.append("[feedback]\nresubmit_prompt = 'x'\nfrontend_countdown = 45\n")
    cases.append('feedback = "not a table"\n')
    cases.append("feedback = 5\n")
    cases.append("[feedback.sub]\nfrontend_countdown = 45\n")
    return cases


def record_timeout(text: str) -> dict[str, Any]:
    from ai_intervention_agent.web_ui_config_sync import (
        _get_default_auto_resubmit_timeout_from_config,
    )

    root = Path(tempfile.mkdtemp(prefix="aiia-timeout-"))
    try:
        path = root / "config.toml"
        path.write_text(text, encoding="utf-8")
        manager = ConfigManager(str(path))
        try:
            with mock.patch.object(web_ui, "get_config", lambda: manager):
                value = _get_default_auto_resubmit_timeout_from_config()
        finally:
            manager.shutdown()
    finally:
        shutil.rmtree(root, ignore_errors=True)
    return {"input": text, "output": value}


def section_cases() -> list[dict[str, Any]]:
    values: list[Any] = [
        0, -5, 1, 5, 9, 10, 11, 239, 240, 3600, 3601, 99999999999, -99999999999,
        "120", " 120 ", "1_0", "abc", "", "0", "-7", "1e3", "12.5", "+30", "0x10", "30\n",
        "\u0663\u0660", "\uff11\uff12\uff10",
        "9" * 40, "1" * 4300, "1" * 4301, "0" * 4301, "-" + "1" * 4301,
        True, False,
        59.9, -0.5, 0.5, 9.99, 10.0, 3600.9, 1000.0, 1e30, -1e30, 0.0, -0.0,
        None, [1], [], {"a": 1},
    ]  # fmt: skip
    cases: list[dict[str, Any]] = [{}, {"resubmit_prompt": "x"}]
    for value in values:
        cases.append({"frontend_countdown": value})
        cases.append({"auto_resubmit_timeout": value})
        cases.append({"frontend_countdown": value, "auto_resubmit_timeout": 60})
        cases.append({"auto_resubmit_timeout": 60, "frontend_countdown": value})
    return cases


def record_section(section: dict[str, Any]) -> dict[str, Any]:
    from ai_intervention_agent.web_ui_config_sync import (
        _get_default_auto_resubmit_timeout_from_config,
    )

    stub = SimpleNamespace(get_section=lambda name: dict(section))
    with mock.patch.object(web_ui, "get_config", lambda: stub):
        value = _get_default_auto_resubmit_timeout_from_config()
    return {"input": section, "output": value}


def record_bind(host: str) -> dict[str, Any]:
    blocker = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    blocker.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    blocker.bind(("127.0.0.1" if host == "localhost" else host, 0))
    blocker.listen()
    port = blocker.getsockname()[1]
    stderr = io.StringIO()
    code: Any = None
    try:
        with (
            contextlib.redirect_stderr(stderr),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            Flask("bind-case").run(
                host=host, port=port, debug=False, use_reloader=False, load_dotenv=False
            )
    except SystemExit as exit_:
        code = exit_.code
    finally:
        blocker.close()
    return {
        "input": {"host": host},
        "output": {
            "stderr": stderr.getvalue().replace(str(port), "{PORT}"),
            "code": code,
        },
    }


def record_refused_bind(platform: str, port: int) -> dict[str, Any]:
    """The refusal sits in `TCPServer.server_bind`, which both the `server_bind` of Werkzeug and
    the one that the Web UI swaps in call. A server that was not refused would run for ever, so
    `serve_forever` fails the recording instead."""

    def refuse(_server: object) -> None:
        raise OSError(errno.EADDRINUSE, "Address already in use")

    def never(_server: object, *_args: object, **_kwargs: object) -> None:
        raise AssertionError("the bind was not refused")

    stderr = io.StringIO()
    code: Any = None
    try:
        with (
            mock.patch.object(sys, "platform", platform),
            mock.patch.object(socketserver.TCPServer, "server_bind", refuse),
            mock.patch.object(BaseWSGIServer, "serve_forever", never),
            contextlib.redirect_stderr(stderr),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            Flask("refused-case").run(
                host="127.0.0.1",
                port=port,
                debug=False,
                use_reloader=False,
                load_dotenv=False,
            )
    except SystemExit as exit_:
        code = exit_.code
    return {
        "input": {"platform": platform, "port": port},
        "output": {
            "stderr": stderr.getvalue().replace(str(port), "{PORT}"),
            "code": code,
        },
    }


def main() -> None:
    remote = [record_remote(case) for case in remote_cases()]
    runs = run_cases()
    timeouts = [record_timeout(text) for text in timeout_cases()]
    sections = [record_section(section) for section in section_cases()]
    binds = [record_bind(host) for host in ("127.0.0.1", "0.0.0.0", "localhost")]
    refused = [
        record_refused_bind(platform, port)
        for platform in ("darwin", "linux")
        for port in (5000, 5001, 80)
    ]
    write_vectors(
        "service_web_run",
        {
            "about": "How the Web UI process starts and ends, from web_ui.py and remote_environment.py.",
            "remote": remote,
            "runs": runs,
            "timeouts": timeouts,
            "sections": sections,
            "binds": binds,
            "refused": refused,
        },
    )
    print(
        f"{len(remote)} remote, {len(runs)} runs, {len(timeouts)} timeouts, "
        f"{len(sections)} sections, {len(binds)} binds, {len(refused)} refused",
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()
