"""R1033: Cmd/Ctrl+Enter does not send the answer that is behind a dialog.

The page has four dialogs that sit over the answer: the settings panel, the "Insert code" box, the
large view of a picture and the list of keyboard shortcuts (all ``aria-modal="true"``). While one is
open, the rest of the page is inert, yet Cmd/Ctrl+Enter was still a page-wide shortcut: the
``keydown`` handler of ``app.js`` called ``submitFeedback()`` and the shortcut of
``keyboard-shortcuts.js`` clicked the Submit button (a click from a script goes through an inert
button). So the answer went out from behind a dialog:

* in the "Insert code" box the key is the natural way to say "done", and it sent the answer instead;
* in a settings field (the Bark address, the device key) it sent whatever was in the answer box.

Now both ignore the key while a dialog is open, the same question the task keys of
``keyboard-shortcuts.js`` already ask (R733), and in the "Insert code" box the key inserts the code,
as its Insert button does (the user's decision 49A); a held key inserts once (R943, R1031).

These tests run the shipped scripts in Node: the handler of the page and the registry on their own, and
the whole ``app.js`` with the dialog opened and closed the way the page does it.
"""

from __future__ import annotations

import json
import shutil
import subprocess
import textwrap
from pathlib import Path

import pytest

from tests.test_keyboard_shortcuts_tab_native_r733 import _harness as _shortcuts_harness
from tests.test_keyboard_shortcuts_tab_native_r733 import _run_node as _run_shortcuts
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

REPO_ROOT = Path(__file__).resolve().parent.parent
JS_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
APP_JS = JS_DIR / "app.js"
KEYBOARD_SHORTCUTS_JS = JS_DIR / "keyboard-shortcuts.js"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

OPEN_DIALOG_SELECTOR = '[aria-modal="true"]:not([hidden]):not(.hidden)'


# ---------------------------------------------------------------------------------------------
# The handler of the page, on its own
# ---------------------------------------------------------------------------------------------


def _page_handler(case_js: str, platform: str) -> str:
    source = APP_JS.read_text(encoding="utf-8")
    return (
        f"""
        console.debug = () => {{}};
        let submits = 0;
        let dialogOpen = false;
        const asked = [];
        const selectedImages = [];
        function detectPlatform() {{ return {platform!r}; }}
        function submitFeedback() {{ submits += 1; }}
        function insertCodeFromClipboard() {{}}
        function clearAllImages() {{}}
        function testNotification() {{}}
        function isEditableTarget() {{ return false; }}
        const document = {{
          getElementById() {{ return null; }},
          querySelector(selector) {{
            asked.push(selector);
            return dialogOpen ? {{ id: 'some-dialog' }} : null;
          }},
        }};
        """
        + _extract_function(source, "_isAriaModalOpen")
        + _extract_function(source, "handleGlobalKeydown")
        + """
        function press(init) {
          const event = Object.assign({
            key: 'Enter', ctrlKey: false, metaKey: false, altKey: false, shiftKey: false,
            repeat: false, target: { tagName: 'BODY' }, defaultPrevented: false,
            preventDefault() { this.defaultPrevented = true; },
          }, init);
          handleGlobalKeydown(event);
          return event;
        }
        """
        + case_js
    )


KEYS = {
    "mac": {"metaKey": True},
    "windows": {"ctrlKey": True},
    "linux": {"ctrlKey": True},
}


@needs_node
@pytest.mark.parametrize("platform", sorted(KEYS))
def test_the_page_shortcut_does_not_send_the_answer_behind_a_dialog(
    platform: str,
) -> None:
    keys = json.dumps(KEYS[platform])
    script = _page_handler(
        f"""
        const keys = {keys};
        const closed = press(keys);
        const afterClosed = submits;
        dialogOpen = true;
        const open = press(keys);
        const afterOpen = submits;
        dialogOpen = false;
        press(keys);
        process.stdout.write(JSON.stringify({{
          afterClosed, afterOpen, submits,
          prevented: [closed, open].map((event) => event.defaultPrevented),
          asked: Array.from(new Set(asked)),
        }}));
        """,
        platform,
    )
    result = json.loads(_run_shortcuts(script))
    assert result == {
        "afterClosed": 1,
        "afterOpen": 1,
        "submits": 2,
        "prevented": [True, True],
        "asked": [OPEN_DIALOG_SELECTOR],
    }


# ---------------------------------------------------------------------------------------------
# The key handler of the "Insert code" box, on its own
# ---------------------------------------------------------------------------------------------


