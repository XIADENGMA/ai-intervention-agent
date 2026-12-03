"""A message of more than 200,000 characters is shown as plain text, not as Markdown.

``marked`` slows down sharply on some long inputs: 200,000 characters of nested list markers take
about three seconds, and 1,000,000 characters take more than twelve. Both clients (the Web UI page
and the VS Code panel) stop at the same limit and show one escaped ``<pre><code>`` block instead.

The tests run the real code in Node: the page's ``DOMSecurity`` with ``renderMarkdownContent`` and
``updateDescriptionDisplay``, and the panel's ``renderSimpleMarkdown`` on the real ``marked``.
The panel also draws task-list items as text (``sanitizePromptHtml`` drops every ``<input>``) and
needs no inline ``style`` attribute (the panel's CSP refuses them).

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
from pathlib import Path
from typing import Any

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
PANEL = REPO_ROOT / "packages" / "vscode"
WEBVIEW_UI_JS = PANEL / "webview-ui.js"

LIMIT = 200_000
PLAIN_OPEN = '<pre class="aiia-plain-prompt"><code>'
PLAIN_CLOSE = "</code></pre>"


def extract_function(source: str, name: str) -> str:
    start = source.index(f"function {name}(")
    depth = 1
    index = source.index("{", start) + 1
    while depth:
        char = source[index]
        depth += (char == "{") - (char == "}")
        index += 1
    return source[start:index]


def same(actual: str, expected: str) -> None:
    """Compare two long strings. A failed ``assert a == b`` makes pytest diff 200,000 characters
    line by line, which takes minutes; this says where the two differ and stops."""
    if actual == expected:
        return
    at = next(
        (i for i, (a, b) in enumerate(zip(actual, expected, strict=False)) if a != b),
        min(len(actual), len(expected)),
    )
    raise AssertionError(
        f"the two texts differ at {at} ({len(actual)} and {len(expected)} characters): "
        f"{actual[at : at + 60]!r} and {expected[at : at + 60]!r}"
    )


def holds(html: str, piece: str) -> bool:
    """``piece in html`` as a plain ``bool``: a failed ``not in`` on a long string is diffed by pytest."""
    return piece in html


# --------------------------------------------------------------------------------------
# the panel

PANEL_HARNESS = r"""
const vm = require('vm');
const fs = require('fs');
const spec = JSON.parse(fs.readFileSync(0, 'utf8'));
const quiet = { warn() {}, error() {}, log() {}, debug() {}, info() {} };

// The exports of marked are getters without setters, so ``parse`` is counted by a wrapper around it.
const lib = vm.createContext({});
vm.runInContext(fs.readFileSync(spec.marked, 'utf8'), lib);
const base = lib.marked;
const counter = { parseCalls: 0 };
const counting = Object.create(base, {
  parse: {
    enumerable: true,
    value() {
      counter.parseCalls += 1;
      return base.parse.apply(base, arguments);
    },
  },
});

function open(mode) {
  const logs = [];
  const globals = { console: quiet, logs };
  if (mode === 'real') globals.marked = counting;
  if (mode === 'throws') globals.marked = { parse() { throw new Error('boom'); } };
  const sandbox = vm.createContext(globals);
  vm.runInContext(
    'function log(message) { logs.push(String(message)); }\nlet markedOptionsConfigured = false\n' + spec.source,
    sandbox
  );
  return sandbox;
}

const out = {};
for (const mode of ['real', 'missing', 'throws']) {
  const sandbox = open(mode);
  out[mode] = {};
  for (const [name, text] of Object.entries(spec.texts)) {
    const before = counter.parseCalls;
    sandbox.input = text;
    const started = process.hrtime.bigint();
    const html = vm.runInContext('renderSimpleMarkdown(input)', sandbox);
    out[mode][name] = {
      html,
      ms: Number(process.hrtime.bigint() - started) / 1e6,
      parsed: counter.parseCalls - before,
      logs: sandbox.logs.splice(0),
    };
  }
}
process.stdout.write(JSON.stringify(out));
"""

MARKUP = "# title <img src=x onerror=alert(1)> & done\n"

RICH = """\
# Heading

| left | centre | right |
|:-----|:------:|------:|
| a    | b      | c     |

```python
def f(x):
    return x * 2
```

1. one
   - nested
