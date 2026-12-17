#!/usr/bin/env python3
"""Install one wheel into a fresh virtual environment and start the program from it.

A wheel that builds can still be broken. The binary may need a library that the platform does
not have. The page may not have reached the binary. The program may land in the wrong folder.
This script finds these faults before a wheel goes anywhere. It uses only the standard library
and runs on Linux, macOS and Windows.

usage: python packaging/pypi/smoke_wheel.py WHEEL [--expect-version X.Y.Z] [--mcp-client SCRIPT]

The script does these checks, in this order, and stops at the first one that fails:
  1. it installs the wheel with pip into a new virtual environment, without a network;
  2. `--version` prints the version of the wheel (and `--expect-version`, if given);
  3. `--print-config` prints a JSON object;
  4. `web` serves the page, the loader of the page and the WebAssembly file;
  5. with `--mcp-client`, a real MCP client runs its checks against the installed program.

Every run uses its own home folder, so it never reads or writes the configuration of the user.
The exit code is 0 when every check holds.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import venv
from pathlib import Path

PROGRAM = "ai-intervention-agent"

#: The Python SDK that the MCP client of the repository uses. It is the same range as the
#: oracle of the contract tests.
MCP_SDK = "mcp>=2.3.0,<3"

#: How long the Web UI may take to answer the first request.
START_SECONDS = 60.0

#: The smallest size of the WebAssembly file that counts as the page. A binary that was built
#: without the page serves an error text instead.
MIN_WASM_BYTES = 500_000


class Failure(Exception):
    """A check did not hold."""


def say(line: str) -> None:
    print(line, flush=True)


def wheel_version(wheel: Path) -> str:
    """The version in the file name: `name-version-python-abi-platform.whl`."""
    parts = wheel.name.removesuffix(".whl").split("-")
    if len(parts) < 5 or not parts[1]:
        raise Failure(f"{wheel.name} is not a wheel file name")
    return parts[1]


def clean_env(home: Path) -> dict[str, str]:
    """The environment of every child: its own home, and nothing that points at a real one."""
    env = dict(os.environ)
    for name in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"):
        env[name] = str(home)
    env["XDG_CONFIG_HOME"] = str(home / ".config")
    env["XDG_DATA_HOME"] = str(home / ".local" / "share")
    env["XDG_STATE_HOME"] = str(home / ".local" / "state")
    # A proxy of the build machine must not catch the requests to the loopback address.
    for name in (
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ):
        env.pop(name, None)
    env["NO_PROXY"] = "127.0.0.1,localhost"
    env["no_proxy"] = env["NO_PROXY"]
    return env


def run(command: list[str], env: dict[str, str], what: str) -> str:
    """Run a command to its end and return its output. A failure shows the whole output."""
    done = subprocess.run(
        command,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
        timeout=600,
    )
    if done.returncode != 0:
        raise Failure(
            f"{what} exited with {done.returncode}\n--- stdout\n{done.stdout}\n--- stderr\n{done.stderr}"
        )
    return done.stdout


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.bind(("127.0.0.1", 0))
        return int(probe.getsockname()[1])


def fetch(url: str) -> tuple[int, str, bytes]:
    """GET a URL on the loopback address: status, content type and body."""
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    try:
        with opener.open(url, timeout=10) as reply:
            return reply.status, reply.headers.get("Content-Type", ""), reply.read()
    except urllib.error.HTTPError as error:
        return error.code, error.headers.get("Content-Type", ""), error.read()


def install(wheel: Path, work: Path, env: dict[str, str]) -> tuple[Path, Path]:
    """A fresh virtual environment with the wheel in it: the program and the Python of the environment."""
    root = work / "venv"
    # Symlinks on Linux and macOS, as `python -m venv` does: a copy of a Python that does not keep its library next to
    # the program (the builds of uv and pyenv, for one) cannot start. On Windows `venv` copies, as it always did.
    venv.EnvBuilder(with_pip=True, clear=True, symlinks=os.name != "nt").create(root)
    bin_dir = root / ("Scripts" if os.name == "nt" else "bin")
    python = bin_dir / ("python.exe" if os.name == "nt" else "python")
    run(
        [
            str(python),
            "-m",
            "pip",
            "install",
            "--quiet",
            "--no-index",
            "--no-deps",
            "--disable-pip-version-check",
            str(wheel),
        ],
        env,
        "pip install",
    )
    program = bin_dir / (PROGRAM + (".exe" if os.name == "nt" else ""))
    if not program.is_file():
        raise Failure(
            f"pip did not put {program.name} into {bin_dir}: {sorted(p.name for p in bin_dir.iterdir())}"
        )
    return program, python


def check_version(program: Path, env: dict[str, str], expected: list[str]) -> str:
    text = run([str(program), "--version"], env, "--version").strip()
    found = text.rsplit(" ", 1)[-1]
    if not text.startswith(PROGRAM + " "):
        raise Failure(
            f"--version printed {text!r}, which does not start with {PROGRAM!r}"
        )
    for want in expected:
        if found != want:
            raise Failure(f"--version says {found}, and {want} was expected")
    return found


def check_print_config(program: Path, env: dict[str, str]) -> None:
    text = run([str(program), "--print-config"], env, "--print-config")
    try:
        config = json.loads(text)
    except json.JSONDecodeError as error:
        raise Failure(
            f"--print-config did not print JSON: {error}\n{text[:400]}"
        ) from error
    if not isinstance(config, dict) or "web_ui" not in config:
        raise Failure(
            f"--print-config printed no web_ui section: {sorted(config)[:10]}"
        )


def check_web(program: Path, env: dict[str, str], work: Path) -> None:
    """Start the Web UI, read the page and the WebAssembly file, and stop it."""
    port = free_port()
    log_path = work / "web.log"
    with log_path.open("wb") as log:
        process = subprocess.Popen(
            [
                str(program),
                "web",
                "--port",
                str(port),
                "--prompt",
                "",
                "--auto-resubmit-timeout",
                "0",
            ],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=log,
            stderr=subprocess.STDOUT,
        )
        try:
            base = f"http://127.0.0.1:{port}"
            deadline = time.monotonic() + START_SECONDS
            page: tuple[int, str, bytes] | None = None
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise Failure(
                        f"the Web UI stopped with {process.returncode}\n{read_log(log_path)}"
                    )
                try:
                    page = fetch(base + "/")
                    break
                except OSError:
                    time.sleep(0.25)
            if page is None:
                raise Failure(
                    f"the Web UI did not answer within {START_SECONDS:.0f} s\n{read_log(log_path)}"
                )
            status, kind, body = page
            text = body.decode("utf-8", errors="replace")
            if status != 200 or "text/html" not in kind:
                raise Failure(f"GET / answered {status} {kind}\n{text[:300]}")
            loader = re.search(r'src="(/static/js/wasm/boot\.js[^"]*)"', text)
            if loader is None:
                raise Failure(
                    "the page does not load /static/js/wasm/boot.js: the page build is not in the binary"
                )
            status, kind, body = fetch(base + loader.group(1))
            if status != 200 or "javascript" not in kind:
                raise Failure(f"GET {loader.group(1)} answered {status} {kind}")
            status, kind, body = fetch(base + "/static/js/wasm/app_bg.wasm")
            if status != 200 or kind != "application/wasm" or body[:4] != b"\0asm":
                raise Failure(
                    f"GET app_bg.wasm answered {status} {kind}, starting {body[:12]!r}"
                )
            if len(body) < MIN_WASM_BYTES:
                raise Failure(
                    f"app_bg.wasm has {len(body)} bytes, fewer than {MIN_WASM_BYTES}"
                )
            say(f"ok   web: page 200, loader 200, app_bg.wasm {len(body)} bytes")
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=15)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()


def read_log(path: Path) -> str:
    return (
        "--- output of the program\n"
        + path.read_text(encoding="utf-8", errors="replace")[-4000:]
    )


def check_mcp(program: Path, python: Path, client: Path, env: dict[str, str]) -> None:
    run(
        [
            str(python),
            "-m",
            "pip",
            "install",
            "--quiet",
            "--disable-pip-version-check",
            MCP_SDK,
        ],
        env,
        "pip install of the MCP SDK",
    )
    out = run([str(python), str(client), str(program)], env, "the MCP client")
    for line in out.splitlines():
        say("     " + line)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("wheel", type=Path)
    parser.add_argument(
        "--expect-version",
        help="the version that --version must print, besides the one in the file name",
    )
    parser.add_argument(
        "--mcp-client",
        type=Path,
        help="a script that takes the program as its argument and checks MCP",
    )
    args = parser.parse_args(argv)

    wheel: Path = args.wheel.resolve()
    expected = [wheel_version(wheel)]
    if args.expect_version:
        expected.append(args.expect_version)

    try:
        with tempfile.TemporaryDirectory(prefix="aiia-smoke-") as folder:
            work = Path(folder)
            home = work / "home"
            home.mkdir()
            env = clean_env(home)
            program, python = install(wheel, work, env)
            say(f"ok   install: {wheel.name} into a new virtual environment")
            version = check_version(program, env, expected)
            say(f"ok   --version: {version}")
            check_print_config(program, env)
            say("ok   --print-config: a JSON object with web_ui")
            check_web(program, env, work)
            if args.mcp_client is not None:
                check_mcp(program, python, args.mcp_client.resolve(), env)
    except Failure as failure:
        print(f"FAIL {failure}", file=sys.stderr)
        return 1
    say("every check holds")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