def _box_handler(case_js: str, platform: str) -> str:
    source = APP_JS.read_text(encoding="utf-8")
    return (
        f"""
        const calls = [];
        function detectPlatform() {{ return {platform!r}; }}
        function handleCodePasteInsertClick() {{ calls.push('insert'); }}
        function closeCodePasteModal() {{ calls.push('close'); }}
        const panel = {{ id: 'code-paste-panel' }};
        const document = {{ getElementById() {{ return panel; }} }};
        const window = {{
          DOMSecurity: {{ trapTabFocus(p, e) {{ calls.push('trap:' + e.key); }} }},
        }};
        """
        + _extract_function(source, "handleCodePasteModalKeydown")
        + """
        function press(init) {
          const event = Object.assign({
            key: 'Enter', ctrlKey: false, metaKey: false, repeat: false, defaultPrevented: false,
            preventDefault() { this.defaultPrevented = true; },
          }, init);
          handleCodePasteModalKeydown(event);
          return event;
        }
        """
        + case_js
    )


@needs_node
@pytest.mark.parametrize("platform", sorted(KEYS))
def test_the_code_box_handler_takes_the_key_itself(platform: str) -> None:
    keys = json.dumps(KEYS[platform])
    other = json.dumps({"ctrlKey": True} if platform == "mac" else {"metaKey": True})
    script = _box_handler(
        f"""
        const first = press({keys});
        const held = press(Object.assign({{ repeat: true }}, {keys}));
        const wrongKey = press({other});
        const plain = press({{}});
        process.stdout.write(JSON.stringify({{
          calls, prevented: [first, held, wrongKey, plain].map((event) => event.defaultPrevented),
        }}));
        """,
        platform,
    )
    # The right key inserts once (a held key does nothing, and keeps its default away); any other Enter
    # goes to the focus trap as before, which only looks at Tab.
    assert json.loads(_run_shortcuts(script)) == {
        "calls": ["insert", "trap:Enter", "trap:Enter"],
        "prevented": [True, True, False, False],
    }


# ---------------------------------------------------------------------------------------------
# The registry of keyboard-shortcuts.js, on its own
# ---------------------------------------------------------------------------------------------


@needs_node
def test_the_registered_shortcut_does_not_click_submit_behind_a_dialog() -> None:
    script = _shortcuts_harness(
        """
        let clicks = 0;
        const button = { disabled: false, click() { clicks += 1; } };
        sandbox.document.getElementById = (id) => (id === 'submit-btn' ? button : null);
        const area = el('TEXTAREA');
        sandbox.__press({ key: 'Enter', metaKey: true, target: area });
        const afterClosed = clicks;
        sandbox.__setDialog({ id: 'settings-panel' });
        const inField = sandbox.__press({ key: 'Enter', metaKey: true, target: el('INPUT') });
        sandbox.__press({ key: 'Enter', metaKey: true, target: area });
        const afterOpen = clicks;
        sandbox.__setDialog(null);
        sandbox.__press({ key: 'Enter', metaKey: true, target: area });
        process.stdout.write(JSON.stringify({
          afterClosed, afterOpen, clicks, inFieldPrevented: inField.defaultPrevented,
        }));
        """
    )
    assert json.loads(_run_shortcuts(script)) == {
        "afterClosed": 1,
        "afterOpen": 1,
        "clicks": 2,
        "inFieldPrevented": True,
    }


# ---------------------------------------------------------------------------------------------
# The whole page script: the dialogs as the page opens and closes them
# ---------------------------------------------------------------------------------------------

