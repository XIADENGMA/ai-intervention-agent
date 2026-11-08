"""R1061: a message that Markdown cannot finish quickly no longer freezes the page or the panel.

``marked`` finds the end of ``*a``, ``_a`` or ``~~a`` by searching the rest of the paragraph for a closer, and it
does that again for every opener that finds none.  So a paragraph full of openers that cannot close (``*args``,
``_private``, ``~/path``, a list of globs, a pasted log) costs the square of its length:

    *a *a *a ...  (60,000 characters)      21 s        ~~a ~~a ...  (80,000 characters)      13 s
    x_y_z_x_y_z_  (150,000 characters)     12 s        100,000 asterisks, then a letter      26 s

and ``marked``'s text rule, which looks ahead over the run of letters, digits and ``.!#$%&'*+/=?_`{|}~-`` that follows
every character it takes, makes a long run of those that has ``*``, ``_`` or ``!`` in it quadratic as well, as does a
run of spaces (200,000 of them cost 16 s).  A model that loops can write any of these; the page and the panel stood
still while ``marked`` worked.  R892 guards the server's Python-Markdown with a size limit; a size limit cannot guard
``marked`` (a paragraph that costs a second is a few thousand characters long, and 48,000 characters of ordinary
Markdown take 9 ms), so the extension of R1057 (``DOMSecurity.cjkFriendlyEmphasis`` on the page, its copy in
``webview-ui.js`` in the panel) now bounds the work itself:

- every call that searches adds the length of what it searched to a count that starts again with every
  ``marked.parse``, and once the count passes ``scanBudget`` (10,000,000 characters, a third of a second) the ``*``,
  ``_`` and ``~`` in the rest of that text are plain characters;
- a space-free stretch of 1,024 characters or more of the text rule's run characters is taken whole as text;
- a run of 1,024 spaces or more is cut to 1,023.

Headings, lists, tables, links and code are untouched, and every ordinary text renders exactly as before.

Pattern: C + Node runtime (the real functions, extracted from the sources, run against the real ``marked`` files, each
pathological text in a worker that is stopped when it takes too long, so that a regression fails in seconds instead
of hanging the suite).
"""

from __future__ import annotations

import atexit
import functools
import html as html_lib
import json
import random
import re
import shutil
import subprocess
import tempfile
from collections.abc import Sequence
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
PAGE_MARKED = STATIC_JS / "marked.js"
PANEL_MARKED = REPO_ROOT / "packages" / "vscode" / "marked.min.js"
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
DOM_SECURITY = STATIC_JS / "dom-security.js"
DOM_SECURITY_MIN = STATIC_JS / "dom-security.min.js"

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

# the old code takes 12 to 26 s on every shape below; the new code 5 to 350 ms
LIMIT_MS = 5000
WORKER_LIMIT_MS = 15000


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
    """One place that carries the extension, with the ``marked`` it runs on."""

    def __init__(
        self,
        label: str,
        marked: Path,
        *,
        dom_security: Path | None = None,
        page_file: Path | None = None,
        function: str = "",
        panel: bool = False,
    ) -> None:
        # page_file and function: where the shipped configuration lives (shipped mode)
        # dom_security or panel: where the extension itself lives (direct mode)
        self.label = label
        self.marked = marked
        self.dom_security = dom_security
        self.panel_source = ""
        self.source = ""
        self.call = ""
        if panel:
            source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
            self.panel_source = extract_function(source, "cjkFriendlyEmphasis")
            self.source = (
                "let markedOptionsConfigured = false;\n"
                + self.panel_source
                + "\n"
                + extract_function(source, "configureMarkedOnce")
            )
            self.call = "configureMarkedOnce();"
        elif page_file is not None:
            self.source = extract_function(
                page_file.read_text(encoding="utf-8"), function
            )
            self.call = f"{function}();"

    def spec(self, mode: str, jobs: list[dict], **extra: object) -> dict:
        return {
            "mode": mode,
            "marked": str(self.marked),
            "domSecurity": str(self.dom_security) if self.dom_security else None,
            "panelSource": self.panel_source,
            "source": self.source,
            "call": self.call,
            "budget": None,
            "jobs": jobs,
            **extra,
        }

    def __repr__(self) -> str:
        return self.label


