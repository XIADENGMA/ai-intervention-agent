"""``except Exception: pass`` 站点必须与 baseline 一致；新增须更新 baseline。

AST 扫描 ``src/``，指纹为 (file, qualified_name)。与
``scripts/silent_failure_audit.py`` 同源。新增 intentional silent 须
CHANGELOG、源码注释并 ``update-baseline``。
"""

from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SCRIPTS_DIR = REPO_ROOT / "scripts"

# 把 scripts/ 加进 sys.path，让 ``from silent_failure_audit import ...`` 工作
# 而不需要 install scripts 为 package
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))


class TestSilentFailureRegressionGuardR120(unittest.TestCase):
    """``src/`` 中 ``except Exception: pass`` 须与 baseline 一致。"""

    def test_baseline_file_exists_and_well_formed(self) -> None:
        """baseline JSON 必须存在且能 load（pre-CI sanity）。"""
        # ty 看不到 ``sys.path.insert`` 后的运行时 search path，
        # 所有从 scripts/ 进来的 import 都要 ignore unresolved-import。
        from silent_failure_audit import BASELINE_PATH  # ty: ignore[unresolved-import]

        self.assertTrue(
            BASELINE_PATH.exists(),
            f"baseline {BASELINE_PATH} 必须存在；如果是新 fork，"
            "跑 `uv run python scripts/silent_failure_audit.py update-baseline`",
        )
        raw = json.loads(BASELINE_PATH.read_text(encoding="utf-8"))
        self.assertIn("approved_sites", raw, "baseline 必须有 approved_sites 字段")
        self.assertIn("_doc", raw, "baseline 必须有 _doc 字段说明用途")
        self.assertIn(
            "_how_to_update", raw, "baseline 必须有 _how_to_update 字段告诉怎么更新"
        )
        self.assertIsInstance(raw["approved_sites"], list, "approved_sites 必须是 list")
        # 每个 site 必须有 file + qualified_name + lineno 三字段
        for site in raw["approved_sites"]:
            self.assertIn("file", site)
            self.assertIn("qualified_name", site)
            self.assertIn("lineno", site)

    def test_no_unapproved_silent_failures(self) -> None:
        """当前扫描结果须与 baseline 完全一致；新增 site 须改代码或 update-baseline。"""
        from silent_failure_audit import (  # ty: ignore[unresolved-import]
            diff_sites,
            load_baseline,
            scan_repo,
        )

        current = scan_repo()
        baseline = load_baseline()
        added, removed = diff_sites(current, baseline)

        if added or removed:
            msg_parts = [
                f"silent-failure baseline drift detected: "
                f"current={len(current)}, baseline={len(baseline)}, "
                f"added={len(added)}, removed={len(removed)}",
            ]
            if added:
                msg_parts.append("")
                msg_parts.append(
                    "Added (NEW silent failure introduced — fix or document):"
                )
                for s in added:
                    msg_parts.append(
                        f"  + {s['file']}:{s['lineno']} {s['qualified_name']}"
                    )
            if removed:
                msg_parts.append("")
                msg_parts.append(
                    "Removed (refactored away — usually OK, please confirm):"
                )
                for s in removed:
                    msg_parts.append(
                        f"  - {s['file']}:{s['lineno']} {s['qualified_name']}"
                    )
            msg_parts.append("")
            msg_parts.append(
                "How to fix: see this test's docstring for the rules and examples."
            )
            self.fail("\n".join(msg_parts))

    def test_baseline_count_is_not_silently_growing(self) -> None:
        """baseline 条目数不超过 30；超出须核对每条新增是否有 CHANGELOG 说明。"""
        from silent_failure_audit import load_baseline  # ty: ignore[unresolved-import]

        baseline = load_baseline()
        self.assertLessEqual(
            len(baseline),
            30,
            f"baseline 已膨胀到 {len(baseline)} site (>30)——"
            "audit 政策可能被绕过，请 review CHANGELOG 是否每条新 site "
            "都有充分论证",
        )

    def test_scanner_handles_nested_except_handlers(self) -> None:
        """scanner 须递归进 ``except`` 块；baseline 须含 ``server_feedback`` 嵌套 site。"""
        from silent_failure_audit import load_baseline  # ty: ignore[unresolved-import]

        baseline = load_baseline()
        nested_known_sites = [
            ("src/ai_intervention_agent/server_feedback.py", "launch_feedback_ui"),
            ("src/ai_intervention_agent/server_feedback.py", "interactive_feedback"),
        ]
        for file, qname in nested_known_sites:
            with self.subTest(file=file, qname=qname):
                hits = [
                    s
                    for s in baseline
                    if s["file"] == file and s["qualified_name"] == qname
                ]
                self.assertTrue(
                    len(hits) >= 1,
                    f"baseline 应该包含 {file} 的 {qname} 嵌套 site；"
                    "如果消失说明 scanner 的 nested visit 被回退",
                )

    def test_scanner_excludes_pure_docstring_pattern(self) -> None:
        """AST 扫描不得把 docstring 里的 except/pass 文案当成代码。"""
        # 临时 .py 文件：纯 docstring 里的 except 字符串不应该被 AST
        # 当成代码节点
        import tempfile

        from silent_failure_audit import scan_file  # ty: ignore[unresolved-import]

        sample = '''
"""Some docstring text that mentions::

    try:
        do_something()
    except Exception:
        pass

But the above is a docstring, not real code.
"""

def real_function() -> None:
    """No silent failure here."""
    return None
'''
        with tempfile.NamedTemporaryFile(
            mode="w", suffix=".py", delete=False, encoding="utf-8"
        ) as tmp:
            tmp.write(sample)
            tmp_path = Path(tmp.name)

        try:
            sites = scan_file(tmp_path)
            self.assertEqual(
                len(sites),
                0,
                f"AST scanner 不能误报 docstring 里的字面 except Exception\n: pass: "
                f"实际匹配到 {sites}",
            )
        finally:
            tmp_path.unlink(missing_ok=True)

    def test_scanner_correctly_distinguishes_alias_form(self) -> None:
        """仅 ``except Exception: pass``（无 alias）计入；``as e`` 形式不匹配。"""
        import tempfile

        from silent_failure_audit import scan_file  # ty: ignore[unresolved-import]

        sample = """
def f1() -> None:
    try:
        x = 1
    except Exception as e:
        pass

def f2() -> None:
    try:
        x = 1
    except Exception:
        pass

def f3() -> None:
    try:
        x = 1
    except Exception:
        x = 2
        pass
"""
        with tempfile.NamedTemporaryFile(
            mode="w", suffix=".py", delete=False, encoding="utf-8"
        ) as tmp:
            tmp.write(sample)
            tmp_path = Path(tmp.name)

        try:
            sites = scan_file(tmp_path)
            qnames = {s["qualified_name"] for s in sites}
            self.assertIn("f2", qnames, "f2 (no alias, body=[Pass]) 必须被识别为 site")
            self.assertNotIn(
                "f1", qnames, "f1 (有 alias) 不应该被识别——alias 通常配 logging"
            )
            self.assertNotIn(
                "f3",
                qnames,
                "f3 (body=[Assign, Pass]) 不应该被识别——body 不止 pass",
            )
        finally:
            tmp_path.unlink(missing_ok=True)


if __name__ == "__main__":
    unittest.main()
