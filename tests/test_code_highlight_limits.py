"""A code block that is too long for Prism is shown without colors instead of freezing the page.

Prism runs on the main thread, and its grammars take quadratic time on some input: 20,000 letters in a row keep the
JavaScript grammar busy for two seconds, and 100,000 characters of ``<a `` keep the HTML grammar busy for twenty. The
page accepts a message of 200,000 characters, so one code block could freeze the tab for minutes.

``code-highlight.js`` turns the grammar off for a block of more than 12,000 characters. The text stays readable, and
the copy button still copies it. Ordinary code, which Prism colors at about 0.2 ms per kilobyte, is not affected.

The tests run the real ``prism.min.js`` and the real ``code-highlight.js`` in Node.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
PRISM = STATIC_JS / "prism.min.js"
CODE_HIGHLIGHT = STATIC_JS / "code-highlight.js"
COMPONENTS = STATIC_JS / "prism-components"

MAX_CODE_CHARS = 12000

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

PRELUDE = r"""
const fs = require('fs');
const path = require('path');
const vm = require('vm');
const config = JSON.parse(fs.readFileSync(0, 'utf8'));

const sandbox = { console, setTimeout, clearTimeout, Prism: { manual: true } };
sandbox.window = sandbox;

const requests = [];
const nonces = [];
const loadErrors = [];
let inflight = 0;
let browser = null;
const blocked = [];
if (config.browser) {
  const failing = new Set(config.browser.failing || []);
  const empty = new Set(config.browser.empty || []);
  const root = config.browser.root || config.components;
  const byId = new Map();
  const fire = (element, type) => {
    if (typeof element['on' + type] === 'function') element['on' + type]();
    element.listeners[type].slice().forEach((listener) => listener());
  };
  browser = {
    currentScript: config.browser.currentScript || null,
    getElementById: (id) => byId.get(id) || null,
    head: config.browser.noHead ? null : {
      appendChild(element) {
        requests.push(element.src);
        nonces.push(element.nonce);
        if (element.id) byId.set(element.id, element);
        inflight += 1;
        setTimeout(() => {
          const url = new URL(element.src, 'http://page.test');
          const name = path.basename(url.pathname);
          const file = path.join(root, url.pathname.slice(config.browser.base.length));
          const allowed = !config.browser.requireNonce || element.nonce === config.browser.requireNonce;
          const reachable = allowed && url.pathname.startsWith(config.browser.base) && fs.existsSync(file) && !failing.has(name);
          inflight -= 1;
          if (!allowed) blocked.push(element.src);
          if (!reachable) {
            fire(element, 'error');
            return;
          }
          const previous = browser.currentScript;
          browser.currentScript = element;
          try {
            if (!empty.has(name)) vm.runInContext(fs.readFileSync(file, 'utf8'), sandbox, { filename: name });
          } catch (error) {
            loadErrors.push(name + ': ' + error.message);
          }
          browser.currentScript = previous;
          fire(element, 'load');
        }, config.browser.delay || 0);
      },
    },
    createElement(tag) {
      const attributes = {};
      const listeners = { load: [], error: [] };
      const element = {
        tagName: tag.toUpperCase(), src: '', id: '', async: false, defer: false,
        onload: null, onerror: null, nonce: undefined, attributes, listeners,
        setAttribute(name, value) {
          if (name === 'nonce') element.nonce = String(value);
          else attributes[name] = String(value);
        },
        getAttribute(name) { return name in attributes ? attributes[name] : null; },
        hasAttribute(name) { return name in attributes; },
        addEventListener(type, listener) { listeners[type].push(listener); },
        removeEventListener(type, listener) {
          listeners[type] = listeners[type].filter((other) => other !== listener);
        },
        remove() {},
        get dataset() {
          const data = {};
          for (const [name, value] of Object.entries(attributes)) {
            if (name.startsWith('data-')) {
              data[name.slice(5).replace(/-([a-z])/g, (_, letter) => letter.toUpperCase())] = value;
            }
          }
          return data;
        },
      };
      return element;
    },
  };
}

vm.createContext(sandbox);
const scriptStandIn = (extra) => ({ tagName: 'SCRIPT', src: '', hasAttribute: () => false, ...extra });
let preset = null;
if (browser) {
  sandbox.Element = { prototype: { matches() { return false; } } };
  sandbox.document = browser;
  preset = browser.currentScript;
  browser.currentScript = config.lazy ? null : scriptStandIn({ src: 'prism.min.js' });
}
if (!config.lazy) {
  vm.runInContext(fs.readFileSync(config.prism, 'utf8'), sandbox, { filename: 'prism.min.js' });
}
if (browser) browser.currentScript = preset && scriptStandIn(preset);
if (config.codeHighlight && !config.lazy) {
  vm.runInContext(fs.readFileSync(config.codeHighlight, 'utf8'), sandbox, { filename: 'code-highlight.js' });
}
let Prism = sandbox.Prism;

function block(code, language) {
  const pre = {
    nodeName: 'PRE',
    className: '',
    parentElement: null,
    classList: { add(name) { if (!pre.className.split(/\s+/).includes(name)) pre.className += ' ' + name; } },
    setAttribute() {},
    hasAttribute() { return true; },
    matches() { return false; },
  };
  const element = {
    nodeName: 'CODE',
    className: language ? 'language-' + language : '',
    parentElement: pre,
    textContent: code,
    innerHTML: null,
    isConnected: true,
    classList: { add(name) { if (!element.className.split(/\s+/).includes(name)) element.className += ' ' + name; } },
    setAttribute() {},
    hasAttribute() { return true; },
    matches() { return false; },
  };
  return element;
}