# every place that configures the shipped renderer
APP = Variant(
    "app.js",
    PAGE_MARKED,
    dom_security=DOM_SECURITY,
    page_file=STATIC_JS / "app.js",
    function="configureMarkedSecurity",
)
APP_MIN = Variant(
    "app.min.js",
    PAGE_MARKED,
    dom_security=DOM_SECURITY_MIN,
    page_file=STATIC_JS / "app.min.js",
    function="configureMarkedSecurity",
)
MULTI = Variant(
    "multi_task.js",
    PAGE_MARKED,
    dom_security=DOM_SECURITY,
    page_file=STATIC_JS / "multi_task.js",
    function="configureMarkedSecurityOnce",
)
MULTI_MIN = Variant(
    "multi_task.min.js",
    PAGE_MARKED,
    dom_security=DOM_SECURITY_MIN,
    page_file=STATIC_JS / "multi_task.min.js",
    function="configureMarkedSecurityOnce",
)
PANEL = Variant("panel", PANEL_MARKED, panel=True)

# the whole set on the page's source, its minified copy and the panel; two shapes on the other call sites
FULL_VARIANTS = [APP, APP_MIN, PANEL]
SMOKE_VARIANTS = [MULTI, MULTI_MIN]
# the extension itself, with a budget of the test's choosing: the page's two copies and the panel's
DIRECT_VARIANTS = [
    Variant("dom-security.js", PAGE_MARKED, dom_security=DOM_SECURITY),
    Variant("dom-security.min.js", PAGE_MARKED, dom_security=DOM_SECURITY_MIN),
    PANEL,
]


def params(variants: list[Variant]) -> list:
    return [pytest.param(v, id=v.label) for v in variants]


HARNESS = r"""
const { Worker, isMainThread, workerData, parentPort } = require('worker_threads');
const vm = require('vm');
const fs = require('fs');
const quiet = { warn() {}, error() {}, log() {}, debug() {}, info() {} };

function build(spec) {
  const lib = vm.createContext({});
  vm.runInContext(fs.readFileSync(spec.marked, 'utf8'), lib);
  const base = lib.marked;
  // The exports of marked are getters without setters: a marked without a Hooks class, or whose
  // Tokenizer has no del, is a wrapper around the real one.
  const overrides = {};
  if (spec.noHooks) overrides.Hooks = { enumerable: true, value: undefined };
  if (spec.noDel) {
    class WithoutDel extends base.Tokenizer {}
    Object.defineProperty(WithoutDel.prototype, 'del', { value: undefined });
    overrides.Tokenizer = { enumerable: true, value: WithoutDel };
  }
  const marked = Object.keys(overrides).length ? Object.create(base, overrides) : base;
  if (spec.mode === 'shipped') {
    const sandbox = vm.createContext({ marked, window: {}, console: quiet });
    if (spec.domSecurity) vm.runInContext(fs.readFileSync(spec.domSecurity, 'utf8'), sandbox);
    vm.runInContext(spec.source + '\n' + spec.call, sandbox);
    return marked;
  }
  marked.setOptions({ breaks: true, gfm: true });
  if (spec.extension !== false) {
    const budget = spec.budget === null ? undefined : spec.budget;
    let extension;
    if (spec.domSecurity) {
      const sandbox = vm.createContext({ marked, window: {}, console: quiet });
      vm.runInContext(fs.readFileSync(spec.domSecurity, 'utf8'), sandbox);
      extension = sandbox.window.DOMSecurity.cjkFriendlyEmphasis(marked, budget);
    } else {
      const sandbox = vm.createContext({ marked, console: quiet });
      const argument = budget === undefined ? '' : String(budget);
      vm.runInContext(spec.panelSource + '\nthis.__extension = cjkFriendlyEmphasis(' + argument + ')', sandbox);
      extension = sandbox.__extension;
    }
    if (extension) marked.use(extension);
  }
  return marked;
}

function texts(job) {
  if (!job.generate) return job.texts;
  const [prefix, unit, times, suffix] = job.generate;
  return [prefix + unit.repeat(times) + suffix];
}

function execute(spec, job) {
  const marked = build(spec);
  const plain = job.compare ? build({ ...spec, extension: false }) : null;
  const list = texts(job);
  const started = process.hrtime.bigint();
  const html = list.map((text) => marked.parse(text));
  const ms = Number((process.hrtime.bigint() - started) / 1000000n);
  return { ms, html, plain: plain ? list.map((text) => plain.parse(text)) : null };
}

if (isMainThread) {
  const spec = JSON.parse(fs.readFileSync(0, 'utf8'));
  (async () => {
    const results = {};
    for (const job of spec.jobs) {
      if (job.timeoutMs) {
        results[job.name] = await new Promise((resolve) => {
          const worker = new Worker(__filename, { workerData: { spec, job } });
          const timer = setTimeout(() => {
            worker.terminate();
            resolve({ timeout: true });
          }, job.timeoutMs);
          worker.on('message', (message) => {
            clearTimeout(timer);
            resolve(message);
          });
          worker.on('error', (error) => {
            clearTimeout(timer);
            resolve({ error: String(error && error.message) });
          });
        });
        // the rest would only wait for the same limit
        if (results[job.name].timeout) break;
      } else {
        try {
          results[job.name] = execute(spec, job);
        } catch (error) {
          results[job.name] = { error: String(error && error.message) };
        }
      }
    }
    process.stdout.write(JSON.stringify(results));
  })();
} else {
  const { spec, job } = workerData;
  try {
    parentPort.postMessage(execute(spec, job));
  } catch (error) {
    parentPort.postMessage({ error: String(error && error.message) });
  }
}
"""

