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
  every Firefox that a script starts with `launch()` the preference, so a script that gets Playwright another way,
  sets the preference itself, or starts a browser in a way that the loader does not wrap (`launchPersistentContext`,
  `launchServer`, `connect`) brings the cut back.

These tests read the scripts, and each rule has samples that break it, in the forms that a change is
likely to take (a call split over lines, an alias, a `.call`, a comment that quotes the safe form, code that
follows a block comment or a `//` inside a string on the same line), so a change of the rule that stops it from
finding anything fails here. The rules read the code of a script after `strip_comments`, which knows strings,
template literals, regular expressions and comments. Two tests compare it with the comments that a real parser
(acorn) finds, in the scripts of `tools/` and in each sample, when `node_modules` has one. The README of the browser
scripts keeps the table of what Firefox does.

The rules are static. A form that a script builds at run time (a name put together from parts, `eval`) is
outside them. So are a variable that is called `net` and holds a browser type, and three forms that the stripper
reads as a division where a parser reads a regular expression: right after a prefix `++` or `--`, on the line after
`break label` or `continue label`, and on the line after the string that ends an `import` or an `export ... from`
(`STRIPPER_LIMITS`). An escape (`\\u`, `\\x`, a backslash before a line break) writes a name in a form that no rule
reads, so every one in a script is listed in `ESCAPES`, with the line that holds it.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
from pathlib import Path

import pytest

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


# ---- the code of a script, without its comments --------------------------------------------------

# A `/` after one of these characters, or after one of these words, starts a regular expression. After anything
# else (a name, a number, `)`, `]`, a string) it divides. Three forms need more than a set, and `code()` below
# decides them: the `}` of an expression, which a `/` divides; `of`, a keyword only in the head of a `for`; and `++`
# or `--`, which are one token only when the two characters touch.
_REGEX_AFTER_CHARS = frozenset("(,=:[!&|?{};+-*/%<>~^")
_REGEX_AFTER_WORDS = frozenset(
    [
        "return",
        "typeof",
        "case",
        "in",
        "delete",
        "void",
        "throw",
        "new",
        "else",
        "do",
        "yield",
        "await",
        "instanceof",
        "default",
        # A line break after one of these ends the statement (a label may follow `break` and `continue` on their line:
        # `STRIPPER_LIMITS`), so a `/` on the next line starts a regular expression. `break /x/` is no JavaScript.
        "break",
        "continue",
        "debugger",
    ]
)
# After one of these words an expression starts, so a `function` or a `class` there is an expression, and a `{` is an
# object literal. After `else`, `do` or a name a statement starts.
_EXPRESSION_WORDS = frozenset(
    [
        "return",
        "typeof",
        "case",
        "in",
        "delete",
        "void",
        "throw",
        "new",
        "yield",
        "await",
        "instanceof",
    ]
)
# The `)` that closes the head of one of these statements ends a statement, so a `/` after it starts a regular
# expression (`if (ready) /a'b/.test(line)`), where after any other `)` it divides.
_STATEMENT_HEADS = frozenset(["if", "while", "for", "with"])
# A `{`, `}` or `;` before a token means that a statement starts there.
_STATEMENT_STARTS = frozenset("{};")
# What ends a `//` comment (and the `#!` line) in JavaScript: the line feed, the carriage return, U+2028 and U+2029.
# `read_text` turns `\r\n` and a lone `\r` into `\n` before the guard sees a script, but `strip_comments` takes any
# string, so it knows all four.
_LINE_END = re.compile("[\n\r\u2028\u2029]")


def strip_comments(text: str) -> str:
    """`text` with each comment blanked: a character of a comment becomes a space and a newline stays, so every
    position and every line number is the same as in `text`. The scan knows what a line of text does not:
    a `//` or a `/*` inside a string, a template literal (also inside its `${ }`), or a regular expression
    starts no comment, code that follows a `/* */` on the same line is code, and a block comment can span
    lines. A `/` is a regular expression after an operator or a keyword and a division after a name, a number
    or a closing bracket, which is the rule that a parser applies without looking ahead. The few places where that
    is not enough are decided by what the code has just been: the `}` of an object literal, a function expression
    or a class expression ends a value and the `}` of a block ends a statement, `of` is a keyword only after what a
    `for` head iterates over, and `++` ends a value only when its two characters touch."""
    out = list(text)
    size = len(text)

    def blank(start: int, end: int) -> None:
        for index in range(start, end):
            if out[index] != "\n":
                out[index] = " "

    def string(index: int) -> int:
        quote = text[index]
        index += 1
        while index < size and text[index] not in (quote, "\n"):
            index += 2 if text[index] == "\\" else 1
        # A string that the line does not close ends at the line, so that one broken line cannot swallow the file.
        return index + 1 if index < size and text[index] == quote else index

    def regex(index: int) -> int:
        in_class = False
        index += 1
        while index < size and text[index] != "\n":
            char = text[index]
            if char == "\\":
                index += 2
                continue
            if char == "[":
                in_class = True
            elif char == "]":
                in_class = False
            elif char == "/" and not in_class:
                # The flags that follow are read as a name, and a `/` divides after a name too.
                return index + 1
            index += 1
        return index

    def template(index: int) -> int:
        index += 1
        while index < size:
            char = text[index]
            if char == "\\":
                index += 2
            elif char == "`":
                return index + 1
            elif text.startswith("${", index):
                index = code(index + 2, in_template=True)
            else:
                index += 1
        return size

    def code(index: int, in_template: bool) -> int:
        # The last token: its last character, the character before it, the name that it is (or ""), and where the
        # two characters stand (`++` is one token, `+ +` is two).
        last = before = word = ""
        last_at = before_at = -2
        # For each open `(`: the word that opens a statement head (`if`, `while`, `for`, `with`) or "", and
        # whether the `(` opens the parameters of a function expression.
        parens: list[tuple[str, bool]] = []
        # For each open `{`: does it hold an expression (an object literal, the body of a function or class
        # expression) and not a block? The `}` of an expression is followed by a division.
        braces: list[bool] = []
        # For the code itself and for each open `{`: how many `?` of a conditional expression wait for their `:`.
        open_ternaries = [0]
        # The last token is a `:` that stands before an expression (a conditional's, or the value of a key of an
        # object literal) and not before a statement (a label, a `case`).
        colon_expression = False
        # What the last token is: the `)` that ends a head, the `}` of an expression, the `)` that ends the
        # parameters of a function expression.
        head_closed = expr_closed = params_closed = False
        # After `function`: 1, after its `*`: 2, after its name: 3. And is that function an expression?
        fn_step = 0
        fn_expr = False
        # The last token is the `of` of `for (x of y)`, and not a name that is called `of`.
        of_keyword = False
        # After `class`: is it an expression, and how deep in `(` is it?
        class_head: tuple[bool, int] | None = None
        # The last word is `async`, and an expression may start where it stands.
        async_expr = False

        def for_head() -> bool:
            return bool(parens) and parens[-1][0] == "for"

        def expression_may_start() -> bool:
            "Does an expression, and not a statement, start after the last token?"
            if last == "":
                return in_template  # the start of a `${ }`
            if last in _STATEMENT_STARTS:
                return False
            if last == ":":
                return colon_expression
            if word:
                return before != "." and (word in _EXPRESSION_WORDS or of_keyword)
            return last in _REGEX_AFTER_CHARS

        def brace_holds_expression() -> bool:
            "Is the `{` that comes after the last token an object literal, and not a block?"
            if last == "":
                return in_template  # the start of a `${ }`
            if last == ")":
                return params_closed
            if last == ">" and before == "=":
                return False  # the body of an arrow function
            if word:
                return before != "." and (
                    word in _EXPRESSION_WORDS or word == "default" or of_keyword
                )
            if last == ":":
                return colon_expression
            return last in _REGEX_AFTER_CHARS and last not in _STATEMENT_STARTS

        def token(new_last: str, new_word: str = "") -> None:
            nonlocal before, last, word, before_at, last_at
            nonlocal head_closed, of_keyword
            before, last, word = last, new_last, new_word
            before_at, last_at = last_at, index - 1
            head_closed = of_keyword = False

        while index < size:
            char = text[index]
            if char.isspace():
                index += 1
            elif text.startswith("//", index):
                found = _LINE_END.search(text, index)
                end = size if found is None else found.start()
                blank(index, end)
                index = end
            elif text.startswith("/*", index):
                end = text.find("*/", index + 2)
                end = size if end == -1 else end + 2
                blank(index, end)
                index = end
            elif char in "'\"":
                index = string(index)
                token(char)
            elif char == "`":
                index = template(index)
                token(char)
            elif char == "/":
                # The name before a `.` is a property (`x.in / 2`), whatever it is called. `++` and `--` end a
                # value only as one token, and `+ +/a/` is a unary plus before a regular expression.
                joined = before + last in ("++", "--") and last_at == before_at + 1
                starts_regex = head_closed or (
                    (
                        last == ""
                        or (
                            last in _REGEX_AFTER_CHARS
                            and not (last == "}" and expr_closed)
                        )
                        or (
                            before != "." and (word in _REGEX_AFTER_WORDS or of_keyword)
                        )
                    )
                    and not joined
                )
                if starts_regex:
                    index = regex(index)
                    token(")")  # a literal is a value: a `/` after it divides
                else:
                    index += 1
                    token(char)
            elif char.isalnum() or char in "_$":
                start = index
                while index < size and (text[index].isalnum() or text[index] in "_$"):
                    index += 1
                name = text[start:index]
                next_step, next_of = 0, False
                if last == ".":
                    pass  # a property
                elif name == "of" and for_head():
                    # The keyword comes after what is iterated over, a value; after an operator, after `(`, and after
                    # the keyword itself, `of` is a name.
                    next_of = not expression_may_start()
                elif name == "function":
                    next_step = 1
                    fn_expr = async_expr if word == "async" else expression_may_start()
                elif fn_step in (1, 2):
                    next_step = 3  # the name of the function
                elif name == "class":
                    class_head = (
                        expression_may_start(),
                        len(parens),
                    )
                elif name == "async":
                    async_expr = expression_may_start()
                # `for await (` opens a head like `for (` does: the word `await` stands in for `for` there.
                token(name[-1], "for" if name == "await" and word == "for" else name)
                fn_step, of_keyword = next_step, next_of
            else:
                closes_head = closes_expr = closes_params = False
                step, width = 0, 1
                if char == "{":
                    if class_head is not None and class_head[1] == len(parens):
                        holds_expression, class_head = class_head[0], None
                    else:
                        holds_expression = brace_holds_expression()
                    braces.append(holds_expression)
                    open_ternaries.append(0)
                elif char == "}":
                    if in_template and not braces:
                        return index + 1
                    closes_expr = braces.pop() if braces else False
                    if len(open_ternaries) > 1:
                        open_ternaries.pop()
                elif char == "?":
                    if text.startswith("??", index):
                        width = 2  # nullish coalescing
                    elif not (
                        text.startswith("?.", index)
                        and not text[index + 2 : index + 3].isdigit()
                    ):
                        open_ternaries[-1] += 1  # not a `?.` of optional chaining
                elif char == ":":
                    conditional = open_ternaries[-1] > 0
                    if conditional:
                        open_ternaries[-1] -= 1
                    colon_expression = conditional or (bool(braces) and braces[-1])
                elif char == "(":
                    opens = word if before != "." and word in _STATEMENT_HEADS else ""
                    parens.append((opens, fn_step > 0 and fn_expr))
                elif char == ")":
                    opened, parameters = parens.pop() if parens else ("", False)
                    closes_head, closes_params = opened != "", parameters
                elif char == "*" and fn_step == 1:
                    step = 2
                if (
                    class_head is not None
                    and char in ":}"
                    and len(parens) == class_head[1]
                ):
                    # a `class` that is a key (`{ a, class: 1 }`) or an export name, and not the keyword of a class
                    class_head = None
                index += width
                token(char)
                head_closed, expr_closed, params_closed = (
                    closes_head,
                    closes_expr,
                    closes_params,
                )
                fn_step = step
        return size

    start = 0
    if text.startswith("#!"):  # the line that names the interpreter
        found = _LINE_END.search(text)
        start = size if found is None else found.start()
        blank(0, start)
    code(start, in_template=False)
    return "".join(out)


