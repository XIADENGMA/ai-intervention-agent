"""Record vectors for the config path rules of `config_manager.py`.

The recorder runs `find_config_file` and its helpers on temp trees. A scenario names the platform,
the environment and the files. `<root>` stands for the temp tree in the text of a scenario and in
its result, so the Rust test can run the same scenario in a tree of its own. The platform is
pretended: `platform.system` and `platformdirs` answer for macOS, Linux or Windows while the paths
stay POSIX on this host.
"""

from __future__ import annotations

import contextlib
import logging
import os
import random
import re
import shutil
import sys
import tempfile
from collections.abc import Generator
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

import platformdirs.windows as win_dirs  # noqa: E402
from platformdirs.macos import MacOS  # noqa: E402
from platformdirs.unix import Unix  # noqa: E402
from platformdirs.windows import Windows  # noqa: E402

from ai_intervention_agent import config_manager as cm  # noqa: E402

ROOT = "<root>"
NAMES = ("config.toml", "config.jsonc", "config.json")
STAMP = re.compile(r"\d{8}T\d{6}")
APP = "ai-intervention-agent"
DEV = "AI_INTERVENTION_AGENT_DEV_MODE"
USER = "AI_INTERVENTION_AGENT_USER_MODE"
OVERRIDE = "AI_INTERVENTION_AGENT_CONFIG_FILE"
MANAGED = [
    "HOME",
    "XDG_CONFIG_HOME",
    OVERRIDE,
    DEV,
    USER,
    "UVX_PROJECT",
    "APPDATA",
    "LOCALAPPDATA",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "UV_TOOL_DIR",
    "UV_CACHE_DIR",
    "UV_PYTHON_INSTALL_DIR",
    "PIPX_HOME",
    "PIPX_LOCAL_VENVS",
    "WIN_PD_OVERRIDE_LOCAL_APPDATA",
    "WIN_PD_OVERRIDE_APPDATA",
]
IMPLEMENTATIONS = {"Darwin": MacOS, "Linux": Unix, "Windows": Windows}
FAKE_MODULE = "/nonexistent/pkg/ai_intervention_agent/config_manager.py"
FAKE_EXE = "/usr/bin/python3"


@contextlib.contextmanager
def scoped_env(values: dict[str, str]) -> Generator[None]:
    saved = {name: os.environ.get(name) for name in MANAGED}
    for name in MANAGED:
        os.environ.pop(name, None)
    os.environ.update(values)
    try:
        yield
    finally:
        for name in MANAGED:
            os.environ.pop(name, None)
        for name, value in saved.items():
            if value is not None:
                os.environ[name] = value


@contextlib.contextmanager
def pretend(
    platform_name: str, executable: str = FAKE_EXE, module: str = FAKE_MODULE
) -> Generator[None]:
    implementation = IMPLEMENTATIONS[platform_name]
    with (
        mock.patch.object(cm.platform, "system", return_value=platform_name),
        mock.patch.object(
            cm, "user_config_dir", lambda app: implementation(app).user_config_dir
        ),
        mock.patch.object(
            win_dirs, "_RESOLVE_WIN_FOLDER", win_dirs.get_win_folder_from_env_vars
        ),
        mock.patch.object(sys, "executable", executable),
        mock.patch.object(cm, "__file__", module),
    ):
        yield


def attempt(call: Any) -> dict[str, Any]:
    """The text of a path that `call` returns, or a mark that it raised."""
    try:
        return {"path": str(call())}
    except Exception:
        return {"error": True}


def directory_cases() -> list[dict[str, Any]]:
    """`platformdirs`, the fallback and the macOS rule on their own, over many environments."""
    cases = []
    homes = ["/home/u", "/home/u/", "/", "//x", "/home/u//", "/h o m e", "/home/ü"]
    xdgs = [
        None,
        "",
        "  ",
        "/x",
        "/x/",
        "rel",
        "~/q",
        "/x y",
        "//x",
        "/a/../b",
        "/home/u/.config",
        " /x ",
    ]
    for platform_name in ("Darwin", "Linux"):
        for home in homes:
            for xdg in xdgs:
                env = {"HOME": home}
                if xdg is not None:
                    env["XDG_CONFIG_HOME"] = xdg
                cases.append(directory_case(platform_name, env))
    windows_envs = []
    for local in [
        "C:\\Users\\u\\AppData\\Local",
        "C:\\L",
        "D:/x/y",
        "\\\\server\\share\\a",
        "/posix/local",
    ]:
        for roaming in [None, "", "C:\\Users\\u\\AppData\\Roaming", "E:\\R"]:
            env = {
                "LOCALAPPDATA": local,
                "HOME": "C:\\Users\\u",
                "USERPROFILE": "C:\\Users\\u",
            }
            if roaming is not None:
                env["APPDATA"] = roaming
            windows_envs.append(env)
    for env in windows_envs:
        cases.append(directory_case("Windows", env))
    return cases


