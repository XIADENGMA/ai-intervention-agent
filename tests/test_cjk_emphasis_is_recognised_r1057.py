"""R1057: bold and italic work next to Chinese, Japanese and Korean text, on the page and in the panel's own renderer.

CommonMark lets a run of ``*`` close only when it is right-flanking, and a run that has punctuation on one side and a
letter on the other is flanking on one side only.  These languages put no spaces between words, so

    **说明：**内容            (a bold label ending in a full-width colon, then the text)
    这是**“重点”**内容         (bold in curly quotes inside a sentence)
    **이 용어(This term)**를    (Korean: a closing parenthesis, then a particle)

were never emphasis: the page printed the asterisks.  The VS Code panel does not have the problem, because the server
draws its HTML with Python-Markdown, which has no flanking rule; only its fallback renderer (``marked`` again) and the
page do.  The CJK-friendly amendment to CommonMark (commonmark-spec#650) lets a Han, Hiragana, Katakana, Hangul or
Bopomofo letter count as the other side of that punctuation, and that is what ``DOMSecurity.cjkFriendlyEmphasis``
(page, ``dom-security.js``) and the panel's copy of it (``webview-ui.js``) now do, as a ``marked`` extension that
builds on the ``emStrong(src, maskedSrc, prevChar)`` tokenizer.  Text that has no CJK letter next to a run of ``*``
goes to ``marked`` unchanged.

It also removes a freeze: ``marked`` looks for the closing run of every opener it cannot close, and unclosable runs
make that scan quadratic.  80,000 characters of ``。**中`` took 84 s and 50,000 characters of ``**说明：**内容`` 20 s
(before the fix); they take 40 ms and 16 ms.

Pattern: C + Node runtime (the real functions, extracted from the sources, run against the real ``marked`` files;
the panel's code runs on its bundled ``marked``, which is the page's ``marked`` since R1059).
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

from ai_intervention_agent.web_ui import WebFeedbackUI

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
PAGE_MARKED = STATIC_JS / "marked.js"
PANEL_MARKED = REPO_ROOT / "packages" / "vscode" / "marked.min.js"
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
TEMPLATE = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"

pytestmark = pytest.mark.skipif(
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
            # a panel without the extension still runs (and fails the checks), it does not
            # break the collection of this file
            extension = (
                extract_function(panel_source, "cjkFriendlyEmphasis")
                if "function cjkFriendlyEmphasis(" in panel_source
                else ""
            )
            self.source = (
                "let markedOptionsConfigured = false;\n"
                + extension
                + "\n"
                + extract_function(panel_source, "configureMarkedOnce")
            )
            self.call = "configureMarkedOnce();"
            self.done = "markedOptionsConfigured"
        else:
            assert page_file is not None
            self.source = extract_function(
                page_file.read_text(encoding="utf-8"), function
            )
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

function freshMarked() {
  const lib = vm.createContext({});
  vm.runInContext(fs.readFileSync(spec.marked, 'utf8'), lib);
  return lib.marked;
}

// the same marked, configured by the shipped code.  The exports of marked are getters without
// setters, so a marked that refuses tokenizers or has no Tokenizer class is a wrapper around it.
const base = freshMarked();
const marked = Object.create(base, {
  use: {
    enumerable: true,
    value: spec.refuseTokenizers
      ? (...args) => {
          if (args.some((arg) => arg && arg.tokenizer)) throw new Error('this marked takes no tokenizer');
          return base.use(...args);
        }
      : base.use,
  },
  Tokenizer: { enumerable: true, value: spec.noTokenizerClass ? undefined : base.Tokenizer },
});
const sandbox = vm.createContext({ marked, window: {}, console: quiet });
if (spec.domSecurity) vm.runInContext(fs.readFileSync(spec.domSecurity, 'utf8'), sandbox);
vm.runInContext(spec.source + '\n' + spec.call, sandbox);
const done = vm.runInContext(spec.done, sandbox);

// the baseline: marked with what the shipped code configures besides the extension (the page's helper that
// shows raw HTML as text, R1058, is there when the page's dom-security.js was loaded; the panel's fallback
// takes its own copy of it, which this harness does not extract)
const plain = freshMarked();
plain.use({
  renderer: { html() { return ''; } },
  walkTokens(token) { if (token.type === 'text' && token.escaped) token.escaped = false; },
});
plain.setOptions({ mangle: false, headerIds: false, breaks: true, gfm: true });
// (a marked that refuses tokenizers refuses that pack as well, as in the page)
const shownAsText = sandbox.window.DOMSecurity;
if (!spec.refuseTokenizers && shownAsText && typeof shownAsText.rawHtmlAsText === 'function') {
  plain.use(shownAsText.rawHtmlAsText());
}

const out = { done, friendly: {}, plain: {}, corpora: {}, timings: {} };
for (const [name, text] of Object.entries(spec.texts || {})) {
  out.friendly[name] = marked.parse(text);
  out.plain[name] = plain.parse(text);
}
for (const [name, list] of Object.entries(spec.corpora || {})) {
  out.corpora[name] = { friendly: list.map((t) => marked.parse(t)), plain: list.map((t) => plain.parse(t)) };
}
for (const [name, [unit, times]] of Object.entries(spec.timing || {})) {
  const text = unit.repeat(times);
  const started = process.hrtime.bigint();
  marked.parse(text);
  out.timings[name] = Number((process.hrtime.bigint() - started) / 1000000n);
}
process.stdout.write(JSON.stringify(out));
"""


