"""前端状态机 JS 与 Rust 常量同步。

``static/js/state.js`` 与 ``packages/vscode/webview-state.js`` 内容一致，常量与
``crates/aiia-ui-core/src/state_machine.rs`` 对齐。

The Rust cutover removed the Python code that this file tested. The behavior tests of
``state_machine.py`` are recorded in the vector ``tasks_gap_state_machine`` and replayed in Rust.
The sync check now reads the Rust source. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_STATE_JS = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "state.js"
)
VSCODE_STATE_JS = REPO_ROOT / "packages" / "vscode" / "webview-state.js"
RUST_STATE = REPO_ROOT / "crates" / "aiia-ui-core" / "src" / "state_machine.rs"


# ---------------------------------------------------------------------------
# JS 同步回归
# ---------------------------------------------------------------------------
# 抓取形如 ``IDLE: 'idle',`` 的字面量键值
_JS_KV_RE = re.compile(r"\b([A-Z_][A-Z0-9_]*)\s*:\s*'([a-z_]+)'")


def _parse_js_const_block(js: str, name: str) -> dict[str, str]:
    """从 JS 源里抓取形如::

        var ConnectionStatus = Object.freeze({
          IDLE: 'idle',
          ...
        })

    返回 ``{'IDLE': 'idle', ...}``。找不到该块返回空字典。
    """
    # 匹配紧跟在 `var <Name> = Object.freeze({` 后面的第一个花括号块
    pattern = re.compile(
        r"var\s+" + re.escape(name) + r"\s*=\s*Object\.freeze\(\s*\{([^}]*)\}\s*\)",
        re.DOTALL,
    )
    m = pattern.search(js)
    if not m:
        return {}
    body = m.group(1)
    return dict(_JS_KV_RE.findall(body))


def _rust_constants(rust: str, module: str) -> dict[str, str]:
    """``{'IDLE': 'idle', ...}`` from ``pub mod <module> { pub const IDLE: &str = "idle"; ... }``。"""
    block = re.search(
        r"pub mod " + re.escape(module) + r" \{([^}]*)\}", rust, re.DOTALL
    )
    if not block:
        return {}
    return dict(re.findall(r'pub const ([A-Z_]+): &str = "([a-z_]+)";', block.group(1)))


def _rust_table(rust: str, name: str) -> dict[str, list[str]]:
    """``const <NAME>: Table = &[("idle", &["connecting", ...]), ...];`` 的起点与终点。"""
    block = re.search(r"const " + name + r": Table = &\[(.*?)\n\];", rust, re.DOTALL)
    if not block:
        return {}
    return {
        state: re.findall(r'"([a-z_]+)"', targets)
        for state, targets in re.findall(
            r'\("([a-z_]+)", &\[([^\]]*)\]\)', block.group(1)
        )
    }


class TestJsSync(unittest.TestCase):
    def setUp(self) -> None:
        self.assertTrue(WEB_STATE_JS.exists(), f"缺少文件: {WEB_STATE_JS}")
        self.assertTrue(VSCODE_STATE_JS.exists(), f"缺少文件: {VSCODE_STATE_JS}")
        self.assertTrue(RUST_STATE.exists(), f"缺少文件: {RUST_STATE}")
        self.web_src = WEB_STATE_JS.read_text(encoding="utf-8")
        self.vsc_src = VSCODE_STATE_JS.read_text(encoding="utf-8")
        self.rust_src = RUST_STATE.read_text(encoding="utf-8")

    def test_two_js_files_are_byte_identical(self):
        self.assertEqual(
            self.web_src,
            self.vsc_src,
            "state.js 两端内容必须完全一致；如需差异请重新同步或重构为共享构建产物",
        )

    def test_the_rust_constants_are_found(self):
        self.assertEqual(len(_rust_constants(self.rust_src, "connection_status")), 6)
        self.assertEqual(len(_rust_constants(self.rust_src, "content_status")), 5)
        self.assertEqual(len(_rust_constants(self.rust_src, "interaction_phase")), 4)
        for name in ("CONNECTION", "CONTENT", "INTERACTION"):
            self.assertTrue(_rust_table(self.rust_src, name), name)

    def test_connection_status_constants_match_rust(self):
        js_map = _parse_js_const_block(self.web_src, "ConnectionStatus")
        rust_map = _rust_constants(self.rust_src, "connection_status")
        self.assertEqual(js_map, rust_map, "JS ConnectionStatus 与 Rust 不一致")

    def test_content_status_constants_match_rust(self):
        js_map = _parse_js_const_block(self.web_src, "ContentStatus")
        rust_map = _rust_constants(self.rust_src, "content_status")
        self.assertEqual(js_map, rust_map, "JS ContentStatus 与 Rust 不一致")

    def test_interaction_phase_constants_match_rust(self):
        js_map = _parse_js_const_block(self.web_src, "InteractionPhase")
        rust_map = _rust_constants(self.rust_src, "interaction_phase")
        self.assertEqual(js_map, rust_map, "JS InteractionPhase 与 Rust 不一致")

    def test_transitions_table_keys_match_rust(self):
        """JS 文件 TRANSITIONS 块应与 Rust 的迁移起点集一致。

        仅对 keys 做断言（JS 数组 value 里的字符串列表在 minify 后可能被
        写成多行，这里不强行解析，避免脆弱）。
        """
        for name in ("CONNECTION", "CONTENT", "INTERACTION"):
            for state in _rust_table(self.rust_src, name):
                self.assertIn(
                    f"{state}:",
                    self.web_src,
                    f"state.js 的 TRANSITIONS.{name.lower()} 块缺少起点 {state!r}",
                )

    def test_iife_attaches_global_AIIAState(self):
        self.assertIn("global.AIIAState = api", self.web_src)
        self.assertIn("module.exports = api", self.web_src)


if __name__ == "__main__":
    unittest.main()
