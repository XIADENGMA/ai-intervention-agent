"""R1058: raw HTML in the agent's message is shown as text, in all three renderers, and only ``<br>`` breaks a line.

The same message is drawn by three renderers: the browser page (``marked`` configured in ``app.js`` and
``multi_task.js``), the VS Code panel's own fallback (``marked`` configured in ``webview-ui.js``) and the server
(Python-Markdown, whose HTML the panel normally shows).  They did not agree about raw HTML:

- the page and the panel's fallback dropped inline tags (``Press <kbd>Esc</kbd> to stop`` came out as ``Press Esc to
  stop``) and swallowed a block of HTML together with the lines after it, up to the next blank line, so a snippet
  such as ``<div class="x">hi</div>`` vanished;
- the server let raw HTML through (``<script>``, ``<img onerror>``, ``<meta http-equiv=refresh>``; the page never
  showed that HTML, the panel sanitised it);
- the page still let an unescaped fragment through: the tag that opens a ``<code>`` or ``<pre>`` run makes
  ``marked`` stop escaping the text after it, so ``text <code><img src=x onerror=alert(1) more`` came out with a
  real ``<img onerror>`` (only the page's content security policy stood in the way).

Now every raw HTML tag, comment, declaration and processing instruction is text that shows up exactly as the agent
wrote it (the Markdown around the tags and between them still applies; what is inside a tag is not read as
Markdown), and ``<br>`` / ``<br/>`` / ``<br />`` (any case) is a line break.  The three renderers do it with a ``marked`` extension (``DOMSecurity.rawHtmlAsText`` for the page, a
copy of it in ``webview-ui.js``) and a Python-Markdown extension (``web_ui_markdown.RawHtmlAsTextExtension``).

Pattern: C + Node runtime (the real functions, extracted from the sources, run against the real ``marked`` files;
the panel's code runs on its bundled ``marked``, which is the page's ``marked`` since R1059) + the real server renderer.
"""

from __future__ import annotations

import functools
import json
import random
import re
import shutil
import subprocess
from html.parser import HTMLParser
from pathlib import Path

import pytest

from ai_intervention_agent import web_ui
from ai_intervention_agent.web_ui import WebFeedbackUI

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
PAGE_MARKED = STATIC_JS / "marked.js"
PANEL_MARKED = REPO_ROOT / "packages" / "vscode" / "marked.min.js"
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
EXTENSION_NAME = "ai_intervention_agent.web_ui_markdown:RawHtmlAsTextExtension"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


def extract_function(source: str, name: str) -> str:
    start = source.index(f"function {name}(")
    open_brace = source.index("{", start)
    depth = 1
    index = open_brace + 1
    while depth:
        char = source[index]
        depth += (char == "{") - (char == "}")
        index += 1
    return source[start:index]


class Variant:
    """One place that configures ``marked``, with the ``marked`` it runs on."""

    def __init__(
        self,
        label: str,
        marked: Path,
        *,
        page_file: Path | None = None,
        dom_security: Path | None = None,
        function: str = "",
        panel: bool = False,
    ) -> None:
        self.label = label
        self.marked = marked
        self.panel = panel
        self.dom_security = dom_security
        if panel:
            panel_source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
            helper = (
                extract_function(panel_source, "rawHtmlAsText")
                if "function rawHtmlAsText(" in panel_source
                else ""
            )
            configure = extract_function(panel_source, "configureMarkedOnce")
            prefix = "let markedOptionsConfigured = false;\n"
            self.source = prefix + helper + "\n" + configure
            self.source_without_helper = prefix + configure
            self.call = "configureMarkedOnce();"
            self.done = "markedOptionsConfigured"
        else:
            assert page_file is not None
            self.source = extract_function(
                page_file.read_text(encoding="utf-8"), function
            )
            self.source_without_helper = self.source
            self.call = f"{function}();"
            self.done = "window.__aiiaMarkedSecurityConfigured"

    def __repr__(self) -> str:
        return self.label


