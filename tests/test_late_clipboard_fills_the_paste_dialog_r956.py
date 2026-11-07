"""R956 回归护栏：剪贴板读得晚了，读到的代码进粘贴框，而不是被丢掉。

背景：页面的“插入代码”调用 ``navigator.clipboard.readText()``，1.5 秒没有结果就打开粘贴框
（``ClipboardReadTimeout``），之后读到的内容一律丢掉（``if (finished) return``）。真实 Chromium
第一次读剪贴板会弹出权限提示，Safari（含 iOS）每次都要用户点一下“粘贴”按钮，两者都要等用户
操作，往往超过 1.5 秒：用户同意以后粘贴框已经开着，里面是空的，刚刚同意读取的代码不见了，
只能再粘贴一次。

现在晚到的内容填进还开着、用户还没写东西的粘贴框；用户已经写了、或者已经关掉粘贴框，就不动；
空白内容不填。及时读到的内容照旧直接插入回答框。测试在 vm 沙箱里运行完整的 ``app.js``。
"""

from __future__ import annotations

import json
import shutil
import subprocess
import textwrap
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
APP_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"


def _node_available() -> bool:
    return shutil.which("node") is not None


HARNESS = """
const fs = require('fs');
const vm = require('vm');
const code = fs.readFileSync(__APP_JS__, 'utf8');
const elements = new Map();
const timers = [];
function element(id) {
  const classes = new Set(id === 'code-paste-panel' ? ['hidden'] : []);
  const el = {
    id, value: '', textContent: '', style: {}, dataset: {}, selectionStart: 0, selectionEnd: 0,
    classList: {
      add(...names) { names.forEach((n) => classes.add(n)); },
      remove(...names) { names.forEach((n) => classes.delete(n)); },
      contains(name) { return classes.has(name); },
    },
    setAttribute() {}, removeAttribute() {}, getAttribute() { return null; },
    addEventListener() {}, removeEventListener() {}, dispatchEvent() { return true; },
    focus() { sandbox.document.activeElement = el; },
    setSelectionRange(start, end) { el.selectionStart = start; el.selectionEnd = end; },
    contains() { return false; },
    querySelectorAll() { return []; },
  };
  elements.set(id, el);
  return el;
}
['feedback-text', 'code-paste-panel', 'code-paste-textarea', 'code-paste-hint'].forEach(element);
let resolveClipboard = null;
const sandbox = {
  JSON, Object, Promise, String, URL, Event, Math, Date, Number, Array, Error, Map, Set,
  console: { debug() {}, error() {}, info() {}, log() {}, warn() {} },
  document: {
    activeElement: null, readyState: 'loading', body: element('body'),
    addEventListener() {}, removeEventListener() {},
    getElementById(id) { return elements.get(id) || null; },
    querySelector() { return null; }, querySelectorAll() { return []; },
    contains() { return true; },
  },
  location: { href: 'http://127.0.0.1:8080/' },
  isSecureContext: true,
  navigator: {
    maxTouchPoints: 0, platform: 'MacIntel', userAgent: 'Mozilla/5.0 (Macintosh)',
    clipboard: { readText: () => new Promise((resolve) => { resolveClipboard = resolve; }) },
  },
  addEventListener() {}, removeEventListener() {},
  fetch: () => Promise.resolve({ ok: true, json: async () => ({}) }),
  setTimeout(fn, delay) { timers.push({ fn, delay }); return timers.length; },
  clearTimeout() {},
  selectedImages: [],
};
sandbox.window = sandbox;
sandbox.globalThis = sandbox;
vm.createContext(sandbox);
vm.runInContext(code, sandbox);
const settle = async () => { for (let i = 0; i < 30; i += 1) await Promise.resolve(); };
const panel = elements.get('code-paste-panel');
const dialog = elements.get('code-paste-textarea');
const answer = elements.get('feedback-text');
const fireFallback = () => { const timer = timers.find((x) => x.delay === 1500); timer.fn(); };
(async () => {
__CASE__
})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });
"""


def _run(case_js: str) -> dict:
    script = HARNESS.replace("__APP_JS__", json.dumps(str(APP_JS))).replace(
        "__CASE__", textwrap.indent(textwrap.dedent(case_js), "  ")
    )
    proc = subprocess.run(
        ["node", "-e", script], capture_output=True, text=True, timeout=30, check=False
    )
    if proc.returncode != 0:
        raise AssertionError(proc.stderr)
    return json.loads(proc.stdout)


REPORT = (
    "process.stdout.write(JSON.stringify({ open: panel.classList.contains('show'),"
    " dialog: dialog.value, answer: answer.value }));"
)


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheLateClipboard(unittest.TestCase):
    def test_what_is_read_late_fills_the_open_dialog(self) -> None:
        result = _run(
            """
            const running = sandbox.insertCodeFromClipboard();
            fireFallback();
            resolveClipboard('print(1)\\n');
            await running; await settle();
            """
            + REPORT
        )
        self.assertEqual(result, {"open": True, "dialog": "print(1)\n", "answer": ""})

    def test_what_the_reviewer_already_wrote_in_the_dialog_stays(self) -> None:
        result = _run(
            """
            const running = sandbox.insertCodeFromClipboard();
            fireFallback();
            dialog.value = 'typed by hand';
            resolveClipboard('print(1)\\n');
            await running; await settle();
            """
            + REPORT
        )
        self.assertEqual(result["dialog"], "typed by hand")

    def test_a_dialog_closed_meanwhile_is_not_opened_or_filled(self) -> None:
        result = _run(
            """
            const running = sandbox.insertCodeFromClipboard();
            fireFallback();
            sandbox.closeCodePasteModal();
            resolveClipboard('print(1)\\n');
            await running; await settle();
            """
            + REPORT
        )
        self.assertEqual(result, {"open": False, "dialog": "", "answer": ""})

    def test_blank_text_read_late_leaves_the_dialog_empty(self) -> None:
        result = _run(
            """
            const running = sandbox.insertCodeFromClipboard();
            fireFallback();
            resolveClipboard('   \\n');
            await running; await settle();
            """
            + REPORT
        )
        self.assertEqual(result["dialog"], "")

    def test_control_text_read_in_time_goes_straight_into_the_answer(self) -> None:
        result = _run(
            """
            const running = sandbox.insertCodeFromClipboard();
            resolveClipboard('print(1)\\n');
            await running; await settle();
            """
            + REPORT
        )
        self.assertEqual(result["open"], False)
        self.assertEqual(result["dialog"], "")
        self.assertIn("print(1)", result["answer"])
        self.assertTrue(result["answer"].startswith("```"))


if __name__ == "__main__":
    unittest.main()
