"""Record vectors for the editor search and the system opener of `system.py`.

`_detect_default_editor` looks for `AI_INTERVENTION_AGENT_OPEN_WITH` and then for ten known
editors, with `shutil.which`. `_system_open_command` picks `open`, the command interpreter,
`xdg-open` or `gio` by `sys.platform`. The recorder builds a tree of fake programs, sets `PATH`
to directories of it, and calls both functions. The platform name is pretended: `system.sys` is a
stand-in that has `platform`, so `shutil.which` keeps the POSIX rules of this host.
"""

from __future__ import annotations

import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import logging  # noqa: E402

logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

from _host import ROOT, blur, built_tree, fill, in_directory, scoped_env  # noqa: E402

from ai_intervention_agent.web_ui_routes import system  # noqa: E402

MANAGED = ["PATH", "AI_INTERVENTION_AGENT_OPEN_WITH", "COMSPEC"]

EDITORS = [
    "cursor",
    "code",
    "code-insiders",
    "windsurf",
    "zed",
    "subl",
    "mate",
    "webstorm",
    "pycharm",
    "idea",
]

TREE: dict[str, Any] = {
    "dirs": ["none", "work"],
    "files": {
        **{f"all/{name}": ["", "755"] for name in EDITORS},
        # One editor alone, so that its own arguments show.
        **{f"solo_{name}/{name}": ["", "755"] for name in EDITORS},
        "all/open": ["", "755"],
        "all/xdg-open": ["", "755"],
        "all/gio": ["", "755"],
        "all/cmd": ["", "755"],
        "all/custom-editor": ["", "755"],
        "partial1/zed": ["", "755"],
        "partial1/code": ["", "755"],
        "partial1/subl": ["", "644"],
        "partial2/idea": ["", "755"],
        "partial2/pycharm": ["", "755"],
        "partial2/xdg-open": ["", "755"],
        "gio_only/gio": ["", "755"],
        "xdg_only/xdg-open": ["", "755"],
        "open_only/open": ["", "755"],
        "cmd_only/cmd": ["", "755"],
        "work/localeditor": ["", "755"],
        "noexec/cursor": ["", "644"],
        "noexec/open": ["", "644"],
    },
    "links": {"viaeditor/code": f"{ROOT}/all/code"},
}

PATHS = [
    f"{ROOT}/all",
    f"{ROOT}/partial1:{ROOT}/partial2",
    f"{ROOT}/partial2:{ROOT}/partial1",
    f"{ROOT}/partial1:{ROOT}/all",
    f"{ROOT}/all:{ROOT}/partial1",
    f"{ROOT}/partial1",
    f"{ROOT}/partial2",
    f"{ROOT}/none",
    "",
    ":",
    f"{ROOT}/gio_only",
    f"{ROOT}/xdg_only:{ROOT}/gio_only",
    f"{ROOT}/gio_only:{ROOT}/xdg_only",
    f"{ROOT}/open_only",
    f"{ROOT}/cmd_only",
    f"{ROOT}/noexec:{ROOT}/partial2",
    f"{ROOT}/noexec",
    f"{ROOT}/viaeditor",
    f"{ROOT}/nowhere",
    f"{ROOT}/nowhere:{ROOT}/open_only:{ROOT}/cmd_only",
    "work",
    *[f"{ROOT}/solo_{name}" for name in EDITORS],
]

OPEN_WITH: list[str | None] = [
    None,
    "",
    "  ",
    "\t",
    "custom-editor",
    " custom-editor ",
    "\tcustom-editor\n",
    "nonexistent-editor",
    f"{ROOT}/all/custom-editor",
    f"{ROOT}/all/nothing",
    f"{ROOT}/all",
    "./localeditor",
    "localeditor",
    "zed",
    "cursor",
    "code --reuse-window",
    "C:\\Program Files\\Editor\\editor.exe",
    "ünï-editor",
    "/",
]

PLATFORMS = [
    "darwin",
    "linux",
    "win32",
    "cygwin",
    "msys",
    "freebsd",
    "openbsd",
    "aix",
    "sunos5",
    "emscripten",
    "wasi",
    "android",
    "ios",
    "win",
    "windows",
    "Darwin",
    "",
]

COMSPECS: list[str | None] = [
    None,
    "",
    "C:\\Windows\\System32\\cmd.exe",
    f"{ROOT}/cmd_only/cmd",
    " ",
]

TARGETS = ["/home/u/.config/aiia/config.toml", "/a b/c d.toml", "/ünï/x"]


def editor_cases(root: Path) -> list[dict[str, Any]]:
    cases = []
    for path in PATHS:
        for open_with in OPEN_WITH:
            env = {"PATH": fill(path, root)}
            if open_with is not None:
                env["AI_INTERVENTION_AGENT_OPEN_WITH"] = fill(open_with, root)
            with scoped_env(env, MANAGED), in_directory(root / "work"):
                found, extra = system._detect_default_editor()
            cases.append(
                {
                    "in": {"path": path, "open_with": open_with},
                    "out": [blur(found, root), extra],
                }
            )
    return cases


def opener_cases(root: Path) -> list[dict[str, Any]]:
    cases = []
    for platform in PLATFORMS:
        # Only a name that starts with `win` reads `COMSPEC`.
        comspecs = COMSPECS if platform.startswith("win") else [None]
        for path in PATHS:
            for comspec in comspecs:
                env = {"PATH": fill(path, root)}
                if comspec is not None:
                    env["COMSPEC"] = fill(comspec, root)
                for target in TARGETS[:2] if comspec is not None else TARGETS:
                    with (
                        scoped_env(env, MANAGED),
                        in_directory(root / "work"),
                        mock.patch.object(
                            system, "sys", SimpleNamespace(platform=platform)
                        ),
                    ):
                        command = system._system_open_command(Path(target))
                    cases.append(
                        {
                            "in": {
                                "platform": platform,
                                "path": path,
                                "comspec": comspec,
                                "target": str(Path(target)),
                            },
                            "out": blur(command, root),
                        }
                    )
    return cases


def main() -> None:
    with built_tree(TREE) as root:
        data = {
            "tree": TREE,
            "editors": editor_cases(root),
            "openers": opener_cases(root),
        }
    write_vectors("system_host_editor", data)


if __name__ == "__main__":
    main()