VARIANTS = [
    Variant(
        "app.js",
        PAGE_MARKED,
        page_file=STATIC_JS / "app.js",
        dom_security=STATIC_JS / "dom-security.js",
        function="configureMarkedSecurity",
    ),
    Variant(
        "multi_task.js",
        PAGE_MARKED,
        page_file=STATIC_JS / "multi_task.js",
        dom_security=STATIC_JS / "dom-security.js",
        function="configureMarkedSecurityOnce",
    ),
    Variant(
        "app.min.js",
        PAGE_MARKED,
        page_file=STATIC_JS / "app.min.js",
        dom_security=STATIC_JS / "dom-security.min.js",
        function="configureMarkedSecurity",
    ),
    Variant(
        "multi_task.min.js",
        PAGE_MARKED,
        page_file=STATIC_JS / "multi_task.min.js",
        dom_security=STATIC_JS / "dom-security.min.js",
        function="configureMarkedSecurityOnce",
    ),
    Variant("panel", PANEL_MARKED, panel=True),
]
VARIANT_PARAMS = [pytest.param(v, id=v.label) for v in VARIANTS]

HARNESS = r"""
const vm = require('vm');
const fs = require('fs');
const spec = JSON.parse(fs.readFileSync(0, 'utf8'));
const quiet = { warn() {}, error() {}, log() {}, debug() {}, info() {} };

const lib = vm.createContext({});
vm.runInContext(fs.readFileSync(spec.marked, 'utf8'), lib);
const base = lib.marked;

// A marked that takes the renderer of the extension and then refuses the rest of it (marked applies a
// pack part by part, so this is what a marked that lacks a hook leaves behind).  The exports of marked are
// getters without setters, hence a wrapper around it.
const marked = Object.create(base, {
  use: {
    enumerable: true,
    value: (...args) => {
      const pack = args.find((one) => one && one.tokenizer && one.tokenizer.html);
      if (spec.refuse && pack) {
        if (pack.renderer) base.use({ renderer: pack.renderer });
        throw new Error('this marked refuses the rest of the extension');
      }
      return base.use(...args);
    },
  },
});
const sandbox = vm.createContext({ marked, window: {}, console: quiet });
if (spec.domSecurity) vm.runInContext(fs.readFileSync(spec.domSecurity, 'utf8'), sandbox);
vm.runInContext(spec.source + '\n' + spec.call, sandbox);
const out = { done: vm.runInContext(spec.done, sandbox), html: {}, corpus: [] };
for (const [name, text] of Object.entries(spec.texts || {})) out.html[name] = marked.parse(text);
for (const text of spec.corpus || []) out.corpus.push(marked.parse(text));
process.stdout.write(JSON.stringify(out));
"""