_TEMP = tempfile.TemporaryDirectory(prefix="aiia-r1061-")
atexit.register(_TEMP.cleanup)
_HARNESS_FILE = Path(_TEMP.name) / "harness.js"
_HARNESS_FILE.write_text(HARNESS, encoding="utf-8")


def run_jobs(spec: dict) -> dict:
    try:
        done = subprocess.run(
            ["node", str(_HARNESS_FILE)],
            input=json.dumps(spec),
            capture_output=True,
            text=True,
            timeout=300,
            check=False,
        )
    except subprocess.TimeoutExpired:
        pytest.fail("the renderer did not finish within 300 s")
    assert done.returncode == 0, done.stderr
    return json.loads(done.stdout)


def render(
    variant: Variant,
    texts: Sequence[str],
    *,
    compare: bool = False,
    **spec_extra: object,
) -> dict:
    """Render ``texts`` in one marked, with the extension and a budget of the test's choosing."""
    spec = variant.spec(
        "direct",
        [{"name": "render", "texts": list(texts), "compare": compare}],
        **spec_extra,
    )
    result = run_jobs(spec)["render"]
    assert "error" not in result, result
    return result


def visible(markup: str) -> str:
    return html_lib.unescape(re.sub(r"<[^>]+>", "", markup)).strip()


def shortened(text: str) -> str:
    """The text as the extension hands it to marked: runs of 1,024 spaces or more are cut to 1,023."""
    return re.sub(" {1024,}", " " * 1023, text)


# --------------------------------------------------------------------------------------
# the shapes that took seconds or minutes: (name, prefix, unit, times, suffix)

SHAPES: list[tuple[str, str, str, int, str]] = [
    ("star_a", "", "*a ", 20000, ""),
    ("underscore_a", "", "_a ", 20000, ""),
    ("double_tilde_a", "", "~~a ", 20000, ""),
    ("tilde_a", "", "~a ", 20000, ""),
    ("double_star_a", "", "**a ", 15000, ""),
    ("mixed_delimiters", "", "*_~a ", 20000, ""),
    ("star_paren_a", "", "*(a ", 15000, ""),
    ("globs", "", " *.py", 16000, ""),
    ("home_paths", "", " ~/x", 20000, ""),
    ("intraword_stars", "", "a*b*c*", 50000, ""),
    ("snake_case_blob", "", "x_y_z_", 25000, ""),
    ("mixed_blob", "", "!*!_", 100000, ""),
    ("asterisks_then_a_letter", "", "*", 100000, "a"),
    ("a_letter_then_asterisks", "a", "*", 150000, ""),
    ("underscores_between_letters", "a", "_", 100000, "b"),
    ("exclamation_marks", "a", "!", 150000, ""),
    ("spaces", "a ", " ", 200000, " b"),
]
# in ``*_~a *_~a`` the second underscore closes the first
CAN_PAIR = {"mixed_delimiters"}
SHAPE_PARAMS = [pytest.param(shape, id=shape[0]) for shape in SHAPES]
SMOKE_NAMES = {"star_a", "double_tilde_a"}
SMOKE_SHAPES = [
    pytest.param(shape, id=shape[0]) for shape in SHAPES if shape[0] in SMOKE_NAMES
]


