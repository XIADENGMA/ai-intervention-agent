"""Runtime checks for Web UI frame fallbacks and toast lifecycle.

After the cutover the page scripts that this file tested are gone. The file stays only as a helper module: other test files import its Node runner and test harness. It holds no tests.
"""

from __future__ import annotations

import shutil
import subprocess
import textwrap
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
APP_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"


def _node_available() -> bool:
    return shutil.which("node") is not None


def _run_node(script: str) -> str:
    # The script goes in on stdin, not on the command line: Linux refuses a single argument over
    # 128 KiB (MAX_ARG_STRLEN) and macOS refuses 1 MiB of arguments and environment together. A
    # harness that embeds a real asset (sprout.json makes a 504 KB script) is under the second
    # limit and far over the first, so it ran on macOS and not on Linux.
    proc = subprocess.run(
        ["node", "-"],
        input=script,
        capture_output=True,
        check=False,
        text=True,
        encoding="utf-8",
        timeout=15,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
        )
    return proc.stdout


def _app_harness(case_js: str) -> str:
    return textwrap.dedent(
        f"""
        const fs = require('fs');
        const vm = require('vm');
        const code = fs.readFileSync({str(APP_JS)!r}, 'utf8');

        const timers = [];
        const clearedTimers = [];
        const documentListeners = {{}};
        const windowListeners = {{}};

        function pushListener(bucket, type, handler) {{
          if (!bucket[type]) bucket[type] = [];
          bucket[type].push(handler);
        }}

        function walk(root, predicate) {{
          if (!root) return null;
          if (predicate(root)) return root;
          for (const child of root.children || []) {{
            const found = walk(child, predicate);
            if (found) return found;
          }}
          return null;
        }}

        function createElement(tagName) {{
          const upperTagName = String(tagName || 'div').toUpperCase();
          const el = {{
            tagName: upperTagName,
            children: [],
            parentNode: null,
            attrs: {{}},
            className: '',
            id: '',
            _innerHTML: '',
            style: {{}},
            textContent: '',
            appendChild(child) {{
              if (child.parentNode && child.parentNode !== this) {{
                child.parentNode.removeChild(child);
              }}
              child.parentNode = this;
              this.children.push(child);
              return child;
            }},
            contains(node) {{
              return walk(this, (candidate) => candidate === node) !== null;
            }},
            getAttribute(name) {{
              return Object.prototype.hasOwnProperty.call(this.attrs, name)
                ? this.attrs[name]
                : null;
            }},
            querySelector(selector) {{
              return this.querySelectorAll(selector)[0] || null;
            }},
            querySelectorAll(selector) {{
              const wanted = String(selector || '').toUpperCase();
              const matches = [];
              function visit(node) {{
                for (const child of node.children || []) {{
                  if (child.tagName === wanted) matches.push(child);
                  visit(child);
                }}
              }}
              visit(this);
              return matches;
            }},
            removeChild(child) {{
              const index = this.children.indexOf(child);
              if (index >= 0) {{
                this.children.splice(index, 1);
                child.parentNode = null;
              }}
              return child;
            }},
            setAttribute(name, value) {{
              this.attrs[name] = String(value);
              if (name === 'id') this.id = String(value);
            }},
          }};
          el.classList = {{
            add(...names) {{
              const classes = new Set(
                String(el.className || '').split(/\\s+/).filter(Boolean),
              );
              names.forEach((name) => classes.add(String(name)));
              el.className = Array.from(classes).join(' ');
            }},
            contains(name) {{
              return String(el.className || '')
                .split(/\\s+/)
                .filter(Boolean)
                .includes(String(name));
            }},
            remove(...names) {{
              const removeSet = new Set(names.map((name) => String(name)));
              el.className = String(el.className || '')
                .split(/\\s+/)
                .filter(Boolean)
                .filter((name) => !removeSet.has(name))
                .join(' ');
            }},
          }};
          Object.defineProperty(el, 'innerHTML', {{
            get() {{
              return this._innerHTML;
            }},
            set(value) {{
              this._innerHTML = String(value);
              this.children.forEach((child) => {{
                child.parentNode = null;
              }});
              this.children = [];
              if (this._innerHTML.includes('<svg')) {{
                this.appendChild(createElement('svg'));
              }}
            }},
          }});
          Object.defineProperty(el, 'isConnected', {{
            get() {{
              return (
                this === body ||
                this === head ||
                this === documentElement ||
                walk(body, (candidate) => candidate === this) !== null
              );
            }},
          }});
          return el;
        }}

        const body = createElement('body');
        const head = createElement('head');
        const documentElement = createElement('html');

        function setTimeoutStub(fn, delay) {{
          const id = `timer-${{timers.length + 1}}`;
          timers.push({{ id, fn, delay, cleared: false }});
          return id;
        }}

        function clearTimeoutStub(id) {{
          clearedTimers.push(id);
          const timer = timers.find((entry) => entry.id === id);
          if (timer) timer.cleared = true;
        }}

        function runTimer(id, force) {{
          const timer = timers.find((entry) => entry.id === id);
          if (!timer || (timer.cleared && !force)) return false;
          timer.fn();
          return true;
        }}

        const sandbox = {{
          AbortController: function AbortController() {{
            this.signal = {{}};
            this.abort = function abort() {{}};
          }},
          AbortSignal: {{}},
          Array,
          Object,
          Promise,
          String,
          URL,
          console: {{
            debug() {{}},
            error() {{}},
            info() {{}},
            log() {{}},
            warn() {{}},
          }},
          document: {{
            body,
            head,
            documentElement,
            readyState: 'loading',
            addEventListener(type, handler) {{
              pushListener(documentListeners, type, handler);
            }},
            createElement(tagName) {{
              return createElement(tagName);
            }},
            createDocumentFragment() {{
              return createElement('#fragment');
            }},
            getElementById(id) {{
              return walk(body, (node) => node.id === id);
            }},
          }},
          fetch() {{
            return Promise.resolve();
          }},
          addEventListener(type, handler) {{
            pushListener(windowListeners, type, handler);
          }},
          location: {{
            href: 'http://127.0.0.1:8080/',
            replace(value) {{
              this.href = String(value);
            }},
          }},
          setTimeout: setTimeoutStub,
          clearTimeout: clearTimeoutStub,
          __clearedTimers: clearedTimers,
          __documentListeners: documentListeners,
          __runTimer: runTimer,
          __timers: timers,
          __windowListeners: windowListeners,
        }};
        sandbox.window = sandbox;
        sandbox.globalThis = sandbox;

        vm.createContext(sandbox);
        vm.runInContext(code, sandbox);

        function callToast(message) {{
          vm.runInContext(`_showToast(${{JSON.stringify(message)}})`, sandbox);
        }}

        function callStatus(message, type) {{
          vm.runInContext(
            `showStatus(${{JSON.stringify(message)}}, ${{JSON.stringify(type)}})`,
            sandbox,
          );
        }}

        (async () => {{
        {textwrap.indent(case_js, "  ")}
        }})().catch((err) => {{
          console.error(err && err.stack ? err.stack : err);
          process.exit(1);
        }});
        """
    )
