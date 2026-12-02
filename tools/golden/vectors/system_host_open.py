"""Record vectors for the two routes that open the config file, from the request to the program.

`POST /api/system/open-config-file` picks a file and an editor and starts the editor.
`GET /api/system/open-config-file/info` tells which editor and which files there are. The recorder
runs the real Flask routes of the baseline through a test client. Three things come from outside,
and the recorder replaces each with a stand-in: `get_config` of `system.py` names the config file
of the case, `find_default_config_template` names the template of the case, and `subprocess.Popen`
keeps the command and the keywords, or raises the error that the case asks for, and starts
nothing. `system.sys` has a `platform` of the case, so `shutil.which` keeps the rules of this host.

A case is a machine (its `PATH`, its platform, its editor variable), a setup (the config file and
the template, as paths in the tree), a request and a way for `Popen` to fail. The answer is the
status, the content type, the body and the commands that `Popen` got. The temp directory shows
as `<root>` everywhere. The Rust replay builds the same tree and puts its own directory there.
"""

from __future__ import annotations

import json
import subprocess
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

from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402
from ai_intervention_agent.web_ui_routes import system  # noqa: E402

OPEN = "/api/system/open-config-file"
INFO = "/api/system/open-config-file/info"
MANAGED = ["PATH", "HOME", "AI_INTERVENTION_AGENT_OPEN_WITH", "COMSPEC"]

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
    "dirs": ["work", "home", "empty"],
    "files": {
        **{f"bin_all/{name}": ["", "755"] for name in EDITORS},
        "bin_all/open": ["", "755"],
        "bin_all/xdg-open": ["", "755"],
        "bin_all/gio": ["", "755"],
        "bin_all/cmd": ["", "755"],
        "bin_all/custom-editor": ["", "755"],
        "bin_partial/zed": ["", "755"],
        "bin_partial/subl": ["", "644"],
        "bin_partial/xdg-open": ["", "755"],
        "bin_mac/open": ["", "755"],
        "bin_win/cmd": ["", "755"],
        "bin_gio/gio": ["", "755"],
        "bin_noexec/cursor": ["", "644"],
        "bin_noexec/open": ["", "644"],
        "config/config.toml": ["", "644"],
        "config/other.toml": ["", "644"],
        "templates/config.toml.default": ["", "644"],
        "locked/inner/config.toml": ["", "644"],
    },
    "links": {
        "config/link.toml": f"{ROOT}/config/config.toml",
        "loop/a": f"{ROOT}/loop/b",
        "loop/b": f"{ROOT}/loop/a",
    },
    "locked": ["locked"],
}

MACHINES: dict[str, dict[str, str]] = {
    "all": {"path": f"{ROOT}/bin_all", "platform": "linux"},
    "all_darwin": {"path": f"{ROOT}/bin_all", "platform": "darwin"},
    "all_win": {"path": f"{ROOT}/bin_all", "platform": "win32"},
    "all_win_comspec": {
        "path": f"{ROOT}/bin_all",
        "platform": "win32",
        "comspec": "C:\\Windows\\System32\\cmd.exe",
    },
    "partial": {"path": f"{ROOT}/bin_partial", "platform": "linux"},
    "partial_first": {
        "path": f"{ROOT}/bin_partial:{ROOT}/bin_all",
        "platform": "linux",
    },
    "mac_opener_only": {"path": f"{ROOT}/bin_mac", "platform": "darwin"},
    "win_cmd_only": {"path": f"{ROOT}/bin_win", "platform": "win32"},
    "gio_only": {"path": f"{ROOT}/bin_gio", "platform": "linux"},
    "bare": {"path": f"{ROOT}/empty", "platform": "linux"},
    "noexec": {"path": f"{ROOT}/bin_noexec", "platform": "linux"},
    "custom": {
        "path": f"{ROOT}/bin_all",
        "platform": "linux",
        "open_with": "custom-editor",
    },
    "custom_missing": {
        "path": f"{ROOT}/bin_partial",
        "platform": "linux",
        "open_with": "no-such-editor",
    },
}

SETUPS: dict[str, dict[str, str | None]] = {
    "both": {
        "config": "config/config.toml",
        "template": "templates/config.toml.default",
    },
    "no_config": {"config": None, "template": "templates/config.toml.default"},
    "no_template": {"config": "config/config.toml", "template": None},
    "neither": {"config": None, "template": None},
    "config_missing": {
        "config": "config/gone.toml",
        "template": "templates/config.toml.default",
    },
    "template_missing": {"config": None, "template": "templates/gone.default"},
    "same_file": {"config": "config/config.toml", "template": "config/config.toml"},
    "through_link": {"config": "config/link.toml", "template": "config/config.toml"},
    "other_file": {
        "config": "config/other.toml",
        "template": "templates/config.toml.default",
    },
    "locked": {"config": "locked/inner/config.toml", "template": None},
}

