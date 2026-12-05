"""The browser scripts keep what a run in Firefox needs, and what the K-02 line needs to read zero.

`tools/browser/run-all.sh --engines firefox` runs the same scripts that run in Chromium and WebKit. Four
places of the scripts exist for Firefox, and each one fails in a way that nobody sees at once:

- A console listener of its own brings back the place that Firefox writes after each line
  (`{file: "..." line: N}`) and the AudioContext warning of both pages, so a check that compares the
  consoles of the two pages stops matching, or matches on nothing.
- A `route.fetch()` forwards `Accept-Encoding` with zstd. Playwright 1.64 cannot unpack the answer.
- A `ClipboardEvent` made with `clipboardData` reaches the page with an empty `DataTransfer` in Firefox,
  so every paste check compares two empty pastes and passes.
- An `allowNoise` call without a reason, or a loose pattern, hides a console line in K-02 for no stated
  cause.

These tests read the scripts, and each rule has a sample that breaks it, so a change of the rule that stops
it from finding anything fails here. The README of the browser scripts keeps the table of what Firefox does.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BROWSER = ROOT / "tools" / "browser"
LIB = ROOT / "tools" / "ui-dev" / "lib.mjs"
README = BROWSER / "README.md"
RUN_ALL = BROWSER / "run-all.sh"
HARNESS = BROWSER / "k_matrix" / "harness.mjs"

HELPERS = (
    "captureConsole",
    "onConsole",
    "consoleEntry",
    "engineOf",
    "fetchReadable",
    "holdColorScheme",
    "allowNoise",
)


def _scripts() -> list[Path]:
    return sorted([*BROWSER.glob("*.mjs"), *BROWSER.glob("k_matrix/*.mjs")])


def raw_console_listeners(text: str) -> list[str]:
    """The lines that register a console listener on a page, in any quote style."""
    return [
        line.strip()
        for line in text.splitlines()
        if re.search(r"""\.on\(\s*["'`]console["'`]""", line)
    ]


def raw_route_fetches(text: str) -> list[str]:
    """The lines that call `route.fetch(` and not the helper `fetchReadable(route)`."""
    return [
        line.strip()
        for line in text.splitlines()
        if re.search(r"\broute\.fetch\(", line) and not line.lstrip().startswith("//")
    ]


def unshadowed_clipboard_events(text: str) -> list[int]:
    """The line numbers of each `new ClipboardEvent(` that is not followed by the shadow of the property."""
    lines = text.splitlines()
    missing = []
    for number, line in enumerate(lines, start=1):
        if "new ClipboardEvent(" not in line:
            continue
        after = "\n".join(lines[number : number + 4])
        if 'Object.defineProperty(event, "clipboardData"' not in after:
            missing.append(number)
    return missing


ALLOW_CALL = re.compile(r"\ballowNoise\(")
ALLOW_WELL_FORMED = re.compile(
    r"""\ballowNoise\(\s*
        (?:/(?:\\.|[^/\n\\])+/[a-z]*|[A-Za-z_][A-Za-z0-9_]*)   # a regular expression or a name
        \s*,\s*
        (?:"[^"\n]{20,}"|`[^`\n]{20,}`)                         # and a reason of some length
        \s*,?\s*\)""",
    re.VERBOSE,
)


def malformed_allow_calls(text: str) -> list[str]:
    """Each `allowNoise(` call that has no pattern followed by a reason of at least 20 characters."""
    bad = []
    for found in ALLOW_CALL.finditer(text):
        line_start = text.rfind("\n", 0, found.start()) + 1
        line = text[line_start : text.find("\n", found.start())]
        if line.lstrip().startswith(("//", "export function")):
            continue
        if not ALLOW_WELL_FORMED.match(text, found.start()):
            bad.append(text[found.start() : found.start() + 80].replace("\n", " "))
    return bad


# ---- the scripts ------------------------------------------------------------------------------


def test_no_script_registers_a_console_listener_of_its_own() -> None:
    found = {
        path.name: raw_console_listeners(path.read_text(encoding="utf-8"))
        for path in _scripts()
    }
    assert {name: lines for name, lines in found.items() if lines} == {}


def test_lib_has_one_console_listener_and_it_is_the_one_that_cuts_the_place() -> None:
    text = LIB.read_text(encoding="utf-8")
    assert len(raw_console_listeners(text)) == 1
    assert "consoleEntry(engine, message)" in text
    assert 'text.replace(PLACE, "]")' in text


def test_no_script_calls_route_fetch_and_the_helper_asks_for_gzip() -> None:
    found = {
        path.name: raw_route_fetches(path.read_text(encoding="utf-8"))
        for path in _scripts()
    }
    assert {name: lines for name, lines in found.items() if lines} == {}
    lib = LIB.read_text(encoding="utf-8")
    helper = re.search(r"export const fetchReadable = [^\n]*", lib)
    assert helper, "lib.mjs has no fetchReadable"
    assert '"accept-encoding": "gzip"' in helper[0]


def test_every_synthetic_paste_gives_the_event_the_data_that_the_test_made() -> None:
    found = {}
    for path in _scripts():
        missing = unshadowed_clipboard_events(path.read_text(encoding="utf-8"))
        if missing:
            found[path.name] = missing
    assert found == {}
    # The scripts that paste are the ones that have the constructor, so the rule is not empty.
    holders = [
        path.name
        for path in _scripts()
        if "new ClipboardEvent(" in path.read_text(encoding="utf-8")
    ]
    assert sorted(holders) == ["s6_images.mjs", "states.mjs"]


def test_every_allow_call_names_a_pattern_and_a_reason() -> None:
    found = {}
    total = 0
    for path in [*_scripts(), LIB]:
        text = path.read_text(encoding="utf-8")
        bad = malformed_allow_calls(text)
        total += len(ALLOW_CALL.findall(text))
        if bad:
            found[path.name] = bad
    assert found == {}
    assert total >= 35, total


def test_firefox_is_on_request_and_not_in_the_default_set() -> None:
    assert 'engines="chromium,webkit"' in RUN_ALL.read_text(encoding="utf-8")
    harness = HARNESS.read_text(encoding="utf-8")
    assert 'export const DEFAULT_ENGINES = ["chromium", "webkit"];' in harness
    assert 'export const ENGINES = ["chromium", "webkit", "firefox"];' in harness


# ---- the rules find what they are for -----------------------------------------------------------


def test_the_listener_rule_finds_each_quote_style() -> None:
    for line in (
        'page.on("console", (m) => seen.push(m));',
        "page.on('console', handler);",
        "page.on( `console`, handler );",
    ):
        assert raw_console_listeners(f"a\n  {line}\nb"), line
    assert (
        raw_console_listeners(
            'page.on("pageerror", handler);\nonConsole(page, handler);'
        )
        == []
    )


def test_the_fetch_rule_finds_a_route_fetch_and_lets_the_helper_and_a_comment_pass() -> (
    None
):
    assert raw_route_fetches("const response = await route.fetch();")
    assert raw_route_fetches("const response = await route.fetch({ headers });")
    assert raw_route_fetches("const response = await fetchReadable(route);") == []
    assert raw_route_fetches("// `route.fetch()` forwards zstd") == []


def test_the_paste_rule_finds_a_constructor_without_the_shadow() -> None:
    bare = 'const event = new ClipboardEvent("paste", { clipboardData: transfer });\ntarget.dispatchEvent(event);\n'
    shadowed = (
        'const event = new ClipboardEvent("paste", { clipboardData: transfer });\n'
        "// a comment\n"
        'if (event.clipboardData !== transfer) Object.defineProperty(event, "clipboardData", { value: transfer });\n'
        "target.dispatchEvent(event);\n"
    )
    assert unshadowed_clipboard_events(bare) == [1]
    assert unshadowed_clipboard_events(shadowed) == []
    far = (
        bare
        + "\n" * 6
        + 'Object.defineProperty(event, "clipboardData", { value: transfer });\n'
    )
    assert unshadowed_clipboard_events(far) == [1]


def test_the_allow_rule_finds_a_call_without_a_reason_or_with_a_short_one() -> None:
    good = 'allowNoise(/^Clipboard read failed: /, "the test makes the clipboard refuse on purpose");'
    named = (
        'allowNoise(FAILED_LOAD, "a section makes the server answer 500 on purpose");'
    )
    multi = 'allowNoise(\n  /a|b|net::ERR_/,\n  "the section cuts the file of the page code on purpose",\n);'
    template = "allowNoise(/status of 429/i, `the oracle limits ${ROUTE} and both pages ask for it`);"
    assert malformed_allow_calls("\n".join([good, named, multi, template])) == []
    assert malformed_allow_calls("allowNoise(/x/);")
    assert malformed_allow_calls('allowNoise(/x/, "short");')
    assert malformed_allow_calls('allowNoise(/x/, "");')
    assert malformed_allow_calls(
        'allowNoise("a string, not a pattern", "a reason that is long enough here");'
    )


# ---- the README ---------------------------------------------------------------------------------


def _firefox_section() -> str:
    text = README.read_text(encoding="utf-8")
    parts = text.split("\n## Firefox\n", 1)
    assert len(parts) == 2, "the README has no section 'Firefox'"
    return parts[1].split("\n## ", 1)[0]


def test_the_readme_has_a_firefox_section_with_the_commands_and_the_table() -> None:
    body = _firefox_section()
    for needle in (
        "tools/browser/run-all.sh --engines firefox",
        "--engines firefox --only k_matrix",
        "npx playwright install firefox",
        "| Place | What Firefox does | What the scripts do |",
        "tests/test_browser_scripts_firefox.py",
    ):
        assert needle in body, f"the Firefox section does not mention {needle!r}"


def test_the_helpers_that_the_ui_dev_readme_lists_exist_in_lib() -> None:
    lib = LIB.read_text(encoding="utf-8")
    readme = (ROOT / "tools" / "ui-dev" / "README.md").read_text(encoding="utf-8")
    for name in HELPERS:
        assert re.search(rf"export (?:async )?(?:function|const) {name}\b", lib), (
            f"lib.mjs does not export {name}"
        )
        assert f"`{name}(" in readme, f"tools/ui-dev/README.md does not list {name}"


def test_the_firefox_section_names_a_folder_of_evidence_that_exists() -> None:
    body = _firefox_section()
    named = re.search(r"`(docs/rust-rewrite/evidence/final/firefox/)`", body)
    assert named, "the Firefox section names no folder of evidence"
    assert (ROOT / named[1] / "README.md").is_file(), named[1]