def directory_case(platform_name: str, env: dict[str, str]) -> dict[str, Any]:
    with scoped_env(env), pretend(platform_name):
        out = {
            "platformdirs": attempt(lambda: cm.user_config_dir(APP)),
            "fallback": attempt(cm._get_user_config_dir_fallback),
            "standard": attempt(cm._resolve_standard_user_config_dir),
        }
    return {"in": {"platform": platform_name, "env": env}, "out": out}


def mode_cases() -> list[dict[str, Any]]:
    rng = random.Random(72)
    words = [
        None,
        "",
        " ",
        "1",
        "true",
        "TRUE",
        " yes ",
        "on",
        "Enabled",
        "0",
        "false",
        "off",
        "no",
        "2",
        "enable",
        "y",
        "\u3000on\u3000",
        "\x1c1\x1c",
    ]
    exes = [
        FAKE_EXE,
        "/home/u/.local/share/uv/tools/x/bin/python",
        "/opt/pipx/venvs/y/bin/python",
        "/x/uvx/z/bin/python",
        "/a/.cache/uv/builds-v0/q/bin/python",
        "/a/.local/share/pipx/venvs/y/bin/python",
        "/a/uv/tools/c",
        "/a/uv/toolsx/c",
        "/a/uvx",
        "/a/.cache/uv/builds/q",
        "C:\\Users\\x\\AppData\\Roaming\\uv\\tools\\py\\Scripts\\python.exe",
        "/home/u/proj/.venv/bin/python",
        f"{ROOT}/uvtools/bin/python",
        f"{ROOT}/pipx/venvs/z/bin/python",
        f"{ROOT}/link/bin/python",
        f"{ROOT}/other/bin/python",
    ]
    dir_vars = [
        "UV_TOOL_DIR",
        "UV_CACHE_DIR",
        "UV_PYTHON_INSTALL_DIR",
        "PIPX_HOME",
        "PIPX_LOCAL_VENVS",
    ]
    dir_values = [
        None,
        "",
        f"{ROOT}/uvtools",
        f"{ROOT}/uvtools/",
        f"{ROOT}/pipx",
        f"{ROOT}/link",
        f"{ROOT}/nowhere",
        f"{ROOT}/uvtools/bin/python",
        "~/tools",
        "/usr",
    ]
    base: dict[str, Any] = {
        "module": None,
        "cwd": "home",
        "dirs": ["home", "uvtools/bin", "pipx/venvs/z/bin", "other/bin"],
        "files": {"uvtools/bin/python": ""},
        "links": {"link": f"{ROOT}/uvtools"},
        "locked": [],
    }
    scenarios: list[dict[str, Any]] = []
    for _ in range(500):
        env: dict[str, str] = {"HOME": f"{ROOT}/home"}
        for name in (DEV, USER):
            word = rng.choice(words)
            if word is not None:
                env[name] = word
        uvx = rng.choice([None, None, "", "x", "0"])
        if uvx is not None:
            env["UVX_PROJECT"] = uvx
        for name in dir_vars:
            value = rng.choice(dir_values)
            if value is not None and rng.random() < 0.4:
                env[name] = value
        scenarios.append({**base, "env": env, "exe": rng.choice(exes)})
    scenarios += [{**base, "env": {"HOME": f"{ROOT}/home"}, "exe": exe} for exe in exes]
    scenarios += [checkout_scenario(rng, words) for _ in range(500)]
    return [{"in": s, "out": run_mode(s)} for s in scenarios]


CHECKOUTS = [
    "repo",
    "uv/tools/repo",
    "pipx/venvs/repo",
    "a/uvx/repo",
    "x/site-packages/repo",
    "x/dist-packages/repo",
    "deep/er/repo",
]


