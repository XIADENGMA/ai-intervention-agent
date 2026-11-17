"""快捷键速查（``?``）在 macOS 上应显示 Cmd，与 ``meta+enter`` / ``meta+/`` / ``meta+,`` 绑定一致。

速查曾一律写 Ctrl，而 macOS 上 ``handleGlobalKeydown`` 与 ``updateShortcutDisplay`` 用 Cmd。
速查在 macOS 把 Ctrl 键帽显示为 Cmd；其他平台不变。测试用最小 DOM 跑 ``keyboard_shortcut_help.js``
并读出键帽文案。
"""

from __future__ import annotations

import json
import shutil
import subprocess
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "keyboard_shortcut_help.js"
)
SHORTCUTS_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "keyboard-shortcuts.js"
)


def _node_available() -> bool:
    return shutil.which("node") is not None


HARNESS = """
const fs = require('fs');
const vm = require('vm');
const code = fs.readFileSync(__JS__, 'utf8');
function makeEl(tag) {
  const el = {
    tagName: String(tag).toUpperCase(), children: [], attributes: {}, className: '', textContent: '',
    style: {}, parentNode: null,
    classList: { add() {}, remove() {}, contains() { return false; }, toggle() {} },
    appendChild(child) { el.children.push(child); child.parentNode = el; return child; },
    insertBefore(child) { return el.appendChild(child); },
    removeChild(child) { el.children = el.children.filter((x) => x !== child); return child; },
    remove() { if (el.parentNode) el.parentNode.removeChild(el); },
    setAttribute(k, v) { el.attributes[k] = String(v); },
    getAttribute(k) { return k in el.attributes ? el.attributes[k] : null; },
    removeAttribute(k) { delete el.attributes[k]; },
    hasAttribute(k) { return k in el.attributes; },
    addEventListener() {}, removeEventListener() {},
    focus() { doc.activeElement = el; },
    querySelector() { return null; }, querySelectorAll() { return []; },
    contains(other) { let n = other; while (n) { if (n === el) return true; n = n.parentNode; } return false; },
  };
  return el;
}
const body = makeEl('body');
const doc = {
  readyState: 'complete', body, documentElement: makeEl('html'), activeElement: null,
  createElement: makeEl,
  getElementById(id) {
    const walk = (n) => { if (n.id === id) return n; for (const c of n.children) { const f = walk(c); if (f) return f; } return null; };
    return walk(body);
  },
  addEventListener() {}, removeEventListener() {},
  querySelector() { return null; }, querySelectorAll() { return []; },
};
const sandbox = {
  document: doc, navigator: { platform: __PLATFORM__, userAgent: 'Mozilla/5.0' },
  console: { debug() {}, log() {}, warn() {}, error() {}, info() {} },
  setTimeout: () => 0, clearTimeout() {}, requestAnimationFrame: (fn) => fn(),
};
sandbox.window = sandbox;
vm.createContext(sandbox);
vm.runInContext(code, sandbox);
sandbox.AIIA_KEYBOARD_SHORTCUT_HELP.showOverlay();
const keys = [];
const walk = (n) => { if (n.tagName === 'KBD') keys.push(n.textContent); n.children.forEach(walk); };
walk(body);
process.stdout.write(JSON.stringify(keys));
"""


def _keys(platform: str) -> list[str]:
    script = HARNESS.replace("__JS__", json.dumps(str(JS))).replace(
        "__PLATFORM__", json.dumps(platform)
    )
    proc = subprocess.run(
        ["node", "-e", script], capture_output=True, text=True, timeout=30, check=False
    )
    if proc.returncode != 0:
        raise AssertionError(proc.stderr)
    return json.loads(proc.stdout)


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheCheatsheetKeys(unittest.TestCase):
    def test_macos_shows_cmd_where_the_bindings_use_it(self) -> None:
        keys = _keys("MacIntel")
        self.assertNotIn("Ctrl", keys)
        self.assertEqual(keys.count("Cmd"), 3)

    def test_control_other_platforms_keep_ctrl(self) -> None:
        for platform in ("Win32", "Linux x86_64"):
            with self.subTest(platform=platform):
                keys = _keys(platform)
                self.assertEqual(keys.count("Ctrl"), 3)
                self.assertNotIn("Cmd", keys)

    def test_the_bindings_use_meta_on_macos(self) -> None:
        source = SHORTCUTS_JS.read_text(encoding="utf-8")
        self.assertIn("'meta+enter' : 'ctrl+enter'", source)
        self.assertIn("'meta+/' : 'ctrl+/'", source)
        self.assertIn("'meta+,' : 'ctrl+,'", source)


if __name__ == "__main__":
    unittest.main()
