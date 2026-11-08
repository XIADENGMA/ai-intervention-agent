"""Process facts that the MCP server and the Web UI process both report.

Three things live here, in a module that needs nothing but the standard library:

* ``PROCESS_STARTED_AT_UNIX`` — the wall-clock time this process started: the moment
  this module is first imported, which the entry modules (``server`` and ``web_ui``)
  do before any heavy import, so the figure includes their import time;
* ``resolve_build_info()`` — the git commit / branch / dirty flag of the running
  checkout, read once and cached;
* ``is_this_project(name)`` — whether a distribution name from some ``pyproject.toml``
  is this project's, which is how the build info and the version fallback of the Web UI
  tell their own checkout from a ``pyproject.toml`` that merely sits two directories up.

They are not in ``server.py`` because ``/api/system/health`` and
``/api/system/metrics`` are answered by the Web UI subprocess, and importing
``server`` there loads the whole MCP stack (fastmcp, mcp, pydantic, starlette,
uvicorn, cryptography, ... about 570 modules, roughly 40 MiB) into a process that
never uses it. It also made "the start time" the moment of the first request, so
``uptime_seconds`` of a Web UI that had been running for hours read a fraction of a
second.
"""

from __future__ import annotations

__all__ = [
    "PROCESS_STARTED_AT_UNIX",
    "is_this_project",
    "reset_build_info_cache_for_testing",
    "resolve_build_info",
]

import re
import threading
import time
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from pathlib import Path

PROCESS_STARTED_AT_UNIX: float = time.time()
"""Wall-clock time (``time.time()``) of the first import of this module."""

_BUILD_INFO_CACHE: dict[str, str] = {}
_BUILD_INFO_CACHE_LOCK: threading.Lock = threading.Lock()

_PROJECT_NAME = "ai-intervention-agent"


def is_this_project(name: object) -> bool:
    """``name`` 是不是本项目的发行名（R1083）；比较方式同 pip：大小写、``-`` ``_`` ``.`` 不分。

    不是字符串（缺失、数字、列表……）一律不是：读到别的项目的 ``pyproject.toml`` 时，
    宁可什么都不报，也不要把它的版本号或提交当成本项目的。
    """
    return (
        isinstance(name, str) and re.sub(r"[-_.]+", "-", name).lower() == _PROJECT_NAME
    )


def _checkout_root(package_dir: Path) -> Path | None:
    """本项目自己的 git 工作树根目录；``package_dir`` 不是它的源码目录时返回 ``None``（R1081）。

    只有这样的目录才算：``<root>/src/<包名>``，``<root>`` 里有本项目的
    ``pyproject.toml``（``project.name`` 按 pip 的规则比较：大小写、``-`` ``_`` ``.`` 不分）
    和 ``.git``（链接 worktree 与 submodule 里它是个文件）。安装出来的副本——虚拟环境的
    ``site-packages``、uv 的缓存目录、容器里的应用目录——都不是。

    为什么不能直接在包目录里运行 ``git``：``git`` 从当前目录往上找仓库，安装副本如果
    恰好在别的工作树里（用户项目根目录下的 ``.venv``，或者家目录本身是 dotfiles 仓库），
    回答的就是那个仓库的提交、分支和是否有未提交改动：既不是本工具的构建信息，
    也把别人私有项目的分支名交给了任何能访问这个端点的人。
    """
    root = package_dir.parent.parent
    if package_dir.parent.name != "src" or not (root / ".git").exists():
        return None
    try:
        import tomllib

        with (root / "pyproject.toml").open("rb") as handle:
            name = tomllib.load(handle)["project"]["name"]
    except Exception:
        return None
    return root if is_this_project(name) else None


def resolve_build_info() -> dict[str, str]:
    """返回 ``{git_commit, git_branch, git_dirty}``，失败字段填 ``"unknown"``。

    只在本项目自己的源码检出里问 ``git``；安装出来的副本（``pip`` / ``uvx`` / 容器镜像）
    三项都是 ``"unknown"``，也不会启动 ``git`` 进程（见 ``_checkout_root``）。
    """
    global _BUILD_INFO_CACHE
    if _BUILD_INFO_CACHE:
        return _BUILD_INFO_CACHE.copy()

    with _BUILD_INFO_CACHE_LOCK:
        if _BUILD_INFO_CACHE:
            return _BUILD_INFO_CACHE.copy()

        import subprocess as _subprocess
        from pathlib import Path as _Path

        repo_root = _checkout_root(_Path(__file__).resolve().parent)
        if repo_root is None:
            _BUILD_INFO_CACHE = dict.fromkeys(
                ("git_commit", "git_branch", "git_dirty"), "unknown"
            )
            return _BUILD_INFO_CACHE.copy()
        cache: dict[str, str] = {}

        def _git(args: list[str]) -> str:
            try:
                out = _subprocess.check_output(
                    ["git", *args],
                    cwd=str(repo_root),
                    stderr=_subprocess.DEVNULL,
                    timeout=2.0,
                )
                return out.decode("utf-8", errors="replace").strip()
            except Exception:
                return "unknown"

        cache["git_commit"] = _git(["rev-parse", "--short", "HEAD"])
        cache["git_branch"] = _git(["rev-parse", "--abbrev-ref", "HEAD"])

        try:
            porc = (
                _subprocess.check_output(
                    ["git", "status", "--porcelain"],
                    cwd=str(repo_root),
                    stderr=_subprocess.DEVNULL,
                    timeout=2.0,
                )
                .decode("utf-8", errors="replace")
                .strip()
            )
            cache["git_dirty"] = "yes" if porc else "no"
        except Exception:
            cache["git_dirty"] = "unknown"

        _BUILD_INFO_CACHE = cache
        return cache.copy()


def reset_build_info_cache_for_testing() -> None:
    """R352 (cycle-39 #C2) · **Test-only**: 清空 ``_BUILD_INFO_CACHE`` 让
    下次 ``resolve_build_info()`` 重新调用 git subprocess。"""
    global _BUILD_INFO_CACHE
    with _BUILD_INFO_CACHE_LOCK:
        _BUILD_INFO_CACHE = {}