# ---- console listeners ------------------------------------------------------------------------

# The event name is what every registration has in common: `page.on("console", ...)`, `once`, `addListener`,
# `prependListener`, `prependOnceListener`, `page["on"]("console", ...)`, `page.on?.("console", ...)`, a variable
# that holds the name, `page.on.bind(page, "console")`. A rule on the name sees all of them.
CONSOLE_NAME = re.compile(r"""(?<![\w$])["'`]console["'`](?![\w$])""")
WAITS_FOR_EVENT = re.compile(r"\bwaitForEvent\s*\(\s*$")


def raw_console_listeners(text: str) -> list[str]:
    """Each place that writes the event name `console` as a string, in any quote style: a registration of a
    listener, with the call split over lines, through `once`, `addListener`, `prependListener`,
    `prependOnceListener`, `?.` or a bracket, and a variable that holds the name for a `page.on(name, ...)` later.
    The one use that passes is `page.waitForEvent("console", ...)`, which waits for a single message and reads
    nothing that K-02 reads. The line of each is returned."""
    code = strip_comments(text)
    return [
        _line_at(text, found.start())
        for found in CONSOLE_NAME.finditer(code)
        if not WAITS_FOR_EVENT.search(code[: found.start()])
    ]


# ---- fetch ------------------------------------------------------------------------------------


def _destructured(name: str) -> re.Pattern[str]:
    """A destructuring pattern that holds `name` at its own level or in one pattern nested in it. The pattern ends
    in one of three ways. A source or a default value follows it, `=` (not `==`; the group `assigned` holds the
    `=`): `const { name } = o`, `const { a: { name } } = o`, `({ name } = o)`, `({ name } = {}) => 1`. A loop head
    follows it, `of` or `in`: `for (const { name } of list)`. Or a parameter list ends after it (the rest of the list
    holds no bracket, so a call such as `check({ name }, x)) {` is no parameter list): `function f({ name }) {`,
    `({ name }) => 1`, `({ name }, other) => 1`, `catch ({ name }) {`. The braces of a default value
    (`{ name = () => { return 1; } }`) are one nested group. A pattern that nests deeper is outside the rule."""
    flat = r"(?:[^{}]|\{[^{}]*\})*"  # text with nested groups of one level
    here = rf"\b{name}\b{flat}"
    nested = r"\{[^{}]*" + rf"\b{name}\b" + r"[^{}]*\}" + flat
    ends = (
        r"\s*(?:(?P<assigned>=(?!=))"
        r"|(?:of|in)(?![\w$])"
        r"|(?:,[^;(){}]*)?\)\s*(?:\{|=>))"
    )
    return re.compile(r"\{" + flat + "(?:" + here + "|" + nested + r")\}" + ends)


MEMBER_FETCH = re.compile(r"""\.\s*fetch\b|\[\s*["'`]fetch["'`]\s*\]""")
FETCH_DESTRUCTURED = _destructured("fetch")
PAGE_SIDE = re.compile(r"(?:window|globalThis|self)\s*$")
# The source of a destructuring is the page itself only when it is the name and nothing goes on after it: no `.`, `?.`,
# `[` or `(` (a member or a call of the page), no operator, no `in`. `window.first` and `self?.x` are no page.
PAGE_SIDE_SOURCE = re.compile(
    r"\s*(?:window|globalThis|self)(?![\w$])"
    r"(?!\s*(?:[.\[(`+\-*/%<>=!&|?^]|(?:in|instanceof)(?![\w$])))"
)


def member_fetches(text: str) -> list[str]:
    """Each place that reaches a `fetch` as a member of something: `route.fetch(`, `r.fetch(`, a call over two
    lines, `const f = route.fetch;`, `route["fetch"](`, and a destructured `fetch` (`const { fetch } = route;`, a
    parameter `function f({ fetch }) {}`, a loop head `for (const { fetch } of routes)`). The plain `fetch(` of Node
    is no member and passes, and so does the `fetch` of the page itself (`window.fetch`, `globalThis.fetch`,
    `const { fetch } = window;`), which code that runs in the page patches or binds. The source of a destructuring
    is the page only when it is that name and nothing goes on after it (`window.first` is no page)."""
    code = strip_comments(text)
    found = [
        _line_at(text, match.start())
        for match in MEMBER_FETCH.finditer(code)
        if not PAGE_SIDE.search(code[: match.start()])
    ]
    found += [
        _line_at(text, match.start())
        for match in FETCH_DESTRUCTURED.finditer(code)
        if match["assigned"] is None or not PAGE_SIDE_SOURCE.match(code, match.end())
    ]
    return found


# ---- ClipboardEvent ---------------------------------------------------------------------------

CLIPBOARD_EVENT = re.compile(
    r"new\s+(?:(?:window|globalThis|self)\s*\.\s*)?ClipboardEvent\s*\("
)
CLIPBOARD_NAME = re.compile(r"\bClipboardEvent\b")
DISPATCH = re.compile(r"\bdispatchEvent\b")