def run(variant: Variant, **extra: object) -> dict:
    without_helper = bool(extra.pop("without_helper", False))
    spec = {
        "marked": str(variant.marked),
        "domSecurity": (
            str(variant.dom_security)
            if variant.dom_security and not without_helper
            else None
        ),
        "source": (variant.source_without_helper if without_helper else variant.source),
        "call": variant.call,
        "done": variant.done,
        **extra,
    }
    done = subprocess.run(
        ["node", "-e", HARNESS],
        input=json.dumps(spec),
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    assert done.returncode == 0, done.stderr
    return json.loads(done.stdout)


# --------------------------------------------------------------------------------------
# reading the HTML that comes out

BLOCK_ELEMENTS = frozenset(
    {
        "p", "br", "li", "ul", "ol", "blockquote", "pre", "hr", "div", "table",
        "thead", "tbody", "tr", "th", "td", "h1", "h2", "h3", "h4", "h5", "h6",
    }
)  # fmt: skip


class Dom(HTMLParser):
    """The elements, their attributes and the visible text of an HTML string."""

    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.elements: list[tuple[str, dict[str, str | None]]] = []
        self.parts: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        self.elements.append((tag, dict(attrs)))
        if tag in BLOCK_ELEMENTS:
            self.parts.append(" ")

    def handle_endtag(self, tag: str) -> None:
        if tag in BLOCK_ELEMENTS:
            self.parts.append(" ")

    def handle_data(self, data: str) -> None:
        self.parts.append(data)

    @property
    def text(self) -> str:
        return " ".join("".join(self.parts).split())

    def count(self, tag: str) -> int:
        return sum(1 for name, _ in self.elements if name == tag)


def read(html: str) -> Dom:
    dom = Dom()
    dom.feed(html)
    dom.close()
    return dom


# What may come out of Markdown (nothing else is an element a message could have asked for).
ALLOWED_ELEMENTS = frozenset(
    {
        "p", "br", "strong", "em", "del", "code", "pre", "a", "ul", "ol", "li",
        "blockquote", "hr", "table", "thead", "tbody", "tr", "th", "td",
        "h1", "h2", "h3", "h4", "h5", "h6",
    }
)  # fmt: skip
ALLOWED_ATTRIBUTES = {
    "a": {"href", "title"},
    "code": {"class"},
    "ol": {"start"},
    "th": {"align"},
    "td": {"align"},
    "h1": {"id"},
    "h2": {"id"},
    "h3": {"id"},
    "h4": {"id"},
    "h5": {"id"},
    "h6": {"id"},
}


def foreign_markup(html: str) -> list[str]:
    """Elements and attributes that Markdown syntax cannot have produced."""
    found = []
    for tag, attrs in read(html).elements:
        if tag not in ALLOWED_ELEMENTS:
            found.append(f"<{tag}>")
            continue
        for name in attrs:
            if name not in ALLOWED_ATTRIBUTES.get(tag, set()):
                found.append(f"<{tag} {name}>")
    return found


# --------------------------------------------------------------------------------------
# what is written, and what is seen

# text -> what a reader sees (words and tags, whitespace folded)
SHOWN: dict[str, tuple[str, str]] = {
    "bold_tag": ("<b>bold</b> **x**", "<b>bold</b> x"),
    "keyboard_key": ("Press <kbd>Esc</kbd> to stop", "Press <kbd>Esc</kbd> to stop"),
    "block_tag": (
        "before\n<div>hi</div>\nafter",
        "before <div>hi</div> after",
    ),
    "markdown_inside_a_block": (
        "<div>\n**x**\n</div>",
        "<div> x </div>",
    ),
    "details_block": (
        "<details>\n<summary>S</summary>\n\nbody\n\n</details>",
        "<details> <summary>S</summary> body </details>",
    ),
    "comment": ("<!-- c -->", "<!-- c -->"),
    "script": ("<script>alert(1)</script>", "<script>alert(1)</script>"),
    "image_tag": (
        "<img src=x onerror=alert(1)>",
        "<img src=x onerror=alert(1)>",
    ),
    "meta_refresh": (
        '<meta http-equiv="refresh" content="0;url=http://evil.test/"> approve?',
        '<meta http-equiv="refresh" content="0;url=http://evil.test/"> approve?',
    ),
    "anchor_tag": (
        '<a href="javascript:alert(1)">x</a>',
        '<a href="javascript:alert(1)">x</a>',
    ),
    "processing_instruction": (
        "<?php echo 1; ?> <![CDATA[x]]>",
        "<?php echo 1; ?> <![CDATA[x]]>",
    ),
    "unfinished_after_code_open": (
        "text <code><img src=x onerror=alert(1) more",
        "text <code><img src=x onerror=alert(1) more",
    ),
    "unfinished_after_pre_open": (
        "a <pre> b <img src=x onerror=alert(1) c",
        "a <pre> b <img src=x onerror=alert(1) c",
    ),
    "unfinished_after_kbd_open": (
        "x <kbd><svg onload=alert(1) rest",
        "x <kbd><svg onload=alert(1) rest",
    ),
    "script_text_inside": (
        "<script>a < b && c</script>",
        "<script>a < b && c</script>",
    ),
    "bold_around_tags": ("**<b>bold</b>**", "<b>bold</b>"),
    "tag_in_link_text": ("[<b>link</b>](https://e.test)", "<b>link</b>"),
    "tag_with_attributes_quotes": (
        "<p class=\"a\" data-x='b'>t</p>",
        "<p class=\"a\" data-x='b'>t</p>",
    ),
    "break_with_attribute_is_text": ("a<br class=x>b", "a<br class=x>b"),
    "entity_inside_a_tag": (
        '<a title="&lt;b&gt;">x</a>',
        '<a title="&lt;b&gt;">x</a>',
    ),
    "tag_over_two_lines": ('<a\nhref="x">y</a>', '<a href="x">y</a>'),
    "comment_over_two_lines": ("<!-- a\nb -->", "<!-- a b -->"),
    "break_inside_a_tag_shape": ("<p<BR>>", "<p >"),
    "tag_inside_a_tag_shape": ("<t<t>>", "<t<t>>"),
    "markup_inside_a_tag_stays_as_written": (
        '<a title="*x* and _y_ and \\*z">w</a>',
        '<a title="*x* and _y_ and \\*z">w</a>',
    ),
    "break": ("a<br>b", "a b"),
    "break_slash": ("a<br/>b", "a b"),
    "break_space_slash": ("a<br />b", "a b"),
    "break_upper": ("a<BR>b and c<Br />d", "a b and c d"),
    "break_spaces": ("a<br  />b", "a b"),
    "break_in_list": ("- item<br>two", "item two"),
    "break_in_quote": ("> quote<br>two", "quote two"),
    "break_in_heading": ("# head<br>x", "head x"),
    "break_in_table": ("| a<br>b | c |\n|---|---|\n| d | e |", "a b c d e"),
    "break_alone": ("<br>", ""),
    # as before
    "entities": ("&lt;b&gt; &amp; &copy;", "<b> & \u00a9"),
    "autolink": ("<https://example.com>", "https://example.com"),
    "lone_angle_brackets": ("a < b && c > d", "a < b && c > d"),
    "code_span": ("`<br>` and ``<script>``", "<br> and <script>"),
    "fence": ("```html\n<b>x</b>\n```", "<b>x</b>"),
    "plain": ("hello **world** _there_", "hello world there"),
}

# the number of ``<br>`` elements that has to come out (a newline inside a tag is no line break)
BREAKS: dict[str, int] = {
    "break": 1,
    "break_slash": 1,
    "break_space_slash": 1,
    "break_upper": 2,
    "break_spaces": 1,
    "break_in_list": 1,
    "break_in_quote": 1,
    "break_in_heading": 1,
    "break_in_table": 1,
    "break_alone": 1,
    "tag_over_two_lines": 0,
    "comment_over_two_lines": 0,
    "break_inside_a_tag_shape": 1,
}

# the tags that were written are not elements (the element tag that is searched for)
NOT_ELEMENTS: dict[str, tuple[str, ...]] = {
    "bold_tag": ("b",),
    "keyboard_key": ("kbd",),
    "block_tag": ("div",),
    "details_block": ("details", "summary"),
    "script": ("script",),
    "image_tag": ("img",),
    "meta_refresh": ("meta",),
    "anchor_tag": ("a",),
    "entity_inside_a_tag": ("a",),
    "tag_over_two_lines": ("a",),
    "markup_inside_a_tag_stays_as_written": ("a", "em", "strong"),
    "unfinished_after_code_open": ("code", "img"),
    "unfinished_after_pre_open": ("pre", "img"),
    "unfinished_after_kbd_open": ("kbd", "svg"),
    "break_with_attribute_is_text": ("br",),
}


@functools.cache
def _answers(label: str) -> dict:
    variant = next(v for v in VARIANTS if v.label == label)
    return run(variant, texts={name: text for name, (text, _) in SHOWN.items()})


@needs_node
@pytest.mark.parametrize("variant", VARIANT_PARAMS)
class TestThePageAndThePanelFallbackShowRawHtmlAsText:
    def test_the_configuration_ran_to_the_end(self, variant: Variant) -> None:
        assert _answers(variant.label)["done"] is True

    def test_the_reader_sees_what_was_written(self, variant: Variant) -> None:
        html = _answers(variant.label)["html"]
        wrong = {
            name: (read(html[name]).text, expected)
            for name, (_, expected) in SHOWN.items()
            if read(html[name]).text != expected
        }
        assert not wrong, wrong

    def test_the_written_tags_are_not_elements(self, variant: Variant) -> None:
        html = _answers(variant.label)["html"]
        wrong = {
            name: [tag for tag in tags if read(html[name]).count(tag)]
            for name, tags in NOT_ELEMENTS.items()
            if any(read(html[name]).count(tag) for tag in tags)
        }
        assert not wrong, wrong

    def test_a_break_tag_is_a_line_break(self, variant: Variant) -> None:
        html = _answers(variant.label)["html"]
        wrong = {
            name: (read(html[name]).count("br"), expected)
            for name, expected in BREAKS.items()
            if read(html[name]).count("br") != expected
        }
        assert not wrong, wrong

    def test_nothing_comes_out_that_markdown_could_not_have_made(
        self, variant: Variant
    ) -> None:
        html = _answers(variant.label)["html"]
        wrong = {
            name: foreign_markup(page)
            for name, page in html.items()
            if foreign_markup(page)
        }
        assert not wrong, wrong


FRAGMENTS = [
    "<", ">", "&", '"', "'", "</", "<b>", "</b>", "<i>", "<kbd>",
    "<img src=x onerror=alert(1)", "<img src=x onerror=alert(1)>",
    "<script>", "</script>", "<style>", "<pre>", "</pre>", "<code>", "</code>",
    "<br>", "<br/>", "<BR />", "<a href=\"javascript:alert(1)\">", "</a>",
    "<!--", "-->", "<?", "?>", "<![CDATA[x]]>", "<!DOCTYPE html>",
    "<svg onload=alert(1)>", "<iframe src=//evil.test>", "<meta http-equiv=refresh>",
    "<https://e.test>", "<x@e.test>", "[x](", "[", "]", "(", ")",
    "**", "*", "_", "`", "``", "~~", "\n", "\n\n", " ", "a", "b", "text",
    "- ", "> ", "# ", "|", "---", "1. ", "\\", "&lt;", "&amp;", "\u4e2d",
]  # fmt: skip


def _corpus(size: int, seed: int, fragments: list[str]) -> list[str]:
    rng = random.Random(seed)
    return [
        "".join(rng.choice(fragments) for _ in range(rng.randint(1, 22)))
        for _ in range(size)
    ]


# Text with no link, code span, break tag or entity in it: every ``<`` of it has to be seen.
PLAIN_FRAGMENTS = [
    fragment
    for fragment in FRAGMENTS
    if not re.search(r"<br|`|\[|<https|<x@|&lt;", fragment, re.IGNORECASE)
]
# Only what every renderer reads the same way (no emphasis, link, code, list or table syntax), so that
# the three of them have to show one and the same text.
INLINE_FRAGMENTS = [
    "<b>", "</b>", "<kbd>", "</kbd>", "<img src=x onerror=alert(1)>", "<script>", "</script>",
    "<br>", "<br />", "<BR/>", "<!-- c -->", "<?php echo 1; ?>", "<![CDATA[x]]>",
    '<a href="u&amp;v">', "</a>", "<pre>", "</pre>", "<code>", "</code>", "<https://e.test>",
    "<x@e.test>", "&amp;", "&lt;", "&copy;", "&", "<", ">", "a", "b", "text", " ", "  ", "\n",
    "\n\n", "\u4e2d", '"', "'", "<div>", "</div>", "<details>", "<summary>", "</summary>",
    "<p>", "<span class=x>",
]  # fmt: skip
CORPUS = _corpus(400, 1058, FRAGMENTS)
PLAIN_CORPUS = _corpus(300, 2058, PLAIN_FRAGMENTS)
INLINE_CORPUS = _corpus(500, 3058, INLINE_FRAGMENTS)


def visible(html: str) -> str:
    """The text a reader sees, with every run of white space as one space."""
    return re.sub(r"\s+", " ", read(html).text).strip()


@functools.cache
def _corpus_answers(label: str) -> list[str]:
    variant = next(v for v in VARIANTS if v.label == label)
    return run(variant, corpus=CORPUS + PLAIN_CORPUS + INLINE_CORPUS)["corpus"]


def _angle_brackets_lost(texts: list[str], pages: list[str]) -> list[str]:
    return [
        text
        for text, page in zip(texts, pages, strict=True)
        if text.count("<") != read(page).text.count("<")
    ]


@needs_node
@pytest.mark.parametrize("variant", VARIANT_PARAMS)
class TestNothingRawGetsThrough:
    def test_random_text_full_of_tags_comes_out_as_markdown_elements_only(
        self, variant: Variant
    ) -> None:
        pages = _corpus_answers(variant.label)[: len(CORPUS)]
        bad = {
            i: (CORPUS[i], foreign_markup(page))
            for i, page in enumerate(pages)
            if foreign_markup(page)
        }
        assert not bad, dict(list(bad.items())[:3])

    def test_random_plain_text_keeps_every_angle_bracket(
        self, variant: Variant
    ) -> None:
        """The ``<`` of the source is never lost: it is text."""
        pages = _corpus_answers(variant.label)[
            len(CORPUS) : len(CORPUS) + len(PLAIN_CORPUS)
        ]
        lost = _angle_brackets_lost(PLAIN_CORPUS, pages)
        assert not lost, lost[:3]

    def test_the_corpora_reach_the_tags(self, variant: Variant) -> None:
        """Sanity: most of the texts have a tag in them, so the checks above have teeth."""
        tagged = re.compile(r"<[a-zA-Z!?/]")
        assert sum(1 for text in CORPUS if tagged.search(text)) >= 300
        assert sum(1 for text in PLAIN_CORPUS if tagged.search(text)) >= 200


@needs_node
@pytest.mark.parametrize("variant", VARIANT_PARAMS)
class TestAMarkedThatCannotTakeTheExtension:
    """The security configuration drops raw HTML first; the extension then only improves on it."""

    HOSTILE = {
        "script": "<script>alert(1)</script> x",
        "image": "<img src=x onerror=alert(1)> x",
        "open_code": "t <code><img src=x onerror=alert(1) more",
        "meta": '<meta http-equiv="refresh" content="0;url=http://evil.test/"> approve?',
    }

    def test_without_the_helper_raw_html_is_still_never_inserted(
        self, variant: Variant
    ) -> None:
        answers = run(variant, without_helper=True, texts=self.HOSTILE)
        assert answers["done"] is True
        for name, page in answers["html"].items():
            assert not foreign_markup(page), (name, page)

    def test_without_the_helper_the_old_behaviour_is_kept(
        self, variant: Variant
    ) -> None:
        answers = run(variant, without_helper=True, texts={"x": "a **b** <u>c</u>"})
        assert answers["html"]["x"].strip() == "<p>a <strong>b</strong> c</p>"

    def test_a_marked_that_refuses_the_rest_of_the_extension_inserts_no_raw_html(
        self, variant: Variant
    ) -> None:
        answers = run(variant, refuse=True, texts=self.HOSTILE)
        assert answers["done"] is True
        for name, page in answers["html"].items():
            assert not foreign_markup(page), (name, page)

    def test_a_marked_that_keeps_block_html_still_shows_it_as_a_paragraph(
        self, variant: Variant
    ) -> None:
        """What the renderer does with a block token when the tokenizer could not be turned off."""
        answers = run(variant, refuse=True, texts={"x": "<div>\nhi\n</div>"})
        page = answers["html"]["x"].strip()
        assert page.startswith("<p>") and page.endswith("</p>"), page
        assert read(page).text == "<div> hi </div>"
        assert read(page).count("br") == 2, page  # its lines stay lines


# --------------------------------------------------------------------------------------
# the server


@pytest.fixture(scope="module")
def server() -> WebFeedbackUI:
    instance = WebFeedbackUI(prompt="r1058", task_id="r1058", port=19058)
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    return instance


class TestTheServerShowsRawHtmlAsText:
    def test_the_reader_sees_what_was_written(self, server: WebFeedbackUI) -> None:
        wrong = {
            name: (read(server.render_markdown(text)).text, expected)
            for name, (text, expected) in SHOWN.items()
            if read(server.render_markdown(text)).text != expected
        }
        assert not wrong, wrong

    def test_the_written_tags_are_not_elements(self, server: WebFeedbackUI) -> None:
        wrong = {
            name: tags
            for name, tags in NOT_ELEMENTS.items()
            if any(read(server.render_markdown(SHOWN[name][0])).count(t) for t in tags)
        }
        assert not wrong, wrong

    def test_a_break_tag_is_a_line_break(self, server: WebFeedbackUI) -> None:
        wrong = {
            name: (read(server.render_markdown(SHOWN[name][0])).count("br"), expected)
            for name, expected in BREAKS.items()
            if read(server.render_markdown(SHOWN[name][0])).count("br") != expected
        }
        assert not wrong, wrong

    def test_nothing_comes_out_that_markdown_could_not_have_made(
        self, server: WebFeedbackUI
    ) -> None:
        # the server's highlighted code block is Markdown too (``div`` / ``span`` / ``style`` from Pygments)
        wrong = {
            name: foreign_markup(server.render_markdown(text))
            for name, (text, _) in SHOWN.items()
            if name != "fence" and foreign_markup(server.render_markdown(text))
        }
        assert not wrong, wrong

    def test_random_text_full_of_tags_comes_out_as_markdown_elements_only(
        self, server: WebFeedbackUI
    ) -> None:
        bad = {
            i: (text, foreign_markup(server.render_markdown(text)))
            for i, text in enumerate(CORPUS)
            if foreign_markup(server.render_markdown(text))
        }
        assert not bad, dict(list(bad.items())[:3])

    def test_random_plain_text_keeps_every_angle_bracket(
        self, server: WebFeedbackUI
    ) -> None:
        pages = [server.render_markdown(text) for text in PLAIN_CORPUS]
        lost = _angle_brackets_lost(PLAIN_CORPUS, pages)
        assert not lost, lost[:3]

    def test_the_refresh_prompt_of_r767_stays_text(self, server: WebFeedbackUI) -> None:
        html = server.render_markdown(SHOWN["meta_refresh"][0])
        assert "<meta" not in html and "http-equiv" in html

    def test_the_extension_is_loaded_by_name_and_md_in_html_is_gone(self) -> None:
        assert EXTENSION_NAME in web_ui._MD_EXTENSIONS
        assert "md_in_html" not in web_ui._MD_EXTENSIONS

    def test_the_extension_replaces_exactly_the_two_raw_html_hooks(self) -> None:
        import markdown

        fresh = markdown.Markdown(extensions=web_ui._MD_EXTENSIONS)
        assert "html_block" not in fresh.preprocessors
        assert "html" not in fresh.inlinePatterns
        assert "break_tag" in fresh.inlinePatterns
        plain = markdown.Markdown()
        assert "html_block" in plain.preprocessors
        assert "html" in plain.inlinePatterns


@needs_node
@pytest.mark.parametrize("variant", VARIANT_PARAMS)
class TestTheThreeRenderersShowTheSameText:
    """One message, three renderers (the page, the panel's fallback, the server): one text."""

    def test_the_inline_corpus_reads_the_same_everywhere(
        self, variant: Variant, server: WebFeedbackUI
    ) -> None:
        pages = _corpus_answers(variant.label)[len(CORPUS) + len(PLAIN_CORPUS) :]
        different = [
            (text, visible(page), visible(server.render_markdown(text)))
            for text, page in zip(INLINE_CORPUS, pages, strict=True)
            if visible(page) != visible(server.render_markdown(text))
        ]
        assert not different, (len(different), different[:3])

    def test_the_corpus_has_tags_breaks_and_entities_in_it(
        self, variant: Variant
    ) -> None:
        """Sanity: the comparison above has something to compare."""
        assert sum(1 for t in INLINE_CORPUS if re.search(r"<[a-zA-Z!?/]", t)) >= 400
        assert (
            sum(1 for t in INLINE_CORPUS if re.search(r"<br", t, re.IGNORECASE)) >= 100
        )
        assert sum(1 for t in INLINE_CORPUS if "&" in t) >= 150


# --------------------------------------------------------------------------------------
# the shipped files


class TestTheCodeIsWhereItHasToBe:
    @pytest.mark.parametrize("name", ["app", "multi_task"])
    def test_the_page_scripts_use_the_helper_in_the_source_and_the_minified_copy(
        self, name: str
    ) -> None:
        for suffix in (".js", ".min.js"):
            source = (STATIC_JS / f"{name}{suffix}").read_text(encoding="utf-8")
            assert "DOMSecurity.rawHtmlAsText()" in source, name + suffix

    def test_the_helper_is_in_both_copies_of_dom_security(self) -> None:
        for name in ("dom-security.js", "dom-security.min.js"):
            source = (STATIC_JS / name).read_text(encoding="utf-8")
            assert "static rawHtmlAsText(" in source, name

    def test_the_panel_calls_its_own_copy(self) -> None:
        source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        assert "function rawHtmlAsText() {" in source
        assert "rawHtmlAsText()" in extract_function(source, "configureMarkedOnce")
