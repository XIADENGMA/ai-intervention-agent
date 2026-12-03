"""Runtime checks for ``multi_task.js`` active task reconciliation.

After the cutover the page scripts that this file tested are gone. The file stays only as a helper module: other test files import its Node runner and test harness. It holds no tests.
"""

from __future__ import annotations

import shutil
import subprocess
import textwrap
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
MULTI_TASK_JS = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "multi_task.js"
)


def _node_available() -> bool:
    return shutil.which("node") is not None


def _run_node(script: str) -> str:
    proc = subprocess.run(
        ["node", "-e", script],
        capture_output=True,
        check=False,
        text=True,
        timeout=20,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
        )
    return proc.stdout


def _multi_task_harness(case_js: str) -> str:
    case_source = "(async () => {\n" + textwrap.indent(case_js, "  ") + "\n})()"
    return textwrap.dedent(
        f"""
        const fs = require('fs');
        const vm = require('vm');
        const code = fs.readFileSync({str(MULTI_TASK_JS)!r}, 'utf8');

        function createClassList() {{
          return {{
            add() {{}},
            remove() {{}},
            toggle() {{}},
            contains() {{ return false; }},
          }};
        }}

        function createElement(tagName, id) {{
          return {{
            tagName: String(tagName || 'div').toUpperCase(),
            id: id || '',
            value: '',
            checked: false,
            style: {{}},
            dataset: {{}},
            children: [],
            textContent: '',
            innerHTML: '',
            classList: createClassList(),
            attributes: {{}},
            addEventListener() {{}},
            removeEventListener() {{}},
            appendChild(child) {{
              this.children.push(child);
              return child;
            }},
            remove() {{
              this.removed = true;
            }},
            setAttribute(name, value) {{
              this.attributes[name] = String(value);
            }},
            removeAttribute(name) {{
              delete this.attributes[name];
            }},
            querySelector() {{
              return null;
            }},
            querySelectorAll() {{
              return [];
            }},
          }};
        }}

        const documentListeners = [];
        const timeouts = [];
        const intervals = [];
        const clearedIntervals = [];
        const loadRequests = [];

        const sandbox = {{
          Date,
          Error,
          JSON,
          Math,
          Object,
          Promise,
          String,
          URL,
          URLSearchParams,
          Array,
          console: {{
            debug() {{}},
            error() {{}},
            info() {{}},
            log() {{}},
            warn() {{}},
          }},
          process: {{
            stdout: {{
              write(text) {{
                process.stdout.write(String(text));
              }},
            }},
          }},
          document: {{
            hidden: false,
            readyState: 'complete',
            addEventListener(type, handler) {{
              documentListeners.push({{ type, handler }});
            }},
            createDocumentFragment() {{
              return createElement('fragment', 'fragment');
            }},
            createElement(tagName) {{
              return createElement(tagName, '');
            }},
            getElementById() {{
              return null;
            }},
          }},
          fetchWithTimeout: (url) => {{
            loadRequests.push(String(url));
            return new Promise(() => {{}});
          }},
          fetch: async () => ({{
            ok: true,
            json: async () => ({{ success: true }}),
          }}),
          setTimeout(fn, delay) {{
            const id = 'timeout-' + (timeouts.length + 1);
            timeouts.push({{ id, fn, delay, cleared: false }});
            return id;
          }},
          clearTimeout(id) {{
            const timer = timeouts.find((entry) => entry.id === id);
            if (timer) timer.cleared = true;
          }},
          setInterval(fn, delay) {{
            const id = 'interval-' + (intervals.length + 1);
            intervals.push({{ id, fn, delay, cleared: false }});
            return id;
          }},
          clearInterval(id) {{
            clearedIntervals.push(String(id));
            const timer = intervals.find((entry) => entry.id === id);
            if (timer) timer.cleared = true;
          }},
          location: {{
            href: 'http://127.0.0.1/',
            search: '',
            origin: 'http://127.0.0.1',
            pathname: '/',
          }},
          addEventListener() {{}},
          removeEventListener() {{}},
          dispatchEvent() {{}},
          CustomEvent: function CustomEvent(type, init) {{
            this.type = type;
            this.detail = init && init.detail;
          }},
          currentTasks: [],
          activeTaskId: null,
          taskCountdowns: {{}},
          tasksPollingTimer: null,
          taskTextareaContents: {{}},
          taskOptionsStates: {{}},
          taskImages: {{}},
          pendingNewTaskCount: 0,
          newTaskHintTimer: null,
          tasksHealthCheckTimer: null,
          hasLoadedTaskSnapshot: true,
          serverTimeOffset: 0,
          taskDeadlines: {{}},
          feedbackPrompts: {{}},
          autoSubmitAttempted: {{}},
          selectedImages: [],
          AIIA_DEBUG: false,
          AIIA_I18N: {{ t: (key) => key }},
          showNewTaskNotification() {{}},
          __loadRequests: loadRequests,
          __clearedIntervals: clearedIntervals,
        }};
        sandbox.window = sandbox;
        sandbox.globalThis = sandbox;

        vm.createContext(sandbox);
        vm.runInContext(code, sandbox);
        sandbox.api = sandbox.window.multiTaskModule;

        (async () => {{
          await vm.runInContext({case_source!r}, sandbox);
        }})().catch((err) => {{
          console.error(err && err.stack ? err.stack : err);
          process.exit(1);
        }});
        """
    )
