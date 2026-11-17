"""Flask 路由 docstring 中 ``---`` 后的 YAML 段不得含 Markdown 块语法。

行首 ``##``、``- ``、``> ``、``* `` 会让 flasgger 解析失败；设计说明应写在函数上方的 ``#`` 注释。

扫描 ``web_ui_routes/*.py`` 与 ``web_ui.py`` 中带 ``@route`` 的 docstring。YAML 内缩进的
``parameters:\n  - name:`` 等合法列表不算违规。只检查 column 0 的块级标记。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_UI_ROUTES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"
WEB_UI_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui.py"


def _route_python_files() -> list[Path]:
    """所有可能含 @route decorator 的 Python 源文件。"""
    files: list[Path] = []
    if WEB_UI_PY.is_file():
        files.append(WEB_UI_PY)
    if WEB_UI_ROUTES_DIR.is_dir():
        files.extend(sorted(WEB_UI_ROUTES_DIR.glob("*.py")))
    return files


# 匹配 @self.app.route 或 @app.route decorator + 紧跟的 def + docstring
# 使用 DOTALL 让 .*? 跨行匹配。
# 由于 def signature 可能跨多行（多参数），用 ([\s\S]+?) 兼容。
_ROUTE_DEF_DOC_RE = re.compile(
    r"""
    @(?:self\.)?app\.route\([^)]*\)        # @route decorator
    (?:\s*@[^\n]+)*                         # 可能跟其它 decorators
    \s*def\s+(?P<name>\w+)                  # def func_name
    \([\s\S]+?\)                            # 参数（可能跨行）
    [^:]*:\s*\n                             # ... return-type 提示等 ... :
    \s*\"\"\"(?P<doc>[\s\S]*?)\"\"\"        # docstring
    """,
    re.VERBOSE,
)


def _extract_yaml_section(docstring: str) -> str | None:
    """flasgger 把 docstring 里 ``---`` 之后当 YAML 解析。返回 YAML 段，
    若无 ``---`` 返回 None。"""
    parts = docstring.split("---", 1)
    if len(parts) < 2:
        return None
    return parts[1]


_MD_BULLET_COL0 = re.compile(r"^(- |\* )", re.MULTILINE)
_MD_HEADING_COL0 = re.compile(r"^##+ ", re.MULTILINE)
_MD_BLOCKQUOTE_COL0 = re.compile(r"^> ", re.MULTILINE)


def _scan_docstring_yaml(yaml_section: str) -> dict[str, list[int]]:
    """返回 YAML 段里违规 Markdown 块级语法的行号映射：
    ``{"bullet": [...], "heading": [...], "blockquote": [...]}``

    所有行号是 yaml_section 内（1-based），调用方需加 docstring + def 偏移。
    """
    out: dict[str, list[int]] = {"bullet": [], "heading": [], "blockquote": []}
    for match in _MD_BULLET_COL0.finditer(yaml_section):
        line_num = yaml_section[: match.start()].count("\n") + 1
        out["bullet"].append(line_num)
    for match in _MD_HEADING_COL0.finditer(yaml_section):
        line_num = yaml_section[: match.start()].count("\n") + 1
        out["heading"].append(line_num)
    for match in _MD_BLOCKQUOTE_COL0.finditer(yaml_section):
        line_num = yaml_section[: match.start()].count("\n") + 1
        out["blockquote"].append(line_num)
    return out


def _scan_file_for_route_violations(path: Path) -> list[str]:
    """扫描单个文件，返回所有违规消息列表。"""
    text = path.read_text(encoding="utf-8")
    violations: list[str] = []
    for match in _ROUTE_DEF_DOC_RE.finditer(text):
        func_name = match.group("name")
        doc = match.group("doc")
        yaml_section = _extract_yaml_section(doc)
        if yaml_section is None:
            continue  # docstring 无 YAML 段，不检
        result = _scan_docstring_yaml(yaml_section)
        if any(result.values()):
            details: list[str] = []
            if result["bullet"]:
                details.append(f"行首 ``- ``/``* `` bullet (lines {result['bullet']})")
            if result["heading"]:
                details.append(f"行首 ``##`` heading (lines {result['heading']})")
            if result["blockquote"]:
                details.append(f"行首 ``> `` blockquote (lines {result['blockquote']})")
            violations.append(
                f"{path.name}::{func_name} docstring 在 ``---`` 之后含 Markdown "
                f"块级语法 → flasgger YAML parser 失败：" + "；".join(details)
            )
    return violations


class TestRouteDocstringYamlClean(unittest.TestCase):
    """路由 docstring 的 YAML 段（``---`` 之后）不含 Markdown 块级语法。"""

    def test_all_route_files_have_clean_yaml(self) -> None:
        all_violations: list[str] = []
        for f in _route_python_files():
            all_violations.extend(_scan_file_for_route_violations(f))
        self.assertEqual(
            all_violations,
            [],
            "以下 Flask route docstring 的 YAML 段含 Markdown 块级语法（"
            "会破坏 flasgger swagger 渲染，触发 yaml.parser.ParserError）。"
            "请把设计注释整段移到 def 上方的 Python ``#`` 注释块。"
            "违规项：\n  • " + "\n  • ".join(all_violations),
        )


class TestRegexSelfTest(unittest.TestCase):
    """元测试：确保 _scan_docstring_yaml 能正确捕获各种 Markdown 违规
    形式与 YAML-legitimate 形式的区分。
    """

    def test_detects_col0_bullet(self) -> None:
        yaml_section = "\ntags:\n  - Tasks\n- bad-root-bullet\n"
        result = _scan_docstring_yaml(yaml_section)
        # `\n  - Tasks` 是 indented YAML sequence，合法
        # `\n- bad-root-bullet` 是 col-0 bullet，违规
        self.assertEqual(len(result["bullet"]), 1)

    def test_detects_col0_heading(self) -> None:
        yaml_section = "\nresponses:\n  200:\n    description: ok\n\n## 设计原因\n"
        result = _scan_docstring_yaml(yaml_section)
        self.assertEqual(len(result["heading"]), 1)

    def test_does_not_detect_indented_yaml_sequence(self) -> None:
        # YAML 内合法的 indented sequence 不应被误检为 bullet
        yaml_section = "\nparameters:\n  - name: task_id\n    in: path\n"
        result = _scan_docstring_yaml(yaml_section)
        self.assertEqual(len(result["bullet"]), 0)

    def test_does_not_detect_yaml_comment_hash(self) -> None:
        # YAML 单 ``#`` 是注释，合法
        yaml_section = "\n# this is a YAML comment\nresponses:\n  200:\n"
        result = _scan_docstring_yaml(yaml_section)
        self.assertEqual(len(result["heading"]), 0)

    def test_extracts_yaml_section_correctly(self) -> None:
        doc = "summary\n---\ntags:\n  - X\n"
        self.assertEqual(_extract_yaml_section(doc), "\ntags:\n  - X\n")
        doc_no_sep = "just text"
        self.assertIsNone(_extract_yaml_section(doc_no_sep))


if __name__ == "__main__":
    unittest.main()
