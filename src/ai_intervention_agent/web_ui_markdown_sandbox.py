"""在一次性子进程里渲染 Markdown：限时、限内存，到时间就杀掉。

``markdown`` 库对几类文本是平方甚至立方时间。5,000 个连续反引号 20 s 渲染不完，
2 万个 ``[`` 也一样；一长串 ``- `` 会先占约 1.8 GB 内存，才抛出 ``RecursionError``。
进程内的渲染停不下来，还会占住 ``web_ui`` 的渲染锁，别的消息全部排队。

``needs_sandbox`` 挑出可能慢的文本：2,000 字符及以上，或含连续 64 个相同字符。
其余文本在进程内渲染。``render_in_sandbox`` 把挑出的文本交给子进程，超过期限就杀掉
子进程，调用方改用纯文本显示。

子进程只 import ``markdown`` 和扩展，不 import Flask，启动约 0.1 s。
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from pathlib import Path
from typing import Any, BinaryIO, Final, Literal, NamedTuple, TextIO

__all__ = [
    "SANDBOX_MIN_CHARS",
    "SANDBOX_RUN_LENGTH",
    "SANDBOX_TIMEOUT_S",
    "SandboxResult",
    "needs_sandbox",
    "render_in_sandbox",
    "serve",
]

SANDBOX_MIN_CHARS: Final[int] = 2_000
"""这个长度及以上的文本进子进程。2,000 字符以内、没有长重复串的文本在进程内最坏约 0.2 s。"""

SANDBOX_RUN_LENGTH: Final[int] = 64
"""文本里有连续这么多个相同字符，就进子进程：反引号串是立方时间，其余字符是平方时间。"""

SANDBOX_TIMEOUT_S: Final[float] = 5.0
"""子进程的期限（秒）。超过就杀掉，调用方改用纯文本。"""

_CHILD_MODULE: Final[str] = "ai_intervention_agent.web_ui_markdown_sandbox"
# 子进程在包所在的目录里启动：``-m`` 会把工作目录放进 ``sys.path`` 最前面，
# 用户目录里的 ``markdown.py`` 之类的文件因此不会盖掉真正的库。
_CHILD_CWD: Final[Path] = Path(__file__).resolve().parent.parent
# 子进程自己设的上限，只在父进程出事、杀不到它时才用得上。
_CHILD_CPU_SECONDS: Final[int] = 30
_CHILD_MEMORY_BYTES: Final[int] = 1 << 30
# 核心转储关掉：内存上限把子进程逼崩时，不在包目录里留 ``core`` 文件。
_CHILD_CORE_BYTES: Final[int] = 0
_CHILD_NICE: Final[int] = 10
_EXIT_FAILED: Final[int] = 2

_LONG_RUN_RE: Final[re.Pattern[str]] = re.compile(
    rf"(.)\1{{{SANDBOX_RUN_LENGTH - 1}}}", re.DOTALL
)

SandboxReason = Literal["ok", "timeout", "failed", "unavailable"]


class SandboxResult(NamedTuple):
    """一次子进程渲染的结果。

    ``html`` 只在 ``reason == "ok"`` 时有值。``failed`` 的 ``detail`` 是子进程里抛出的
    异常类名（不含异常文字，免得消息内容进日志）。
    """

    html: str | None
    reason: SandboxReason
    detail: str = ""


def needs_sandbox(text: str) -> bool:
    """这条文本要不要进子进程渲染。长度判断在前，所以长文本不会再跑一遍正则。"""
    return len(text) >= SANDBOX_MIN_CHARS or _LONG_RUN_RE.search(text) is not None


def render_in_sandbox(
    text: str,
    extensions: list[str],
    extension_configs: dict[str, dict[str, Any]],
    timeout_s: float | None = None,
) -> SandboxResult:
    """在子进程里把 ``text`` 渲染成 HTML。

    返回的 ``reason`` 有四种：``ok``（``html`` 有值）、``timeout``（到期被杀）、
    ``failed``（子进程异常退出或输出不对）、``unavailable``（子进程起不来）。
    ``unavailable`` 说不定下一次就好了，调用方别缓存它。
    """
    if not sys.executable:
        return SandboxResult(None, "unavailable")
    request = json.dumps(
        {
            "text": text,
            "extensions": extensions,
            "extension_configs": extension_configs,
        }
    ).encode("ascii")
    try:
        done = subprocess.run(
            [sys.executable, "-m", _CHILD_MODULE],
            input=request,
            capture_output=True,
            timeout=SANDBOX_TIMEOUT_S if timeout_s is None else timeout_s,
            cwd=_CHILD_CWD,
            check=False,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    except subprocess.TimeoutExpired:
        return SandboxResult(None, "timeout")
    except OSError:
        return SandboxResult(None, "unavailable")
    if done.returncode != 0:
        detail = done.stderr[:80].decode("ascii", errors="replace").strip()
        return SandboxResult(None, "failed", detail)
    try:
        html = json.loads(done.stdout)["html"]
    except (ValueError, KeyError, TypeError):
        return SandboxResult(None, "failed", "bad output")
    if not isinstance(html, str):
        return SandboxResult(None, "failed", "bad output")
    return SandboxResult(html, "ok")


def serve(stdin: BinaryIO, stdout: TextIO) -> int:
    """子进程的主体：从 ``stdin`` 读一个 JSON 请求，把 ``{"html": ...}`` 写到 ``stdout``。

    任何异常（包括 ``RecursionError`` 和内存不足）都变成退出码 2，
    ``stderr`` 里只写异常类名。
    """
    try:
        request = json.loads(stdin.read())
        import markdown

        converter = markdown.Markdown(
            extensions=request["extensions"],
            extension_configs=request["extension_configs"],
        )
        payload = json.dumps({"html": str(converter.convert(request["text"]))})
    except BaseException as exc:
        sys.stderr.write(type(exc).__name__)
        return _EXIT_FAILED
    stdout.write(payload)
    stdout.flush()
    return 0


def _limit_resources() -> None:
    """给子进程设 CPU、内存上限，关掉核心转储，并降低优先级。某一项设不上就跳过那一项。"""
    try:
        import resource
    except ImportError:  # Windows 没有 resource 模块
        return
    for name, value in (
        ("RLIMIT_CPU", _CHILD_CPU_SECONDS),
        ("RLIMIT_AS", _CHILD_MEMORY_BYTES),
        ("RLIMIT_CORE", _CHILD_CORE_BYTES),
    ):
        kind = getattr(resource, name, None)
        if kind is None:
            continue
        try:
            resource.setrlimit(kind, (value, value))
        except (ValueError, OSError):
            continue
    try:
        os.nice(_CHILD_NICE)
    except (AttributeError, OSError):
        pass


def main() -> int:
    """``python -m ai_intervention_agent.web_ui_markdown_sandbox`` 的入口。"""
    _limit_resources()
    return serve(sys.stdin.buffer, sys.stdout)


if __name__ == "__main__":
    sys.exit(main())