def unshadowed_clipboard_events(text: str) -> list[int]:
    """The line numbers of each use of `ClipboardEvent` that the rule cannot clear. A `new ClipboardEvent(` is
    cleared when `Object.defineProperty(<the variable that holds the event>, "clipboardData", ...)` follows it
    on its line or within the four lines below it, and before the first `dispatchEvent` (a comment does not count,
    and the variable must be the one that holds the event).
    Any other mention of the name is a finding, because it is a way to make the event that the rule cannot
    follow: an alias (`const CE = ClipboardEvent; new CE(`), `Reflect.construct(ClipboardEvent, ...)`,
    `new (window.ClipboardEvent)(`, a destructured name, `window["ClipboardEvent"]`."""
    code = strip_comments(text)
    constructors = list(CLIPBOARD_EVENT.finditer(code))
    missing = [
        code.count("\n", 0, name.start()) + 1
        for name in CLIPBOARD_NAME.finditer(code)
        if not any(
            found.start() <= name.start() < found.end() for found in constructors
        )
    ]
    for found in constructors:
        number = code.count("\n", 0, found.start()) + 1
        # The declaration ends where the constructor starts: `const event =` and then the constructor, on the same
        # line or on the next one, and after another statement on the line (`a(); const event = new ...`).
        holder = re.search(
            r"(?:const|let|var)\s+(\w+)\s*=\s*$",
            code[max(0, found.start() - 300) : found.start()],
        )
        shadow = (
            re.compile(
                rf"""Object\.defineProperty\(\s*{re.escape(holder[1])}\s*,\s*["'`]clipboardData["'`]"""
            )
            if holder
            else None
        )
        # The window is the rest of the line that holds the constructor and the four lines below it. The shadow has to
        # come before the event is dispatched: what follows the first `dispatchEvent` is too late, also when the
        # dispatch stands on the line of the constructor.
        window = "\n".join(code[found.end() :].split("\n", 5)[:5])
        dispatched = DISPATCH.search(window)
        if dispatched:
            window = window[: dispatched.start()]
        if shadow is None or not shadow.search(window):
            missing.append(number)
    return sorted(missing)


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
# `import { allowNoise as quiet }` hands out the allowance under a name that no rule reads.
RENAMED_ALLOWANCE = re.compile(rf"\b({'|'.join(ALLOW_NAMES)})\s+as\s+{NAME}")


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
    """What is wrong with the allowances in `text`: a use that is not a plain call, an import under another name,
    a call that has no pattern and reason of the right shape, a reason of fewer than 20 characters, or a pattern
    that is too loose."""
    problems = []
    text, lib = strip_comments(text), strip_comments(lib)
    imports = [(m.start(), m.end()) for m in IMPORT_STATEMENT.finditer(text)]
    for statement in IMPORT_STATEMENT.finditer(text):
        problems.extend(
            f"{renamed[1]}: imported under another name: {renamed[0]!r}"
            for renamed in RENAMED_ALLOWANCE.finditer(statement[0])
        )
    for found in NAMED.finditer(text):
        name, start = found[1], found.start()
        line = _line_at(text, start)
        if any(a <= start < b for a, b in imports) or re.match(
            r"export\s+function\s", line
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
    text = strip_comments(text)
    imports = [(m.start(), m.end()) for m in IMPORT_STATEMENT.finditer(text)]
    return sum(
        1
        for found in NAMED.finditer(text)
        if not re.match(r"export\s+function\s", _line_at(text, found.start()))
        and not any(a <= found.start() < b for a, b in imports)
    )


# ---- the pages that a script opens ------------------------------------------------------------

# A page that a script opens with `context.newPage()` is in K-02 only when the script hands it to
# `trackPage` (or the call is inside `openPage`). This table has each mention of `newPage` in the code of a
# script, by file, and what the pages are. A call with arguments, `newPage ()`, `context["newPage"]()` and a
# destructured `newPage` count as much as `context.newPage()`. A new one needs a line here, which is the moment
# to ask whether K-02 must read the page.
DIRECT_NEW_PAGES = {
    "g_page_a.mjs": 1,  # openOld: the old page
    "g_page_b.mjs": 1,  # openOld
    "g_page_c.mjs": 1,  # openOld
    "s1_foundation.mjs": 1,  # collectOldPage: the old page
    "s1b_server.mjs": 1,  # the offline page of the Rust server, handed to trackPage
    "s2_live.mjs": 2,  # two observers on /api/health (the pages of the sections come from openPage)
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
    "k_matrix/selftest.mjs": 3,  # the self-test of the harness: three Chromium pages with setContent (one, and a left and a right page), no Rust page
}
NEW_PAGE = re.compile(r"\bnewPage\b")


def direct_new_pages(text: str) -> int:
    return len(NEW_PAGE.findall(strip_comments(text)))


# ---- escapes ----------------------------------------------------------------------------------------

# A `\u` or `\x` escape, and a backslash before a line break, write a character another way. A name that a rule looks for
# (`console`, `fetch`, `connect`, `ClipboardEvent`, a package) can be written with one, so that no rule matches it
# and the engine still reads the name. An odd number of backslashes opens an escape. The scripts have the escapes
# below and none of them is in a name that a rule reads. The table holds the line of each escape and not a count, so
# that moving a listed escape into a name changes the line and fails the test. A new escape needs a line here, which is
# the moment to ask what it spells.
ESCAPE = re.compile(
    r"(?<!\\)(?:\\\\)*\\(?:u[0-9A-Fa-f{]|x[0-9A-Fa-f]{2}|[\n\r\u2028\u2029])"
)
# The line of `s4_submit.mjs` that holds the range of the CJK ideographs, in a regular expression (two escapes).
_CJK_LINE = r'check(E, "A-12", "the card is in Chinese and is still the card", /[\u4e00-\u9fff]/.test(chinese.fresh.title) && chinese.fresh.buttons === "none", JSON.stringify(chinese.fresh));'
ESCAPES = {
    # `\u0000`: the NUL byte that separates a reason from a line, written and read
    "tools/ui-dev/lib.mjs": (
        r"bump(covered, `${reason}\u0000${fold(`${entry.type}: ${noiseText(entry)}`)}`);",
        r'const [reason, line] = key.split("\u0000");',
    ),
    "tools/browser/s4_submit.mjs": (_CJK_LINE, _CJK_LINE),
    # `\u{1F600}`: an emoji in a string
    "tools/browser/s5_composer.mjs": (
        r'{ name: "a caret after an emoji counts in UTF-16 units", box: "ab\u{1F600}cd", caret: 4, clip: "x" },',
    ),
}


def escape_lines(text: str) -> list[str]:
    "The line that holds each escape (see `ESCAPE`) in the code of `text`, in order, once for each escape."
    return [
        _line_at(text, found.start()) for found in ESCAPE.finditer(strip_comments(text))
    ]


def escapes_in(text: str) -> int:
    "How many escapes (see `ESCAPE`) the code of `text` has."
    return len(escape_lines(text))


# ---- how a script gets Playwright and its Firefox preferences ---------------------------------------

PLAYWRIGHT_IMPORT = re.compile(
    r"""(?:\b(?:require|import)\s*\(\s*|\bfrom\s+|\bimport\s+)["'`]@?playwright[\w./~-]*["'`]"""
)
CREATE_REQUIRE = re.compile(r"\bcreateRequire\b")
OWN_FIREFOX_PREFS = re.compile(r"firefoxUserPrefs|network-changed")
# What starts or reaches a browser without the `launch` that `loadPlaywright()` wraps. Every `.connect` or
# `["connect"]` is one, called or not (`engine.connect.bind(engine)`, `const c = engine.connect;`), and so is a
# destructured `connect` (`const { connect } = engine;`). The `connect` of `net` is a socket and passes.
OTHER_LAUNCH = re.compile(
    r"\b(?:launchPersistentContext|launchServer|connectOverCDP)\b"
)
CONNECT_MEMBER = re.compile(r"""\.\s*connect\b|\[\s*["'`]connect["'`]\s*\]""")
CONNECT_DESTRUCTURED = _destructured("connect")
# The text before a `.connect` or `["connect"]`: `net`, `net?` (before `.connect`) or `net?.` (before `["connect"]`).
SOCKET_RECEIVER = re.compile(r"(?<![\w$.])net\s*(?:\?\.?)?\s*$")


def _code_matches(text: str, pattern: re.Pattern[str]) -> list[str]:
    "The lines of `text` where `pattern` matches in the code, not in a comment."
    return [
        _line_at(text, found.start())
        for found in pattern.finditer(strip_comments(text))
    ]


def playwright_without_the_loader(text: str) -> list[str]:
    """Each place that gets the Playwright package without `loadPlaywright()`: a `require`, a dynamic `import()`
    or an `import ... from` of `playwright`, `playwright-core`, `playwright-firefox`, `@playwright/test` or any
    other name that starts with `playwright` or `@playwright` (an npm alias can give the package such a name),
    or a `createRequire`."""
    return _code_matches(text, PLAYWRIGHT_IMPORT) + _code_matches(text, CREATE_REQUIRE)


def own_firefox_preferences(text: str) -> list[str]:
    "Each place that sets a Firefox preference of its own, or names the preference of the network change."
    return _code_matches(text, OWN_FIREFOX_PREFS)


def other_browser_starts(text: str) -> list[str]:
    """Each place that starts or reaches a browser in a way that `loadPlaywright()` does not wrap:
    `launchPersistentContext`, `launchServer`, `connectOverCDP`, a `.connect` of anything but `net` (a call, a
    `.bind`, a `.call`, an alias) and a destructured `connect`. Only `firefox.launch()` is wrapped, and it is the
    one that adds the preference. A variable that is called `net` and holds a browser type is outside the rule."""
    code = strip_comments(text)
    found = [_line_at(text, m.start()) for m in OTHER_LAUNCH.finditer(code)]
    found += [
        _line_at(text, m.start())
        for m in CONNECT_MEMBER.finditer(code)
        if not SOCKET_RECEIVER.search(code[: m.start()])
    ]
    found += [_line_at(text, m.start()) for m in CONNECT_DESTRUCTURED.finditer(code)]
    return found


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
        if CLIPBOARD_NAME.search(strip_comments(path.read_text(encoding="utf-8")))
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


def test_no_script_starts_a_browser_in_a_way_that_the_loader_does_not_wrap() -> None:
    """`loadPlaywright()` wraps `firefox.launch` only. A Firefox that a script starts with
    `launchPersistentContext` or `launchServer`, or reaches with `connect`, has no preference."""
    found = {}
    for path in [*_scripts(), *sorted(UI_DEV.glob("*.mjs"))]:
        lines = other_browser_starts(path.read_text(encoding="utf-8"))
        if lines:
            found[str(path.relative_to(ROOT))] = lines
    assert found == {}
    # The rule is not empty: the sockets of two files are `net.connect(`, and the launches are all `launch(`.
    sockets = [
        path.name
        for path in [*_scripts(), *sorted(UI_DEV.glob("*.mjs"))]
        if re.search(
            r"\bnet\s*\.\s*connect\s*\(",
            strip_comments(path.read_text(encoding="utf-8")),
        )
    ]
    assert sorted(sockets) == ["marionette.mjs", "s8_notify.mjs"]


def test_every_escape_of_a_script_is_listed() -> None:
    found = {}
    for path in [*_scripts(), *sorted(UI_DEV.glob("*.mjs"))]:
        lines = escape_lines(path.read_text(encoding="utf-8"))
        if lines:
            found[str(path.relative_to(ROOT)).replace("\\", "/")] = tuple(lines)
    assert found == ESCAPES


def test_an_escape_that_moves_into_a_name_changes_the_table_though_the_count_stays() -> (
    None
):
    """The table holds the line of each escape. The emoji of `s5_composer.mjs` written as a character, and a name that
    holds `\\u006c` added elsewhere, leave the count at one and change the lines."""
    text = (BROWSER / "s5_composer.mjs").read_text(encoding="utf-8")
    listed = "ab\\u{1F600}cd"
    assert text.count(listed) == 1
    moved = text.replace(listed, "ab\N{GRINNING FACE}cd")
    moved += '\npage.on("conso\\u006ce", () => {});\n'
    assert escapes_in(moved) == escapes_in(text) == 1
    assert escape_lines(moved) != escape_lines(text)
    assert tuple(escape_lines(moved)) != ESCAPES["tools/browser/s5_composer.mjs"]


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


def _after_a_comment(text: str) -> list[str]:
    """`text` as code that follows something on its line which a line-based reading takes for a comment or
    a string: a block comment (one line, two, or a block that spans lines), a `//` inside each kind of string,
    and a regular expression with `//` in it. The rules must see `text` in every one of them."""
    return [
        f"/* a comment */ {text}",
        f"/* one */ /* two */ {text}",
        f"/*\n * a block\n * of lines\n */ {text}",
        f'const url = "https://example.test/x"; {text}',
        f"const url = 'http://example.test/x'; {text}",
        f"const url = `https://example.test/${{path}}`; {text}",
        f"const url = `https://${{'//'}}example.test`; {text}",
        f"const re = /^https?:\\/\\/x/; {text}",
        f"const re = /[/]x/g; {text}",
        f"const half = total / 2; const rest = total / 3; {text}",
    ]


def _inside_a_comment(text: str) -> list[str]:
    """`text` quoted in each kind of comment, where no rule may see it. A text of several lines is quoted in
    the blocks only, because the second line of a `//` comment is code, and a text that holds `*/` (the end of
    a regular expression like `/.*/`) is quoted in the lines only, because it would end the block."""
    blocks = [
        f"/* {text} */",
        f"/*\n * {text}\n */",
        f"/**\n{text}\n*/",
        f"const x = 1; /* {text} */",
        f"/* before */ const x = 1; /* {text} */",
        f"// a line before\n/* {text} */\n// a line after",
    ]
    if "*/" in text:
        blocks = []
    lines = [
        f"// {text}",
        f"const x = 1; // {text}",
        f"/* before */ const x = 1; // {text}",
        f'const url = "https://example.test/x"; // {text}',
    ]
    return blocks if "\n" in text else blocks + lines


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
        'const { firefox } = require("playwright-firefox");',
        'import { firefox } from "@playwright/browser-firefox";',
        'const lib = require("playwright/lib/server");',
        # a name that only starts with `playwright`: an npm alias can give the package such a name
        'import { firefox } from "playwright2";',
        'const pw = require("playwrightfoo");',
        'import { test } from "@playwrightx/test";',
        'const pw = await import("playwright.js");',
        "const pw = require(`playwright_alias`);",
    ):
        assert playwright_without_the_loader(text), text
        for variant in _after_a_comment(text):
            assert playwright_without_the_loader(variant), variant
        for variant in _inside_a_comment(text):
            assert playwright_without_the_loader(variant) == [], variant
    for text in (
        '// const { firefox } = require("playwright");',
        'const loaded = loadPlaywright(); // not require("playwright")',
        '/**\n * import { firefox } from "playwright";\n */',
        "const { chromium } = loadPlaywright();",
        'import { loadPlaywright } from "../ui-dev/lib.mjs";',
        'const name = require("path");',
        'import { x } from "./playwright-helpers.mjs";',
        'import { x } from "../playwright/helpers.mjs";',
        'import { x } from "my-playwright";',
        'const label = "the playwright run";',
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
        for variant in _after_a_comment(text):
            assert own_firefox_preferences(variant), variant
        for variant in _inside_a_comment(text):
            assert own_firefox_preferences(variant) == [], variant
    for text in (
        "// firefoxUserPrefs: the loader adds the preference",
        "const launched = await playwright.firefox.launch(); // no firefoxUserPrefs here",
        "/**\n * network.http.network-changed.timeout is 600 in lib.mjs\n */",
        "const browser = await playwright[engine].launch();",
    ):
        assert own_firefox_preferences(text) == [], text


def test_the_launch_rule_finds_each_form_and_lets_launch_and_a_socket_pass() -> None:
    for text in (
        'const context = await playwright.firefox.launchPersistentContext("/tmp/x", {});',
        "const server = await playwright.firefox.launchServer({});",
        "const browser = await playwright.chromium.connectOverCDP(url);",
        "const browser = await playwright.firefox.connect(endpoint);",
        "const browser = await playwright[engine].connect(endpoint);",
        'const browser = await playwright["firefox"]["connect"](endpoint);',
        "const browser = await engine . connect (endpoint);",
        "const browser = await engine\n  .connect(endpoint);",
        "const browser = await engine?.connect(endpoint);",
        "const browser = await engine.connect?.(endpoint);",
        "const make = engine.launchPersistentContext.bind(engine);",
        "const { launchServer } = engine;",
        "const socket = tls.connect(443, host);",
        "const socket = network.connect(port);",
        # a `connect` that is taken as a value and not called: the shapes of `bind`, `call`, `apply` and an alias
        "const dial = playwright.firefox.connect.bind(playwright.firefox);",
        "const browser = await engine.connect.call(engine, endpoint);",
        "const browser = await engine.connect.apply(engine, [endpoint]);",
        "const dial = engine.connect;",
        'const dial = engine["connect"];',
        "const dial = engine\n  .connect;",
        "const { connect } = playwright.firefox;",
        "const { connect: dial, other } = engine;",
        "const { other, connect } = engine;",
        "const { connect } = await import(`node:net`);",
        "({ connect } = engine);",
        # a destructured `connect` in a nested pattern, with a default value that has braces, over lines, or as a parameter
        "const { firefox: { connect } } = playwright;",
        "const { a, b: { connect: dial } } = engine;",
        "const { connect = () => { return 1; } } = engine;",
        "const { other: { connect = 1 } } = engine;",
        "const {\n  connect,\n} = engine;",
        "async function start({ connect } = engine) {}",
        # a parameter with no default value, an arrow function, a catch binding and a loop head
        "async function start({ connect }) {}",
        "const start = ({ connect }) => connect(endpoint);",
        "const start = async ({ a, connect }, other) => connect(endpoint);",
        "try { go(); } catch ({ connect }) { connect(1); }",
        "for (const { connect } of engines) await connect(endpoint);",
        "for (const { connect } in engines) connect(endpoint);",
        "const o = { start({ connect }) { return connect(1); } };",
        # a receiver that is called `net` as a property, or that only ends in `net`, is no socket
        "const browser = await engine.net.connect(endpoint);",
        "const socket = await mynet.connect(port);",
        "const browser = await engine.net?.connect(endpoint);",
        "const socket = await mynet?.connect(port);",
        'const socket = await mynet?.["connect"](port);',
    ):
        assert other_browser_starts(text), text
        for variant in _after_a_comment(text):
            assert other_browser_starts(variant), variant
        for variant in _inside_a_comment(text):
            assert other_browser_starts(variant) == [], variant
    for text in (
        "const browser = await playwright[engine].launch();",
        "const browser = await playwright.firefox.launch({ headless: true });",
        "const upstream = net.connect(Number(port), host);",
        "const upstream = net .connect(port);",
        'const upstream = net["connect"](port);',
        # the socket of `net` through optional chaining
        "const upstream = net?.connect(port);",
        "const upstream = net ?. connect(port);",
        'const upstream = net?.["connect"](port);',
        'const candidate = net.connect(port, "127.0.0.1");',
        "const marionette = await connectMarionette({ port });",
        "const reconnected = await reconnect(page);",
        'socket.on("connect", handler);',
        "const { connected } = socket;",
        # a name that holds `connect` inside a longer name, at the first level and in a nested pattern
        "const { reconnect } = engine;",
        "const { a: { connected } } = engine;",
        "const { a: { reconnect } } = engine;",
        "const connect = () => 1;\nconnect();",
        "if (state === connect) run();",
        "const same = { connect } === other;",
        "const o = { connect }\noffset();",
        "const o = { connect }\ninclude();",
        "const o = { connect } instanceof Other;",
        "if (isReady({ connect })) { go(); }",
        "while (check({ connect }, retries)) { go(); }",
        "register({ connect });",
        "register({ connect }, other);",
        "setTimeout(function () { connect(1); }, 100);",
        "p.then(() => { connect(1); }).then(() => {});",
        "const upstream = net.connect;",
        'const upstream = net["connect"];',
        "const up = socket.connected;",
        "const n = server.connections;",
    ):
        assert other_browser_starts(text) == [], text


def test_the_destructuring_rules_read_one_nested_level_and_no_deeper() -> None:
    """The limit is pinned: a pattern nested two levels deep is outside the rules, and a change that reads it has to
    take the limit out of this test and out of the README."""
    assert other_browser_starts("const { a: { connect } } = x;")
    assert member_fetches("const { a: { fetch } } = x;")
    assert other_browser_starts("const { a: { b: { connect } } } = x;") == []
    assert member_fetches("const { a: { b: { fetch } } } = x;") == []


def test_the_destructuring_rules_keep_these_limits() -> None:
    """Four limits, pinned. A change that moves one has to take it out of this test and out of the README (round 14
    named all four; the first three refuse good code, the last one reads less than it could).

    1. A key inside the default value of a property is read as the name: the rules refuse
       `const { url, options = { fetch: true } } = cfg;`. They fail closed, and no script writes it.
    2. The socket allowance of `net` does not reach a destructured `connect`: `const { connect } = net;` is a finding
       and `net.connect(port)` passes. Write `net.connect(port)`.
    3. A parameter list whose end the rules cannot see is not read: a default value that holds a call
       (`function f({ fetch }, x = g()) {}`) puts a bracket in the rest of the list.
    4. An array pattern (`const [fetch] = route;`) is not read. A Playwright route is no array."""
    assert member_fetches("const { url, options = { fetch: true } } = cfg;")
    assert other_browser_starts("const { port, options = { connect: true } } = cfg;")
    assert other_browser_starts("const { connect } = net;\nconnect(port);")
    assert other_browser_starts("const upstream = net.connect(port);") == []
    assert member_fetches("function f({ fetch }, x = g()) {}") == []
    assert other_browser_starts("function f({ connect }, x = g()) {}") == []
    assert member_fetches("const [fetch] = route;") == []
    assert other_browser_starts("const [connect] = engine;") == []


def test_the_listener_rule_finds_each_form() -> None:
    for text in (
        'page.on("console", (m) => seen.push(m));',
        "page.on('console', handler);",
        "page.on( `console`, handler );",
        'page.on(\n  "console",\n  handler,\n);',
        'page.once("console", handler);',
        'page.addListener("console", handler);',
        'page.prependListener("console", handler);',
        'page.prependOnceListener("console", handler);',
        'page["on"]("console", handler);',
        'context.on("console", handler);',
        'page\n  .on("console", handler);',
        'page.on?.("console", handler);',
        'page.on(/* the event */ "console", handler);',
        'const event = "console"; page.on(event, handler);',
        "const events = ['console', 'pageerror'];",
        "const bound = page.on.bind(page, `console`);",
    ):
        assert raw_console_listeners(f"a\n  {text}\nb"), text
        for variant in _after_a_comment(text):
            assert raw_console_listeners(variant), variant
        for variant in _inside_a_comment(text):
            assert raw_console_listeners(variant) == [], variant
    for text in (
        'page.on("pageerror", handler);\nonConsole(page, handler);\n// page.on("console", handler)\n',
        'const started = page.waitForEvent("console", { predicate });',
        'const started = page.waitForEvent(\n  "console",\n  { predicate },\n);',
        'const type = "consoleX"; const other = "my console";',
        "const name = `console.log`;",
    ):
        assert raw_console_listeners(text) == [], text


# What can follow the name of the page and make the source something else: a member, an index, a call, a template, an
# operator, a comparison, an assignment, a condition, `in` and `instanceof`. Each has its own sample below.
PAGE_SIDE_CONTINUATIONS = (
    ".",
    "[",
    "(",
    "`",
    "+",
    "-",
    "*",
    "/",
    "%",
    "<",
    ">",
    "=",
    "!",
    "&",
    "|",
    "?",
    "^",
    "in",
    "instanceof",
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
        "const response = await route?.fetch();",
        # a destructured `fetch`: a plain pattern, a renamed one, a nested one, an assignment, a default value, a
        # parameter, and a pattern over lines
        "const { fetch } = route;\nawait fetch();",
        "const { fetch: get } = route;",
        "const { request: { fetch } } = page;",
        "({ fetch } = route);",
        "const { fetch = nothing } = route;",
        "async function f({ fetch } = route) {}",
        "const {\n  fetch,\n} = route;",
        "const { a, fetch = () => { return 1; } } = route;",
        # a source that only starts like the page's own names is no page
        "const { fetch } = selfish;",
        "const { fetch } = windows.first;",
        # a source that goes on after the page's name is no page: a member, a call, an operator, over lines
        "const { fetch } = window.first;",
        "const { fetch } = self.api;",
        "const { fetch } = globalThis?.x;",
        "const { fetch } = window\n  .route;",
        "const { fetch } = window[name];",
        "const { fetch } = window.route;\nawait fetch(u);",
        "const { fetch } = window || route;",
        "const { fetch } = self ?? route;",
        "const { fetch } = window ? a : route;",
        "const { fetch } = window\n(route);",
        # every way that an expression goes on after the page's name (the characters of `PAGE_SIDE_SOURCE`)
        *(f"const {{ fetch }} = window {tail} x;" for tail in PAGE_SIDE_CONTINUATIONS),
        # the source check belongs to `=`: a parameter or a loop head has no source, so a body or a list that starts with
        # the page's name does not clear it
        "function g({ fetch }) { window; }",
        "for (const { fetch } of window) go();",
        # a parameter with no default value, and a loop head
        "function g({ fetch }) { return fetch(u); }",
        "const g = ({ fetch }) => fetch(u);",
        "const g = async ({ a, fetch }, other) => fetch(u);",
        "function g({ a: { fetch } }) {}",
        "try { go(); } catch ({ fetch }) { fetch(u); }",
        "for (const { fetch } of routes) await fetch(u);",
        "for (const { fetch } in routes) fetch(u);",
        "const o = { m({ fetch }) { return fetch(u); } };",
    ):
        assert member_fetches(text), text
        for variant in _after_a_comment(text):
            assert member_fetches(variant), variant
        for variant in _inside_a_comment(text):
            assert member_fetches(variant) == [], variant
    for text in (
        "const nativeFetch = window.fetch;",
        "const send = window.fetch.bind(window);",
        "globalThis.fetch = (input, init) => nativeFetch(input, init);",
        'const nativeFetch = self["fetch"];',
        "const response = await fetchReadable(route);",
        "const answer = await fetch(`${base}/api/tasks`);",
        # the page's own fetch, destructured, and patterns and objects that are no destructuring of `fetch`
        "const { fetch } = window;",
        "const { fetch: nativeFetch } = globalThis;",
        "({ fetch } = self);",
        "const { fetched } = route;",
        "const { prefetch } = route;",
        "const { a: { fetched } } = route;",
        "const { a: { prefetch } } = route;",
        "const same = { fetch } === other;",
        "const o = { fetch };",
        "if (ready) { fetch(url); }\nlast = 1;",
        # the page's own name, and the statement ends after it in another way
        "const { fetch } = window\nconst next = 1;",
        "const { fetch } = window\ninclude();",
        "const { fetch } = window\ninstanceofCheck();",
        "const { fetch } = window, other = 2;",
        "const { fetch } = globalThis // the page\nconst next = 1;",
        # a call, an object and a block that look like a parameter list and are none
        "if (isReady({ fetch })) { go(); }",
        "while (check({ fetch }, retries)) { go(); }",
        "register({ fetch });",
        "register({ fetch }, other);",
        "const next = cond({ fetch }) ? a : b;",
        "setTimeout(function () { fetch(u); }, 100);",
        "p.then(() => { fetch(u); }).then(() => {});",
        "for (const x of items.map(() => { fetch(x); })) { go(x); }",
        "run({ fetch })\nlast = 1;",
        # a word after an object that only starts like `of` or `in`
        "const o = { fetch }\noffset();",
        "const o = { fetch }\ninclude();",
        "const o = { fetch } instanceof Other;",
        "// `route.fetch()` forwards zstd",
        "/**\n * route.fetch() is not called here\n */",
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
    # the shadow may stand on the fourth line below the constructor, and not on the fifth
    constructor = bare.splitlines()[0]
    assert unshadowed_clipboard_events(constructor + "\n" * 4 + shadow) == []
    assert unshadowed_clipboard_events(constructor + "\n" * 5 + shadow) == [1]
    # a shadow that comes after the dispatch is too late, on the next line and on the same line
    late = bare + shadow
    assert unshadowed_clipboard_events(late) == [1]
    late_same_line = (
        bare.splitlines()[0]
        + "\ntarget.dispatchEvent(event); "
        + shadow.rstrip("\n")
        + "\n"
    )
    assert unshadowed_clipboard_events(late_same_line) == [1]
    early_same_line = (
        bare.splitlines()[0]
        + "\n"
        + shadow.rstrip("\n")
        + " target.dispatchEvent(event);\n"
    )
    assert unshadowed_clipboard_events(early_same_line) == []
    # a dispatch on the line of the constructor comes before a shadow on the next line, so that shadow is too late; a
    # shadow on the line of the constructor, before the dispatch, counts
    dispatched_on_its_line = (
        bare.splitlines()[0] + " target.dispatchEvent(event);\n" + shadow
    )
    assert unshadowed_clipboard_events(dispatched_on_its_line) == [1]
    shadowed_on_its_line = (
        bare.splitlines()[0]
        + " "
        + shadow.rstrip("\n")
        + " target.dispatchEvent(event);\n"
    )
    assert unshadowed_clipboard_events(shadowed_on_its_line) == []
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
    # the constructor after a block comment, or after a `//` inside a string, is code
    for text in (bare, far):
        for variant in _after_a_comment(text.splitlines()[0]):
            assert unshadowed_clipboard_events(
                variant + "\n" + "\n".join(text.splitlines()[1:])
            ), variant
    # a comment that holds the constructor is not code, and the shadow of a real one counts after a block comment
    for variant in _inside_a_comment(bare.splitlines()[0]):
        assert unshadowed_clipboard_events(variant) == [], variant
    after_block = "/* a comment */ " + good
    assert unshadowed_clipboard_events(after_block) == []
    assert unshadowed_clipboard_events("/* a comment */ " + bare) == [1]
    assert unshadowed_clipboard_events('const u = "https://x"; ' + bare) == [1]
    # a block comment that spans the four lines does not hide a missing shadow, and a block that holds the shadow is no shadow
    block_shadow = (
        bare.splitlines()[0] + "\n/*\n" + shadow + "*/\n" + bare.splitlines()[1] + "\n"
    )
    assert unshadowed_clipboard_events(block_shadow) == [1]
    # the event made another way: an alias, Reflect.construct, a parenthesised constructor, a destructured name,
    # the name as a string
    for text in (
        'const CE2 = ClipboardEvent;\nconst event = new CE2("paste", { clipboardData: transfer });\n',
        'const event = Reflect.construct(ClipboardEvent, ["paste", { clipboardData: transfer }]);\n',
        'const event = new (window.ClipboardEvent)("paste", { clipboardData: transfer });\n',
        'const { ClipboardEvent: CE } = window;\nconst event = new CE("paste");\n',
        'const CE = window["ClipboardEvent"];\n',
        "const CE = globalThis.ClipboardEvent;\n",
        "const make = (type) => new self.ClipboardEvent(type);\n" + shadow,
    ):
        assert unshadowed_clipboard_events(text), text
        assert unshadowed_clipboard_events("/* a comment */ " + text), text
        assert unshadowed_clipboard_events(f"/* {text} */") == [], text
    # a mention that is the shadowed constructor passes, and the number of the line is the line of the mention
    assert unshadowed_clipboard_events("a();\n\n" + bare) == [3]
    assert unshadowed_clipboard_events("const CE = ClipboardEvent;\n" + good) == [1]
    # the declaration split over two lines (round 14: the holder is read from the declaration, not from the line of the
    # constructor), and a declaration after another statement on its line; a wrong holder is still a finding
    two_lines = (
        'const event =\n  new ClipboardEvent("paste", { clipboardData: transfer });\n'
        + shadow
        + "target.dispatchEvent(event);\n"
    )
    assert unshadowed_clipboard_events(two_lines) == []
    assert unshadowed_clipboard_events(
        two_lines.replace("const event", "const ev")
    ) == [2]
    for keyword in ("const", "let", "var"):
        assert unshadowed_clipboard_events(good.replace("const", keyword, 1)) == [], (
            keyword
        )
    assert unshadowed_clipboard_events("prepare(); " + good) == []
    assert unshadowed_clipboard_events(
        "prepare(); " + good.replace("const event", "const ev")
    ) == [1]
    assert unshadowed_clipboard_events("export " + good) == []
    assert unshadowed_clipboard_events(
        good.replace("const event = ", "var x = 1, event = ")
    ) == [1]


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
        "/**\n * allowNoise(/x/, 'short') is how it is called\n */\nexport function allowNoise(pattern, reason) {",
    )
    for text in texts:
        assert allowance_problems(text, lib) == [], text
        # a call after a block comment or a `//` inside a string is the same call
        for variant in _after_a_comment(text):
            if (
                "export function" not in variant
            ):  # the rule reads that form at the start of its line
                assert allowance_problems(variant, lib) == [], variant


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
        # an import under another name hands out the allowance where no rule reads the call
        'import { allowNoise as quiet } from "../ui-dev/lib.mjs";',
        f'import {{ allowNoise as quiet }} from "../ui-dev/lib.mjs";\nquiet(/.*/, {GOOD_REASON});',
        'import {\n  loadPlaywright,\n  allowNoiseIn as noisy,\n} from "../ui-dev/lib.mjs";',
        'import { openPage, explainNoise  as  e } from "../ui-dev/lib.mjs";',
    )
    for text in bad:
        assert allowance_problems(text, lib), text
        # a bad call after a block comment or a `//` inside a string is as bad, and in a comment it is no call
        for variant in _after_a_comment(text):
            assert allowance_problems(variant, lib), variant
        for variant in _inside_a_comment(text):
            assert allowance_problems(variant, lib) == [], variant
    # the constant that a pattern names is read in the code of the lib and of the script, and not in a comment
    assert (
        allowance_problems(
            f"allowNoise(SERVER_DOWN, {GOOD_REASON});",
            f"const SERVER_DOWN = {STATUS_PATTERN};",
        )
        == []
    )
    assert allowance_problems(
        f"allowNoise(SERVER_DOWN, {GOOD_REASON});",
        f"// const SERVER_DOWN = {STATUS_PATTERN};",
    )
    assert (
        allowance_problems(
            f"allowNoise(SERVER_DOWN, {GOOD_REASON});",
            f"/* const SERVER_DOWN = /x/;\n */ const SERVER_DOWN = {STATUS_PATTERN};",
        )
        == []
    )