PERMISSION = "denied"
FAILURES = ["not_found", PERMISSION, "os_error"]


def post(body: Any = None, *, raw: str | None = None, kind: str | None = None) -> dict:
    """A POST. `body` is sent as JSON text, `raw` is sent as it is, and neither is no body."""
    if raw is not None:
        return {"method": "POST", "body": raw, "type": kind}
    if body is None:
        return {"method": "POST", "body": None, "type": None}
    return {
        "method": "POST",
        "body": json.dumps(body),
        "type": kind or "application/json",
    }


EDITOR_BODIES: list[dict] = [
    post(),
    post({}),
    post(raw="{", kind="application/json"),
    post(raw='{"editor": "zed"}', kind="text/plain"),
    *[post({"editor": name}) for name in [*EDITORS, "system", "default"]],
    post({"editor": "CODE"}),
    post({"editor": "  Cursor  "}),
    post({"editor": "Code-Insiders"}),
    post({"editor": "SYSTEM"}),
    post({"editor": " Default\t"}),
    post({"editor": "\u00a0code\u00a0"}),
    post({"editor": "\u3000zed\u3000"}),
    post({"editor": "subl\u2028"}),
    post({"editor": "vim"}),
    post({"editor": "custom-editor"}),
    post({"editor": "cmd"}),
    post({"editor": "ünï"}),
    post({"editor": "code\u0000"}),
    post({"editor": "İ"}),
    post({"editor": ""}),
    post({"editor": "   "}),
    post({"editor": None}),
    post({"editor": False}),
    post({"editor": 0}),
    post({"editor": []}),
    post({"editor": {}}),
    post({"editor": 5}),
    post({"editor": 1.5}),
    post({"editor": True}),
    post({"editor": ["code"]}),
    post({"editor": {"a": 1}}),
    post({"editor": "zed", "path": f"{ROOT}/config/config.toml"}),
    post({"editor": "code", "path": 7}),
]

PATH_BODIES: list[dict] = [
    post({}),
    post({"path": f"{ROOT}/config/config.toml"}),
    post({"path": f"{ROOT}/config/link.toml"}),
    post({"path": f"{ROOT}/templates/config.toml.default"}),
    post({"path": f"{ROOT}/config/other.toml"}),
    post({"path": f"{ROOT}/config/gone.toml"}),
    post({"path": f"{ROOT}/config/../config/config.toml"}),
    post({"path": f"{ROOT}/config/./config.toml"}),
    post({"path": f"{ROOT}//config///config.toml"}),
    post({"path": f"{ROOT}/config/config.toml/"}),
    post({"path": f"{ROOT}/work/../config/config.toml"}),
    post({"path": f"{ROOT}/work/nowhere/../../config/config.toml"}),
    post({"path": f"{ROOT}/loop/a"}),
    post({"path": "../config/config.toml"}),
    post({"path": "config/config.toml"}),
    post({"path": "../templates/config.toml.default"}),
    post({"path": "~/../config/config.toml"}),
    post({"path": "~"}),
    post({"path": "~/"}),
    post({"path": "~no-such-user-aiia/x"}),
    post({"path": f" {ROOT}/config/config.toml"}),
    post({"path": f"{ROOT}/config/config.toml "}),
    post({"path": "/etc/hosts"}),
    post({"path": "/"}),
    post({"path": ""}),
    post({"path": 0}),
    post({"path": 0.0}),
    post({"path": None}),
    post({"path": False}),
    post({"path": []}),
    post({"path": {}}),
    post({"path": 5}),
    post({"path": 1.5}),
    post({"path": True}),
    post({"path": ["x"]}),
    post({"path": {"a": 1}}),
    post({"path": "a\u0000b"}),
    post({"path": "ünï/ö.toml"}),
    post({"path": f"{ROOT}/locked/inner/config.toml"}),
    post({"path": f"{ROOT}/config/config.toml", "editor": "system"}),
]

INFO_REQUEST = {"method": "GET", "body": None, "type": None}


def make_popen(calls: list[dict[str, Any]], failure: str | None):
    """A stand-in for `subprocess.Popen` that starts nothing."""

    def popen(cmd: Any, **kwargs: Any) -> None:
        calls.append({"cmd": list(cmd), "kwargs": kwargs})
        if failure == "not_found":
            raise FileNotFoundError(2, "No such file or directory", cmd[0])
        if failure == PERMISSION:
            raise PermissionError(13, "Permission denied", cmd[0])
        if failure == "os_error":
            raise OSError(5, "Input/output error")

    return popen


