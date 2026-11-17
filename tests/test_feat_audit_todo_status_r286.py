"""``scripts/audit_todo_status.py`` CLI 契约（TODO.md 常被 gitignore）。

脚本读 TODO.md 与 CHANGELOG.md，输出 TODO 与对应 commit 的映射。

1. CLI 可执行且不抛未处理异常
2. ``--md`` 输出 markdown 表格
3. ``--strict`` 在有 open 项找不到 CHANGELOG 对应条目时 exit 1
4. 只读文件，不写盘、不跑 git 写操作
5. TODO.md 缺失时 warn 并 exit 0
"""

from __future__ import annotations

import subprocess
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
AUDIT_SCRIPT = REPO_ROOT / "scripts" / "audit_todo_status.py"


class TestAuditTodoStatusScript(unittest.TestCase):
    """``audit_todo_status.py`` CLI 契约。"""

    def setUp(self) -> None:
        # 用 sys.executable 而非 'python3'，避免环境差异
        self.python = sys.executable

    def test_script_exists_and_executable(self) -> None:
        """脚本必须存在 + 可执行 bit 已设置。"""
        self.assertTrue(
            AUDIT_SCRIPT.exists(),
            f"``{AUDIT_SCRIPT}`` 必须存在",
        )
        self.assertTrue(
            AUDIT_SCRIPT.stat().st_mode & 0o100,
            f"``{AUDIT_SCRIPT}`` 必须有 owner-execute bit (chmod +x)",
        )

    def test_script_has_module_docstring(self) -> None:
        """脚本的 module docstring 须说明用途与用法。"""
        src = AUDIT_SCRIPT.read_text(encoding="utf-8")
        for marker in (
            "TODO.md",
            "CHANGELOG.md",
            ".gitignore",
        ):
            self.assertIn(
                marker,
                src,
                f"脚本 module docstring 必须提到 ``{marker}``",
            )

    def test_script_help_works(self) -> None:
        """``--help`` 必须正常工作不抛异常。"""
        result = subprocess.run(
            [self.python, str(AUDIT_SCRIPT), "--help"],
            capture_output=True,
            text=True,
            timeout=10,
        )
        self.assertEqual(
            result.returncode,
            0,
            f"``--help`` 必须 exit 0 (got {result.returncode})。"
            f" stderr={result.stderr[:300]}",
        )
        self.assertIn(
            "--md",
            result.stdout,
            "``--help`` 输出必须列出 ``--md`` flag",
        )
        self.assertIn(
            "--strict",
            result.stdout,
            "``--help`` 输出必须列出 ``--strict`` flag",
        )

    def test_script_runs_clean_no_exception(self) -> None:
        """主路径必须 exit 0（默认行为，非 strict）。"""
        result = subprocess.run(
            [self.python, str(AUDIT_SCRIPT)],
            capture_output=True,
            text=True,
            timeout=15,
        )
        self.assertEqual(
            result.returncode,
            0,
            f"默认执行必须 exit 0 (got {result.returncode})。"
            f" stderr={result.stderr[:300]}",
        )

    def test_script_md_flag_renders_table(self) -> None:
        """``--md`` 必须输出 markdown 表格（含 ``|`` 分隔符与 header 行）。

        两个合法的空数据分支跳过表格断言（TODO.md 是 gitignored 的
        user scratchpad，内容完全由用户掌控）：

        * TODO.md 不存在 → 脚本 fallback warn + exit 0；
        * TODO.md 存在但没有任何 ``- [ ]`` / ``- [x]`` checkbox 项
          （例如用户把它当纯笔记用）→ 脚本正确输出 ``(no TODO items)``，
          此时没有表格可断言。
        """
        result = subprocess.run(
            [self.python, str(AUDIT_SCRIPT), "--md"],
            capture_output=True,
            text=True,
            timeout=15,
        )
        self.assertEqual(result.returncode, 0)
        out = result.stdout
        if "TODO.md 不存在" not in result.stderr and "(no TODO items)" not in out:
            self.assertIn(
                "|",
                out,
                "``--md`` 输出必须有 ``|`` 分隔符",
            )
            self.assertIn(
                "TODO snippet",
                out,
                "``--md`` 输出必须有 ``TODO snippet`` 表头",
            )

    def test_script_summary_line_present(self) -> None:
        """主路径 stdout 必须以 ``# Summary:`` 行结尾。"""
        result = subprocess.run(
            [self.python, str(AUDIT_SCRIPT)],
            capture_output=True,
            text=True,
            timeout=15,
        )
        if "TODO.md 不存在" in result.stderr:
            self.skipTest("TODO.md 不存在，跳过 summary 断言")
        self.assertIn(
            "# Summary:",
            result.stdout,
            "主输出必须含 ``# Summary:`` 行",
        )


class TestAuditScriptReadOnly(unittest.TestCase):
    """脚本只读，不写任何文件。"""

    def test_script_does_not_import_write_apis(self) -> None:
        """脚本不能 import 任何明显的写文件 / git 操作 API。"""
        src = AUDIT_SCRIPT.read_text(encoding="utf-8")
        # 反向 invariant: 不能出现 .write(/.write_text(/git.* import
        forbidden = [
            r"\.write\(",
            r"\.write_text\(",
            r"\.write_bytes\(",
            r"shutil\.copy",
            r"os\.remove",
            r"os\.unlink",
            r"subprocess.*git\s+(add|commit|push)",
        ]
        import re

        for pat in forbidden:
            matches = re.findall(pat, src)
            self.assertEqual(
                len(matches),
                0,
                f"脚本必须 read-only，不能含 ``{pat}``（找到 {len(matches)} 处）",
            )


if __name__ == "__main__":
    unittest.main()
