"""包内文本 I/O 必须显式 ``encoding="utf-8"``，不跟本机 locale。

``notification_inflight.json`` 曾用无 encoding 的 ``write_text`` 写中文，读侧固定 UTF-8：
非 UTF-8 locale 上可能 ``UnicodeEncodeError`` 被吞掉，或 GBK 字节导致解码失败，重启后看不到未投递通知。

测试：在 ``LC_ALL=C`` 子进程里中文可读写；源码扫描要求每个文本 ``open`` / ``Path`` I/O /
``subprocess(text=True)`` 写明 encoding。子进程用脚本文件而非 ``python -c``，避免 Linux C locale 下
命令行中文变成非法源。
"""

from __future__ import annotations

import ast
import json
import os
import subprocess
import sys
import textwrap
from pathlib import Path

import pytest

PACKAGE = Path(__file__).resolve().parent.parent / "src" / "ai_intervention_agent"

TEXT_IO_NAMES = {"open", "fdopen", "read_text", "write_text"}
SUBPROCESS_NAMES = {"run", "Popen", "check_output", "check_call", "call"}

CHILD = textwrap.dedent(
    """
    import json, locale, sys
    from pathlib import Path
    from unittest.mock import patch

    folder = Path(sys.argv[1])
    from ai_intervention_agent import notification_manager as nm
    from ai_intervention_agent.notification_models import (
        NotificationEvent, NotificationPriority, NotificationTrigger, NotificationType,
    )

    with patch.object(nm, "_get_inflight_file_dir", return_value=folder):
        manager = nm.NotificationManager()
        manager._inflight_persisted_ids = set()
        event = NotificationEvent(
            id="evt-r785",
            title="新任务：请确认",
            message="是否继续执行？（选项：继续 / 取消）",
            trigger=NotificationTrigger.IMMEDIATE,
            types=[NotificationType.WEB],
            max_retries=3,
            priority=NotificationPriority.NORMAL,
        )
        with manager._queue_lock:
            manager._event_queue.append(event)
        manager._track_event_inflight(event)
        loaded = manager._load_persisted_inflight_events()
        manager.shutdown()

    print(json.dumps({
        "encoding": locale.getpreferredencoding(False),
        "loaded": loaded,
    }, ensure_ascii=True))
    """
)


def run_child(folder: Path) -> dict:
    config = folder / "config.toml"
    env = {
        **os.environ,
        "LC_ALL": "C",
        "PYTHONUTF8": "0",
        "PYTHONCOERCECLOCALE": "0",
        "AI_INTERVENTION_AGENT_CONFIG_FILE": str(config),
    }
    env.pop("LANG", None)
    # Child runs from a script file, not ``-c``: under C locale Linux decodes argv as ASCII and
    # can break inline Chinese in ``-c`` source; the script file is always read as UTF-8.
    script = folder / "child_r785.py"
    script.write_text(CHILD, encoding="utf-8")
    done = subprocess.run(
        [sys.executable, str(script), str(folder)],
        env=env,
        cwd=folder,
        capture_output=True,
        text=True,
        encoding="utf-8",
        timeout=120,
        check=False,
    )
    assert done.returncode == 0, (
        f"the child exited {done.returncode}\n--- stdout ---\n{done.stdout}\n--- stderr ---\n{done.stderr}"
    )
    return json.loads(done.stdout.strip().splitlines()[-1])


class TestTheInflightFileUnderAnAsciiLocale:
    def test_a_chinese_event_is_persisted_and_read_back(self, tmp_path: Path) -> None:
        result = run_child(tmp_path)
        if result["encoding"].lower().replace("-", "").replace("_", "") in {
            "utf8",
            "cp65001",
        }:
            pytest.skip("this platform ignores LC_ALL: the locale encoding is UTF-8")

        loaded = result["loaded"]
        assert [entry["id"] for entry in loaded] == ["evt-r785"]
        assert loaded[0]["title"] == "新任务：请确认"
        assert loaded[0]["message"] == "是否继续执行？（选项：继续 / 取消）"

    def test_the_file_on_disk_is_valid_utf8(self, tmp_path: Path) -> None:
        run_child(tmp_path)

        # 子进程退出前 shutdown 不会删文件；事件还在"未完成"集合里
        raw = (tmp_path / "notification_inflight.json").read_bytes()
        assert "新任务：请确认" in raw.decode("utf-8")