function colored(element) {
  return typeof element.innerHTML === 'string' && element.innerHTML.includes('class="token');
}

function highlight(code, language) {
  const element = block(code, language);
  const start = process.hrtime.bigint();
  Prism.highlightElement(element);
  const ms = Number(process.hrtime.bigint() - start) / 1e6;
  return { html: element.innerHTML, ms, colored: colored(element) };
}

async function settle() {
  for (let round = 0; round < 60; round += 1) {
    await new Promise((resolve) => setTimeout(resolve, 3));
    if (inflight === 0) {
      await new Promise((resolve) => setTimeout(resolve, 3));
      if (inflight === 0) return;
    }
  }
  throw new Error('the loads did not settle');
}
"""


def run_node(body: str, **config: object) -> dict:
    """Run ``body`` after the prelude and return the object it passes to ``report``."""
    script = (
        PRELUDE
        + "\nconst report = (value) => console.log(JSON.stringify(value));\n"
        + "(async () => {\n"
        + body
        + "\n})().catch((error) => { console.error(error); process.exit(1); });\n"
    )
    payload: dict[str, object] = {
        "prism": str(PRISM),
        "codeHighlight": str(CODE_HIGHLIGHT),
        "components": str(COMPONENTS),
    }
    payload.update(config)
    completed = subprocess.run(
        ["node", "-e", script],
        input=json.dumps(payload),
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )
    assert completed.returncode == 0, completed.stderr
    assert completed.stderr == ""
    return json.loads(completed.stdout)


def test_ordinary_code_is_colored() -> None:
    result = run_node(
        """
        report(highlight('const total = items.length + 1;', 'js'));
        """
    )
    assert result["colored"] is True
    assert 'class="token keyword"' in result["html"]


def test_a_block_at_the_limit_is_colored_and_one_character_more_is_not() -> None:
    result = run_node(
        f"""
        const line = 'const a = 1;\\n';
        const atLimit = line.repeat(Math.floor({MAX_CODE_CHARS} / line.length));
        const filler = 'x'.repeat({MAX_CODE_CHARS} - atLimit.length);
        const exact = atLimit + filler;
        report({{
          exactLength: exact.length,
          atLimit: highlight(exact, 'js').colored,
          overLimit: highlight(exact + ';', 'js').colored,
        }});
        """
    )
    assert result["exactLength"] == MAX_CODE_CHARS
    assert result["atLimit"] is True
    assert result["overLimit"] is False


def test_a_block_over_the_limit_keeps_its_text_and_escapes_it() -> None:
    result = run_node(
        f"""
        const code = '<img src=x onerror="alert(1)"> & ' + 'a'.repeat({MAX_CODE_CHARS});
        const shown = highlight(code, 'markup');
        report({{ html: shown.html.slice(0, 80), colored: shown.colored, same: shown.html === Prism.util.encode(code) }});
        """
    )
    assert result["colored"] is False
    assert result["same"] is True
    assert "<img" not in result["html"]


@pytest.mark.parametrize(
    ("language", "pathological"),
    [
        ("js", "'q'.repeat(60000)"),
        ("css", "'- '.repeat(40000)"),
        ("markup", "'<a '.repeat(30000)"),
    ],
)
def test_input_that_makes_a_grammar_quadratic_cannot_freeze_the_page(
    language: str, pathological: str
) -> None:
    result = run_node(
        f"""
        const shown = highlight({pathological}, {language!r});
        report({{ ms: shown.ms, colored: shown.colored }});
        """
    )
    assert result["colored"] is False
    assert result["ms"] < 250, result


def test_an_empty_block_and_a_block_with_no_language_still_work() -> None:
    result = run_node(
        """
        report({ empty: highlight('', 'js').html, none: highlight('plain <b>', '').html });
        """
    )
    assert result["empty"] is None
    assert result["none"] == "plain &lt;b>"


def test_the_docs_state_the_limit_of_the_code() -> None:
    assert f"MAX_CODE_CHARS = {MAX_CODE_CHARS}" in CODE_HIGHLIGHT.read_text(
        encoding="utf-8"
    )
    for name in ("troubleshooting.md", "troubleshooting.zh-CN.md"):
        text = (REPO_ROOT / "docs" / name).read_text(encoding="utf-8")
        entry = text.split("## 25.", 1)[1].split("\n## ", 1)[0]
        assert "12,000" in entry, name


def test_the_page_loads_the_script_after_prism_and_before_the_app() -> None:
    from ai_intervention_agent.web_ui import WebFeedbackUI

    ui = WebFeedbackUI(prompt="highlight limits", port=18934)
    ui.app.config["TESTING"] = True
    client = ui.app.test_client()
    page = client.get("/").get_data(as_text=True)
    sources = re.findall(r'<script\b[^>]*\bsrc="(?P<src>[^"]+)"', page)
    names = [re.match(r"/static/js/([\w.-]+)\?v=", src) for src in sources]
    order = [m.group(1) for m in names if m]
    assert order.index("prism.min.js") < order.index("code-highlight.js")
    assert order.index("code-highlight.js") < order.index("app.js")
    source = next(src for src in sources if "/code-highlight.js?v=" in src)
    assert re.search(r"\?v=[0-9a-f]+$", source), source
    served = client.get(source)
    assert served.status_code == 200
    assert b"MAX_CODE_CHARS" in served.get_data()
    served.close()