def test_the_escape_rule_counts_each_form_and_lets_a_comment_and_a_pair_pass() -> None:
    for text in (
        'page.on("conso\\u006ce", handler);',
        'route["fe\\u0074ch"]();',
        'playwright.chromium["conn\\u0065ct"](url);',
        'const name = "\\x63onsole";',
        'const name = "cons\\u{6f}le";',
        "const name = `cons\\u006fle`;",
        "const re = /\\u0063onsole/;",
        'const name = "con\\\nsole";',
        'const name = "con\\\r\nsole";',
        'const name = "con\\\rsole";',
        'const name = "con\\\u2028sole";',
        'const name = "con\\\u2029sole";',
        "o.connec\\u0074(1);",
        'const name = "\\\\\\u0063onsole";',
        # the hex digits of both cases
        'const name = "\\x6f";',
        'const name = "\\x6F";',
        'const name = "\\uA000";',
        'const name = "\\ua000";',
    ):
        assert escapes_in(text) == 1, text
        for variant in _after_a_comment(text):
            assert escapes_in(variant) == 1, variant
        for variant in _inside_a_comment(text):
            assert escapes_in(variant) == 0, variant
    assert escapes_in('const both = "\\u0061\\x62";') == 2
    for text in (
        'const text = "a\\nb\\tc\\\\d\\0";',
        'const text = "\\\\u0041 and \\\\x41";',
        "const re = /\\d+\\s\\/x/;",
        'const text = "unicode and hex";',
        "const re = /\\x6z/;",
        "const re = /\\uxyz/;",
        "// o.connec\\u0074(1)",
        "/* \\x63onsole */",
        'const url = "https://example.test/x"; // "\\u0063onsole"',
    ):
        assert escapes_in(text) == 0, text
    # the one that closes a pair of backslashes does not open a new one
    assert escapes_in(r'x = "\\\\u0041";') == 0
    assert escapes_in(r'x = "\\\\\u0041";') == 1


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