def checkout_scenario(rng: random.Random, words: list[str | None]) -> dict[str, Any]:
    """The program sits in a source checkout. Where the working directory is decides the mode."""
    checkout = rng.choice(CHECKOUTS)
    env = {"HOME": f"{ROOT}/home"}
    for name in (DEV, USER):
        word = rng.choice([None, None, None, *words])
        if word is not None:
            env[name] = word
    if rng.random() < 0.1:
        env["UVX_PROJECT"] = "x"
    cwd = rng.choice(
        [
            checkout,
            f"{checkout}/sub",
            f"{checkout}/src/ai_intervention_agent",
            "elsewhere",
            "home",
            "linkrepo/sub",
            "linkrepo",
        ]
    )
    return {
        "env": env,
        "exe": f"{ROOT}/{checkout}/bin/python",
        "module": f"{ROOT}/{checkout}/src/ai_intervention_agent/config_manager.py",
        "cwd": cwd,
        "dirs": [
            f"{checkout}/bin",
            f"{checkout}/sub",
            f"{checkout}/src/ai_intervention_agent",
            "elsewhere",
            "home",
        ],
        "files": {
            f"{checkout}/pyproject.toml": "",
            f"{checkout}/Cargo.toml": "",
            f"{checkout}/config.toml.default": "",
            f"{checkout}/src/ai_intervention_agent/server.py": "",
            f"{checkout}/bin/python": "",
        },
        "links": {"linkrepo": f"{ROOT}/{checkout}"},
        "locked": [],
    }


def build_tree(root: Path, scenario: dict[str, Any]) -> None:
    for rel in scenario["dirs"]:
        (root / rel).mkdir(parents=True, exist_ok=True)
    for rel, content in scenario["files"].items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
    for rel, target in scenario["links"].items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.symlink_to(target.replace(ROOT, str(root)))
    for rel in scenario["locked"]:
        (root / rel).chmod(0)


def run_mode(scenario: dict[str, Any]) -> bool:
    root = Path(os.path.realpath(tempfile.mkdtemp(prefix="aiia-mode-")))
    old_cwd = os.getcwd()
    try:
        build_tree(root, scenario)
        env = {k: v.replace(ROOT, str(root)) for k, v in scenario["env"].items()}
        exe = scenario["exe"].replace(ROOT, str(root))
        module = (scenario["module"] or FAKE_MODULE).replace(ROOT, str(root))
        os.chdir(root / scenario["cwd"])
        with scoped_env(env), pretend("Linux", exe, module):
            return cm._is_uvx_mode()
    finally:
        os.chdir(old_cwd)
        shutil.rmtree(root, ignore_errors=True)


def overrides() -> list[str]:
    return [
        "",
        f"{ROOT}/ov/config.toml",
        f"{ROOT}/ov/",
        f"{ROOT}/ovdir",
        f"{ROOT}/ovdir/",
        "~/ov.toml",
        "~/",
        "~",
        "~no_such_user_zz/x.toml",
        "~no_such_user_zz",
        "rel/ov.toml",
        "ov.toml",
        "./ov.toml",
        "ovdir",
        f"{ROOT}/plainfile/x",
        f"{ROOT}/locked/sub/config.toml",
        f"  {ROOT}/ov/config.toml  ",
        f"{ROOT}/ovdir\\",
        f"{ROOT}/ov/../ov2/config.toml",
        f"{ROOT}//ov//config.toml",
    ]