_PAGE = r"""
const fs = require('fs');
const vm = require('vm');
const code = fs.readFileSync(__APP_JS__, 'utf8');
const elements = new Map();
const keydown = [];
const statuses = [];
const traps = [];
let submits = 0;

function element(id, { classes = [], attrs = {} } = {}) {
  const set = new Set(classes);
  const attributes = Object.assign({}, attrs);
  const el = {
    id, value: '', textContent: '', style: {}, dataset: {}, selectionStart: 0, selectionEnd: 0,
    tagName: 'DIV',
    classList: {
      add(...names) { names.forEach((n) => set.add(n)); },
      remove(...names) { names.forEach((n) => set.delete(n)); },
      contains(name) { return set.has(name); },
    },
    setAttribute(name, value) { attributes[name] = String(value); },
    removeAttribute(name) { delete attributes[name]; },
    getAttribute(name) { return name in attributes ? attributes[name] : null; },
    hasAttribute(name) { return name in attributes; },
    addEventListener() {}, removeEventListener() {}, dispatchEvent() { return true; },
    focus() { sandbox.document.activeElement = el; },
    setSelectionRange(start, end) { el.selectionStart = start; el.selectionEnd = end; },
    contains() { return false; },
    querySelectorAll() { return []; },
    isOpenDialog() {
      return attributes['aria-modal'] === 'true' && !('hidden' in attributes) && !set.has('hidden');
    },
  };
  elements.set(id, el);
  return el;
}

element('feedback-text');
element('code-paste-panel', { classes: ['settings-panel', 'hidden'], attrs: { 'aria-modal': 'true' } });
element('code-paste-textarea');
element('code-paste-hint');
element('settings-panel', { classes: ['settings-panel', 'hidden'], attrs: { 'aria-modal': 'true' } });
element('image-modal', { attrs: { 'aria-modal': 'true', hidden: '' } });
let helpOverlay = null;

const sandbox = {
  JSON, Object, Promise, String, URL, Event, Math, Date, Number, Array, Error, Map, Set,
  console: { debug() {}, error() {}, info() {}, log() {}, warn() {} },
  document: {
    activeElement: null, readyState: 'loading', body: element('body'),
    addEventListener(type, handler) { if (type === 'keydown') keydown.push(handler); },
    removeEventListener(type, handler) {
      if (type !== 'keydown') return;
      const at = keydown.indexOf(handler);
      if (at >= 0) keydown.splice(at, 1);
    },
    getElementById(id) { return elements.get(id) || null; },
    // The question of the page: is a dialog that is not hidden open?
    querySelector(selector) {
      if (selector !== '__SELECTOR__') return null;
      const open = ['settings-panel', 'image-modal', 'code-paste-panel']
        .map((id) => elements.get(id))
        .find((el) => el.isOpenDialog());
      return open || helpOverlay;
    },
    querySelectorAll() { return []; },
    contains() { return true; },
  },
  location: { href: 'http://127.0.0.1:8080/' },
  isSecureContext: true,
  navigator: { maxTouchPoints: 0, platform: __PLATFORM__, userAgent: __USER_AGENT__ },
  addEventListener() {}, removeEventListener() {},
  fetch: () => Promise.resolve({ ok: true, json: async () => ({}) }),
  setTimeout() { return 1; },
  clearTimeout() {},
  selectedImages: [],
  DOMSecurity: { trapTabFocus(panel, event) { traps.push(event.key); } },
};
sandbox.window = sandbox;
sandbox.globalThis = sandbox;
vm.createContext(sandbox);
vm.runInContext(code, sandbox);
sandbox.submitFeedback = () => { submits += 1; };
sandbox.showStatus = (message, type) => { statuses.push({ message, type }); };
sandbox.installGlobalKeydownHandler();

const panel = elements.get('code-paste-panel');
const dialog = elements.get('code-paste-textarea');
const answer = elements.get('feedback-text');
const settings = elements.get('settings-panel');
const imageModal = elements.get('image-modal');

function press(init) {
  const event = Object.assign({
    key: 'Enter', ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, repeat: false,
    target: { tagName: 'BODY' }, defaultPrevented: false,
    preventDefault() { this.defaultPrevented = true; }, stopPropagation() {},
  }, init);
  for (const handler of keydown.slice()) handler(event);
  return event;
}
const cmdEnter = (extra) => press(Object.assign({ key: 'Enter', metaKey: true, ctrlKey: false }, extra));
const ctrlEnter = (extra) => press(Object.assign({ key: 'Enter', ctrlKey: true, metaKey: false }, extra));

(async () => {
__CASE__
})().catch((err) => { console.error(err && err.stack ? err.stack : err); process.exit(1); });
"""