def test_the_page_rule_counts_every_mention_of_newpage_and_not_comments() -> None:
    for text in (
        "const page = await context.newPage();",
        "const page = await browser.newPage();",
        "const page = await context.newPage( );",
        "const page = await context.newPage\n  ();",
        "const page = await context .newPage();",
        "const page = await browser.newPage({ viewport: { width: 400, height: 300 } });",
        'const page = await context["newPage"]();',
        "const page = await context?.newPage();",
        "const { newPage } = context;",
        "const open = context.newPage.bind(context);",
        "const page = await (await browser.newContext()).newPage();",
    ):
        assert direct_new_pages(text) == 1, text
        for variant in _after_a_comment(text):
            assert direct_new_pages(variant) == 1, variant
        for variant in _inside_a_comment(text):
            assert direct_new_pages(variant) == 0, variant
    assert direct_new_pages("// context.newPage() would not be tracked") == 0
    assert direct_new_pages("go(); // browser.newPage()") == 0
    assert direct_new_pages("/**\n * context.newPage() would not be tracked\n */") == 0
    assert (
        direct_new_pages("const a = await x.newPage();\nconst b = await y.newPage();")
        == 2
    )
    # a name that only contains the word is no mention
    assert direct_new_pages("const newPageCount = 3; openNewPage(); renewPage();") == 0