def shape_text(shape: tuple[str, str, str, int, str]) -> str:
    _name, prefix, unit, times, suffix = shape
    return prefix + unit * times + suffix


@functools.cache
def shipped(label: str) -> dict:
    """The shapes through the renderer a variant configures, one process per variant."""
    variant = {v.label: v for v in FULL_VARIANTS + SMOKE_VARIANTS}[label]
    smoke = variant in SMOKE_VARIANTS
    jobs = [
        {
            "name": shape[0],
            "generate": [shape[1], shape[2], shape[3], shape[4]],
            "texts": None,
            "timeoutMs": WORKER_LIMIT_MS,
        }
        for shape in SHAPES
        if not smoke or shape[0] in SMOKE_NAMES
    ]
    return run_jobs(variant.spec("shipped", jobs))


def outcome(label: str, name: str) -> dict:
    result = shipped(label).get(name)
    if result is None:
        pytest.fail(f"{label}: stopped before {name} (an earlier text took too long)")
    assert "error" not in result, result
    assert not result.get("timeout"), (
        f"{label}: {name} was still running after {WORKER_LIMIT_MS} ms"
    )
    return result


class TestPathologicalTextsDoNotFreezeTheShippedRenderer:
    @pytest.mark.parametrize("variant", params(FULL_VARIANTS))
    @pytest.mark.parametrize("shape", SHAPE_PARAMS)
    def test_it_finishes_quickly(self, variant: Variant, shape: tuple) -> None:
        result = outcome(variant.label, shape[0])
        assert result["ms"] < LIMIT_MS, f"{variant.label}: {shape[0]} {result['ms']} ms"

    @pytest.mark.parametrize("variant", params(FULL_VARIANTS))
    @pytest.mark.parametrize("shape", SHAPE_PARAMS)
    def test_the_text_is_shown_as_written(self, variant: Variant, shape: tuple) -> None:
        shown = visible(outcome(variant.label, shape[0])["html"][0])
        written = shortened(shape_text(shape)).strip()
        if shape[0] in CAN_PAIR:
            # a few pairs close before the count runs out; no other character is lost
            shown, written = (re.sub(r"[*_~]", "", text) for text in (shown, written))
        # nothing else in these texts can close, so every delimiter must be on the screen, in order
        assert shown == written

    @pytest.mark.parametrize("variant", params(SMOKE_VARIANTS))
    @pytest.mark.parametrize("shape", SMOKE_SHAPES)
    def test_the_other_call_sites_are_bounded_too(
        self, variant: Variant, shape: tuple
    ) -> None:
        result = outcome(variant.label, shape[0])
        assert result["ms"] < LIMIT_MS, f"{variant.label}: {shape[0]} {result['ms']} ms"
        assert visible(result["html"][0]) == shape_text(shape).strip()


# --------------------------------------------------------------------------------------
# what the count does, with budgets small enough to see it


