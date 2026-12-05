"""The browser scripts keep what a run in Firefox needs, and what the K-02 line needs to read zero.

`tools/browser/run-all.sh --engines firefox` runs the same scripts that run in Chromium and WebKit. Six
places of the scripts exist for Firefox or for K-02, and each one fails in a way that nobody sees at once:

- A console listener of its own brings back the place that Firefox writes after each line
  (`{file: "..." line: N}`) and the AudioContext warning of both pages, so a check that compares the
  consoles of the two pages stops matching, or matches on nothing.
- A `route.fetch()` forwards `Accept-Encoding` with zstd. Playwright 1.64 cannot unpack the answer.
- A `ClipboardEvent` made with `clipboardData` reaches the page with an empty `DataTransfer` in Firefox,
  so every paste check compares two empty pastes and passes.
- An allowance of K-02 (`allowNoise`, `allowNoiseIn`, `explainNoise`) without a reason, with a loose
  pattern, or called in a form that these rules cannot read, hides a console line for no stated cause.
  A line of a failed request is allowed only with its status or error and its route (`@ <path>`), so
  the failure of another request stays a finding.
- A page that a script opens without `openPage` or `trackPage` is not in K-02 at all.
- A script whose own default engine set holds Firefox runs it where nobody asked for it.
- A Firefox that does not get `network.http.network-changed.timeout` loses a quiet event stream to every network
  change that the host reports (a DHCP lease that macOS publishes again, about every half hour on a laptop). Firefox
  closes the stream five seconds later and writes an error to the console that K-02 counts. `loadPlaywright()` gives
  every Firefox the preference, so a script that gets Playwright another way, or sets the preference itself, brings
  the cut back.

These tests read the scripts, and each rule has samples that break it, in the forms that a change is
likely to take (a call split over lines, an alias, a `.call`, a comment that quotes the safe form), so a
change of the rule that stops it from finding anything fails here. The README of the browser scripts keeps
the table of what Firefox does.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BROWSER = ROOT / "tools" / "browser"
UI_DEV = ROOT / "tools" / "ui-dev"
LIB = UI_DEV / "lib.mjs"
README = BROWSER / "README.md"
RUN_ALL = BROWSER / "run-all.sh"
HARNESS = BROWSER / "k_matrix" / "harness.mjs"

HELPERS = (
    "loadPlaywright",
    "captureConsole",
    "onConsole",
    "consoleEntry",
    "engineOf",
    "fetchReadable",
    "holdColorScheme",
    "allowNoise",
    "allowNoiseIn",
    "explainNoise",
    "noiseText",
    "trackPage",
)


def _scripts() -> list[Path]:
    return sorted([*BROWSER.glob("*.mjs"), *BROWSER.glob("k_matrix/*.mjs")])


def _line_at(text: str, position: int) -> str:
    """The line of `text` that holds `position`, stripped."""
    start = text.rfind("\n", 0, position) + 1
    end = text.find("\n", position)
    return text[start : len(text) if end == -1 else end].strip()


def _is_comment(line: str) -> bool:
    return line.lstrip().startswith(("//", "/*", "*"))


def _after_a_line_comment(text: str, position: int) -> bool:
    """True when a `//` comment starts earlier on the line of `position`."""
    start = text.rfind("\n", 0, position) + 1
    return "//" in text[start:position]


# ---- console listeners ------------------------------------------------------------------------

_EVENT_METHODS = r"(?:on|once|addListener|prependListener)"
CONSOLE_LISTENER = re.compile(
    rf"""(?:\.\s*{_EVENT_METHODS}|\[\s*["'`]{_EVENT_METHODS}["'`]\s*\])\s*\(\s*["'`]console["'`]"""
)


def raw_console_listeners(text: str) -> list[str]:
    """The registrations of a console listener, in any quote style, with the call split over lines, or as
    `once`, `addListener` and `prependListener`. The line of each is returned."""
    return [
        _line_at(text, found.start())
        for found in CONSOLE_LISTENER.finditer(text)
        if not _is_comment(_line_at(text, found.start()))
    ]


# ---- fetch ------------------------------------------------------------------------------------

MEMBER_FETCH = re.compile(r"""\.\s*fetch\b|\[\s*["'`]fetch["'`]\s*\]""")
PAGE_SIDE = re.compile(r"(?:window|globalThis|self)\s*$")


def member_fetches(text: str) -> list[str]:
    """Each place that reaches a `fetch` as a member of something: `route.fetch(`, `r.fetch(`, a call over two
    lines, `const f = route.fetch;`, `route["fetch"](`. The plain `fetch(` of Node is no member and passes, and
    so does the `fetch` of the page itself (`window.fetch`, `globalThis.fetch`), which code that runs in the
    page patches or binds."""
    return [
        _line_at(text, found.start())
        for found in MEMBER_FETCH.finditer(text)
        if not _is_comment(_line_at(text, found.start()))
        and not _after_a_line_comment(text, found.start())
        and not PAGE_SIDE.search(text[: found.start()])
    ]


# ---- ClipboardEvent ---------------------------------------------------------------------------

CLIPBOARD_EVENT = re.compile(
    r"new\s+(?:(?:window|globalThis|self)\s*\.\s*)?ClipboardEvent\s*\("
)


def unshadowed_clipboard_events(text: str) -> list[int]:
    """The line numbers of each `new ClipboardEvent(` that is not followed, within four lines of code, by
    `Object.defineProperty(<the variable that holds the event>, "clipboardData", ...)`. A comment does not
    count, and the variable must be the one that holds the event."""
    lines = text.splitlines()
    missing = []
    for found in CLIPBOARD_EVENT.finditer(text):
        number = text.count("\n", 0, found.start()) + 1
        if _is_comment(lines[number - 1]) or _after_a_line_comment(text, found.start()):
            continue
        line_start = text.rfind("\n", 0, found.start()) + 1
        holder = re.match(
            r"\s*(?:const|let|var)\s+(\w+)\s*=\s*$", text[line_start : found.start()]
        )
        code = [line for line in lines[number : number + 4] if not _is_comment(line)]
        shadow = (
            re.compile(
                rf"""Object\.defineProperty\(\s*{re.escape(holder[1])}\s*,\s*["'`]clipboardData["'`]"""
            )
            if holder
            else None
        )
        if shadow is None or not any(shadow.search(line) for line in code):
            missing.append(number)
    return missing


# ---- the allowances of K-02 -------------------------------------------------------------------

ALLOW_NAMES = ("allowNoise", "allowNoiseIn", "explainNoise")
NAME = r"[A-Za-z_][A-Za-z0-9_]*"
LOGS = rf"{NAME}(?:\.{NAME})*"  # the logs of a page: `logs` or `opened.logs`
REGEX_LITERAL = r"/(?:\\.|\[(?:\\.|[^\]\\\n])*\]|[^/\n\\\[])+/[a-z]*"
PATTERN = rf"(?:{REGEX_LITERAL}|{NAME})"
REASON = r"""(?:"[^"\n]{20,}"|`[^`\n]{20,}`)"""
SHAPES = {
    "allowNoise": re.compile(
        rf"allowNoise\(\s*(?P<pattern>{PATTERN})\s*,\s*{REASON}\s*,?\s*\)"
    ),
    "allowNoiseIn": re.compile(
        rf"allowNoiseIn\(\s*{LOGS}\s*,\s*(?P<pattern>{PATTERN})\s*,\s*{REASON}\s*,?\s*\)"
    ),
    "explainNoise": re.compile(rf"explainNoise\(\s*{REASON}\s*,\s*{NAME}\s*,?\s*\)"),
}
# The shortest alternative of a pattern needs this many literal characters. The pattern of a call that
# covers every page of the script is held to more than one that covers a single page.
MIN_LITERAL = {"allowNoise": 12, "allowNoiseIn": 8}
IMPORT_STATEMENT = re.compile(r"import\s*\{[^}]*\}\s*from\s*[\"'][^\"']+[\"']")
NAMED = re.compile(rf"\b({'|'.join(ALLOW_NAMES)})\b")


def _alternatives(source: str) -> list[str]:
    """The alternatives of a regular expression at its top level."""
    parts, depth, current, index = [], 0, "", 0
    while index < len(source):
        char = source[index]
        if char == "\\":
            current += source[index : index + 2]
            index += 2
            continue
        if char == "[":
            end = index + 1
            while end < len(source) and source[end] != "]":
                end += 2 if source[end] == "\\" else 1
            current += source[index : end + 1]
            index = end + 1
            continue
        if char == "(":
            depth += 1
        elif char == ")":
            depth -= 1
        if char == "|" and depth == 0:
            parts.append(current)
            current = ""
        else:
            current += char
        index += 1
    parts.append(current)
    return parts


def literal_length(alternative: str) -> int:
    """How many characters of an alternative are text: a class, a quantifier, an anchor, a group mark and
    a dot count for nothing, and an escaped punctuation mark counts for one."""
    text = re.sub(r"\[(?:\\.|[^\]\\])*\]", "", alternative)
    text = re.sub(r"\{\d+(?:,\d*)?\}", "", text)
    text = re.sub(r"\(\?(?:[:=!]|<[=!])", "(", text)
    length, index = 0, 0
    while index < len(text):
        char = text[index]
        if char == "\\":
            if index + 1 < len(text) and text[index + 1] not in "dDwWsSbBnrtfv0":
                length += 1
            index += 2
            continue
        if char not in "^$.*+?()[]{}|":
            length += 1
        index += 1
    return length


def shortest_literal(source: str) -> int:
    return min(literal_length(part) for part in _alternatives(source))


# K-02 matches an allowance against the text of a console entry, and for the line of a failed request
# against `<text> @ <route>`, where the route is the path and query of the request (`noiseText` of
# `lib.mjs`). A pattern that is about a failed request names the route that the test makes fail.
REQUEST_LINE = re.compile(r"Failed to load resource|net::ERR_|status of ")
ROUTE_TEXT = 5


def request_problems(source: str) -> list[str]:
    """What is wrong with a pattern that is about the line of a failed request: it must start at the line,
    end at the route, and have exactly one ` @ ` with a route of some text behind it."""
    if not REQUEST_LINE.search(source):
        return []
    problems = []
    if not source.startswith("^Failed to load resource: "):
        problems.append("does not start with ^Failed to load resource: ")
    if source.count(" @ ") != 1:
        problems.append("does not have exactly one ` @ ` that opens the route")
    elif literal_length(source.partition(" @ ")[2]) < ROUTE_TEXT:
        problems.append(f"names a route of fewer than {ROUTE_TEXT} characters of text")
    if not source.endswith("$"):
        problems.append("does not end at the route with $")
    return problems


def _regex_sources(literal: str) -> str:
    return literal[1 : literal.rindex("/")]


def _resolve(name: str, *texts: str) -> list[str]:
    """The regular expression sources that a name stands for: a constant, a list of them, or the variable of a
    loop over such a list. An empty list means that the name could not be read."""
    for text in texts:
        found = re.search(rf"\bconst\s+{name}\s*=\s*({REGEX_LITERAL})\s*;", text)
        if found:
            return [_regex_sources(found[1])]
        looped = re.search(rf"for\s*\(\s*const\s+{name}\s+of\s+({NAME})\s*\)", text)
        if looped:
            listed = re.search(
                rf"\bconst\s+{looped[1]}\s*=\s*\[(.*?)\]\s*;", text, re.DOTALL
            )
            if listed:
                return [
                    _regex_sources(item[0])
                    for item in re.finditer(REGEX_LITERAL, listed[1])
                ]
    return []


def allowance_problems(text: str, lib: str = "") -> list[str]:
    """What is wrong with the allowances in `text`: a use that is not a plain call, a call that has no pattern
    and reason of the right shape, a reason of fewer than 20 characters, or a pattern that is too loose."""
    problems = []
    imports = [(m.start(), m.end()) for m in IMPORT_STATEMENT.finditer(text)]
    for found in NAMED.finditer(text):
        name, start = found[1], found.start()
        line = _line_at(text, start)
        if (
            _is_comment(line)
            or _after_a_line_comment(text, start)
            or any(a <= start < b for a, b in imports)
            or re.match(r"export\s+function\s", line)
        ):
            continue
        shape = SHAPES[name].match(text, start)
        if shape is None:
            problems.append(
                f"{name}: not a plain call of the right shape: {text[start : start + 80]!r}"
            )
            continue
        if name == "explainNoise":
            continue
        pattern = shape["pattern"]
        if pattern.startswith("/"):
            sources = [_regex_sources(pattern)]
        else:
            sources = _resolve(pattern, text, lib)
            if not sources:
                problems.append(f"{name}: cannot read the pattern {pattern!r}")
                continue
        for source in sources:
            if shortest_literal(source) < MIN_LITERAL[name]:
                problems.append(
                    f"{name}: the pattern /{source}/ has an alternative with fewer than {MIN_LITERAL[name]} characters of text"
                )
            problems.extend(
                f"{name}: the pattern /{source}/ {why}"
                for why in request_problems(source)
            )
    return problems


def allowance_uses(text: str) -> int:
    return sum(
        1
        for found in NAMED.finditer(text)
        if not _is_comment(_line_at(text, found.start()))
        and not _after_a_line_comment(text, found.start())
        and not re.match(r"export\s+function\s", _line_at(text, found.start()))
        and not any(
            a <= found.start() < b
            for a, b in ((m.start(), m.end()) for m in IMPORT_STATEMENT.finditer(text))
        )
    )


# ---- the pages that a script opens ------------------------------------------------------------

# A page that a script opens with `context.newPage()` is in K-02 only when the script hands it to
# `trackPage` (or the call is inside `openPage`). This table has each direct call, by file, and what the
# pages are. A new call needs a line here, which is the moment to ask whether K-02 must read the page.
DIRECT_NEW_PAGES = {
    "g_page_a.mjs": 1,  # openOld: the old page
    "g_page_b.mjs": 1,  # openOld
    "g_page_c.mjs": 1,  # openOld
    "s1_foundation.mjs": 1,  # collectOldPage: the old page
    "s1b_server.mjs": 1,  # the offline page of the Rust server, handed to trackPage
    "s2_live.mjs": 3,  # two observers on /api/health, and the pair of the reload test (the Rust page is tracked)
    "s4_submit.mjs": 1,  # openOld
    "s5_composer.mjs": 1,  # openOld
    "s6_images.mjs": 2,  # a blank page for fixtures, and openOld
    "s7_render.mjs": 1,  # openOld
    "s8_notify.mjs": 1,  # openOld
    "s9_settings.mjs": 3,  # openOld, the ?lang= pages (tracked), and a blank page for layouts
    "s10_theme.mjs": 2,  # openOld, and a blank page
    "s12_pages.mjs": 2,  # the offline, sign-in and not-found pages, compared with the old page by J-03
    "k_matrix/harness.mjs": 1,  # the matrix has its own console cells
    "k_matrix/perf.mjs": 1,
    "k_matrix/selftest.mjs": 1,
}
NEW_PAGE = re.compile(r"\.newPage\(\)")


def direct_new_pages(text: str) -> int:
    return sum(
        1
        for found in NEW_PAGE.finditer(text)
        if not _is_comment(_line_at(text, found.start()))
        and not _after_a_line_comment(text, found.start())
    )


# ---- how a script gets Playwright and its Firefox preferences ---------------------------------------

PLAYWRIGHT_IMPORT = re.compile(
    r"""(?:\b(?:require|import)\s*\(\s*|\bfrom\s+|\bimport\s+)["'`](?:playwright|playwright-core|@playwright/test)["'`]"""
)
CREATE_REQUIRE = re.compile(r"\bcreateRequire\b")
OWN_FIREFOX_PREFS = re.compile(r"firefoxUserPrefs|network-changed")


def _code_matches(text: str, pattern: re.Pattern[str]) -> list[str]:
    "The lines of `text` where `pattern` matches outside a comment."
    return [
        _line_at(text, found.start())
        for found in pattern.finditer(text)
        if not _is_comment(_line_at(text, found.start()))
        and not _after_a_line_comment(text, found.start())
    ]


def playwright_without_the_loader(text: str) -> list[str]:
    """Each place that gets the Playwright package without `loadPlaywright()`: a `require`, a dynamic `import()`
    or an `import ... from` of `playwright`, `playwright-core` or `@playwright/test`, or a `createRequire`."""
    return _code_matches(text, PLAYWRIGHT_IMPORT) + _code_matches(text, CREATE_REQUIRE)


def own_firefox_preferences(text: str) -> list[str]:
    "Each place that sets a Firefox preference of its own, or names the preference of the network change."
    return _code_matches(text, OWN_FIREFOX_PREFS)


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


def test_no_script_reaches_a_fetch_as_a_member_and_the_helper_asks_for_gzip() -> None:
    found = {
        path.name: member_fetches(path.read_text(encoding="utf-8"))
        for path in _scripts()
    }
    assert {name: lines for name, lines in found.items() if lines} == {}
    lib = LIB.read_text(encoding="utf-8")
    helper = re.search(r"export const fetchReadable = [^\n]*", lib)
    assert helper, "lib.mjs has no fetchReadable"
    assert '"accept-encoding": "gzip"' in helper[0]
    # The helper is the one member fetch of the lib.
    assert member_fetches(lib) == [helper[0].strip()]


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
        if CLIPBOARD_EVENT.search(path.read_text(encoding="utf-8"))
    ]
    assert sorted(holders) == ["s6_images.mjs", "states.mjs"]


def test_every_allowance_has_a_plain_call_a_reason_and_a_pattern_that_is_not_loose() -> (
    None
):
    lib = LIB.read_text(encoding="utf-8")
    found = {}
    total = 0
    for path in [*_scripts(), LIB]:
        text = path.read_text(encoding="utf-8")
        bad = allowance_problems(text, lib)
        total += allowance_uses(text)
        if bad:
            found[path.name] = bad
    assert found == {}
    assert total >= 35, total


def test_the_failed_load_pattern_names_the_line_of_the_engine() -> None:
    lib = LIB.read_text(encoding="utf-8")
    assert "export const FAILED_LOAD = /^Failed to load resource: /;" in lib


def test_k02_matches_a_failed_request_with_its_route() -> None:
    """The rule for the patterns (a route behind ` @ `) means something only while K-02 builds that text."""
    lib = LIB.read_text(encoding="utf-8")
    # The entry gets the route of the request that failed, from the location of the console message.
    assert "const address = message.location().url;" in lib
    assert (
        "if (address && FAILED_LOAD.test(text)) ROUTES.set(entry, routeOf(address));"
        in lib
    )
    # The text that an allowance is matched against.
    assert "export function noiseText(entry) {" in lib
    assert (
        "return route === undefined ? entry.text : `${entry.text} @ ${route}`;" in lib
    )
    assert lib.count("const text = noiseText(entry);") == 1
    assert "ALLOWED_NOISE.find((item) => item.pattern.test(text))" in lib
    assert "(logs.allowed || []).find((item) => item.pattern.test(text))" in lib
    # What the log prints, so that a reader sees the route of each allowed and each refused line.
    assert lib.count("${entry.type}: ${noiseText(entry)}") == 2
    # The entry keeps the text of the engine, so that a check that compares two pages reads the same.
    assert "const entry = { type: message.type(), text };" in lib


def test_k02_bounds_each_line_that_it_leaves_out() -> None:
    """A line that K-02 leaves out has a bound, and the exit of the process checks the bound."""
    lib = LIB.read_text(encoding="utf-8")
    block = re.search(r"const LEFT_OUT = \[(.*?)\n\];", lib, re.DOTALL)
    assert block, "lib.mjs has no LEFT_OUT"
    items = re.findall(r"  \{\n(.*?)\n  \},", block[1], re.DOTALL)
    assert len(items) == 2, items
    audio = next(item for item in items if "AudioContext" in item)
    layout = next(item for item in items if "Layout was forced" in item)
    # No Rust page prints more of the AudioContext line than the other pages do.
    assert "max: Infinity," in audio and "parity: true," in audio
    # The layout line has a count for a run, and a line beyond it is a finding.
    assert "max: 3," in layout and "parity" not in layout
    assert "left.count < left.max" in lib
    # The exit looks at the bound before it prints the lines, and a breach is a warning.
    assert "const bound = item.parity ? Math.max(1, ...kinds.other) : null;" in lib
    assert re.search(
        r"if \(bound !== null && most > bound\) \{\n\s+warnings \+= 1;\n\s+bump\(groups, ",
        lib,
    )
    assert lib.index("leftOut.push") < lib.index("K-02 not allowed x")


def test_every_firefox_of_the_tests_gets_the_network_change_preference() -> None:
    """`loadPlaywright()` adds `FIREFOX_PREFS` to each launch of Firefox, once, and a value in the call wins."""
    lib = LIB.read_text(encoding="utf-8")
    block = re.search(
        r"export const FIREFOX_PREFS = Object\.freeze\(\{(.*?)\}\);", lib, re.DOTALL
    )
    assert block, "lib.mjs has no frozen FIREFOX_PREFS"
    # One preference, and 600 seconds is the most that Firefox takes.
    assert re.findall(r'"([^"]+)":\s*([^,\n]+),', block[1]) == [
        ("network.http.network-changed.timeout", "600")
    ]
    loader = re.search(
        r"export function loadPlaywright\(\) \{.*?\n\}\n", lib, re.DOTALL
    )
    assert loader, "lib.mjs has no loadPlaywright"
    for needle in (
        "const { firefox } = playwright;",
        "if (!firefox.launch.addsFirefoxPrefs) {",
        "const launch = firefox.launch.bind(firefox);",
        "firefox.launch = (options = {}) => launch({ ...options, firefoxUserPrefs: { ...FIREFOX_PREFS, ...options.firefoxUserPrefs } });",
        "firefox.launch.addsFirefoxPrefs = true;",
        "return playwright;",
    ):
        assert needle in loader[0], needle
    # The wrapper is made before the package is handed out.
    assert loader[0].index("firefox.launch.addsFirefoxPrefs = true;") < loader[0].index(
        "return playwright;"
    )


def test_no_script_gets_playwright_without_the_loader() -> None:
    found = {}
    for path in [*_scripts(), *sorted(UI_DEV.glob("*.mjs"))]:
        if path == LIB:
            continue
        lines = playwright_without_the_loader(path.read_text(encoding="utf-8"))
        if lines:
            found[str(path.relative_to(ROOT))] = lines
    assert found == {}
    # The lib itself gets the package once, and `createRequire` is how.
    lib = LIB.read_text(encoding="utf-8")
    assert len(_code_matches(lib, CREATE_REQUIRE)) == 2  # the import and the call
    assert 'createRequire(path.join(dir, "package.json"))("playwright")' in lib


def test_no_script_sets_a_firefox_preference_of_its_own() -> None:
    found = {}
    for path in _scripts():
        lines = own_firefox_preferences(path.read_text(encoding="utf-8"))
        if lines:
            found[str(path.relative_to(ROOT))] = lines
    assert found == {}


def test_s10_explains_a_429_line_only_for_the_route_that_the_oracle_limits() -> None:
    text = (BROWSER / "s10_theme.mjs").read_text(encoding="utf-8")
    assert 'const LIMITED_ROUTE = "/api/get-feedback-prompts";' in text
    assert "/status of 429/i.test(entry.text) && onLimitedRoute(entry)" in text
    assert (
        'const onLimitedRoute = (entry) => (noiseText(entry).split(" @ ")[1] || "").split("?")[0] === LIMITED_ROUTE;'
        in text
    )


def test_s9_allows_the_lines_of_the_fault_flows_on_the_page_of_a_fault_flow_only() -> (
    None
):
    text = (BROWSER / "s9_settings.mjs").read_text(encoding="utf-8")
    assert (
        'if (kind === "new" && setup.canned) for (const pattern of FAULT_LINES) allowNoiseIn(opened.logs, pattern, '
        in text
    )
    # No fault label is allowed for the whole script.
    listed = re.search(r"const FAULT_LINES = \[(.*?)\];", text, re.DOTALL)
    assert listed, "s9_settings.mjs has no FAULT_LINES"
    labels = [item[0] for item in re.finditer(REGEX_LITERAL, listed[1])]
    assert len(labels) == 12, labels
    for label in labels:
        assert f"allowNoise({label}" not in text, label


def test_every_page_that_a_script_opens_directly_is_listed() -> None:
    found = {}
    for path in _scripts():
        count = direct_new_pages(path.read_text(encoding="utf-8"))
        key = str(path.relative_to(BROWSER)).replace("\\", "/")
        if count:
            found[key] = count
    assert found == DIRECT_NEW_PAGES


def test_a_page_of_the_rust_server_that_a_script_opens_directly_is_tracked() -> None:
    needles = {
        "s1b_server.mjs": "trackPage(page, { rust: true });",
        "s2_live.mjs": 'if (site === "fresh") trackPage(page, { rust: true });',
        "s9_settings.mjs": "trackPage(other);",
    }
    for name, needle in needles.items():
        assert needle in (BROWSER / name).read_text(encoding="utf-8"), name


def test_firefox_is_on_request_and_not_in_the_default_set() -> None:
    assert 'engines="chromium,webkit"' in RUN_ALL.read_text(encoding="utf-8")
    harness = HARNESS.read_text(encoding="utf-8")
    assert 'export const DEFAULT_ENGINES = ["chromium", "webkit"];' in harness
    assert 'export const ENGINES = ["chromium", "webkit", "firefox"];' in harness
    default = re.compile(
        r"""option\(\s*["'](?:--)?engine["']\s*,\s*["']([^"']*)["']\s*\)"""
    )
    found = {}
    for path in sorted(BROWSER.glob("*.mjs")):
        if path.name == "k_matrix.mjs":
            continue
        found[path.name] = default.findall(path.read_text(encoding="utf-8"))
    assert {
        name: values for name, values in found.items() if values != ["chromium,webkit"]
    } == {}
    assert len(found) == 17, sorted(found)


# ---- the rules find what they are for -----------------------------------------------------------


def test_the_loader_rule_finds_each_form_and_lets_a_comment_pass() -> None:
    for text in (
        'const { firefox } = require("playwright");',
        "const pw = require('playwright');",
        "const pw = require( `playwright-core` );",
        'import { firefox } from "playwright";',
        "import { firefox } from 'playwright-core';",
        'import { test } from "@playwright/test";',
        'const pw = await import("playwright");',
        'const pw = await import(\n  "playwright-core",\n);',
        'import "playwright";',
        "import { createRequire } from 'node:module';\nconst r = createRequire(import.meta.url);",
        "const require = createRequire(import.meta.url);",
    ):
        assert playwright_without_the_loader(text), text
    for text in (
        '// const { firefox } = require("playwright");',
        'const loaded = loadPlaywright(); // not require("playwright")',
        ' * import { firefox } from "playwright";',
        "const { chromium } = loadPlaywright();",
        'import { loadPlaywright } from "../ui-dev/lib.mjs";',
    ):
        assert playwright_without_the_loader(text) == [], text


def test_the_preference_rule_finds_each_form_and_lets_a_comment_pass() -> None:
    for text in (
        'await playwright.firefox.launch({ firefoxUserPrefs: { "a.b": 1 } });',
        "const options = { firefoxUserPrefs };",
        'const prefs = { "network.http.network-changed.timeout": 5 };',
        "const key = 'network.http.network-changed.timeout';",
        "launch({\n  firefoxUserPrefs: {},\n});",
        'const name = "network.http.network-changed.timeout";',
    ):
        assert own_firefox_preferences(text), text
    for text in (
        "// firefoxUserPrefs: the loader adds the preference",
        "const launched = await playwright.firefox.launch(); // no firefoxUserPrefs here",
        " * network.http.network-changed.timeout is 600 in lib.mjs",
        "const browser = await playwright[engine].launch();",
    ):
        assert own_firefox_preferences(text) == [], text


def test_the_listener_rule_finds_each_form() -> None:
    for text in (
        'page.on("console", (m) => seen.push(m));',
        "page.on('console', handler);",
        "page.on( `console`, handler );",
        'page.on(\n  "console",\n  handler,\n);',
        'page.once("console", handler);',
        'page.addListener("console", handler);',
        'page.prependListener("console", handler);',
        'page["on"]("console", handler);',
        'context.on("console", handler);',
        'page\n  .on("console", handler);',
    ):
        assert raw_console_listeners(f"a\n  {text}\nb"), text
    assert (
        raw_console_listeners(
            'page.on("pageerror", handler);\nonConsole(page, handler);\n// page.on("console", handler)\n'
        )
        == []
    )


def test_the_fetch_rule_finds_each_form_and_lets_the_helper_and_a_comment_pass() -> (
    None
):
    for text in (
        "const response = await route.fetch();",
        "const response = await route.fetch({ headers });",
        "const response = await r.fetch();",
        "const response = await route .fetch();",
        "const response = await route\n  .fetch();",
        "const rf2 = route.fetch; await rf2.call(route);",
        'const response = await route["fetch"]();',
        "const response = await page.request.fetch(url);",
        "const w = window; await w.fetch(url);",
        "const response = await window.route.fetch();",
    ):
        assert member_fetches(text), text
    for text in (
        "const nativeFetch = window.fetch;",
        "const send = window.fetch.bind(window);",
        "globalThis.fetch = (input, init) => nativeFetch(input, init);",
        'const nativeFetch = self["fetch"];',
        "const response = await fetchReadable(route);",
        "const answer = await fetch(`${base}/api/tasks`);",
        "// `route.fetch()` forwards zstd",
        " * route.fetch() is not called here",
        "go(); // route.fetch() would forward zstd",
    ):
        assert member_fetches(text) == [], text


def test_the_paste_rule_finds_a_constructor_without_the_right_shadow() -> None:
    shadow = 'if (event.clipboardData !== transfer) Object.defineProperty(event, "clipboardData", { value: transfer });\n'
    bare = 'const event = new ClipboardEvent("paste", { clipboardData: transfer });\ntarget.dispatchEvent(event);\n'
    good = (
        'const event = new ClipboardEvent("paste", { clipboardData: transfer });\n'
        "// a comment\n" + shadow + "target.dispatchEvent(event);\n"
    )
    assert unshadowed_clipboard_events(bare) == [1]
    assert unshadowed_clipboard_events(good) == []
    far = bare + "\n" * 6 + shadow
    assert unshadowed_clipboard_events(far) == [1]
    # a comment that quotes the shadow
    quoted = (
        bare + '// Object.defineProperty(event, "clipboardData", { value: transfer })\n'
    )
    assert unshadowed_clipboard_events(quoted) == [1]
    # the shadow of another variable
    other = (
        'const ev = new ClipboardEvent("paste", { clipboardData: transfer });\n'
        + shadow
    )
    assert unshadowed_clipboard_events(other) == [1]
    # the constructor by another spelling
    for spelling in (
        "new window.ClipboardEvent(",
        "new   ClipboardEvent(",
        "new\n  ClipboardEvent(",
    ):
        text = f'const event = {spelling}"paste", {{ clipboardData: transfer }});\ntarget.dispatchEvent(event);\n'
        assert unshadowed_clipboard_events(text), spelling
    # not held by a variable
    inline = (
        'target.dispatchEvent(new ClipboardEvent("paste", { clipboardData: transfer }));\n'
        + shadow
    )
    assert unshadowed_clipboard_events(inline) == [1]


GOOD_REASON = '"the test makes the clipboard refuse on purpose"'
# The line of a failed request, with the route that the test makes fail.
STATUS_PATTERN = r"/^Failed to load resource: the server responded with a status of (?:500|503) \((?:Internal Server Error|Service Unavailable)\) @ \/api\/tasks$/"
NETWORK_PATTERN = r"/^Failed to load resource: (?:net::ERR_[A-Z_]+|The network connection was lost\.) @ \/api\/events(?:\?last_event_id=\d+)?$/"


def test_the_allowance_rule_accepts_the_forms_that_the_scripts_use() -> None:
    lib = "export const FAILED_LOAD = /^Failed to load resource: /;\n"
    texts = (
        f"allowNoise(/^Clipboard read failed: /, {GOOD_REASON});",
        f"allowNoise({STATUS_PATTERN}, {GOOD_REASON});",
        f"allowNoise({NETWORK_PATTERN}, {GOOD_REASON});",
        f"allowNoise(\n  {STATUS_PATTERN},\n  {GOOD_REASON},\n);",
        f"const SERVER_DOWN = {STATUS_PATTERN};\nallowNoise(SERVER_DOWN, {GOOD_REASON});",
        "allowNoise(/^Clipboard read failed: NotAllowedError: denied$/, `the oracle limits ${ROUTE} and both pages ask for it`);",
        f"allowNoiseIn(logs, /^Sprout animation data failed to load: /, {GOOD_REASON});",
        f"allowNoiseIn(opened.logs, {STATUS_PATTERN}, {GOOD_REASON});",
        f"allowNoiseIn(logs, /^\\[aiia\\] the page code did not load /, {GOOD_REASON});",
        "explainNoise(`the oracle limits ${ROUTE} and both pages ask for it`, explained);",
        f'import {{ FAILED_LOAD, allowNoise, allowNoiseIn, explainNoise }} from "../ui-dev/lib.mjs";\nallowNoise({STATUS_PATTERN}, {GOOD_REASON});',
        f"const SAME = [/^Notification prompting can only be done from a user gesture\\.$/];\nfor (const pattern of SAME) allowNoise(pattern, {GOOD_REASON});",
        "// allowNoise(/x/, 'short') is how it is called\nexport function allowNoise(pattern, reason) {",
    )
    for text in texts:
        assert allowance_problems(text, lib) == [], text


def test_the_allowance_rule_finds_each_bad_form() -> None:
    lib = "export const FAILED_LOAD = /^Failed to load resource: /;\n"
    bad = (
        "allowNoise(/x/);",
        'allowNoise(/x/, "short");',
        'allowNoise(/x/, "");',
        'allowNoise("a string, not a pattern", "a reason that is long enough here");',
        f"allowNoise(/.*/, {GOOD_REASON});",
        f"allowNoise(/.+/, {GOOD_REASON});",
        f"allowNoise(/^$/, {GOOD_REASON});",
        f"allowNoise(/error/, {GOOD_REASON});",
        f"allowNoise(/^Failed to load resource: |.*/, {GOOD_REASON});",
        f"allowNoise(FAILED_LOAD, {GOOD_REASON});",
        f"allowNoiseIn(opened.logs, FAILED_LOAD, {GOOD_REASON});",
        f"allowNoise(/^Failed to load resource: /, {GOOD_REASON});",
        f"allowNoise(/^Failed to load resource: net::ERR_FAILED$/, {GOOD_REASON});",
        f"allowNoise(/^Failed to load resource: the server responded with a status of 500 \\(Internal Server Error\\)$/, {GOOD_REASON});",
        f"allowNoise(/^Failed to load resource: the server responded with a status of 500 @ \\/a$/, {GOOD_REASON});",
        f"allowNoise(/^Failed to load resource: the server responded with a status of 500 @ \\/api\\/tasks/, {GOOD_REASON});",
        f"allowNoise(/^Failed to load resource: (?:a status of 500 @ \\/api\\/x|net::ERR_FAILED @ \\/api\\/y)$/, {GOOD_REASON});",
        f"allowNoise(/Failed to load resource: net::ERR_FAILED @ \\/api\\/tasks$/, {GOOD_REASON});",
        f"allowNoise(/^an error with net::ERR_FAILED @ \\/api\\/tasks$/, {GOOD_REASON});",
        f"allowNoise(/status of 429 on any route/i, {GOOD_REASON});",
        f"allowNoiseIn(logs, /\\[aiia\\] the page code did not load|Failed to load resource|net::ERR_/, {GOOD_REASON});",
        f"allowNoise(/^(?:a|b)+$/, {GOOD_REASON});",
        f"allowNoise(/[a-z]{{4,}}/, {GOOD_REASON});",
        f"allowNoise(UNKNOWN, {GOOD_REASON});",
        "allowNoise.call(null, /x/, 'short');",
        f"const quiet = allowNoise;\nquiet(/^some line of text here$/, {GOOD_REASON});",
        f"allowNoise?.(/^some line of text here$/, {GOOD_REASON});",
        f"allowNoiseIn(logs, /.*/, {GOOD_REASON});",
        f"allowNoiseIn(logs, /x/, {GOOD_REASON});",
        'allowNoiseIn(logs, /^some line of text here$/, "short");',
        f"allowNoiseIn(/^some line of text here$/, {GOOD_REASON});",
        'explainNoise("short", explained);',
        f"explainNoise({GOOD_REASON});",
    )
    for text in bad:
        assert allowance_problems(text, lib), text


def test_the_request_rule_wants_the_line_start_one_route_and_the_end() -> None:
    good = r"^Failed to load resource: net::ERR_FAILED @ \/api\/events$"
    assert request_problems(good) == []
    assert request_problems(r"^Clipboard read failed: denied$") == []
    for source in (
        r"^Failed to load resource: ",
        r"^Failed to load resource: net::ERR_FAILED$",
        r"^Failed to load resource: net::ERR_FAILED @ \/a$",
        r"^Failed to load resource: net::ERR_FAILED @ \/api\/events",
        r"^Failed to load resource: net::ERR_FAILED @ \/api @ \/events$",
        r"Failed to load resource: net::ERR_FAILED @ \/api\/events$",
        r"^some net::ERR_FAILED @ \/api\/events$",
        r"status of 429",
    ):
        assert request_problems(source), source


def test_the_literal_length_counts_text_only() -> None:
    assert literal_length("^Failed to load resource: ") == 25
    assert literal_length(r"http:\/\/x\/y\.png") == 14
    assert literal_length(r"[a-z]{4,}") == 0
    assert literal_length(r".*") == 0
    assert literal_length(r"status of \d+") == 10
    assert shortest_literal(r"net::ERR_|Load failed|NetworkError") == 9
    assert shortest_literal(r"^(?:Failed to fetch|Load failed)$") == 26
    assert [*_alternatives(r"a(?:b|c)|d[|]e")] == ["a(?:b|c)", "d[|]e"]


def test_the_page_rule_counts_direct_calls_and_not_comments() -> None:
    assert direct_new_pages("const page = await context.newPage();") == 1
    assert direct_new_pages("const page = await browser.newPage();") == 1
    assert direct_new_pages("// context.newPage() would not be tracked") == 0
    assert direct_new_pages("go(); // browser.newPage()") == 0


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
    readme = (UI_DEV / "README.md").read_text(encoding="utf-8")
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