def _run_page(case_js: str, *, windows: bool = False) -> dict:
    platform, user_agent = (
        ("Win32", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        if windows
        else ("MacIntel", "Mozilla/5.0 (Macintosh)")
    )
    script = (
        _PAGE.replace("__APP_JS__", json.dumps(str(APP_JS)))
        .replace("__PLATFORM__", json.dumps(platform))
        .replace("__USER_AGENT__", json.dumps(user_agent))
        .replace("__SELECTOR__", OPEN_DIALOG_SELECTOR)
        .replace("__CASE__", textwrap.indent(textwrap.dedent(case_js), "  "))
    )
    proc = subprocess.run(
        ["node", "-e", script], capture_output=True, text=True, timeout=30, check=False
    )
    if proc.returncode != 0:
        raise AssertionError(proc.stderr)
    return json.loads(proc.stdout)


@needs_node
def test_with_no_dialog_open_the_shortcut_sends_the_answer() -> None:
    # Control: nothing changes for the ordinary page.
    result = _run_page(
        """
        cmdEnter();
        process.stdout.write(JSON.stringify({ submits }));
        """
    )
    assert result == {"submits": 1}


@needs_node
@pytest.mark.parametrize("dialog", ["settings", "image", "help"])
def test_an_open_dialog_keeps_the_shortcut_from_sending_the_answer(
    dialog: str,
) -> None:
    opens = {
        "settings": "settings.classList.remove('hidden');",
        "image": "imageModal.removeAttribute('hidden');",
        "help": "helpOverlay = { id: 'aiia-kshelp-overlay' };",
    }[dialog]
    closes = {
        "settings": "settings.classList.add('hidden');",
        "image": "imageModal.setAttribute('hidden', '');",
        "help": "helpOverlay = null;",
    }[dialog]
    result = _run_page(
        f"""
        {opens}
        const open = cmdEnter();
        const whileOpen = submits;
        {closes}
        cmdEnter();
        process.stdout.write(JSON.stringify({{
          whileOpen, submits, prevented: open.defaultPrevented,
        }}));
        """
    )
    assert result == {"whileOpen": 0, "submits": 1, "prevented": True}


@needs_node
def test_in_the_code_box_the_shortcut_inserts_the_code_and_sends_nothing() -> None:
    result = _run_page(
        """
        answer.value = 'My answer';
        answer.selectionStart = answer.selectionEnd = answer.value.length;
        sandbox.openCodePasteModal();
        dialog.value = 'print(1)';
        const event = cmdEnter();
        process.stdout.write(JSON.stringify({
          submits, open: panel.classList.contains('show'),
          hidden: panel.classList.contains('hidden'), answer: answer.value,
          prevented: event.defaultPrevented, traps,
        }));
        """
    )
    assert result == {
        "submits": 0,
        "open": False,
        "hidden": True,
        "answer": "My answer\n```\nprint(1)\n```\n",
        "prevented": True,
        "traps": [],
    }


@needs_node
def test_on_windows_the_code_box_takes_ctrl_enter_not_cmd_enter() -> None:
    result = _run_page(
        """
        sandbox.openCodePasteModal();
        dialog.value = 'print(1)';
        cmdEnter();  // the Windows key is Ctrl; Meta (the Windows key) is not it
        const afterMeta = { open: panel.classList.contains('show'), answer: answer.value };
        ctrlEnter();
        process.stdout.write(JSON.stringify({
          afterMeta, open: panel.classList.contains('show'), answer: answer.value, submits,
        }));
        """,
        windows=True,
    )
    assert result == {
        "afterMeta": {"open": True, "answer": ""},
        "open": False,
        "answer": "```\nprint(1)\n```\n",
        "submits": 0,
    }


@needs_node
def test_a_held_shortcut_with_nothing_in_the_box_complains_once() -> None:
    result = _run_page(
        """
        sandbox.openCodePasteModal();
        dialog.value = '';
        cmdEnter();
        for (let i = 0; i < 4; i += 1) cmdEnter({ repeat: true });
        process.stdout.write(JSON.stringify({
          statuses: statuses.map((s) => s.type), open: panel.classList.contains('show'), submits,
        }));
        """
    )
    assert result == {"statuses": ["error"], "open": True, "submits": 0}


@needs_node
def test_a_held_shortcut_inserts_the_code_once() -> None:
    result = _run_page(
        """
        sandbox.openCodePasteModal();
        dialog.value = 'print(1)';
        cmdEnter();
        // the dialog is closed now; the repeats of the held key find the page again
        for (let i = 0; i < 4; i += 1) cmdEnter({ repeat: true });
        process.stdout.write(JSON.stringify({ submits, answer: answer.value }));
        """
    )
    assert result == {"submits": 0, "answer": "```\nprint(1)\n```\n"}


@needs_node
def test_the_shortcut_with_nothing_in_the_code_box_says_so_and_keeps_it_open() -> None:
    result = _run_page(
        """
        sandbox.openCodePasteModal();
        dialog.value = '   ';
        cmdEnter();
        process.stdout.write(JSON.stringify({
          submits, open: panel.classList.contains('show'), answer: answer.value,
          statuses: statuses.map((s) => s.type),
        }));
        """
    )
    assert result == {"submits": 0, "open": True, "answer": "", "statuses": ["error"]}


@needs_node
def test_the_code_box_still_closes_on_escape_and_traps_tab() -> None:
    result = _run_page(
        """
        sandbox.openCodePasteModal();
        press({ key: 'Tab' });
        press({ key: 'Escape' });
        process.stdout.write(JSON.stringify({
          traps, open: panel.classList.contains('show'), submits,
        }));
        """
    )
    assert result == {"traps": ["Tab"], "open": False, "submits": 0}


@needs_node
def test_after_the_code_box_closes_the_shortcut_sends_again() -> None:
    result = _run_page(
        """
        sandbox.openCodePasteModal();
        press({ key: 'Escape' });
        cmdEnter();
        process.stdout.write(JSON.stringify({ submits }));
        """
    )
    assert result == {"submits": 1}


# ---------------------------------------------------------------------------------------------
# The sources
# ---------------------------------------------------------------------------------------------


def test_the_page_asks_the_same_question_as_the_task_keys() -> None:
    page = APP_JS.read_text(encoding="utf-8")
    registry = KEYBOARD_SHORTCUTS_JS.read_text(encoding="utf-8")
    assert registry.count(OPEN_DIALOG_SELECTOR) == 1
    assert page.count(OPEN_DIALOG_SELECTOR) == 1, "the page asks the same question once"