2. two

> quote with `code`

![alt](/api/tasks/t/images/0) and [a link](https://example.com)

~~gone~~ **bold** *italic*
"""

TEXTS = {
    "at_limit": "a" * LIMIT,
    "over_limit": "a" * (LIMIT + 1),
    "over_limit_markup": MARKUP * (LIMIT // len(MARKUP) + 1),
    "over_limit_nested_lists": "- " * LIMIT + "x",
    "short": "# Title\n\nhello",
    "task_list": "- [x] done\n- [ ] todo\n- plain",
    "rich": RICH,
    "empty": "",
}


def plain(text: str) -> str:
    escaped = (
        text.replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace('"', "&quot;")
        .replace("'", "&#039;")
    )
    return PLAIN_OPEN + escaped + PLAIN_CLOSE


@pytest.fixture(scope="module")
def panel() -> dict[str, dict[str, dict[str, Any]]]:
    if shutil.which("node") is None:
        pytest.skip("node runtime unavailable")
    source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
    limit_line = re.search(r"^\s*const MARKDOWN_MAX_CHARS = \d+$", source, re.MULTILINE)
    assert limit_line
    functions = [
        extract_function(source, name)
        for name in (
            "escapeHtml",
            "plainTextHtml",
            "renderSimpleMarkdown",
            "configureMarkedOnce",
            "cjkFriendlyEmphasis",
            "rawHtmlAsText",
        )
    ]
    spec = {
        "marked": str(PANEL / "marked.min.js"),
        "source": limit_line.group(0).strip() + "\n" + "\n".join(functions),
        "texts": TEXTS,
    }
    done = subprocess.run(
        ["node", "-e", PANEL_HARNESS],
        input=json.dumps(spec),
        env=os.environ,
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    assert done.returncode == 0, done.stderr
    return json.loads(done.stdout)


class TestThePanelStopsAtTheLimit:
    def test_text_at_the_limit_still_goes_through_marked(
        self, panel: dict[str, Any]
    ) -> None:
        one = panel["real"]["at_limit"]
        assert one["parsed"] == 1
        assert one["html"].startswith("<p>")

    def test_text_over_the_limit_is_one_escaped_plain_block(
        self, panel: dict[str, Any]
    ) -> None:
        one = panel["real"]["over_limit"]
        same(one["html"], plain(TEXTS["over_limit"]))
        assert one["parsed"] == 0

    def test_the_panel_logs_how_long_the_message_is(
        self, panel: dict[str, Any]
    ) -> None:
        logs = panel["real"]["over_limit"]["logs"]
        assert len(logs) == 1 and str(LIMIT + 1) in logs[0], logs

    def test_markup_in_a_long_message_stays_text(self, panel: dict[str, Any]) -> None:
        html = panel["real"]["over_limit_markup"]["html"]
        same(html, plain(TEXTS["over_limit_markup"]))
        assert holds(html, "&lt;img src=x onerror=alert(1)&gt;")
        assert not holds(html, "<img") and not holds(html, "<h1")
        assert html.count("<pre") == 1

    def test_the_worst_input_for_marked_comes_back_at_once(
        self, panel: dict[str, Any]
    ) -> None:
        # 400,001 characters of list markers would keep ``marked`` busy for many seconds
        one = panel["real"]["over_limit_nested_lists"]
        assert one["parsed"] == 0
        assert one["ms"] < 1000, one["ms"]

    def test_a_short_message_is_still_markdown(self, panel: dict[str, Any]) -> None:
        one = panel["real"]["short"]
        assert "<h1" in one["html"] and "hello" in one["html"]
        assert one["parsed"] == 1

    def test_an_empty_message_gives_an_empty_string(
        self, panel: dict[str, Any]
    ) -> None:
        assert panel["real"]["empty"]["html"] == ""

    def test_without_marked_the_message_is_plain_text(
        self, panel: dict[str, Any]
    ) -> None:
        one = panel["missing"]["short"]
        assert one["html"] == plain(TEXTS["short"])
        assert any("not loaded" in line for line in one["logs"]), one["logs"]

    def test_when_marked_throws_the_message_is_plain_text(
        self, panel: dict[str, Any]
    ) -> None:
        one = panel["throws"]["short"]
        assert one["html"] == plain(TEXTS["short"])
        assert any("failed" in line for line in one["logs"]), one["logs"]


class TestThePanelDrawsWhatItsSanitizerKeeps:
    def test_a_task_list_shows_its_state_as_text_and_has_no_input(
        self, panel: dict[str, Any]
    ) -> None:
        html = panel["real"]["task_list"]["html"]
        assert "<input" not in html
        assert "[x] done" in html
        assert "[ ] todo" in html
        assert html.count("<li") == 3

    def test_no_element_the_markdown_makes_carries_an_inline_style(
        self, panel: dict[str, Any]
    ) -> None:
        # the panel's CSP refuses ``style`` attributes; table alignment is an ``align`` attribute
        html = panel["real"]["rich"]["html"]
        assert re.search(r"<[a-zA-Z][^<>]*\sstyle\s*=", html) is None, html
        assert '<th align="center">' in html
        assert 'class="language-python"' in html

    def test_the_sanitizer_keeps_the_class_of_the_plain_block(self) -> None:
        source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        body = extract_function(source, "sanitizePromptHtml")
        for tag in ("pre", "code"):
            assert f"'{tag}'" in body, tag
            assert re.search(rf"\b{tag}: new Set\(\['class'\]\)", body), tag

    def test_the_text_of_a_plain_block_cannot_close_its_own_block(self) -> None:
        html = plain("</code></pre><script>alert(1)</script>")
        assert html.count("</pre>") == 1
        assert "<script>" not in html


class TestThePanelFlow:
    def test_nothing_reads_the_server_html_any_more(self) -> None:
        source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        assert "prompt_html" not in source

    def test_init_loads_marked_before_the_first_message_arrives(self) -> None:
        init = extract_function(WEBVIEW_UI_JS.read_text(encoding="utf-8"), "init")
        assert "ensureMarkedLoaded()" in init

    def test_the_late_second_render_is_for_messages_marked_could_have_drawn(
        self,
    ) -> None:
        update = extract_function(WEBVIEW_UI_JS.read_text(encoding="utf-8"), "updateUI")
        assert "promptKey.length <= MARKDOWN_MAX_CHARS" in update
        assert update.index("typeof marked === 'undefined'") < update.index(
            "ensureMarkedLoaded()"
        )


# --------------------------------------------------------------------------------------
# the troubleshooting page says what the code does

TROUBLESHOOTING = {
    "en": REPO_ROOT / "docs" / "troubleshooting.md",
    "zh-CN": REPO_ROOT / "docs" / "troubleshooting.zh-CN.md",
}


def section_22(lang: str) -> str:
    text = TROUBLESHOOTING[lang].read_text(encoding="utf-8")
    start = text.index("## 22. ")
    return text[start : text.index("## 23. ", start)]


@pytest.mark.parametrize("lang", sorted(TROUBLESHOOTING))
class TestTheTroubleshootingPageSaysWhatTheCodeDoes:
    def test_the_page_names_the_limit_of_the_code(self, lang: str) -> None:
        assert f"{LIMIT:,}" in section_22(lang)

    def test_the_page_names_the_wait_for_marked_of_the_code(self, lang: str) -> None:
        source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        assert "5000" in extract_function(source, "ensureMarkedLoaded")
        assert re.search(r"\b5 (seconds|秒)", section_22(lang))

    def test_the_page_quotes_the_log_line_of_the_panel(self, lang: str) -> None:
        source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        render = extract_function(source, "renderSimpleMarkdown")
        assert "' characters, rendering as plain text'" in render
        assert "characters, rendering as plain text" in section_22(lang)

    def test_the_page_names_the_setting_that_shows_the_line(self, lang: str) -> None:
        assert "ai-intervention-agent.logLevel" in section_22(lang)
        package = json.loads((PANEL / "package.json").read_text(encoding="utf-8"))
        settings = package["contributes"]["configuration"]["properties"]
        assert "ai-intervention-agent.logLevel" in settings

    def test_the_area_index_lists_the_section_for_the_page_and_the_panel(
        self, lang: str
    ) -> None:
        text = TROUBLESHOOTING[lang].read_text(encoding="utf-8")
        index = text[
            text.index("Web UI →") : text.index(
                "Notifications →" if lang == "en" else "通知 →"
            )
        ]
        assert index.count("22") == 2, index