class TestTheCount:
    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_emphasis_before_the_budget_is_spent_is_kept(
        self, variant: Variant
    ) -> None:
        text = "**one** " + "*a " * 300 + "**two**"
        html = render(variant, [text], budget=300)["html"][0]
        assert html.startswith("<p><strong>one</strong> *a *a ")

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_after_that_the_delimiters_are_plain_and_the_rest_is_markdown(
        self, variant: Variant
    ) -> None:
        text = (
            "**one** "
            + "*a " * 300
            + "**two**\n\n# Heading\n\n- item **x**\n\n`code` and [link](https://example.com)"
        )
        html = render(variant, [text], budget=300)["html"][0]
        assert "**two**</p>" in html
        assert "<h1>Heading</h1>" in html
        assert "<li>item **x**</li>" in html
        assert "<code>code</code>" in html
        assert '<a href="https://example.com">link</a>' in html

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_every_parse_starts_with_a_full_budget(self, variant: Variant) -> None:
        spent = "*a " * 300
        fresh = "**fresh** and *em* and ~~del~~"
        html = render(variant, [spent, fresh, spent, fresh], budget=300)["html"]
        for result in (html[1], html[3]):
            assert result == (
                "<p><strong>fresh</strong> and <em>em</em> and <del>del</del></p>\n"
            )

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_strikethrough_is_counted_too(self, variant: Variant) -> None:
        html = render(variant, ["~~a~~ ~~b~~ ~~c~~ ~~d~~"], budget=5)["html"][0]
        assert html == "<p><del>a</del> ~~b~~ ~~c~~ ~~d~~</p>\n"

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_underscores_are_counted_too(self, variant: Variant) -> None:
        html = render(variant, ["_a_ _b_ _c_ _d_"], budget=5)["html"][0]
        assert html == "<p><em>a</em> <em>b</em> _c_ _d_</p>\n"

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_the_same_text_gives_the_same_page_every_time(
        self, variant: Variant
    ) -> None:
        # a count of characters, not of time: the same text gives the same page on any machine
        text = "x " + "*a " * 400 + "**late**"
        first, second = render(variant, [text, text], budget=2000)["html"]
        assert first == second
        assert first.endswith("**late**</p>\n")

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_words_that_open_nothing_are_not_counted(self, variant: Variant) -> None:
        # marked stops at once on all of these (snake_case, ``a*(b)``, a delimiter between spaces,
        # three tildes in front of a letter): they must not use up the count that is there for the calls that search
        text = (
            "snake_case_name " * 20000
            + "f(a*(b)) " * 5000
            + "2 * 3 _ 4 ~ 5 " * 5000
            + "a ~~~b " * 5000
            + "**bold**"
        )
        html = render(variant, [text], budget=300000)["html"][0]
        assert html.endswith("<strong>bold</strong></p>\n")

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_a_marked_without_hooks_is_not_counted(self, variant: Variant) -> None:
        # nothing would reset a count there, so there is none: emphasis never runs out
        text = "**a** *b* ~~c~~ " + "*x " * 20
        result = render(variant, [text], compare=True, budget=0, noHooks=True)
        assert result["html"] == result["plain"]
        assert result["html"][0].startswith(
            "<p><strong>a</strong> <em>b</em> <del>c</del> *x "
        )

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_a_marked_without_del_still_counts_emphasis(self, variant: Variant) -> None:
        html = render(variant, ["*a* *b* *c* *d*"], budget=5, noDel=True)["html"][0]
        assert html == "<p><em>a</em> <em>b</em> *c* *d*</p>\n"

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_text_below_the_budget_renders_as_marked_alone_renders_it(
        self, variant: Variant
    ) -> None:
        rng = random.Random(1061)
        alphabets = [
            ["*", "_", "~", "a", "b", " ", "\n", "(", ")", ".", ",", "!", "[", "]", "`"],
            ["**", "__", "~~", "*", "_", "~", "x", "y", " ", "/", ".", "-", "&", ";", "#"],
            ["*", "*", "_", "a", "é", "ß", " ", " ", "\u00a0", "\U0001f600", ">", "<", "|"],
        ]  # fmt: skip
        texts = []
        for index in range(600):
            alphabet = alphabets[index % len(alphabets)]
            texts.append(
                "".join(rng.choice(alphabet) for _ in range(rng.randint(1, 70)))
            )
        result = render(variant, texts, compare=True)
        different = [
            (text, mine, theirs)
            for text, mine, theirs in zip(
                texts, result["html"], result["plain"], strict=True
            )
            if mine != theirs
        ]
        assert not different, different[:3]


# --------------------------------------------------------------------------------------
# the two rules about long runs, and the margin real documents have


