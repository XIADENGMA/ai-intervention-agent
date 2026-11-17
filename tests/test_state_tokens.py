"""Web UI 与 VS Code webview 的 ``--aiia-state-*`` token 须同名同值。

三态面板依赖这些共享 design token；缺失 ``main.css`` / ``webview.css`` 时测试应 fail。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_CSS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"
VSCODE_CSS = REPO_ROOT / "packages" / "vscode" / "webview.css"

TOKEN_RE = re.compile(
    r"--aiia-state-([a-z_-]+)\s*:\s*([^;]+);",
    flags=re.MULTILINE,
)

EXPECTED_TOKENS: frozenset[str] = frozenset(
    {
        "padding-y",
        "padding-x",
        "gap",
        "icon-size",
        "title-size",
        "message-size",
        "radius",
        "max-width",
        "transition",
    }
)


def _extract_tokens(path: Path) -> dict[str, str]:
    """从 CSS 文件里提取 ``--aiia-state-<name>: <value>;`` 映射。"""
    if not path.exists():
        return {}
    content = path.read_text(encoding="utf-8")
    return {name: value.strip() for name, value in TOKEN_RE.findall(content)}


def _fail_missing_css(test: unittest.TestCase, path: Path, label: str) -> None:
    """核心 CSS 路径不存在时必须 ``fail``，不得 ``skipTest``。"""
    try:
        rel = path.relative_to(REPO_ROOT).as_posix()
    except ValueError:
        rel = str(path)
    test.fail(
        f"CSS 文件不存在: {label} {rel}\n"
        f"  Resolved absolute path: {path}\n"
        f"  Configuration drift, not OK. Fail loud.\n"
        f"  Update WEB_CSS / VSCODE_CSS in tests/test_state_tokens.py\n"
        f"  or restore the missing file.\n"
        f""
    )


class TestAiiaStateTokens(unittest.TestCase):
    """C10a · 双端 ``--aiia-state-*`` token 完整性与一致性。"""

    def test_web_css_defines_all_expected_tokens(self):
        """Web UI main.css 里必须定义全部 9 个 ``--aiia-state-*`` token。"""
        if not WEB_CSS.exists():
            _fail_missing_css(self, WEB_CSS, "Web UI")
        tokens = _extract_tokens(WEB_CSS)
        missing = EXPECTED_TOKENS - set(tokens.keys())
        self.assertFalse(
            missing,
            f"Web UI CSS 缺少 --aiia-state-* token: {sorted(missing)}",
        )

    def test_vscode_css_defines_all_expected_tokens(self):
        """VSCode webview.css 里必须定义全部 9 个 ``--aiia-state-*`` token。"""
        if not VSCODE_CSS.exists():
            _fail_missing_css(self, VSCODE_CSS, "VSCode webview")
        tokens = _extract_tokens(VSCODE_CSS)
        missing = EXPECTED_TOKENS - set(tokens.keys())
        self.assertFalse(
            missing,
            f"VSCode webview CSS 缺少 --aiia-state-* token: {sorted(missing)}",
        )

    def test_cross_platform_token_values_equal(self):
        """每个 ``--aiia-state-*`` token 在 Web UI 和 VSCode 的数值必须完全一致。

        这是 T1 的硬性契约：三态面板的尺寸 / 间距 / 圆角 / 过渡时间必须
        在双端表现一样，否则用户在浏览器和 VSCode 侧边栏看到的"加载中"
        面板会长得不一样，形成体感割裂。
        """
        if not WEB_CSS.exists():
            _fail_missing_css(self, WEB_CSS, "Web UI")
        if not VSCODE_CSS.exists():
            _fail_missing_css(self, VSCODE_CSS, "VSCode webview")
        web = _extract_tokens(WEB_CSS)
        vs = _extract_tokens(VSCODE_CSS)
        mismatches: list[str] = []
        for key in sorted(EXPECTED_TOKENS):
            wv = web.get(key, "<missing>")
            vv = vs.get(key, "<missing>")
            if wv != vv:
                mismatches.append(
                    f"  --aiia-state-{key}: Web UI={wv!r} vs VSCode={vv!r}"
                )
        if mismatches:
            self.fail("双端 --aiia-state-* token 数值漂移：\n" + "\n".join(mismatches))

    def test_transition_token_is_proper_shorthand(self):
        """``--aiia-state-transition`` 须为非空 transition 简写，且不含 ``url(`` / ``!important``。"""
        for label, path in (
            ("Web UI", WEB_CSS),
            ("VSCode webview", VSCODE_CSS),
        ):
            if not path.exists():
                _fail_missing_css(self, path, label)
            tokens = _extract_tokens(path)
            transition = tokens.get("transition", "")
            self.assertTrue(
                transition,
                f"{label} 的 --aiia-state-transition 为空",
            )
            self.assertNotIn(
                "url(",
                transition,
                f"{label} 的 --aiia-state-transition 不应包含 url()",
            )
            self.assertNotIn(
                "!important",
                transition,
                f"{label} 的 --aiia-state-transition 不应包含 !important",
            )


class TestPathDriftR104(unittest.TestCase):
    """``WEB_CSS`` / ``VSCODE_CSS`` 路径常量必须指向存在的文件。"""

    def _format_path(self, path: Path) -> str:
        try:
            return path.relative_to(REPO_ROOT).as_posix()
        except ValueError:
            return str(path)

    def test_web_css_path_resolves_to_existing_file(self) -> None:
        """``WEB_CSS`` 路径常量必须指向实际存在的文件。"""
        self.assertTrue(
            WEB_CSS.exists(),
            msg=(
                f"WEB_CSS path drift detected.\n"
                f"  Constant: WEB_CSS = {self._format_path(WEB_CSS)}\n"
                f"  Absolute: {WEB_CSS}\n"
                f"  File missing. Update WEB_CSS in tests/test_state_tokens.py\n"
                f"  or restore the file."
            ),
        )

    def test_vscode_css_path_resolves_to_existing_file(self) -> None:
        """``VSCODE_CSS`` 路径常量必须指向实际存在的文件。"""
        self.assertTrue(
            VSCODE_CSS.exists(),
            msg=(
                f"VSCODE_CSS path drift detected.\n"
                f"  Constant: VSCODE_CSS = {self._format_path(VSCODE_CSS)}\n"
                f"  Absolute: {VSCODE_CSS}\n"
                f"  File missing. Update VSCODE_CSS in "
                f"tests/test_state_tokens.py or restore the file."
            ),
        )


if __name__ == "__main__":
    unittest.main()