def make_scenario(rng: random.Random, platform_name: str) -> dict[str, Any]:
    files: dict[str, str] = {"plainfile": "x", "locked/inner/keep": "k"}
    links: dict[str, str] = {}
    dirs = ["cwd", "home", "ovdir", "ov"]
    env = {"HOME": f"{ROOT}/home"}
    if platform_name == "Windows":
        env["USERPROFILE"] = f"{ROOT}/home"
        env["LOCALAPPDATA"] = f"{ROOT}/win/Local"
        if rng.random() < 0.5:
            env["APPDATA"] = f"{ROOT}/win/Roaming"
    else:
        xdg = rng.choice(
            [
                None,
                None,
                f"{ROOT}/home/.config",
                f"{ROOT}/xdg",
                "rel/xdg",
                "",
                "  ",
                f"{ROOT}/home/.config/",
                "~/xdg",
                f"{ROOT}/home/.config/../.config",
            ]
        )
        if xdg is not None:
            env["XDG_CONFIG_HOME"] = xdg
    mode = rng.choice(
        [
            {},
            {},
            {DEV: "1"},
            {DEV: "1"},
            {USER: "1"},
            {DEV: "yes", USER: "1"},
            {"UVX_PROJECT": "x"},
            {DEV: "0"},
            {DEV: "off"},
        ]
    )
    env.update(mode)
    override = rng.choice(overrides()) if rng.random() < 0.35 else None
    if override is not None:
        env[OVERRIDE] = override
    name = rng.choice(["config.toml"] * 7 + ["app.toml", "x.json"])
    candidates = [
        "cwd",
        f"home/Library/Application Support/{APP}",
        f"home/.config/{APP}",
        f"xdg/{APP}",
        f"win/Local/{APP}/{APP}",
        f"win/Roaming/{APP}",
        f"home/AppData/Roaming/{APP}",
        "ov",
        "ovdir",
    ]
    if platform_name == "Darwin" and rng.random() < 0.1:
        links[f"home/.config/{APP}"] = f"{ROOT}/home/Library/Application Support/{APP}"
        dirs.append(f"home/Library/Application Support/{APP}")
        candidates.remove(f"home/.config/{APP}")
    for directory in candidates:
        if rng.random() < 0.3:
            for filename in NAMES:
                if rng.random() < 0.45:
                    files[f"{directory}/{filename}"] = rng.choice(
                        ["a = 1\n", "b = 2\n"]
                    )
    return {
        "platform": platform_name,
        "name": name,
        "env": env,
        "dirs": dirs,
        "files": files,
        "links": links,
        "locked": ["locked"] if override and "locked" in override else [],
        "cwd": "cwd",
    }


def name_scenarios() -> list[dict[str, Any]]:
    out = []
    for platform_name in ("Darwin", "Linux", "Windows"):
        for name in [
            "sub/config.toml",
            f"{ROOT}/abs.toml",
            "~/x.toml",
            "~",
            "./config.toml",
            "../c.toml",
            "config.toml",
            "a/b/c.toml",
            "~/",
            "x/",
            "..",
            ".",
        ]:
            out.append(
                {
                    "platform": platform_name,
                    "name": name,
                    "env": {
                        "HOME": f"{ROOT}/home",
                        "USERPROFILE": f"{ROOT}/home",
                        "LOCALAPPDATA": f"{ROOT}/win/Local",
                    },
                    "dirs": ["cwd", "home"],
                    "files": {},
                    "links": {},
                    "locked": [],
                    "cwd": "cwd",
                }
            )
    return out


def restore_permissions(root: Path) -> None:
    with contextlib.suppress(OSError):
        (root / "locked").chmod(0o755)


def listing(root: Path) -> dict[str, str]:
    out: dict[str, str] = {}
    for current, dirs, files in os.walk(root, followlinks=False):
        for entry in [*dirs, *files]:
            full = Path(current) / entry
            rel = STAMP.sub("<ts>", str(full.relative_to(root)))
            if full.is_symlink():
                out[rel] = "-> " + os.readlink(full).replace(str(root), ROOT)
            elif full.is_dir():
                out[rel] = "dir"
            else:
                out[rel] = full.read_text(encoding="utf-8")
    return dict(sorted(out.items()))


def run(scenario: dict[str, Any]) -> dict[str, Any]:
    root = Path(os.path.realpath(tempfile.mkdtemp(prefix="aiia-paths-")))
    old_cwd = os.getcwd()
    try:
        build_tree(root, scenario)
        env = {k: v.replace(ROOT, str(root)) for k, v in scenario["env"].items()}
        os.chdir(root / scenario["cwd"])
        name = scenario["name"].replace(ROOT, str(root))
        with scoped_env(env), pretend(scenario["platform"]):
            found = cm.find_config_file(name)
        os.chdir(old_cwd)
        restore_permissions(root)
        return {
            "path": str(found).replace(str(root), ROOT),
            "tree": listing(root),
        }
    finally:
        os.chdir(old_cwd)
        restore_permissions(root)
        shutil.rmtree(root, ignore_errors=True)


def find_cases() -> list[dict[str, Any]]:
    rng = random.Random(71)
    scenarios = name_scenarios()
    for platform_name, count in (("Darwin", 450), ("Linux", 250), ("Windows", 150)):
        scenarios += [make_scenario(rng, platform_name) for _ in range(count)]
    return [{"in": scenario, "out": run(scenario)} for scenario in scenarios]


def main() -> None:
    data = {
        "directories": directory_cases(),
        "modes": mode_cases(),
        "find": find_cases(),
        "APP_NAME": APP,
    }
    write_vectors("config_paths", data)


main()
