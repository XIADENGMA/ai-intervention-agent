"""Tab must move focus; ``[`` / ``]`` switch tasks without stealing Tab from the browser.

Task switching uses ``[`` and ``]`` (including Option / AltGr where layouts need it).
``preventDefault`` runs only when a task actually switches, not in text fields and
not while a modal dialog is open.

Tests run ``keyboard-shortcuts.js`` in Node and check template ``aria-modal``
elements start closed so the open-dialog guard works from first paint.

After the cutover the page script is gone. This file keeps the test of the page template, which stays.
"""

from __future__ import annotations

import re
import subprocess
import textwrap
from html.parser import HTMLParser
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
KEYBOARD_SHORTCUTS_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "keyboard-shortcuts.js"
)


def _run_node(script: str) -> str:
    proc = subprocess.run(
        ["node", "-e", script],
        check=False,
        capture_output=True,
        text=True,
        timeout=15,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
        )
    return proc.stdout


def _harness(case_js: str) -> str:
    return textwrap.dedent(
        f"""
        const fs = require('fs');
        const vm = require('vm');
        const code = fs.readFileSync({str(KEYBOARD_SHORTCUTS_JS)!r}, 'utf8');
        const documentListeners = {{}};
        let currentTabs = [];
        let openDialog = null;
        const dialogSelectors = [];
        function el(tagName) {{
          return {{
            tagName,
            isContentEditable: false,
            classList: {{ contains() {{ return false; }} }},
          }};
        }}
        const body = el('BODY');
        const sandbox = {{
          Array, JSON, Map, Object, Set, String,
          console: {{ debug() {{}}, error(...a) {{ process.stderr.write(a.join(' ') + '\\n'); }}, info() {{}}, log() {{}}, warn() {{}} }},
          document: {{
            body,
            addEventListener(type, handler) {{
              if (!documentListeners[type]) documentListeners[type] = [];
              documentListeners[type].push(handler);
            }},
            removeEventListener() {{}},
            getElementById() {{ return null; }},
            querySelector(selector) {{
              dialogSelectors.push(selector);
              return selector.includes('aria-modal') ? openDialog : null;
            }},
            querySelectorAll(selector) {{
              return selector === '.task-tab:not(.hidden)' ? currentTabs : [];
            }},
          }},
          module: {{ exports: {{}} }},
          navigator: {{ platform: 'MacIntel' }},
          __press(init) {{
            const event = Object.assign({{
              type: 'keydown', key: 'Tab', ctrlKey: false, altKey: false,
              shiftKey: false, metaKey: false, target: body, defaultPrevented: false,
              preventDefault() {{ this.defaultPrevented = true; }},
              stopPropagation() {{}},
            }}, init || {{}});
            for (const handler of [...(documentListeners.keydown || [])]) handler(event);
            return event;
          }},
          __setTabs(count, activeIndex, clicks) {{
            currentTabs = Array.from({{ length: count }}, (_, index) => ({{
              classList: {{ contains(name) {{ return name === 'active' && index === activeIndex; }} }},
              click() {{ clicks.push(index); }},
            }}));
          }},
          __setDialog(value) {{ openDialog = value; }},
          __dialogSelectors: dialogSelectors,
        }};
        sandbox.window = sandbox;
        sandbox.globalThis = sandbox;
        vm.createContext(sandbox);
        vm.runInContext(code, sandbox);
        const KeyboardShortcuts = sandbox.module.exports;
        KeyboardShortcuts.init();
        {case_js}
        """
    )


WEB_UI_HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"


class _ModalCollector(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.modals: list[dict[str, object]] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        attributes = dict(attrs)
        if attributes.get("aria-modal") == "true":
            self.modals.append(
                {
                    "id": attributes.get("id") or "?",
                    "hidden_attr": "hidden" in attributes,
                    "hidden_class": "hidden" in (attributes.get("class") or "").split(),
                }
            )


def test_every_modal_dialog_of_the_template_starts_closed_in_a_way_the_query_excludes() -> (
    None
):
    html = WEB_UI_HTML.read_text(encoding="utf-8")
    html = re.sub(r"\{\{.*?\}\}", "PH", html, flags=re.DOTALL)
    html = re.sub(r"\{%.*?%\}", "", html, flags=re.DOTALL)
    collector = _ModalCollector()
    collector.feed(html)
    ids = {str(modal["id"]) for modal in collector.modals}
    assert {"code-paste-panel", "settings-panel", "image-modal"} <= ids, ids
    open_at_load = [
        modal["id"]
        for modal in collector.modals
        if not (modal["hidden_attr"] or modal["hidden_class"])
    ]
    assert open_at_load == [], (
        f"modal dialogs that count as open on first paint: {open_at_load}; "
        "the Tab shortcut would be disabled until they are closed"
    )
