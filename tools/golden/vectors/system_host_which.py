"""Record vectors for `shutil.which`, which `system.py` uses to find an editor and an opener.

The recorder builds a tree of programs, plain files, links, and directories that look like
programs. It asks `shutil.which` for many names over many search paths, from two working
directories. The Windows rules run on this POSIX host: `shutil` is told that the platform is
`win32`, the search path separator becomes `;`, and paths keep the `/` of the host. A second set
holds `os.path.split` and `ntpath.split`, which `which` uses to cut the name.

`PATH` unset is not recorded. Python then reads `os.confstr("CS_PATH")`, and the answer belongs
to the host.
"""

from __future__ import annotations

import contextlib
import ntpath
import os
import posixpath
import random
import shutil
import sys
from collections.abc import Generator
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from _host import ROOT, blur, built_tree, fill, in_directory, scoped_env  # noqa: E402

MANAGED = ["PATH", "PATHEXT", "NoDefaultCurrentDirectoryInExePath"]

POSIX_TREE: dict[str, Any] = {
    "dirs": ["bin1", "bin2", "bin3/tool", "bin4", "work/sub", "sp ace"],
    "files": {
        "bin1/tool": ["#!/bin/sh\n", "755"],
        "bin1/noexec": ["", "644"],
        "bin1/locked": ["", "000"],
        "bin1/ünï": ["", "755"],
        "bin2/tool": ["", "644"],
        "bin1/second": ["", "755"],
        "bin2/second": ["", "755"],
        "bin4/tool": ["", "755"],
        "bin4/second": ["", "755"],
        "work/local": ["", "755"],
        "work/sub/deep": ["", "755"],
        "sp ace/my tool": ["", "755"],
        "sp ace/owner": ["", "700"],
    },
    "links": {
        "lnk": f"{ROOT}/bin1",
        "bin2/viatool": f"{ROOT}/bin1/tool",
        "bin2/dangling": f"{ROOT}/nowhere",
        "bin2/viaplain": f"{ROOT}/bin1/noexec",
    },
}

POSIX_PATHS = [
    f"{ROOT}/bin1:{ROOT}/bin2",
    f"{ROOT}/bin2:{ROOT}/bin1",
    f"{ROOT}/bin3:{ROOT}/bin2:{ROOT}/bin4",
    f"{ROOT}/bin4:{ROOT}/bin2:{ROOT}/bin1",
    f"{ROOT}/bin1:{ROOT}/bin2:{ROOT}/bin4",
    "",
    ":",
    "::",
    f"{ROOT}/bin1:",
    f":{ROOT}/bin2",
    f"{ROOT}/nowhere:{ROOT}/bin1",
    f"{ROOT}/lnk",
    f"{ROOT}/bin1/:{ROOT}/bin2/",
    "bin1:bin2",
    f"{ROOT}/bin1:{ROOT}/bin1",
    f"{ROOT}/bin1/../bin2",
    f"{ROOT}/sp ace",
    f"{ROOT}/bin2:{ROOT}/bin4",
    "work:sub",
    f"{ROOT}/bin1//",
]

POSIX_COMMANDS = [
    "tool",
    "noexec",
    "second",
    "viatool",
    "dangling",
    "viaplain",
    "local",
    "deep",
    "missing",
    "my tool",
    "owner",
    "ünï",
    "locked",
    "./local",
    "sub/deep",
    "./sub/deep",
    "../bin1/tool",
    "bin1/tool",
    "bin1/",
    "bin1",
    "lnk/tool",
    f"{ROOT}/bin1/tool",
    f"{ROOT}/bin2/tool",
    f"{ROOT}/bin3/tool",
    f"{ROOT}/bin1//tool",
    f"{ROOT}/bin2/viatool",
    f"{ROOT}/bin1/",
    "",
    "/",
    ".",
    "..",
    "tool/",
    "//",
    " tool",
    "tool ",
    "to ol",
]

WINDOWS_TREE: dict[str, Any] = {
    "dirs": ["bin1", "bin2", "work"],
    "files": {
        "bin1/tool.exe": ["", "755"],
        "bin1/TOOL.CMD": ["", "755"],
        "bin1/plain": ["", "755"],
        "bin1/plain.exe": ["", "755"],
        "bin1/script.js": ["", "755"],
        "bin2/tool": ["", "755"],
        "bin2/tool.com": ["", "755"],
        "bin2/tool.bat": ["", "644"],
        "bin2/second.bat": ["", "755"],
        "work/here.exe": ["", "755"],
        "work/tool.exe": ["", "755"],
        "work/local": ["", "755"],
    },
}

WINDOWS_PATHEXTS = [
    None,
    ".COM;.EXE;.BAT;.CMD",
    ".EXE;.CMD",
    ".exe",
    "",
    ".EXE;;.CMD",
    "EXE",
    ".BAT.",
    ".;.EXE",
    ".JS",
    ";",
]