# ---- the comment stripper ------------------------------------------------------------------------

# (text, the comments in it, in order). The stripper must blank the characters of those comments and no others.
STRIPPER_SAMPLES = (
    ("a(); // b", ["// b"]),
    ("a(); /* b */ c();", ["/* b */"]),
    ("/* b */ a();", ["/* b */"]),
    ("/*\n * b\n */ a();", ["/*\n * b\n */"]),
    ("a(); /* b\nc */\nd();", ["/* b\nc */"]),
    ('const u = "https://x"; run();', []),
    ("const u = 'http://x'; run(); // c", ["// c"]),
    ("const u = `//x`; run();", []),
    ("const u = `/*x*/`; run();", []),
    ("const u = `a ${ /* c */ b } d`;", ["/* c */"]),
    ("const u = `a ${ b // c\n} d`;", ["// c"]),
    ("const u = `${`//${x}`}`; run(); // c", ["// c"]),
    ("const u = `${ {a: 1}.a }//`; run();", []),
    ("const u = `${ {a: 1}.a /* c */ }`; run();", ["/* c */"]),
    (
        "const u = `${ {a: {b: 1}}.a.b /* c */ } ${ d // e\n}`; run();",
        ["/* c */", "// e"],
    ),
    ("const u = `a\\`b//c`; run();", []),
    ('const u = "a\\"//b"; run();', []),
    ("const u = 'a\\'//b'; run();", []),
    ("const r = /a\\/\\/b/g; run(); // c", ["// c"]),
    ("const r = /[/]x/; run(); // c", ["// c"]),
    ("const r = /[//]/; run();", []),
    # a slash in a class or after a backslash does not end the regular expression: what follows it is still the regex
    ("const r = /[/']/; run(); // c", ["// c"]),
    ("const r = /a\\/'/; run(); // c", ["// c"]),
    ("const r = /'/; run(); // c", ["// c"]),
    ('const r = /"/; run(); // c', ["// c"]),
    ("const r = /`/; run(); // c", ["// c"]),
    ("x = [/a/, /b/]; // c", ["// c"]),
    ("f(/a/); // c", ["// c"]),
    ("return /a\\/b/.test(s); // c", ["// c"]),
    ("const a = b / c; // d", ["// d"]),
    ("const a = x / 2 / 3; run(); // c", ["// c"]),
    ("const a = (x + y) / 2; // c", ["// c"]),
    ("const a = list[0] / 2; // c", ["// c"]),
    ("const a = n++ / 2; // c", ["// c"]),
    ("const a = n-- / 2; // c", ["// c"]),
    ("const a = 'x' / 2; // c", ["// c"]),
    ("if (a) {\n}\n/re/.test(s); // c", ["// c"]),
    ("if (a) {\n}\n/'/.test(s); // c", ["// c"]),
    ("return /'/.test(s); // c", ["// c"]),
    ("typeof /'/; // c", ["// c"]),
    # `break`, `continue` and `debugger` end a statement at a line break, so a `/` on the next line is a regex; as a
    # property they are names, and a `/` after them divides
    ("while (a) break\n/'/.test(s); // c", ["// c"]),
    ("for (;;) continue\n/'/.test(s); // c", ["// c"]),
    ("debugger\n/'/.test(s); // c", ["// c"]),
    ("while (a) { break\n/'/.test(s); } // c", ["// c"]),
    ("const a = x.break / 2; // it's c", ["// it's c"]),
    ("const a = x?.continue / 2; // it's c", ["// it's c"]),
    ("const a = x.debugger / 2; // it's c", ["// it's c"]),
    # the `)` that ends the head of `if`, `while`, `for` and `with` ends a statement: a `/` after it is a regex
    ("if (a) /'/.test(s); // c", ["// c"]),
    ('while (a) /"/.test(s); // c', ["// c"]),
    ("for (;;) /`/.test(s); // c", ["// c"]),
    ("with (o) /'/.test(s); // c", ["// c"]),
    ("if (a) b(); else if (c) /'/.test(s); // c", ["// c"]),
    ("if ((a)) /'/.test(s); // c", ["// c"]),
    ("if (a) /\\/\\//.test(s); run(); // c", ["// c"]),
    ("if (a) x(); const q = (b) / 2; // it's c", ["// it's c"]),
    ("if (a) x(); const q = f(b) / 2 / 3; // it's c", ["// it's c"]),
    ("if (a) b / 2; // it's c", ["// it's c"]),
    ("if (a) 'x' / 2; // it's c", ["// it's c"]),
    ("if (a) /x/ / 2; // it's c", ["// it's c"]),
    # a name before a `.` is a property, so `x.return / 2` divides
    ("const a = x.return / 2; // it's c", ["// it's c"]),
    ("const a = x?.typeof / 2; // it's c", ["// it's c"]),
    ("const a = x.if(b) / 2; // it's c", ["// it's c"]),
    ("const a = x?.while(b) / 2; // it's c", ["// it's c"]),
    ("// don't\nrun();", ["// don't"]),
    ("/* it's */ run();", ["/* it's */"]),
    ("// */ run();", ["// */ run();"]),
    ("/* // */ run(); /* /* */ run2();", ["/* // */", "/* /* */"]),
    ('const s = "abc\nrun(); // c', ["// c"]),
    ("#!/usr/bin/env node\nrun(); // c", ["#!/usr/bin/env node", "// c"]),
    # a `//` comment ends at any line terminator of JavaScript: the line feed, the carriage return, U+2028, U+2029
    ("a(); // b\r\nc();", ["// b"]),
    ("a(); // b\rrun(); // c", ["// b", "// c"]),
    ("a(); // b\u2028run(); // c", ["// b", "// c"]),
    ("a(); // b\u2029run(); // c", ["// b", "// c"]),
    ("#!/usr/bin/env node\u2028run(); // c", ["#!/usr/bin/env node", "// c"]),
    # a block comment holds them all, and a string may hold U+2028
    ("a(); /* b\u2028c */ run();", ["/* b\u2028c */"]),
    ("const s = 'a\u2028// b'; run(); // c", ["// c"]),
    ("", []),
    ("// only", ["// only"]),
    ("/* never closed\nrun();", ["/* never closed\nrun();"]),
    ("a(); // b\nc(); // d\ne(); /* f */", ["// b", "// d", "/* f */"]),
    # a `/` after the `/` that divides starts a regular expression, and so does a `/` after `default`
    ("const a = b / /'/.source; // c", ["// c"]),
    ("const a = b / /\\/\\//.source; run(); // c", ["// c"]),
    ("export default /'/.test(s); // c", ["// c"]),
    # `+ +` is two unary operators before a regular expression; `n ++` and `n --` end a value, so a `/` divides
    ("const a = b + +/'/.source; // c", ["// c"]),
    ("const a = b - -/'/.source; // c", ["// c"]),
    ("const a = n ++ / 2; // it's c", ["// it's c"]),
    ("const a = n -- / 2; // it's c", ["// it's c"]),
    # `of` is a keyword in a `for` head, after what is iterated over; anywhere else it is a name and a `/` divides
    ("for (const k of /'/g.exec(s)) ; // c", ["// c"]),
    ("const q = of / 2; // it's c", ["// it's c"]),
    ("const q = x.of / 2; // it's c", ["// it's c"]),
    ("for (const k of of / 2) ; // it's c", ["// it's c"]),
    ("for (let i = of / 2; i < 3; i++) ; // it's c", ["// it's c"]),
    ("for (of of /'/) ; // c", ["// c"]),
    ("async function h() {\n  for await (const k of /'/g.exec(s)) ; // c\n}", ["// c"]),
    ("async function h() {\n  for await (const k of b) /'/.test(s); // c\n}", ["// c"]),
    # the `}` of an object literal, a function expression or a class expression ends a value: a `/` divides
    ("const q = {} / 2; // it's c", ["// it's c"]),
    ("const q = { a: {} } / 2; // it's c", ["// it's c"]),
    ("const q = a ? {} : {} / 2; // it's c", ["// it's c"]),
    ("const q = a ?.5 : {} / 2; // it's c", ["// it's c"]),
    ("const q = { m() {} } / 2; // it's c", ["// it's c"]),
    ("const q = { get a() { return 1; } } / 2; // it's c", ["// it's c"]),
    ("const f = function () {} / 2; // it's c", ["// it's c"]),
    ("const f = function g() {} / 2; // it's c", ["// it's c"]),
    ("const f = function* g() {} / 2; // it's c", ["// it's c"]),
    ("const f = function* () {} / 2; // it's c", ["// it's c"]),
    ("const f = async function () {} / 2; // it's c", ["// it's c"]),
    ("const f = function ({ a }) {} / 2; // it's c", ["// it's c"]),
    ("const f = function (a = {}) {} / 2; // it's c", ["// it's c"]),
    ("const K = class {} / 2; // it's c", ["// it's c"]),
    ("const K = class A extends B {} / 2; // it's c", ["// it's c"]),
    ("const K = class extends (a ? b : c) {} / 2; // it's c", ["// it's c"]),
    ("const K = class extends a.b {} / 2; // it's c", ["// it's c"]),
    # a function is an expression after these words too
    ("const g = () => { return function () {} / 2; }; // it's c", ["// it's c"]),
    ("const g = typeof function () {} / 2; // it's c", ["// it's c"]),
    ("const g = void function () {} / 2; // it's c", ["// it's c"]),
    ("const g = delete function () {} / 2; // it's c", ["// it's c"]),
    ("const g = 1 in function () {} / 2; // it's c", ["// it's c"]),
    ("const g = a instanceof function () {} / 2; // it's c", ["// it's c"]),
    ("const g = new function () {} / 2; // it's c", ["// it's c"]),
    ("function h() { throw function () {} / 2; } // it's c", ["// it's c"]),
    ("async function h() { await function () {} / 2; } // it's c", ["// it's c"]),
    ("function* h() { yield function () {} / 2; } // it's c", ["// it's c"]),
    ("switch (a) { case function () {} / 2: break; } // it's c", ["// it's c"]),
    # the same inside a `${ }`, and after the `of` of a `for` head
    ("const u = `${ {} / 2 }`; // it's c", ["// it's c"]),
    ("const u = `${ function () {} / 2 }`; // it's c", ["// it's c"]),
    ("for (const k of {} / 2) ; // it's c", ["// it's c"]),
    ("for (const k of function () {} / 2) ; // it's c", ["// it's c"]),
    ("export default {} / 2; // it's c", ["// it's c"]),
    # the `}` of a block, a function declaration or a class declaration ends a statement: a `/` starts a regular expression
    ("{}\n/'/.test(s); // c", ["// c"]),
    ("function f() {}\n/'/.test(s); // c", ["// c"]),
    ("function f({ a }) {}\n/'/.test(s); // c", ["// c"]),
    ("function* f() {}\n/'/.test(s); // c", ["// c"]),
    ("class K {}\n/'/.test(s); // c", ["// c"]),
    ("class K { m() {} }\n/'/.test(s); // c", ["// c"]),
    ("async function f() {}\n/'/.test(s); // c", ["// c"]),
    ("export default function () {}\n/'/.test(s); // c", ["// c"]),
    ("export default function* () {}\n/'/.test(s); // c", ["// c"]),
    ("export default class {}\n/'/.test(s); // c", ["// c"]),
    ("export default async function () {}\n/'/.test(s); // c", ["// c"]),
    ("const f = () => {}\n/'/.test(s); // c", ["// c"]),
    ("const f = async (a) => {}\n/'/.test(s); // c", ["// c"]),
    ("if (a) b(); else {}\n/'/.test(s); // c", ["// c"]),
    ("try {} finally {}\n/'/.test(s); // c", ["// c"]),
    ("try {} catch (e) {}\n/'/.test(s); // c", ["// c"]),
    ("do {} while (a)\n/'/.test(s); // c", ["// c"]),
    ("lab: {}\n/'/.test(s); // c", ["// c"]),
    ("switch (a) {\ncase 1: {}\n/'/.test(s);\n} // c", ["// c"]),
    # a label, a `case`, `??`, `?.`, a property that is called `in`, `default`, `async` or `class` do not make an expression
    ("const q = { a: 1, class: 2 };\n{}\n/'/.test(s); // c", ["// c"]),
    ("const q = a ?? b; lab: {}\n/'/.test(s); // c", ["// c"]),
    ("const q = a?.b; lab: {}\n/'/.test(s); // c", ["// c"]),
    ("const q = a.in\n{}\n/'/.test(s); // c", ["// c"]),
    ("const q = a.in\nfunction f() {}\n/'/.test(s); // c", ["// c"]),
    ("const q = a.default\nfunction f() {}\n/'/.test(s); // c", ["// c"]),
    ("const q = a.async\nfunction f() {}\n/'/.test(s); // c", ["// c"]),
    ("const q = a.class\n{}\n/'/.test(s); // c", ["// c"]),
    ("for (const k of b) {}\n/'/.test(s); // c", ["// c"]),
    ("for (const { a } of b) {}\n/'/.test(s); // c", ["// c"]),
    # a `/` at the start of the text or of a `${ }`, and after each word that starts an expression, starts a
    # regular expression
    ("/'/.test(s); // c", ["// c"]),
    ("const u = `${ /'/.test(s) }`; // c", ["// c"]),
    ("switch (a) { case /'/.test(s): break; } // c", ["// c"]),
    ("const q = a in /'/.source; // c", ["// c"]),
    ("delete /'/.x; // c", ["// c"]),
    ("void /'/.test(s); // c", ["// c"]),
    ("function h() { throw /'/.source; } // c", ["// c"]),
    ("const q = new /'/.constructor(); // c", ["// c"]),
    ("if (a) b(); else /'/.test(s); // c", ["// c"]),
    ("do /'/.test(s); while (a) // c", ["// c"]),
    ("function* h() { yield /'/.source; } // c", ["// c"]),
    ("async function h() { await /'/.source; } // c", ["// c"]),
    ("const q = a instanceof /'/.constructor; // c", ["// c"]),
    # a `function` or a `class` after a `)` and a line break is a declaration, and so is a function after a `case`
    ("foo()\nfunction f() {}\n/'/.test(s); // c", ["// c"]),
    ("foo()\nclass K {}\n/'/.test(s); // c", ["// c"]),
    # the value of a key is an expression; a `{` after `return` is an object literal; after `;` or `{` it is a block
    ("const q = { a: function () {} / 2 }; // it's c", ["// it's c"]),
    ("switch (a) {\ncase 1: function f() {}\n/'/.test(s);\n} // c", ["// c"]),
    ("switch (a) { case 1: function f() {}\n/'/.test(s); // c\n}", ["// c"]),
    ("const g = () => { return {} / 2; }; // it's c", ["// it's c"]),
    ("const x = 1;\n{}\n/'/.test(s); // c", ["// c"]),
    ("{\n{}\n/'/.test(s);\n} // c", ["// c"]),
    # `of` is a name after a `.` and after a value that no `for` head iterates over; after `)` a `/` divides
    ("for (const k of x.of / 2) ; // it's c", ["// it's c"]),
    ("a\nof / 2; // it's c", ["// it's c"]),
    ("for (const k of (b) / 2) ; // it's c", ["// it's c"]),
    ("for (let i = a.of / 2; i < 1; i++) { break; } // it's c", ["// it's c"]),
    # a class expression in parentheses, a class and a block at one depth, an object in a conditional, a function
    # expression before a block, a `class` that is no keyword
    ("const K = (class {} / 2); // it's c", ["// it's c"]),
    ("f(class {} / 2); // it's c", ["// it's c"]),
    ("const K = class {};\n{}\n/'/.test(s); // c", ["// c"]),
    ("const q = a ? { k: 1 } : {} / 2; // it's c", ["// it's c"]),
    ("const f = function () {};\nif (a) {}\n/'/.test(s); // c", ["// c"]),
    ('import { a, class as c } from "m";\n{}\n/\'/.test(s); // c', ["// c"]),
    ("const x = 1;\nexport { x as class };\n{}\n/'/.test(s); // c", ["// c"]),
    ("const q = (class { m() {} }) / 2; // it's c", ["// it's c"]),
    ("const q = { class() {} } / 2; // it's c", ["// it's c"]),
    # the object after `return` in a method of a class, and the object that is the value of a key called `class`
    ("class A { m() { return { a: 1 } / 2; } } // it's c", ["// it's c"]),
    ("const o = { class: { a: 1 } / 2 }; // it's c", ["// it's c"]),
    # a property called `class` is no class: the `{` after it holds an object, and a `/` after that `}` divides
    ("x.class; const q = { a: 1 } / 2; // it's c", ["// it's c"]),
    ("x?.class; const q = { a: 1 } / 2; // it's c", ["// it's c"]),
    # a `/` after each character that allows a regular expression starts one: ( [ , = : ? ! & | { ; + - * % < > ~ ^
    ("f(/'/.source); // c", ["// c"]),
    ("const q = [/'/, 1]; // c", ["// c"]),
    ("f(a, /'/.source); // c", ["// c"]),
    ("const q = /'/.source; // c", ["// c"]),
    ("const q = a ? 1 : /'/.source; // c", ["// c"]),
    ("const q = a ? /'/.source : 1; // c", ["// c"]),
    ("const q = !/'/.test(s); // c", ["// c"]),
    ("const q = a && /'/.test(s); // c", ["// c"]),
    ("const q = a || /'/.test(s); // c", ["// c"]),
    ("const q = a & /'/.source; // c", ["// c"]),
    ("const q = a | /'/.source; // c", ["// c"]),
    ("const q = a ?? /'/.source; // c", ["// c"]),
    ("{ /'/.test(s); } // c", ["// c"]),
    ("a(); /'/.test(s); // c", ["// c"]),
    ("const q = 1 + /'/.source; // c", ["// c"]),
    ("const q = 1 - /'/.source; // c", ["// c"]),
    ("const q = 2 * /'/.source; // c", ["// c"]),
    ("const q = 2 % /'/.source; // c", ["// c"]),
    ("const q = 1 < /'/.source; // c", ["// c"]),
    ("const q = 1 > /'/.source; // c", ["// c"]),
    ("const q = ~/'/.source; // c", ["// c"]),
    ("const q = 1 ^ /'/.source; // c", ["// c"]),
    # a function declaration after `;`, `{`, `}` or another declaration is a statement, and a regular expression
    # may follow its `}`
    ("a(); function f() {} /'/.test(s); // c", ["// c"]),
    ("{ function f() {} /'/.test(s); } // c", ["// c"]),
    ("{} function f() {} /'/.test(s); // c", ["// c"]),
    ("function f() {}\nfunction g() {}\n/'/.test(s); // c", ["// c"]),
    # a name that contains a keyword is a name
    ("const q = x_if(b) / 2; // it's c", ["// it's c"]),
    ("const q = a$return / 2; // it's c", ["// it's c"]),
    # an `of` in parentheses that no `for` head owns is a name, and a `for` head inside a call is a head
    ("foo(function () { a\nof / 2; }); // it's c", ["// it's c"]),
    ("foo(function () { for (const k of /'/g.exec(s)) ; }); // c", ["// c"]),
    # a class that extends a call with an object in it, and a label after a conditional
    ("const K = class extends f({}) {} / 2; // it's c", ["// it's c"]),
    ("const q = a ? b : c;\nlab: {}\n/'/.test(s); // c", ["// c"]),
    # a function after a name on a line of its own, names with _ and $, `>` before an object
    ("a\nfunction f() {}\n/'/.test(s); // c", ["// c"]),
    ("const q = _if(b) / 2; // it's c", ["// it's c"]),
    ("const q = $if(b) / 2; // it's c", ["// it's c"]),
    ("const q = 1 > {} / 2; // it's c", ["// it's c"]),
    # a closer with nothing open, and a regular expression that the line does not close: no JavaScript, and the scan
    # goes on after them
    ("} // c", ["// c"]),
    (") // c", ["// c"]),
    ("} a ? b : c; // c", ["// c"]),
    ("const r = /abc\nrun(); // c", ["// c"]),
)