def kwargs_text(kwargs: dict[str, Any]) -> dict[str, Any]:
    """The keywords of one `Popen` call, with the null device written as a word."""
    return {
        key: "DEVNULL" if value == subprocess.DEVNULL else value
        for key, value in sorted(kwargs.items())
    }


def answer(response: Any, root: Path) -> dict[str, Any]:
    if response.mimetype == "application/json":
        body: Any = response.get_json()
    else:
        body = response.get_data(as_text=True)
    return {
        "status": response.status_code,
        "type": response.content_type,
        "body": blur(body, root),
    }


def run_case(
    client: Any,
    root: Path,
    machine: dict[str, str],
    setup: dict[str, str | None],
    request: dict,
    failure: str | None,
    seen_kwargs: list[dict[str, Any]],
) -> dict[str, Any]:
    env = {"PATH": fill(machine["path"], root), "HOME": str(root / "home")}
    if "open_with" in machine:
        env["AI_INTERVENTION_AGENT_OPEN_WITH"] = machine["open_with"]
    if "comspec" in machine:
        env["COMSPEC"] = machine["comspec"]
    config_file = setup["config"]
    config = SimpleNamespace(
        config_file=str(root / config_file) if config_file else None
    )
    template_file = setup["template"]
    template = root / template_file if template_file else None
    calls: list[dict[str, Any]] = []
    options: dict[str, Any] = {"method": request["method"]}
    if request["body"] is not None:
        options["data"] = request["body"]
    if request["type"] is not None:
        options["content_type"] = request["type"]
    url = INFO if request["method"] == "GET" else OPEN
    with (
        scoped_env(env, MANAGED),
        in_directory(root / "work"),
        mock.patch.object(system, "sys", SimpleNamespace(platform=machine["platform"])),
        mock.patch.object(system, "get_config", lambda: config),
        mock.patch(
            "ai_intervention_agent.config_manager.find_default_config_template",
            lambda: template,
        ),
        mock.patch.object(system.subprocess, "Popen", make_popen(calls, failure)),
    ):
        response = client.open(url, **options)
    seen_kwargs.extend(kwargs_text(call["kwargs"]) for call in calls)
    out = answer(response, root)
    out["launched"] = [blur(call["cmd"], root) for call in calls]
    return out


def main() -> None:
    ui = WebFeedbackUI(prompt="open vectors", task_id="open", port=19793)
    # An error that no handler of the view catches must reach the client as Flask's 500 answer, as
    # it does on a running server. The test client would raise it again in testing mode.
    ui.app.config["TESTING"] = False
    ui.app.config["PROPAGATE_EXCEPTIONS"] = False
    ui.limiter.enabled = False
    client = ui.app.test_client()
    seen_kwargs: list[dict[str, Any]] = []
    cases: list[dict[str, Any]] = []

    def record(machine: str, setup: str, request: dict, failure: str | None) -> None:
        out = run_case(
            client,
            root,
            MACHINES[machine],
            SETUPS[setup],
            request,
            failure,
            seen_kwargs,
        )
        cases.append(
            {
                "in": {
                    "machine": machine,
                    "setup": setup,
                    "request": request,
                    "failure": failure,
                },
                "out": out,
            }
        )

    with built_tree(TREE) as root:
        for machine in MACHINES:
            for request in EDITOR_BODIES:
                record(machine, "both", request, None)
        for setup in SETUPS:
            for request in PATH_BODIES:
                record("all", setup, request, None)
        for failure in FAILURES:
            for request in [
                post({}),
                post({"editor": "system"}),
                post({"editor": "zed"}),
            ]:
                record("all", "both", request, failure)
            record("bare", "both", post({"editor": "system"}), failure)
        for machine in MACHINES:
            for setup in SETUPS:
                record(machine, setup, INFO_REQUEST, None)
    distinct = {json.dumps(item, sort_keys=True) for item in seen_kwargs}
    if len(distinct) != 1:
        raise SystemExit(f"Popen keywords differ between calls: {sorted(distinct)}")
    data = {
        "tree": TREE,
        "machines": MACHINES,
        "setups": SETUPS,
        "popen_kwargs": json.loads(next(iter(distinct))),
        "cases": cases,
    }
    write_vectors("system_host_open", data)
    statuses = sorted({case["out"]["status"] for case in cases})
    print(f"{len(cases)} cases, statuses {statuses}, {len(seen_kwargs)} launches")


if __name__ == "__main__":
    main()