def run(variant: Variant, **extra: object) -> dict:
    spec = {
        "marked": str(variant.marked),
        "domSecurity": str(variant.dom_security) if variant.dom_security else None,
        "source": variant.source,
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
# what is written, and what it must become

CASES: dict[str, tuple[str, str]] = {
    "full_width_colon": ("**说明：**内容", "<p><strong>说明：</strong>内容</p>"),
    "full_width_period": (
        "**这些星号不会被识别为强调标记，而是就这么原样显示出来。**都是因为这个句子。",
        "<p><strong>这些星号不会被识别为强调标记，而是就这么原样显示出来。</strong>都是因为这个句子。</p>",
    ),
    "japanese_question_mark": (
        "**この文を強調できますか？**残念ながらできません。",
        "<p><strong>この文を強調できますか？</strong>残念ながらできません。</p>",
    ),
    "korean_parenthesis": (
        "**이 용어(This term)**를 강조해 주세요.",
        "<p><strong>이 용어(This term)</strong>를 강조해 주세요.</p>",
    ),
    "code_span_inside": (
        "我可以强调**这个`code`**吗？",
        "<p>我可以强调<strong>这个<code>code</code></strong>吗？</p>",
    ),
    "opening_curly_quote": (
        "这是**“重点”**内容",
        "<p>这是<strong>“重点”</strong>内容</p>",
    ),
    "corner_brackets": (
        "**外层「内层」**文字",
        "<p><strong>外层「内层」</strong>文字</p>",
    ),
    "italic": ("*斜体：*内容", "<p><em>斜体：</em>内容</p>"),
    "bold_italic": (
        "***粗斜体。***内容",
        "<p><em><strong>粗斜体。</strong></em>内容</p>",
    ),
    "two_in_a_line": (
        "**说明：**内容 和 **另一个：**内容",
        "<p><strong>说明：</strong>内容 和 <strong>另一个：</strong>内容</p>",
    ),
    "after_a_closed_span": (
        "**强调**：**说明：**内容",
        "<p><strong>强调</strong>：<strong>说明：</strong>内容</p>",
    ),
    "astral_han_letter": (
        "\U00020bb7**“字”**内容",
        "<p>\U00020bb7<strong>“字”</strong>内容</p>",
    ),
    "symbol_before_closing": ("**加号+**内容", "<p><strong>加号+</strong>内容</p>"),
    "astral_symbol_before_closing": (
        "**说明\U0001f600**内容",
        "<p><strong>说明\U0001f600</strong>内容</p>",
    ),
    "astral_symbol_after_the_span": (
        "**说明：**内容 \U0001f600**文字**",
        "<p><strong>说明：</strong>内容 \U0001f600<strong>文字</strong></p>",
    ),
    "after_hiragana": ("**注意：**これは", "<p><strong>注意：</strong>これは</p>"),
    "after_katakana": ("**注意：**テスト", "<p><strong>注意：</strong>テスト</p>"),
    "after_hangul": ("**주의:**한국어", "<p><strong>주의:</strong>한국어</p>"),
    "after_bopomofo": ("**注意：**ㄅㄆㄇ", "<p><strong>注意：</strong>ㄅㄆㄇ</p>"),
    "after_prolonged_sound_mark": (
        "**注意：**ーテスト",
        "<p><strong>注意：</strong>ーテスト</p>",
    ),
    "before_hangul": (
        "한국**“중요”**입니다",
        "<p>한국<strong>“중요”</strong>입니다</p>",
    ),
    "before_katakana": (
        "テスト**「重要」**です",
        "<p>テスト<strong>「重要」</strong>です</p>",
    ),
    "before_prolonged_sound_mark": (
        "スー**「車」**です",
        "<p>スー<strong>「車」</strong>です</p>",
    ),
    "line_break_after": (
        "**说明：**内容\n第二行",
        "<p><strong>说明：</strong>内容<br>第二行</p>",
    ),
    "strikethrough_inside": (
        "**~~删除。~~**内容",
        "<p><strong><del>删除。</del></strong>内容</p>",
    ),
    "underscores_inside": (
        "**_强调。_**内容",
        "<p><strong><em>强调。</em></strong>内容</p>",
    ),
    "list_item": ("- **说明：**内容", "<li><strong>说明：</strong>内容</li>"),
    "blockquote": ("> **注意：**内容", "<strong>注意：</strong>内容</p>"),
    "table_cell": (
        "| a | b |\n|---|---|\n| **说明：**内容 | x |",
        "<td><strong>说明：</strong>内容</td>",
    ),
    "heading": ("## **标题：**正文", "<strong>标题：</strong>正文</h2>"),
}

# marked renders these as CommonMark says, with or without the extension
CONTROLS: dict[str, str] = {
    "spaced_stars": "2 * 3 * 4",
    "latin_quote_then_letter": "a **“quoted”**b",
    "plain_bold": "**bold**text",
    "list_marker": "* 中文 *",
    "space_after_closing": "**说明：** 内容",
    "underscore_emphasis": "_说明：_内容",
    "strikethrough": "~~删除。~~内容",
    "label_then_italic": "价格：*待定*",
    "emoji_before": "😀**内容**",
    "emoji_after": "**内容**😀",
    "intraword": "文**字**文",
    "underscores_after_cjk": "中文_“重点”_ 内容",
    "stars_with_spaces": "中文 ** 中文 **",
    "latin_with_cjk_far_away": "中文 a **“b”** c",
    "escaped_star": r"\*说明：\*内容",
    "code_span": "`**说明：**内容`",
    "fence": "```\n**说明：**内容\n```",
}


def _alphabet_ascii() -> list[str]:
    alphabet = [
        "*",
        "**",
        "***",
        "_",
        "~",
        "a",
        "b",
        " ",
        ".",
        ",",
        '"',
        "(",
        ")",
        "[",
        "]",
    ]
    alphabet += ["`", "\n", "x", "1", "-", "!", "<", ">", "😀", "🙂", "\\"]
    return alphabet


CJK_LETTERS = ["中", "文", "日", "本", "あ", "ア", "한", "국", "ー", "ㄅ", "\U00020bb7"]
CJK_PUNCTUATION = ["，", "。", "：", "“", "”", "「", "」", "（", "）", "！", "？"]


def _corpus(*, with_cjk: bool, seed: int, size: int) -> list[str]:
    rng = random.Random(seed)
    alphabet = _alphabet_ascii()
    if with_cjk:
        alphabet = alphabet + CJK_LETTERS + CJK_PUNCTUATION
    return [
        "".join(rng.choice(alphabet) for _ in range(rng.randint(1, 30)))
        for _ in range(size)
    ]


@functools.cache
def _answers(label: str) -> dict:
    variant = next(v for v in VARIANTS if v.label == label)
    texts = {name: text for name, (text, _) in CASES.items()}
    texts.update(CONTROLS)
    return run(
        variant,
        texts=texts,
        corpora={
            "ascii": _corpus(with_cjk=False, seed=1057, size=500),
            "cjk": _corpus(with_cjk=True, seed=2057, size=900),
        },
    )


def _delimiter_free_text(html: str) -> str:
    """The text of the output without tags and without the characters that are delimiters."""
    return re.sub(r"[*_~]", "", re.sub(r"<[^>]*>", "", html))


@pytest.mark.parametrize("variant", VARIANT_PARAMS)
class TestEmphasisNextToCjkText:
    def test_the_configuration_ran_to_the_end(self, variant: Variant) -> None:
        assert _answers(variant.label)["done"] is True

    def test_the_written_asterisks_are_emphasis(self, variant: Variant) -> None:
        out = _answers(variant.label)["friendly"]
        wrong = {
            name: out[name].strip()
            for name, (_, expected) in CASES.items()
            if expected not in out[name].strip()
        }
        assert not wrong, wrong

    def test_the_baseline_marked_prints_the_asterisks(self, variant: Variant) -> None:
        """The cases are real: only the strikethrough one already worked without the extension."""
        plain = _answers(variant.label)["plain"]
        already_right = [
            name
            for name, (_, expected) in CASES.items()
            if expected in plain[name].strip()
        ]
        assert already_right == ["strikethrough_inside"], already_right

    def test_text_that_commonmark_does_not_emphasise_stays_as_it_was(
        self, variant: Variant
    ) -> None:
        answers = _answers(variant.label)
        changed = [
            name
            for name in CONTROLS
            if answers["friendly"][name] != answers["plain"][name]
        ]
        assert not changed, changed

    def test_random_text_without_a_cjk_letter_is_rendered_as_before(
        self, variant: Variant
    ) -> None:
        corpus = _answers(variant.label)["corpora"]["ascii"]
        different = [
            i
            for i, (a, b) in enumerate(
                zip(corpus["friendly"], corpus["plain"], strict=True)
            )
            if a != b
        ]
        assert not different, different[:5]

    def test_random_text_with_cjk_letters_loses_no_character(
        self, variant: Variant
    ) -> None:
        corpus = _answers(variant.label)["corpora"]["cjk"]
        lost = [
            i
            for i, (a, b) in enumerate(
                zip(corpus["friendly"], corpus["plain"], strict=True)
            )
            if _delimiter_free_text(a) != _delimiter_free_text(b)
        ]
        assert not lost, lost[:5]

    def test_the_random_cjk_text_does_reach_the_new_code(
        self, variant: Variant
    ) -> None:
        """About one string in ten has a run of ``*`` next to a CJK letter, so the check above has teeth."""
        corpus = _answers(variant.label)["corpora"]["cjk"]
        changed = sum(
            1
            for a, b in zip(corpus["friendly"], corpus["plain"], strict=True)
            if a != b
        )
        assert changed >= 20, changed

    def test_raw_html_is_still_never_an_element(self, variant: Variant) -> None:
        # dropped in the panel's fallback here, shown as text on the page since R1058 (R1058 has the details)
        text = "内容<script>alert(1)</script><img src=x onerror=alert(1)>文字"
        html = run(variant, texts={"x": text})["friendly"]["x"]
        assert "<script" not in html and "<img" not in html

    def test_emphasis_beside_raw_html_is_still_emphasis(self, variant: Variant) -> None:
        text = "**说明：**内容<script>alert(1)</script><img src=x onerror=alert(1)>**注意：**文字"
        html = run(variant, texts={"x": text})["friendly"]["x"]
        assert "<script" not in html and "<img" not in html
        assert html.count("<strong>") == 2, html

    def test_a_line_break_is_still_a_line_break(self, variant: Variant) -> None:
        html = run(variant, texts={"x": "内容\n第二行"})["friendly"]["x"]
        assert "内容<br>第二行" in html

    def test_text_that_used_to_freeze_marked_is_now_quick(
        self, variant: Variant
    ) -> None:
        """Plain marked needs 13 s for the first of these (32,000 characters), 4 s for the second."""
        timings = run(
            variant,
            timing={
                "punctuation_stars_letter": ["。**中", 8000],
                "bold_labels": ["**说明：**内容 ", 2000],
                "letter_stars_punctuation": ["中**。", 8000],
            },
        )["timings"]
        assert all(ms < 1500 for ms in timings.values()), timings

    def test_a_marked_that_refuses_the_extension_keeps_its_security_configuration(
        self, variant: Variant
    ) -> None:
        answers = run(
            variant,
            refuseTokenizers=True,
            texts={
                "x": "**说明：**内容<script>alert(1)</script>\n第二行",
                "plain": "**bold** a\nb",
            },
        )
        assert answers["done"] is True
        html = answers["friendly"]["x"]
        assert "<script" not in html, (
            "the html() renderer of the security configuration is gone"
        )
        assert "<br>" in html, "breaks: true is gone"
        assert answers["friendly"]["plain"].count("<strong>") == 1
        # and what the extension would have fixed is what plain marked does
        assert answers["friendly"]["x"] == answers["plain"]["x"]

    def test_a_marked_without_a_tokenizer_class_renders_as_before(
        self, variant: Variant
    ) -> None:
        answers = run(
            variant,
            noTokenizerClass=True,
            texts={"x": "**说明：**内容", "y": "**bold** text"},
        )
        assert answers["done"] is True
        assert answers["friendly"] == answers["plain"]


# --------------------------------------------------------------------------------------
# the page, the panel's renderer and the server draw the same message the same way


class _Emphasised(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.depth = 0
        self.texts: list[str] = []

    def handle_starttag(self, tag: str, attrs: object) -> None:
        if tag in ("strong", "em"):
            self.depth += 1

    def handle_endtag(self, tag: str) -> None:
        if tag in ("strong", "em"):
            self.depth -= 1

    def handle_data(self, data: str) -> None:
        if self.depth > 0:
            self.texts.append(data)


def emphasised_texts(html: str) -> list[str]:
    parser = _Emphasised()
    parser.feed(html)
    return parser.texts


@pytest.fixture(scope="module")
def server() -> WebFeedbackUI:
    return WebFeedbackUI(prompt="r1057", task_id="r1057", port=19057)


class TestThePageAgreesWithTheServer:
    """What the panel normally shows is the server's Python-Markdown HTML."""

    def test_the_emphasised_words_are_the_same(self, server: WebFeedbackUI) -> None:
        page = _answers(VARIANTS[0].label)["friendly"]
        panel = _answers(VARIANTS[4].label)["friendly"]
        # underscores, strikethrough and block syntax are not what this is about
        names = [
            name
            for name in CASES
            if name not in {"strikethrough_inside", "underscores_inside", "table_cell"}
        ]
        disagree = {}
        for name in names:
            text = CASES[name][0]
            from_server = emphasised_texts(server.render_markdown(text))
            if (
                emphasised_texts(page[name]) != from_server
                or emphasised_texts(panel[name]) != from_server
            ):
                disagree[name] = (
                    emphasised_texts(page[name]),
                    emphasised_texts(panel[name]),
                    from_server,
                )
        assert not disagree, disagree


# --------------------------------------------------------------------------------------
# the shipped files and the page's script order


def _script_sources(template: str) -> list[str]:
    return re.findall(
        r"<script\b[^>]*?\bsrc=\"/static/js/([^\"?]+)", template, re.DOTALL
    )


class TestTheCodeIsWhereItHasToBe:
    def test_the_helper_is_loaded_before_the_scripts_that_configure_marked(
        self,
    ) -> None:
        order = _script_sources(TEMPLATE.read_text(encoding="utf-8"))
        assert order.index("marked.js") < order.index("dom-security.js")
        assert order.index("dom-security.js") < order.index("multi_task.js")
        assert order.index("dom-security.js") < order.index("app.js")

    @pytest.mark.parametrize(
        ("name", "needle"),
        [
            ("dom-security", "static cjkFriendlyEmphasis("),
            ("app", "DOMSecurity.cjkFriendlyEmphasis(marked)"),
            ("multi_task", "DOMSecurity.cjkFriendlyEmphasis(marked)"),
        ],
    )
    def test_the_minified_copies_carry_it(self, name: str, needle: str) -> None:
        assert needle in (STATIC_JS / f"{name}.min.js").read_text(encoding="utf-8")

    def test_the_panel_calls_its_own_copy(self) -> None:
        source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        # R1061 gave the function a limit on the work it lets marked do
        assert "function cjkFriendlyEmphasis(scanBudget = 10000000) {" in source
        assert "cjkFriendlyEmphasis()" in extract_function(
            source, "configureMarkedOnce"
        )