def _blanked(text: str, comments: list[str]) -> str:
    "`text` with the characters of each listed comment (found in order) turned into spaces, newlines kept."
    out, cursor = list(text), 0
    for comment in comments:
        start = text.index(comment, cursor)
        cursor = start + len(comment)
        for index in range(start, cursor):
            if out[index] != "\n":
                out[index] = " "
    return "".join(out)


# The samples that no parser reads: a string or a regular expression that the line does not close, a comment that
# never closes, and a closer with nothing open. The stripper must not let one broken line swallow what follows, and
# must not fail on a closer without its opener, so these stay samples, and the test below names them.
NOT_JAVASCRIPT = (
    'const s = "abc\nrun(); // c',
    "/* never closed\nrun();",
    "} // c",
    ") // c",
    "} a ? b : c; // c",
    "const r = /abc\nrun(); // c",
)
# JavaScript that acorn 8.17 does not parse and V8 does. After `?.` acorn reads a keyword such as `typeof` as an
# operator. After `of`, `await` and `yield`, and after the `async function` of an expression, it reads the `}` of a
# function expression as the end of a block. It reads an `of` that follows a value as a keyword, also outside a `for`
# head (`a` and `of / 2` on two lines). The `/` that follows starts a regular expression to it. V8 divides in each
# (the test below has V8 compile every one of them), and so does the stripper.
ACORN_CANNOT_PARSE = (
    "const a = x?.typeof / 2; // it's c",
    "const f = async function () {} / 2; // it's c",
    "async function h() { await function () {} / 2; } // it's c",
    "function* h() { yield function () {} / 2; } // it's c",
    "for (const k of function () {} / 2) ; // it's c",
    "a\nof / 2; // it's c",
    "foo(function () { a\nof / 2; }); // it's c",
)