WINDOWS_PATHS = [
    f"{ROOT}/bin1;{ROOT}/bin2",
    f"{ROOT}/bin2;{ROOT}/bin1",
    "",
    ";",
    f"{ROOT}/nowhere",
    f"{ROOT}/bin2",
    "bin1;bin2",
    "work",
]

WINDOWS_COMMANDS = [
    "tool",
    "tool.exe",
    "TOOL.EXE",
    "tool.cmd",
    "TOOL.CMD",
    "tool.com",
    "tool.bat",
    "plain",
    "plain.exe",
    "here",
    "local",
    "script",
    "script.js",
    "Tool",
    "second",
    f"{ROOT}/bin1/tool",
    f"{ROOT}/bin1/tool.exe",
    "bin1/tool",
    "bin1/tool.exe",
    "./tool",
    "tool.exe.",
    "missing",
]


@contextlib.contextmanager
def windows_rules() -> Generator[None]:
    """`shutil.which` as it behaves on Windows, as far as one host can pretend."""

    def needs_current_directory(_command: str) -> bool:
        # `NeedCurrentDirectoryForExePath` is false when this variable is set.
        return "NoDefaultCurrentDirectoryInExePath" not in os.environ

    with (
        mock.patch.object(sys, "platform", "win32"),
        mock.patch.object(
            shutil,
            "_winapi",
            SimpleNamespace(NeedCurrentDirectoryForExePath=needs_current_directory),
            create=True,
        ),
        mock.patch.object(os, "pathsep", ";"),
    ):
        yield


def answers(
    root: Path, env: dict[str, str], cwd: str, commands: list[str], windows: bool
) -> list[list[str | None]]:
    out: list[list[str | None]] = []
    with scoped_env(env, MANAGED), in_directory(root / cwd):
        for command in commands:
            asked = fill(command, root)
            if windows:
                with windows_rules():
                    found = shutil.which(asked)
            else:
                found = shutil.which(asked)
            out.append([command, blur(found, root)])
    return out


def posix_cases() -> list[dict[str, Any]]:
    cases = []
    with built_tree(POSIX_TREE) as root:
        for cwd in ("", "work"):
            for path in POSIX_PATHS:
                env = {"PATH": fill(path, root)}
                cases.append(
                    {
                        "cwd": cwd,
                        "path": path,
                        "answers": answers(root, env, cwd, POSIX_COMMANDS, False),
                    }
                )
    return cases


def windows_cases() -> list[dict[str, Any]]:
    rng = random.Random(15)
    combos = [
        (pathext, no_default, cwd, path)
        for pathext in WINDOWS_PATHEXTS
        for no_default in (False, True)
        for cwd in ("", "work")
        for path in WINDOWS_PATHS
    ]
    chosen = rng.sample(combos, 110)
    cases = []
    with built_tree(WINDOWS_TREE) as root:
        for pathext, no_default, cwd, path in chosen:
            env = {"PATH": fill(path, root)}
            if pathext is not None:
                env["PATHEXT"] = pathext
            if no_default:
                env["NoDefaultCurrentDirectoryInExePath"] = "1"
            cases.append(
                {
                    "cwd": cwd,
                    "path": path,
                    "pathext": pathext,
                    "no_default_current_directory": no_default,
                    "answers": answers(root, env, cwd, WINDOWS_COMMANDS, True),
                }
            )
    return cases


def split_cases() -> dict[str, list[list[Any]]]:
    texts = [
        "",
        "a",
        "/",
        "//",
        "///",
        "/a",
        "//a",
        "///a",
        "a/",
        "a//",
        "a/b",
        "a//b",
        "a///b",
        "/a/b",
        "//a/b",
        "a/b/",
        "./a",
        "../a",
        "a/./b",
        "C:",
        "C:a",
        "C:/",
        "C:/a",
        "C:\\",
        "C:\\a",
        "C:\\a\\b",
        "C:a\\b",
        "a\\b",
        "a\\\\b",
        "\\a",
        "\\\\a",
        "\\\\server\\share",
        "\\\\server\\share\\",
        "\\\\server\\share\\a",
        "\\\\server\\share\\a\\b",
        "//server/share/a",
        "\\\\?\\C:\\a",
        "1:a",
        "é:a",
        "a:b",
        "ab:c",
        *tricky_strings(15, 150, 10),
    ]
    return {
        "posix": [[text, list(posixpath.split(text))] for text in texts],
        "windows": [[text, list(ntpath.split(text))] for text in texts],
    }


def main() -> None:
    write_vectors(
        "system_host_which",
        {
            "posix_tree": POSIX_TREE,
            "windows_tree": WINDOWS_TREE,
            "posix": posix_cases(),
            "windows": windows_cases(),
            "split": split_cases(),
        },
    )


if __name__ == "__main__":
    main()
