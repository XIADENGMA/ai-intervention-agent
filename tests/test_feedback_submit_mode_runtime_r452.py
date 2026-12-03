"""Runtime checks for feedback submit-mode listener lifecycle.

``feedback_submit_mode.js`` auto-initializes on load and exposes ``init()`` for
tests and future partial UI refreshes. Repeated initialization must not stack
capture-phase ``keydown`` handlers, because Enter-mode users would otherwise
submit the same feedback multiple times from one key press.

After the cutover the page scripts that this file tested are gone. The file stays only as a helper module: other test files import its Node runner and test harness. It holds no tests.
"""

from __future__ import annotations

import subprocess
import textwrap
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
FEEDBACK_SUBMIT_MODE_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "feedback_submit_mode.js"
)


def _run_node(script: str) -> str:
    proc = subprocess.run(
        ["node", "-e", script],
        capture_output=True,
        check=False,
        text=True,
        timeout=15,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
        )
    return proc.stdout


def _submit_mode_harness(case_js: str) -> str:
    return textwrap.dedent(
        f"""
        const fs = require('fs');
        const vm = require('vm');
        const code = fs.readFileSync({str(FEEDBACK_SUBMIT_MODE_JS)!r}, 'utf8');

        const storage = new Map();

        function createElement(tagName, name) {{
          const listeners = {{}};
          return {{
            tagName: String(tagName || 'div').toUpperCase(),
            name,
            value: '',
            disabled: false,
            clickCalls: 0,
            addCalls: [],
            removeCalls: [],
            addEventListener(type, handler, options) {{
              this.addCalls.push({{ type, handler, options }});
              listeners[type] = listeners[type] || [];
              listeners[type].push({{ handler, options }});
            }},
            removeEventListener(type, handler, options) {{
              this.removeCalls.push({{ type, handler, options }});
              listeners[type] = (listeners[type] || []).filter(
                (entry) => entry.handler !== handler || entry.options !== options,
              );
            }},
            dispatch(type, init) {{
              const event = Object.assign({{
                type,
                key: '',
                shiftKey: false,
                altKey: false,
                ctrlKey: false,
                metaKey: false,
                isComposing: false,
                keyCode: 0,
                currentTarget: this,
                defaultPrevented: false,
                preventDefault() {{
                  this.defaultPrevented = true;
                }},
              }}, init || {{}});
              for (const entry of [...(listeners[type] || [])]) {{
                entry.handler(event);
              }}
              return event;
            }},
            listenerCount(type) {{
              return (listeners[type] || []).length;
            }},
            click() {{
              this.clickCalls += 1;
            }},
            __listeners: listeners,
          }};
        }}

        let textarea = createElement('textarea', 'textarea-one');
        let select = createElement('select', 'select-one');
        let submitButton = createElement('button', 'submit');

        const sandbox = {{
          Date: {{ now: () => 1700000000000 }},
          JSON,
          Map,
          Object,
          String,
          console: {{
            debug() {{}},
            error() {{}},
            info() {{}},
            log() {{}},
            warn() {{}},
          }},
          document: {{
            readyState: 'complete',
            addEventListener() {{}},
            getElementById(id) {{
              if (id === 'feedback-text') return textarea;
              if (id === 'feedback-submit-mode-select') return select;
              if (id === 'submit-btn') return submitButton;
              return null;
            }},
          }},
          localStorage: {{
            getItem(key) {{
              return storage.has(key) ? storage.get(key) : null;
            }},
            setItem(key, value) {{
              storage.set(key, String(value));
            }},
            removeItem(key) {{
              storage.delete(key);
            }},
          }},
          window: null,
          __createElement: createElement,
          __getElements() {{
            return {{ textarea, select, submitButton }};
          }},
          __setElements(next) {{
            if (next.textarea) textarea = next.textarea;
            if (next.select) select = next.select;
            if (next.submitButton) submitButton = next.submitButton;
          }},
          __storage: storage,
        }};
        sandbox.window = sandbox;
        sandbox.globalThis = sandbox;

        vm.createContext(sandbox);
        vm.runInContext(code, sandbox);
        const api = sandbox.window.AIIA_FEEDBACK_SUBMIT_MODE;

        (async () => {{
        {textwrap.indent(case_js, "  ")}
        }})().catch((err) => {{
          console.error(err && err.stack ? err.stack : err);
          process.exit(1);
        }});
        """
    )