# What the stripper gets wrong on purpose, because the fix is more code than the form is worth. (1) A regular expression
# right after a prefix `++` or `--`. The characters `++` end a value when they follow one (`n++ / 2`) and do not when they
# come first (`++/a/.lastIndex`), and the stripper reads both as the first. (2) A regular expression on the line after
# `break label` or `continue label`: the label is a name, and a `/` after a name divides, but here a line break ends the
# statement. (3) A regular expression on the line after the string that ends an `import` or an `export ... from`:
# the same, a string is a value and a `/` after it divides. Each needs the scan to know the statement that it is in. The
# test below pins the errors, so a fix that makes one go away has to remove its limit from this list and from the README.
STRIPPER_LIMITS = (
    "++/'/.lastIndex; // c",
    "-- /'/.lastIndex; // c",
    "a: while (b) break a\n/'/.test(s); // c",
    "a: while (b) continue a\n/'/.test(s); // c",
    'import x from "y"\n/\'/.test(s); // c',
    'export * from "y"\n/\'/.test(s); // c',
    'import "y"\n/\'/.test(s); // c',
)


def test_the_comment_stripper_blanks_comments_and_keeps_everything_else() -> None:
    for text, comments in STRIPPER_SAMPLES:
        expected = _blanked(text, comments)
        stripped = strip_comments(text)
        assert stripped == expected, (text, stripped, expected)
        assert len(stripped) == len(text), text
        assert stripped.count("\n") == text.count("\n"), text
        assert strip_comments(stripped) == stripped, (
            text
        )  # the code that remains has no comment


# A real parser reads the same texts. `node` runs acorn over a JSON file of {key: text} and answers, for each key, the
# text with the characters of its comments (and of a `#!` line) turned into spaces and the line feeds kept, or null
# when the text is not JavaScript. The answer is what `strip_comments` must give.
_ACORN_BLANKER = r"""
const fs = require('node:fs');
const acorn = require(process.argv[1]);
const items = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const out = {};
for (const [key, text] of Object.entries(items)) {
  let comments = [];
  let parsed = false;
  for (const sourceType of ['module', 'script']) {
    comments = [];
    try {
      acorn.parse(text, { ecmaVersion: 'latest', sourceType, allowHashBang: true, allowReturnOutsideFunction: true, onComment: comments });
      parsed = true;
      break;
    } catch (error) {
      // the next source type
    }
  }
  if (!parsed) { out[key] = null; continue; }
  const inside = new Set();
  for (const c of comments) for (let k = c.start; k < c.end; k += 1) inside.add(k);
  if (text.startsWith('#!')) {
    const found = text.search(/[\n\r\u2028\u2029]/);
    for (let k = 0; k < (found === -1 ? text.length : found); k += 1) inside.add(k);
  }
  const chars = [];
  let index = 0;
  for (const char of text) { chars.push(char !== '\n' && inside.has(index) ? ' ' : char); index += char.length; }
  out[key] = chars.join('');
}
process.stdout.write(JSON.stringify(out));
"""


def _acorn_blanked(tmp_path: Path, texts: dict[str, str]) -> dict[str, str | None]:
    """What acorn reads as code in each text. Skips the test when `node` or the `acorn` of `node_modules` (an `npm ci`) is missing."""
    acorn = ROOT / "node_modules" / "acorn"
    node = shutil.which("node")
    if node is None or not (acorn / "package.json").is_file():
        pytest.skip("node or node_modules/acorn is not there")
    items = tmp_path / "items.json"
    items.write_text(
        json.dumps(texts), encoding="utf-8"
    )  # ASCII only: U+2028 is escaped
    done = subprocess.run(
        [node, "-e", _ACORN_BLANKER, str(acorn), str(items)],
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    assert done.returncode == 0, done.stderr[-2000:]
    return json.loads(done.stdout)


def test_the_comment_stripper_agrees_with_a_real_parser_on_the_scripts(
    tmp_path: Path,
) -> None:
    """acorn lists the comments of each script. The stripper blanks the same characters, so every rule reads
    the code that a parser reads."""
    paths = sorted((ROOT / "tools").rglob("*.mjs"))
    assert len(paths) >= 40, len(paths)
    texts = {str(path): path.read_text(encoding="utf-8") for path in paths}
    expected = _acorn_blanked(tmp_path, texts)
    different, unparsed = [], []
    for path in paths:
        text, theirs = texts[str(path)], expected[str(path)]
        if theirs is None:
            unparsed.append(str(path.relative_to(ROOT)))
            continue
        ours = strip_comments(text)
        if ours != theirs:
            first = next(
                (
                    i
                    for i, (a, b) in enumerate(zip(ours, theirs, strict=False))
                    if a != b
                ),
                min(len(ours), len(theirs)),
            )
            different.append(
                (str(path.relative_to(ROOT)), text.count("\n", 0, first) + 1)
            )
    assert unparsed == [], unparsed
    assert different == []


def test_the_samples_of_the_stripper_say_what_a_real_parser_reads(
    tmp_path: Path,
) -> None:
    """The samples are the tests of the stripper, so a wrong sample would pin a wrong stripper. Each sample that is
    JavaScript must have exactly the comments that its list names, as acorn reads them. The samples that acorn does
    not read are named (six are not JavaScript, the others are forms that acorn gets wrong and V8 takes, see the
    next test), so a parser option that drops more of them fails here."""
    texts = {str(index): text for index, (text, _) in enumerate(STRIPPER_SAMPLES)}
    theirs = _acorn_blanked(tmp_path, texts)
    unparsed = []
    for index, (text, comments) in enumerate(STRIPPER_SAMPLES):
        read = theirs[str(index)]
        if read is None:
            unparsed.append(text)
            continue
        assert read == _blanked(text, comments), (text, read, comments)
    assert sorted(unparsed) == sorted(NOT_JAVASCRIPT + ACORN_CANNOT_PARSE), unparsed


def test_the_known_limits_of_the_stripper_are_still_limits(tmp_path: Path) -> None:
    """Each limit is JavaScript that a parser reads, and the stripper reads it differently. A limit that
    the stripper has overcome is a line to take out of `STRIPPER_LIMITS` and of the README."""
    theirs = _acorn_blanked(
        tmp_path, {str(index): text for index, text in enumerate(STRIPPER_LIMITS)}
    )
    for index, text in enumerate(STRIPPER_LIMITS):
        read = theirs[str(index)]
        assert read is not None, text
        assert read == _blanked(text, ["// c"]), text
        assert strip_comments(text) != read, text


def test_the_samples_that_acorn_cannot_parse_are_scripts_to_v8(tmp_path: Path) -> None:
    """The stripper follows V8 where acorn is wrong, so V8 has to take each of those samples. Each ends in a comment
    that holds a quote: if the `/` in it started a regular expression, the text would not compile, so a sample that
    compiles is a sample in which the `/` divides. `vm.Script` compiles and does not run. The last text is a control:
    it is no script, so a check that takes every text fails on it."""
    node = shutil.which("node")
    if node is None:
        pytest.skip("node is not there")
    items = tmp_path / "items.json"
    control = "const a = ; // it's c"
    items.write_text(json.dumps([*ACORN_CANNOT_PARSE, control]), encoding="utf-8")
    program = (
        "const vm = require('node:vm'); const fs = require('node:fs');"
        "const texts = JSON.parse(fs.readFileSync(process.argv[1], 'utf8'));"
        "process.stdout.write(JSON.stringify(texts.map((text) => {"
        "try { new vm.Script(text); return true; } catch (error) { return false; } })));"
    )
    done = subprocess.run(
        [node, "-e", program, str(items)],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    assert done.returncode == 0, done.stderr[-2000:]
    assert json.loads(done.stdout) == [*[True] * len(ACORN_CANNOT_PARSE), False]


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