MODULES_WITH_OPEN = {"io", "gzip", "bz2", "lzma", "codecs", "os"}


def _call_name(func: ast.expr) -> str | None:
    if isinstance(func, ast.Name):
        return func.id
    if isinstance(func, ast.Attribute):
        return func.attr
    return None


def _mode_of(node: ast.Call) -> str | None:
    """``open`` 类调用写明的模式；没写（或不是字面量）时返回 ``None``，按默认的文本模式算。"""
    for keyword in node.keywords:
        if keyword.arg == "mode" and isinstance(keyword.value, ast.Constant):
            return str(keyword.value.value)
    func = node.func
    is_path_method = (
        isinstance(func, ast.Attribute)
        and func.attr == "open"
        and not (
            isinstance(func.value, ast.Name) and func.value.id in MODULES_WITH_OPEN
        )
    )
    index = 0 if is_path_method else 1
    if len(node.args) > index:
        argument = node.args[index]
        if isinstance(argument, ast.Constant):
            return str(argument.value)
    return None


def undeclared_text_io(source: str) -> list[tuple[int, str]]:
    """没有写 ``encoding`` 的文本 I/O 调用点：``[(行号, 描述)]``。"""
    found: list[tuple[int, str]] = []
    for node in ast.walk(ast.parse(source)):
        if not isinstance(node, ast.Call):
            continue
        func = node.func
        name = _call_name(func)
        keywords = {keyword.arg for keyword in node.keywords}
        if name in {"read_text", "write_text"}:
            if "encoding" not in keywords:
                found.append((node.lineno, f"{name}() without encoding"))
        elif name in {"open", "fdopen"}:
            # os.open(path, flags) 是底层文件描述符，不是文本文件
            if (
                name == "open"
                and isinstance(func, ast.Attribute)
                and isinstance(func.value, ast.Name)
                and func.value.id == "os"
            ):
                continue
            mode = _mode_of(node)
            if mode is not None and "b" in mode:
                continue
            if "encoding" not in keywords:
                found.append((node.lineno, f"{name}(mode={mode!r}) without encoding"))
        elif (
            name in SUBPROCESS_NAMES
            and keywords & {"text", "universal_newlines"}
            and "encoding" not in keywords
        ):
            found.append(
                (node.lineno, f"subprocess {name}(text=True) without encoding")
            )
    return found


class TestNoTextFileFollowsTheLocale:
    def test_every_text_io_call_in_the_package_names_an_encoding(self) -> None:
        offenders = {}
        for path in sorted(PACKAGE.rglob("*.py")):
            found = undeclared_text_io(path.read_text(encoding="utf-8"))
            if found:
                offenders[str(path.relative_to(PACKAGE))] = found

        assert offenders == {}

    def test_the_scan_catches_what_it_is_meant_to_catch(self) -> None:
        source = textwrap.dedent(
            """
            from pathlib import Path
            import os, subprocess

            Path("a").write_text("x")                    # caught
            Path("a").read_text()                        # caught
            open("a")                                    # caught
            open("a", "w")                               # caught
            Path("a").open("w")                          # caught
            os.fdopen(1, "w")                            # caught
            subprocess.run(["x"], text=True)             # caught

            Path("a").write_text("x", encoding="utf-8")
            open("a", encoding="utf-8")
            open("a", "rb")
            Path("a").open("wb")
            os.open("a", os.O_RDONLY)
            subprocess.run(["x"], capture_output=True)
            """
        )

        expected = [
            number
            for number, line in enumerate(source.splitlines(), start=1)
            if line.rstrip().endswith("# caught")
        ]
        assert len(expected) == 7
        assert sorted(line for line, _ in undeclared_text_io(source)) == expected