class TestLongRuns:
    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_a_stretch_of_1023_keeps_its_emphasis_and_1024_is_text(
        self, variant: Variant
    ) -> None:
        below = "a" * 500 + "*b*" + "c" * 520
        at_the_limit = "a" * 500 + "*b*" + "c" * 521
        assert (len(below), len(at_the_limit)) == (1023, 1024)
        html = render(variant, [below, at_the_limit])["html"]
        assert "<em>b</em>" in html[0]
        assert "<em>" not in html[1]
        assert visible(html[1]) == at_the_limit

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_a_space_ends_the_stretch(self, variant: Variant) -> None:
        # words of 600 characters with spaces between them are sentences, not a blob
        text = " ".join(["a" * 300 + "*b*" + "c" * 300] * 5)
        html = render(variant, [text])["html"][0]
        assert html.count("<em>b</em>") == 5

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_a_long_run_is_taken_from_where_it_starts(self, variant: Variant) -> None:
        # words around a run of 1,800 characters: everything comes out once, in order, and the
        # Markdown on either side of the run is still Markdown
        run = "x_y_z_" * 300
        html = render(variant, [f"**a** hello {run} world *b*"])["html"][0]
        assert html == f"<p><strong>a</strong> hello {run} world <em>b</em></p>\n"

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_spaces_below_1024_are_untouched_and_more_are_cut_to_1023(
        self, variant: Variant
    ) -> None:
        texts = [f"a{' ' * count}b" for count in (1022, 1023, 1024, 5000)]
        html = render(variant, texts, compare=True)
        assert html["html"][0] == html["plain"][0]
        assert html["html"][1] == html["plain"][1]
        assert html["html"][2] == html["html"][3] == html["html"][1]
        assert html["html"][0] != html["html"][1]

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_a_long_run_of_spaces_between_paragraphs_does_not_change_them(
        self, variant: Variant
    ) -> None:
        text = "first **one**" + " " * 3000 + "\n\nsecond *two*"
        html = render(variant, [text])["html"][0]
        assert "<strong>one</strong>" in html
        assert "<p>second <em>two</em></p>" in html

    @pytest.mark.parametrize("variant", params(DIRECT_VARIANTS))
    def test_the_documents_of_this_repository_are_far_below_the_limit(
        self, variant: Variant
    ) -> None:
        documents = [REPO_ROOT / "README.md", REPO_ROOT / "README.zh-CN.md"]
        documents += sorted((REPO_ROOT / "docs").glob("*.md"))
        documents += [REPO_ROOT / "CHANGELOG.md"]
        texts = [path.read_text(encoding="utf-8") for path in documents]
        # a tenth of the default gives the same pages as a count nothing reaches
        tight = render(variant, texts, budget=1000000)["html"]
        unlimited = render(variant, texts, budget=10**15)["html"]
        assert tight == unlimited, [
            path.name
            for path, mine, theirs in zip(documents, tight, unlimited, strict=True)
            if mine != theirs
        ]


# --------------------------------------------------------------------------------------
# page and panel carry the same code


class TestTheCodeIsWhereItHasToBe:
    def test_the_page_and_the_panel_have_the_same_limits(self) -> None:
        page = DOM_SECURITY.read_text(encoding="utf-8")
        panel = WEBVIEW_UI_JS.read_text(encoding="utf-8")
        assert "static cjkFriendlyEmphasis(marked, scanBudget = 10000000)" in page
        assert "function cjkFriendlyEmphasis(scanBudget = 10000000)" in panel
        for source in (page, panel):
            assert "const longRun = 1024" in source
            assert "preprocess(markdown)" in source
            assert "spent = 0" in source
            assert "tokenizer.del = function" in source
            assert "tokenizer.inlineText = function" in source

    def test_both_copies_make_the_same_decisions(self) -> None:
        def body(source: str, start: str) -> str:
            begin = source.index(start)
            return source[begin : source.index("return extension", begin)]

        page = body(DOM_SECURITY.read_text(encoding="utf-8"), "let spent = 0")
        panel = body(WEBVIEW_UI_JS.read_text(encoding="utf-8"), "let spent = 0")

        def code(text: str) -> str:
            # without the comments and the layout, the two are the same program
            text = re.sub(r"//[^\n]*", "", text)
            return re.sub(r"[\s,]+", "", text)

        assert code(page) == code(panel)

    def test_the_minified_copy_carries_it(self) -> None:
        minified = DOM_SECURITY_MIN.read_text(encoding="utf-8")
        for needle in (
            "scanBudget=10000000",
            "longRun=1024",
            "preprocess(markdown)",
            "tokenizer.del=function",
            "tokenizer.inlineText=function",
        ):
            assert needle in minified, needle
