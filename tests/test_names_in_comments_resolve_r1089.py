"""R1089: the routes, the private functions and the identifiers that comments and pages name exist.

Reading the comments, docstrings and pages that point at *other* code, against that code, found names
that had been wrong from the start or had been renamed:

* ``static.py`` told the reader that the ``/fonts/`` and ``/icons/`` extension whitelists were the
  same defence as the one on ``/api/locales/``; the locale files are served at
  ``/static/locales/<file>.json`` (``serve_locales``).  The R112 test header said the same, and
  called the view ``serve_locale``;
* the debug line of the Bark test route began ``/api/notification/test-bark``; the route is
  ``/api/test-bark``.  (The R119 test named the wrong route in its docstring too, and a docstring
  of ``test_frontend_input_range_parity`` sent the settings panel to ``/api/feedback-config``, which
  it never fetched: it reads ``/api/get-feedback-prompts``);
* ``_track_event_inflight`` said it ran "after ``_create_event`` queued the event" (there is no
  such function; ``send_notification`` calls it), ``_send_with_optional_gzip`` said it was really
  ``_send_with_optional_compressed`` (nothing of the kind exists), and the docstring of
  ``_qualified_name`` in ``silent_failure_audit.py`` said it returned ``module_level`` where the
  code returns ``<module>``;
* ``docs/perf-mcp-cold-start*.md`` described the SSE round trip as ``task_status_change`` (the event
  is ``task_changed``; ``_on_task_status_change`` is the callback that emits it);
* ``docs/i18n.md`` credited ICU4J 74 with a ``MessageFormatter.formatWithBidiIsolate`` (the API is the
  draft ``MessageFormatter.Builder.setBidiIsolation`` of ICU 78), said the cap of 256 entries of the
  ICU compile cache "matches FormatJS's default ``maxCacheSize``" (FormatJS has no such option; the
  test of the cache said the same) and that day.js, luxon and date-fns-tz all inherit the thresholds
  of moment.js (day.js's ``relativeTime`` plugin does; the others were never looked up);
  ``docs/mcp_tools*.md`` named the middleware chain by four shorthand names and left out
  ``ToolCallCounterMiddleware`` (ours) and ``DereferenceRefsMiddleware`` (FastMCP's own).

What this module pins:

* (A) every route a comment, a docstring, a string or a page writes (``/api/...``, ``/static/...``,
  ``/fonts/...``, ``/icons/...``, ``/sounds/...`` and the few single files the app serves), in
  backticks or not, fenced or not, bare or after the address of the local server, is served by the
  real Web UI's URL map; a placeholder stands for a segment of any kind, a ``*`` or a trailing ``/``
  for a prefix, and a trailing lone placeholder (``/api/system/<endpoint>``) for any route below
  that prefix.  Flask's ``/static/<path:filename>`` answers for any name, so the URL map cannot say
  that a file is gone: every file such a route names under a folder the app serves from
  (``/static/js/app.js``, ``/icons/icon.svg``, ``/sounds/deng.wav``) must also be in the package;
* (B) every private name (``_name``, ``Class._name``) a comment, a docstring or a living page puts in
  backticks is used by some code, as a name and not only in another comment;
* (C) every identifier (``snake_case``, ``UPPER_SNAKE``, ``CamelCase``, ``lowerCamel``, and dotted
  chains of names) that a comment, a docstring or a living page puts in backticks is a name of the
  repo: one the code or a test uses, a script or a test module, a word of a data file (the
  configuration template, the manifests, the locales, the dashboards), or a metric ``/metrics``
  builds.  What the comments of a data file say does not count, or a comment would vouch for its
  own name; nor does what the strings and docstrings of the tests say: that is where the stale
  names of the past are kept.

The few names that are somebody else's, a placeholder, a name a page says is gone, or a name a page
proposes, are listed with the reason; where the name belongs to a library that is installed, it is
looked up there.  ``tests/`` is out of scope on purpose (its docstrings say what a test looked at when
it was written), and so are the dated records, the changelogs and the generated pages.  The scanners
are tested on small samples, so that a pin that matches nothing cannot pass unseen.

Pattern: A (documentation vs. repository facts).
"""

from __future__ import annotations

import ast
import functools
import importlib
import inspect
import io
import re
import tokenize
from collections import defaultdict
from collections.abc import Callable, Mapping
from pathlib import Path

import pytest
from werkzeug.routing import Map

from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_routes import system as system_routes
from tests.test_documented_commands_and_endpoints_exist_r872 import (
    concrete,
    is_served,
    living_docs,
    read,
    rel,
    served_first_segments,
)
from tests.test_references_into_the_code_resolve_r1088 import (
    commented_files,
    is_ours,
    line_of,
    repo_files,
    unfenced,
)

REPO = Path(__file__).resolve().parents[1]

Mention = tuple[int, str]

# --------------------------------------------------------------------------- (A) routes

#: ``<id>``, ``<int:index>``, ``{task_id}``: a segment of any kind.
_PLACEHOLDER = r"<[A-Za-z_][\w:]*>|\{[A-Za-z_]\w*\}"
_SEGMENT = rf"(?:[A-Za-z0-9_\-.*]|{_PLACEHOLDER})+"
#: Where a route may follow a host: the local server, written as an address or as a variable.
_LOCAL_HOST = (
    r"(?:https?://)?(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1\]|<[A-Za-z_][\w\-]*>|\{[A-Za-z_]\w*\}"
    r"|\$\{[^}\s]+\}|\$[A-Za-z_]\w*)(?::(?:\d{2,5}|<[A-Za-z_]\w*>|\{[A-Za-z_]\w*\}|\$\{[^}\s]+\}))?"
)


def route_pattern(first_segments: frozenset[str]) -> re.Pattern[str]:
    """A route of the app: one of its first segments (and not the start of a longer word: ``/apidocs``
    is not ``/api`` and ``docs``), then segments, with an optional host before it."""
    first = "|".join(re.escape(name) for name in sorted(first_segments))
    path = rf"/(?:{first})(?![A-Za-z0-9_\-])(?:/{_SEGMENT})*/?"
    after_host = rf"{_LOCAL_HOST}(?P<hosted>{path})"
    bare = rf"(?<![A-Za-z0-9_.\\/<>{{}}:$\-])(?P<bare>{path})"
    return re.compile(f"{after_host}|{bare}")


def route_mentions(text: str, pattern: re.Pattern[str]) -> list[Mention]:
    """Each route ``text`` names, with its line (a trailing full stop is the sentence's)."""
    found: list[Mention] = []
    for match in pattern.finditer(text):
        written = match.group("hosted") or match.group("bare")
        if "..." in written:
            continue  # an ellipsis, not a segment
        found.append((line_of(text, match.start()), written.rstrip(".")))
    return found


def rule_starts_with(url_map: Map, start: str) -> bool:
    """Whether some rule of the app begins with ``start`` (placeholders filled)."""
    return any(
        concrete(rule.rule).startswith(concrete(start)) for rule in url_map.iter_rules()
    )


def route_is_served(url_map: Map, route: str) -> bool:
    """Whether ``route`` is served: as it is (``is_served``: placeholders filled, a trailing ``/``
    a prefix); written as a family (``/api/system/<endpoint>``), as a prefix of some rule; or with a
    ``*`` in it (``/static/js/*``, ``/api/te*``), when what comes before the star is served or the
    start of some rule."""
    if "*" in route:
        start = route.split("*", 1)[0]
        return is_served(url_map, start) or rule_starts_with(url_map, start)
    family = re.fullmatch(rf"(.*/)(?:{_PLACEHOLDER})/?", route)
    if family and rule_starts_with(url_map, family.group(1)):
        return True
    return is_served(url_map, route)


@pytest.fixture(scope="module")
def url_map() -> Map:
    ui = WebFeedbackUI(
        prompt="r1089", task_id="r1089-ui", auto_resubmit_timeout=0, port=19089
    )
    return ui.app.url_map


@functools.cache
def page_texts() -> dict[str, str]:
    """The living pages (``living_docs``) by file name."""
    return {rel(path): read(path) for path in living_docs()}


@functools.cache
def corpus_texts() -> dict[str, str]:
    """The whole text of every file whose routes are read: the code, its configuration and the pages."""
    return {rel(path): read(path) for path in commented_files()} | page_texts()


def named_routes(url_map: Map, texts: dict[str, str]) -> list[tuple[str, int, str]]:
    """Each route that ``texts`` (by file name) write, as ``(file, line, route)``."""
    pattern = route_pattern(served_first_segments(url_map))
    return [
        (name, line, route)
        for name, text in texts.items()
        for line, route in route_mentions(text, pattern)
    ]


def unserved_routes(url_map: Map, texts: dict[str, str]) -> list[str]:
    """``file:line: route`` for each route the app does not serve."""
    return [
        f"{name}:{line}: {route}"
        for name, line, route in named_routes(url_map, texts)
        if not route_is_served(url_map, route)
    ]


#: The folders of the package that the app serves files from, by the first segment of the route:
#: ``/static/js/app.js`` is the file ``static/js/app.js`` (``/static/<path:filename>`` answers for
#: any name, so the URL map cannot say that a file is gone).
ASSET_FOLDERS = ("static", "icons", "sounds", "fonts")
PACKAGE = REPO / "src" / "ai_intervention_agent"
FILE_NAME = re.compile(r"\.[A-Za-z0-9]+$")


def named_assets(url_map: Map, texts: dict[str, str]) -> list[tuple[str, int, str]]:
    """Each route of ``named_routes`` that is one file under a folder of ``ASSET_FOLDERS`` (it ends
    in an extension and has no placeholder or star)."""
    return [
        (name, line, route)
        for name, line, route in named_routes(url_map, texts)
        if route.split("/")[1] in ASSET_FOLDERS
        and FILE_NAME.search(route)
        and not re.search(r"[<>{}*]", route)
    ]


def missing_assets(url_map: Map, texts: dict[str, str]) -> list[str]:
    """``file:line: route`` for each file that ``named_assets`` finds and the package does not have."""
    return [
        f"{name}:{line}: {route}"
        for name, line, route in named_assets(url_map, texts)
        if not (PACKAGE / route.lstrip("/")).is_file()
    ]


# --------------------------------------------------------------------------- (B) private names

#: ``_name``, ``Class._name`` or ``self._name``, with or without ``()``, between backticks.
PRIVATE_NAME = re.compile(
    r"(?<!`)(`{1,2})(?:[A-Za-z_]\w*\.)*(?P<name>_[A-Za-z][A-Za-z0-9_]{2,})(?:\(\))?\1(?!`)"
)

#: Names a comment or a page may use although no code of the repo has them, and why.
NOT_OURS: dict[str, str] = {
    "_adjust_thread_count": "a private method of the standard library's ThreadPoolExecutor, that a comment says not to override",
    "_shutdown": "``threading._shutdown`` and the flag ``ThreadPoolExecutor._shutdown``, standard-library names a comment explains",
    "_python_exit": "the function the standard library's concurrent.futures registers to stop its workers",
    "_emph_": "what Markdown linters rewrite *emph* into, in the history of a script",
    "_HAS_FOO": "a placeholder in the rule about guarding optional imports",
    "_formatLogs": "the function a page says was shipped with a bug and is gone with its UI consumer",
}

PY = ".py"


def python_parts(text: str) -> tuple[set[str], list[Mention]]:
    """The names the code of a Python file uses (name tokens, and the words of strings that are not
    statements by themselves) and its comments and docstrings, as ``(line, text)``."""
    try:
        tree = ast.parse(text)
    except SyntaxError:
        return set(re.findall(r"[A-Za-z_]\w*", text)), []
    documentation: set[int] = set()
    for node in ast.walk(tree):
        if (
            isinstance(node, ast.Expr)
            and isinstance(node.value, ast.Constant)
            and isinstance(node.value.value, str)
        ):
            documentation.update(
                range(
                    node.value.lineno, (node.value.end_lineno or node.value.lineno) + 1
                )
            )
    names: set[str] = set()
    prose: list[Mention] = []
    for token in tokenize.generate_tokens(io.StringIO(text).readline):
        line = token.start[0]
        if token.type == tokenize.NAME:
            names.add(token.string)
        elif token.type == tokenize.STRING and line not in documentation:
            names.update(re.findall(r"[A-Za-z_]\w*", token.string))
        elif token.type == tokenize.STRING or token.type == tokenize.COMMENT:
            prose.append((line, token.string))
    return names, prose


BLOCK_COMMENT = re.compile(r"/\*.*?\*/|<!--.*?-->", re.S)
LINE_COMMENT = re.compile(r"(?<![:\"'`\\])//[^\n]*")


def script_parts(text: str) -> tuple[set[str], list[Mention]]:
    """The same for JavaScript, TypeScript, CSS and HTML: comments are ``/* */``, ``<!-- -->`` and
    ``//`` up to the end of the line (not the ``//`` of ``https://``)."""
    prose: list[Mention] = []
    for pattern in (BLOCK_COMMENT, LINE_COMMENT):
        prose.extend(
            (line_of(text, m.start()), m.group(0)) for m in pattern.finditer(text)
        )
        text = pattern.sub(lambda m: re.sub(r"[^\n]", " ", m.group(0)), text)
    return set(re.findall(r"[A-Za-z_]\w*", text)), prose


def hash_parts(text: str) -> tuple[set[str], list[Mention]]:
    """The same for TOML, YAML, shell, INI and the Makefile: a comment starts with ``#`` at the
    start of a line or after a blank."""
    code: list[str] = []
    prose: list[Mention] = []
    for number, line in enumerate(text.split("\n"), start=1):
        if line.lstrip().startswith("#"):
            prose.append((number, line))
            continue
        before, sep, after = line.partition(" #")
        code.append(before)
        if sep:
            prose.append((number, after))
    return set(re.findall(r"[A-Za-z_]\w*", "\n".join(code))), prose


def parts_of(path: Path) -> tuple[set[str], list[Mention]]:
    text = read(path)
    if path.suffix == PY:
        return python_parts(text)
    if path.suffix in {".js", ".mjs", ".cjs", ".ts", ".css", ".html"}:
        return script_parts(text)
    if path.suffix == ".json":
        return set(re.findall(r"[A-Za-z_]\w*", text)), []
    return hash_parts(text)


@functools.cache
def code_names_and_prose() -> tuple[frozenset[str], dict[str, list[Mention]]]:
    """The names used by the code of the repo (``commented_files``), and the prose in it by file."""
    names: set[str] = set()
    prose: dict[str, list[Mention]] = {}
    for path in commented_files():
        used, comments = parts_of(path)
        names |= used
        if comments:
            prose[rel(path)] = comments
    return frozenset(names), prose


DEFINITION = re.compile(
    r"^[ \t]*(?:async[ \t]+)?(?:def|class)[ \t]+(_\w+)|^(_\w+)[ \t]*[:=]", re.M
)


@functools.cache
def defined_in_tests() -> frozenset[str]:
    """The private names the tests define (a function, a class, or a module-level constant): a
    comment may point at a fixture or a helper there.  A name that a test only calls or mentions
    does not count, so a test cannot keep a stale name in a comment alive."""
    defined: set[str] = set()
    for path in sorted((REPO / "tests").rglob("*.py")):
        for match in DEFINITION.finditer(read(path)):
            defined.add(match.group(1) or match.group(2))
    return frozenset(defined)


def known_private_names() -> frozenset[str]:
    """Every private name a comment may name: used by the code, defined by the tests, or left out."""
    names, _prose = code_names_and_prose()
    return names | defined_in_tests() | frozenset(NOT_OURS)


def private_names(text: str) -> list[Mention]:
    return [
        (line_of(text, m.start()), m.group("name")) for m in PRIVATE_NAME.finditer(text)
    ]


def code_prose() -> dict[str, list[Mention]]:
    """The comments and docstrings of the code of the repo, as ``(line, text)`` by file."""
    return code_names_and_prose()[1]


def mentioned(
    find: Callable[[str], list[Mention]],
    prose: dict[str, list[Mention]],
    pages: dict[str, str],
) -> list[tuple[str, int, str]]:
    """Each name ``find`` picks out of the comments and docstrings (``prose``: a docstring that starts
    at line 10 and names it on its second line is at line 11) and out of the pages (what is outside
    their fenced blocks), as ``(file, line, name)``."""
    found = [
        (name, start + line - 1, mention)
        for name, comments in prose.items()
        for start, text in comments
        for line, mention in find(text)
    ]
    found.extend(
        (name, line, mention)
        for name, text in pages.items()
        for line, mention in find(unfenced(text))
    )
    return found


def unused_private_names(
    known: frozenset[str], prose: dict[str, list[Mention]], pages: dict[str, str]
) -> list[str]:
    """``file:line: name`` for each private name the comments and the pages put in backticks that
    is not in ``known``."""
    return [
        f"{name}:{line}: {private}"
        for name, line, private in mentioned(private_names, prose, pages)
        if private not in known
    ]


@functools.cache
def written_text() -> str:
    """Everything the comments, the docstrings and the pages say, in one string."""
    comments = (text for found in code_prose().values() for _line, text in found)
    return "\n".join([*comments, *page_texts().values()])


def stale_exceptions(
    reasons: Mapping[str, str], in_repo: Callable[[str], bool], written: str
) -> list[str]:
    """What is wrong with the names a check leaves out, each with its reason: one that is a name of the
    repo after all, one that nothing writes any more, one that has no reason."""
    problems: list[str] = []
    for name, reason in reasons.items():
        if in_repo(name):
            problems.append(f"{name} is a name of the repo after all: drop it")
        if name not in written:
            problems.append(f"{name} is named nowhere any more: drop it")
        if not reason:
            problems.append(f"{name} has no reason")
    return problems


# --------------------------------------------------------------------------- (C) identifiers

_IDENT = r"[A-Za-z_]\w*"
#: ``task_changed``, ``AUTO_RESUBMIT_TIMEOUT_DEFAULT``, ``TaskQueue``, ``wrapBidi``
_COMPOUND = (
    r"(?:[a-z][a-z0-9]*(?:_[a-z0-9]+)+"
    r"|[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+"
    r"|(?:[A-Z][a-z0-9]+){2,}[A-Za-z0-9]*"
    r"|[a-z][a-z0-9]*(?:[A-Z][a-z0-9]*)+)"
)
#: A compound name, or a chain of names with dots (``Class.method``, ``module.function``), between
#: backticks, with or without ``()``.
IDENTIFIER = re.compile(
    rf"(?<!`)(`{{1,2}})(?P<name>{_COMPOUND}|{_IDENT}(?:\.{_IDENT})+)(?:\(\))?\1(?!`)"
)
#: The last part of a dotted name that is a file name (``config.toml``), not an identifier.
FILE_SUFFIXES = frozenset(
    {"py", "pyi", "js", "mjs", "cjs", "ts", "tsx", "css", "html", "toml", "yml", "yaml"}
    | {
        "json",
        "md",
        "sh",
        "ini",
        "txt",
        "lock",
        "cfg",
        "vsix",
        "whl",
        "png",
        "svg",
        "ico",
    }
    | {"wav", "mp3", "ogg", "br", "gz", "default", "webmanifest", "map", "log", "zip"}
    | {"tgz", "env", "conf", "vsixmanifest"}
)
#: The data files whose words (keys, values) are names that a page may use: the configuration
#: template, the manifests, the workflows, the locales.
DATA_SUFFIXES = frozenset(
    {".json", ".toml", ".default", ".yml", ".yaml", ".txt", ".cfg", ".ini"}
    | {".webmanifest", ".sh"}
)


def _importable(path: str) -> Callable[[], bool]:
    """Whether ``package.module.Object.attribute`` can be reached by import and attribute access."""

    def check() -> bool:
        parts = path.split(".")
        for cut in range(len(parts), 0, -1):
            try:
                found: object = importlib.import_module(".".join(parts[:cut]))
            except ImportError:
                continue
            for part in parts[cut:]:
                if not hasattr(found, part):
                    return False
                found = getattr(found, part)
            return True
        return False

    return check


def _source_says(module: str, word: str) -> Callable[[], bool]:
    return lambda: word in inspect.getsource(importlib.import_module(module))


def _markdown_has(attribute: str) -> Callable[[], bool]:
    def check() -> bool:
        markdown = importlib.import_module("markdown")
        md = markdown.Markdown()
        return hasattr(md, attribute) or attribute in md.postprocessors

    return check


def _annotation_wire_name(name: str) -> Callable[[], bool]:
    def check() -> bool:
        types = importlib.import_module("mcp.types")
        schema = types.ToolAnnotations.model_json_schema(by_alias=True)
        return name in schema["properties"]

    return check


def _gone_from(path: str) -> Callable[[], bool]:
    """Whether ``path`` can no longer be reached by import and attribute access, as a page says."""
    reachable = _importable(path)
    return lambda: not reachable()


def _file_is_gone(name: str) -> Callable[[], bool]:
    return lambda: not (REPO / name).exists()


def _fastmcp_lacks_parameter(name: str) -> Callable[[], bool]:
    def check() -> bool:
        fastmcp = importlib.import_module("fastmcp")
        return name not in inspect.signature(fastmcp.FastMCP.__init__).parameters

    return check


def _markdown_extensions_lack(name: str) -> Callable[[], bool]:
    def check() -> bool:
        web_ui = importlib.import_module("ai_intervention_agent.web_ui")
        return not any(name in str(extension) for extension in web_ui._MD_EXTENSIONS)

    return check


def _pydantic_error_says_input_value() -> bool:
    pydantic = importlib.import_module("pydantic")

    class Model(pydantic.BaseModel):
        number: int

    try:
        Model.model_validate({"number": "x"})
    except pydantic.ValidationError as exc:
        return "input_value" in str(exc)
    return False


#: Names a page or a comment uses that are not the repo's: somebody else's library, product or API
#: (looked up in the installed library where it is one, or checked to be gone where a page says it
#: is), a term the pages define, a name from the history a page recounts, or a name a page proposes
#: for a change that has not been made.  Each is checked to be still written somewhere and still
#: unknown to the code.
EXTERNAL: dict[str, tuple[str, Callable[[], bool] | None]] = {
    "OrderedDict": ("collections.OrderedDict", _importable("collections.OrderedDict")),
    "UnsupportedMediaType": (
        "the werkzeug exception for a 415",
        _importable("werkzeug.exceptions.UnsupportedMediaType"),
    ),
    "ctx.enable_components": (
        "the method of the FastMCP request context that makes components visible to a session",
        _importable("fastmcp.Context.enable_components"),
    ),
    "ServerSession.list_roots": (
        "the session method of the MCP SDK that asks the client for its roots (deprecated in mcp 2)",
        _importable("mcp.server.session.ServerSession.list_roots"),
    ),
    "Context.list_roots": (
        "the method of the FastMCP request context that fastmcp 4 dropped",
        _gone_from("fastmcp.Context.list_roots"),
    ),
    "stdout_writer": (
        "the task of the MCP SDK's stdio server that writes the replies",
        _source_says("mcp.server.stdio", "stdout_writer"),
    ),
    "raw_html": (
        "the Python-Markdown postprocessor that puts the raw HTML back",
        _markdown_has("raw_html"),
    ),
    "htmlStash": (
        "the store of raw HTML in Python-Markdown",
        _markdown_has("htmlStash"),
    ),
    "input_value": (
        "a field of the text of a pydantic validation error",
        _pydantic_error_says_input_value,
    ),
    "DereferenceRefsMiddleware": (
        "the middleware FastMCP adds to every server for itself",
        _importable("fastmcp.server.middleware.dereference.DereferenceRefsMiddleware"),
    ),
    "readOnlyHint": (
        "the wire name of an MCP tool annotation (the Python field is snake_case)",
        _annotation_wire_name("readOnlyHint"),
    ),
    "destructiveHint": (
        "the wire name of an MCP tool annotation",
        _annotation_wire_name("destructiveHint"),
    ),
    "idempotentHint": (
        "the wire name of an MCP tool annotation",
        _annotation_wire_name("idempotentHint"),
    ),
    "openWorldHint": (
        "the wire name of an MCP tool annotation",
        _annotation_wire_name("openWorldHint"),
    ),
    "on_duplicate_tools": (
        "the old spelling of a FastMCP constructor parameter, which a page says is gone",
        _fastmcp_lacks_parameter("on_duplicate_tools"),
    ),
    "md_in_html": (
        "the Python-Markdown extension that the code does not load any more",
        _markdown_extensions_lack("md_in_html"),
    ),
    "static_folder": (
        "the Flask setting for the folder of static files",
        _importable("flask.Flask.static_folder"),
    ),
    "HTTP_PROXY": (
        "a standard proxy variable, which the code deliberately does not read",
        None,
    ),
    "HTTPS_PROXY": ("a standard proxy variable, which the code does not read", None),
    "ALL_PROXY": ("a standard proxy variable, which the code does not read", None),
    "proxy_pass": ("the nginx directive", None),
    "proxy_set_header": ("the nginx directive", None),
    "config.inicfg": (
        "the dictionary of ini values that pytest keeps on its Config object",
        _source_says("_pytest.config", "inicfg"),
    ),
    "ask_user": ("the tool of gemini-cli whose schema the project borrowed from", None),
    "ask_user.header": ("the field of that schema that header_label comes from", None),
    "getExtension": ("the VS Code API call the extension no longer makes", None),
    "vscode.extensions.getExtension": (
        "the VS Code API call the extension no longer makes",
        None,
    ),
    "snake_case": ("the name of a naming style, written as a sample input", None),
    "mcp_auth": (
        "the virtual tool Cursor adds to the tools of an MCP server that needs authentication",
        None,
    ),
    "metrics_path": ("the key of a Prometheus scrape configuration", None),
    "ERR_CONNECTION_REFUSED": ("the error Chrome shows for a refused connection", None),
    "JetsamEvent": (
        "the type of the macOS report written when the system ends a process for memory",
        None,
    ),
    "files.watcherExclude": ("a VS Code setting", None),
    "hypothesis.strategies": (
        "the module of the Hypothesis library that a page suggests for a seeded generator",
        None,
    ),
    "FormattedMessage": ("the component of react-intl", None),
    "createIntlCache": ("the function of FormatJS that hands out its caches", None),
    "relativeTimeThreshold": ("the option of moment.js", None),
    "relativeTime": ("the plugin of day.js that keeps those thresholds", None),
    "MessagePattern.ApostropheMode.DOUBLE_OPTIONAL": (
        "the ICU4J setting for apostrophes in message patterns",
        None,
    ),
    "ClassName.method_name": ("a placeholder in a docstring", None),
    "toLocaleString": ("the JavaScript method", None),
    "MessageFormatter.Builder.setBidiIsolation": (
        "the ICU4J method of MessageFormat 2 (draft since ICU 78)",
        None,
    ),
    "BidiIsolation.DEFAULT": ("the ICU4J enum constant of that method", None),
    "lastTooltipRefreshAt": (
        "the variable the page proposes to add to the extension, not there yet",
        None,
    ),
    "backend_wait": (
        "the name the configuration template and pages give to the first wait of a call, which "
        "``calculate_backend_timeout`` computes",
        _importable("ai_intervention_agent.server_config.calculate_backend_timeout"),
    ),
    "test_housekeeping_r151": (
        "the test that the worked example of the release recovery page says failed a release; removed since",
        _file_is_gone("tests/test_housekeeping_r151.py"),
    ),
}


def python_names(text: str) -> set[str]:
    """The names of a Python file: its name tokens, and nothing a string or a comment says."""
    try:
        return {
            token.string
            for token in tokenize.generate_tokens(io.StringIO(text).readline)
            if token.type == tokenize.NAME
        }
    except (tokenize.TokenError, SyntaxError):
        return set(re.findall(r"[A-Za-z_]\w*", text))


def data_files() -> list[Path]:
    """The data files of the repo (not the ones under ``tests/``, not a lock file, not a vendored
    one) whose words are names a page may use."""
    return [
        REPO / name
        for name in repo_files()
        if not name.startswith("tests/")
        and is_ours(name)
        and (REPO / name).suffix in DATA_SUFFIXES
        and "lock" not in name.rsplit("/", 1)[-1]
    ]


def data_words(path: Path) -> set[str]:
    """The words of a data file, without its comments: a name that only a comment says (a stale one,
    in a TOML or YAML comment) is not a name the file has."""
    if path.suffix in {".json", ".webmanifest"}:
        return set(re.findall(r"[A-Za-z_]\w*", read(path)))
    return hash_parts(read(path))[0]


def composed_metric_names() -> frozenset[str]:
    """The metrics ``/metrics`` builds from a prefix and the suffixes of the notification providers."""
    return frozenset(
        f"aiia_notification_{suffix}"
        for suffix, *_rest in system_routes._NOTIFICATION_PROVIDER_FIELD_SPECS
    )


@functools.cache
def known_words() -> frozenset[str]:
    """Every name a page or a comment may use: the names the code uses (and the words of its strings),
    the names the tests use (a test named by a page, a helper named by a comment; not what their
    strings and docstrings say, which is where the stale names of the past are kept), the words of the
    data files (the configuration template, the manifests, the workflows, the locales, the dashboards
    next to the pages; not their comments), the stem of each file (``check_changelog_freshness`` is a
    script, ``test_runtime_behavior`` a test module), and the metric names ``/metrics`` builds from a
    prefix and a suffix."""
    names, _prose = code_names_and_prose()
    words: set[str] = set(names)
    for name in repo_files():
        stem = (REPO / name).name.split(".")[0]
        if stem:
            words.add(stem)
    for path in data_files():
        words |= data_words(path)
    for path in sorted((REPO / "tests").rglob("*.py")):
        words |= python_names(read(path))
    return frozenset(words | composed_metric_names())


def identifier_mentions(text: str) -> list[Mention]:
    """Each compound name and each dotted name that ``text`` puts in backticks, with its line (a file
    name such as ``config.toml`` is not one)."""
    found: list[Mention] = []
    for match in IDENTIFIER.finditer(text):
        name = match.group("name")
        if name.rsplit(".", 1)[-1].lower() in FILE_SUFFIXES and "." in name:
            continue
        found.append((line_of(text, match.start()), name))
    return found


def parts_are_known(name: str, known: frozenset[str]) -> bool:
    """Whether every part of a dotted name is known (a part that starts with an underscore is a
    private name, which (B) reads)."""
    return all(part.startswith("_") or part in known for part in name.split("."))


def is_resolved(name: str, known: frozenset[str]) -> bool:
    """A name is resolved when it is listed as external, or every part of it is known."""
    return name in EXTERNAL or parts_are_known(name, known)


def unresolved_identifiers(
    known: frozenset[str], prose: dict[str, list[Mention]], pages: dict[str, str]
) -> list[str]:
    """``file:line: name`` for each identifier the comments and the pages put in backticks that is not
    resolved."""
    return [
        f"{name}:{line}: {identifier}"
        for name, line, identifier in mentioned(identifier_mentions, prose, pages)
        if not is_resolved(identifier, known)
    ]


# --------------------------------------------------------------------------- the checks


class TestRoutesNamedAreServed:
    def test_every_route_a_comment_or_a_page_names_is_served(
        self, url_map: Map
    ) -> None:
        assert unserved_routes(url_map, corpus_texts()) == []

    def test_every_file_a_comment_or_a_page_names_under_a_served_folder_is_in_the_package(
        self, url_map: Map
    ) -> None:
        assert missing_assets(url_map, corpus_texts()) == []

    def test_the_check_reaches_enough_of_the_repo(self, url_map: Map) -> None:
        kinds: dict[str, set[str]] = defaultdict(set)
        for name, _line, route in named_routes(url_map, corpus_texts()):
            kinds[Path(name).suffix].add(route)
        assert len(kinds[".py"]) >= 20
        assert len(kinds[".js"]) >= 10
        assert len(kinds[".md"]) >= 20
        assert "/api/test-bark" in kinds[".py"]
        assert "/static/locales/" in {r for rs in kinds.values() for r in rs}

    def test_the_files_it_looks_for_are_many_and_of_several_kinds(
        self, url_map: Map
    ) -> None:
        routes = {route for _n, _l, route in named_assets(url_map, corpus_texts())}
        assert len(routes) >= 30
        assert {Path(route).suffix for route in routes} >= {
            ".js",
            ".css",
            ".png",
            ".json",
            ".wav",
            ".svg",
        }
        assert {route.split("/")[1] for route in routes} >= {
            "static",
            "icons",
            "sounds",
        }


class TestPrivateNamesNamedAreUsed:
    def test_every_private_name_a_comment_or_a_page_puts_in_backticks_is_used(
        self,
    ) -> None:
        unused = unused_private_names(known_private_names(), code_prose(), page_texts())
        assert unused == []

    def test_every_name_left_out_is_still_named_and_still_unused(self) -> None:
        names, _prose = code_names_and_prose()
        looked_at: list[str] = []

        def in_repo(name: str) -> bool:
            looked_at.append(name)
            return name in names

        problems = stale_exceptions(NOT_OURS, in_repo, written_text())
        assert problems == []
        assert sorted(looked_at) == sorted(NOT_OURS)  # every one of them was looked at

    def test_the_check_reaches_enough_of_the_repo(self) -> None:
        found = mentioned(private_names, code_prose(), page_texts())
        in_pages = [name for name, _line, _private in found if name in page_texts()]
        assert len(found) - len(in_pages) >= 150
        assert len(in_pages) >= 60

    def test_the_names_of_the_tests_are_those_they_define(self) -> None:
        defined = defined_in_tests()
        assert {
            "_isolate_config_and_notification_singletons",
            "_make_manager",
            "_JS_T_CALL_RE",
        } <= defined
        # a name that is only called, or only mentioned in a string, is not defined
        assert "_send_to_provider" not in defined


class TestIdentifiersNamedExist:
    def test_every_identifier_a_comment_a_docstring_or_a_page_puts_in_backticks_is_a_name_in_the_repo(
        self,
    ) -> None:
        unresolved = unresolved_identifiers(known_words(), code_prose(), page_texts())
        assert unresolved == []

    def test_the_check_reaches_enough_of_the_repo(self) -> None:
        found = mentioned(identifier_mentions, code_prose(), page_texts())
        in_pages = [name for name, _line, _name in found if name in page_texts()]
        assert len(found) - len(in_pages) >= 600
        assert len(in_pages) >= 700

    def test_every_external_name_is_still_named_and_still_unknown(self) -> None:
        known = known_words()
        looked_at: list[str] = []

        def in_repo(name: str) -> bool:
            looked_at.append(name)
            return parts_are_known(name, known)

        reasons = {name: reason for name, (reason, _check) in EXTERNAL.items()}
        problems = stale_exceptions(reasons, in_repo, written_text())
        assert problems == []
        assert sorted(looked_at) == sorted(EXTERNAL)  # every one of them was looked at

    @pytest.mark.parametrize(
        "name", [name for name, (_reason, check) in EXTERNAL.items() if check]
    )
    def test_an_external_name_that_can_be_looked_up_is_in_the_library(
        self, name: str
    ) -> None:
        check = EXTERNAL[name][1]
        assert check is not None
        assert check() is True

    def test_the_names_the_check_knows_are_those_of_the_code_and_the_tests(
        self,
    ) -> None:
        known = known_words()
        assert {
            "task_changed",
            "AUTO_RESUBMIT_TIMEOUT_DEFAULT",
            "TaskQueue",
            "wrapBidi",
            "start_url",  # a key of the manifest
            "check_changelog_freshness",  # a script
            "test_runtime_behavior",  # a test module
        } <= known
        # a prefix and a suffix of /metrics: these two are written nowhere else
        assert {
            "aiia_notification_success_total",
            "aiia_notification_failure_total",
        } <= composed_metric_names()
        assert composed_metric_names() <= known
        # what a page says about a name does not make it one
        assert "task_status_change" not in known
        assert "formatWithBidiIsolate" not in known

    def test_the_data_files_it_reads_are_those_of_the_repo(self) -> None:
        names = {rel(path) for path in data_files()}
        assert {
            "config.toml.default",
            "pyproject.toml",
            ".pre-commit-config.yaml",
            "packages/vscode/package.json",
            "src/ai_intervention_agent/static/locales/en.json",
        } <= names
        # the data of a test is not a name of the repo, nor is a lock file or a vendored file
        assert not {name for name in names if name.startswith("tests/")}
        assert not {name for name in names if "lock" in name.rsplit("/", 1)[-1]}
        assert all(is_ours(name) for name in names)
        assert {Path(name).suffix for name in names} <= DATA_SUFFIXES


# --------------------------------------------------------------------------- the scanners on samples

SEGMENTS = frozenset(
    {"api", "apidocs", "static", "fonts", "icons", "sounds", "manifest.webmanifest"}
)


@pytest.mark.parametrize(
    ("text", "routes"),
    [
        ("see `/api/test-bark` for it", ["/api/test-bark"]),
        ("see ``/static/locales/`` for it", ["/static/locales/"]),
        ("curl http://localhost:8080/api/system/health | jq", ["/api/system/health"]),
        ("curl -s http://127.0.0.1:9000/api/tasks", ["/api/tasks"]),
        ("fetch(`${base}/api/tasks/${id}/submit`)", ["/api/tasks/"]),
        ('f"{base_url}/api/config"', ["/api/config"]),
        (
            "open `/api/tasks/<task_id>/images/<int:index>`",
            ["/api/tasks/<task_id>/images/<int:index>"],
        ),
        ("`/api/tasks/{task_id}`.", ["/api/tasks/{task_id}"]),
        ("POST /api/test-bark - Bark", ["/api/test-bark"]),
        ("`/static/js/*`", ["/static/js/*"]),
        ("/manifest.webmanifest and /apidocs", ["/manifest.webmanifest", "/apidocs"]),
        ("the end of the sentence is /api/health.", ["/api/health"]),
        ("curl $BASE_URL/api/health", ["/api/health"]),
        ("curl ${BASE_URL}/api/health", ["/api/health"]),
        ("curl http://$HOST:8080/api/health", ["/api/health"]),
    ],
)
def test_a_route_is_found(text: str, routes: list[str]) -> None:
    pattern = route_pattern(SEGMENTS)
    assert [route for _line, route in route_mentions(text, pattern)] == routes


@pytest.mark.parametrize(
    "text",
    [
        "docs/api/index.md and src/static/js/app.js",
        "https://open-vsx.org/api/xiadengma/ai-intervention-agent",
        "https://api.github.com/api/x",
        r"/^\/static\/css\//",
        "scripts/static/anything",
        "the apidocs page",
        "an ellipsis /api/...",
        "/other/api/x and /v1/api",
        "../static/x.css and ./api/x",
        "/metrics and /health",
    ],
)
def test_text_that_is_not_a_route_of_the_app_is_left_alone(text: str) -> None:
    pattern = route_pattern(SEGMENTS)
    assert route_mentions(text, pattern) == []


def test_the_line_of_a_route_is_reported() -> None:
    pattern = route_pattern(SEGMENTS)
    assert route_mentions("a\nb `/api/x` c\n", pattern) == [(2, "/api/x")]


@pytest.mark.parametrize(
    ("route", "expected"),
    [
        ("/api/test-bark", True),
        ("/api/notification/test-bark", False),
        ("/static/locales/zh-CN.json", True),
        ("/static/locales/", True),
        ("/api/locales/", False),
        ("/api/locales/zh-CN.json", False),
        ("/static/js/*", True),
        ("/static/js/ap*", True),
        ("/api/te*", True),  # the start of /api/test-bark
        ("/api/zz*", False),
        ("/api/nothing/*", False),
        ("/api/tasks/<task_id>", True),
        ("/api/tasks/{task_id}/submit", True),
        ("/api/tasks/", True),
        ("/api/system/<endpoint>", True),
        ("/api/nothing/<endpoint>", False),
        ("/api/feedback-config", False),
        ("/fonts/<filename>", True),
        ("/apidocs", True),
    ],
)
def test_a_route_is_judged_by_the_url_map(
    url_map: Map, route: str, expected: bool
) -> None:
    assert route_is_served(url_map, route) is expected


def test_a_route_that_is_not_served_is_reported(url_map: Map) -> None:
    texts = {
        "a.md": "See `/api/nothing`.\n```\ncurl localhost:8080/api/health\n```\n",
        "b.js": "// POST /api/nothing/here",
        "c.py": "# GET /api/health and /static/js/*",
    }
    assert unserved_routes(url_map, texts) == [
        "a.md:1: /api/nothing",
        "b.js:1: /api/nothing/here",
    ]


def test_a_file_that_the_package_does_not_have_is_reported(url_map: Map) -> None:
    texts = {
        "a.md": (
            "`/static/js/app.js`, `/static/js/nothing.js`, `/icons/nothing.png`,\n"
            "`/sounds/nothing.wav` and `/fonts/nothing.woff2`"
        )
    }
    assert missing_assets(url_map, texts) == [
        "a.md:1: /static/js/nothing.js",
        "a.md:1: /icons/nothing.png",
        "a.md:2: /sounds/nothing.wav",
        "a.md:2: /fonts/nothing.woff2",
    ]


def test_only_a_file_under_a_folder_the_app_serves_is_an_asset(url_map: Map) -> None:
    texts = {
        "a.md": "`/api/health.json` `/static/js/` `/static/js/<name>.js` `/static/js/*.js` `/static/js/app.js`"
    }
    routes = [route for _name, _line, route in named_assets(url_map, texts)]
    assert routes == ["/static/js/app.js"]


@pytest.mark.parametrize(
    ("text", "names"),
    [
        ("see `_send_to_provider` here", ["_send_to_provider"]),
        ("see ``_create_event`` here", ["_create_event"]),
        ("see ``NotificationManager._send_to_provider`` here", ["_send_to_provider"]),
        ("see `self._lock` here", ["_lock"]),
        ("call `_persist()` after", ["_persist"]),
        ("``_a_b``, ``_c_d``", ["_a_b", "_c_d"]),
    ],
)
def test_a_private_name_in_backticks_is_found(text: str, names: list[str]) -> None:
    assert [name for _line, name in private_names(text)] == names


@pytest.mark.parametrize(
    "text",
    [
        "see _send_to_provider here",
        "see `__hash__` here",
        "see `__init__.py` here",
        "see `a_b` here",
        "see `_x` here",
        "see ```_send_to_provider``` here",
        "see `_send to provider` here",
        "see `_persist.write()` here",
    ],
)
def test_text_that_is_not_a_private_name_in_backticks_is_left_alone(text: str) -> None:
    assert private_names(text) == []


def test_the_line_of_a_private_name_is_reported() -> None:
    assert private_names("a\nb `_name_x` c") == [(2, "_name_x")]


def test_the_words_of_a_data_file_leave_out_its_comments(tmp_path: Path) -> None:
    toml = tmp_path / "a.toml"
    toml.write_text(
        'key = "value_one"  # comment_one\n# comment_two\n', encoding="utf-8"
    )
    json = tmp_path / "b.json"
    json.write_text('{"key": "value_two #not_a_comment"}', encoding="utf-8")
    assert {"key", "value_one"} <= data_words(toml)
    assert not {"comment_one", "comment_two"} & data_words(toml)
    assert {"value_two", "not_a_comment"} <= data_words(json)


PROSE = {"a.py": [(10, "first `_gone_one`\nsecond `_gone_two`"), (20, "`_known_one`")]}
PAGES = {"b.md": "a `_gone_three`\n```\n`_gone_fenced`\n```\n"}


def test_the_names_of_the_comments_and_the_pages_are_listed_with_their_lines() -> None:
    assert mentioned(private_names, PROSE, PAGES) == [
        ("a.py", 10, "_gone_one"),
        ("a.py", 11, "_gone_two"),
        ("a.py", 20, "_known_one"),
        ("b.md", 1, "_gone_three"),
    ]


def test_a_private_name_that_nothing_uses_is_reported() -> None:
    known = frozenset({"_known_one"})
    assert unused_private_names(known, PROSE, PAGES) == [
        "a.py:10: _gone_one",
        "a.py:11: _gone_two",
        "b.md:1: _gone_three",
    ]


def test_a_name_left_out_that_should_not_be_is_reported() -> None:
    reasons = {"_ours": "r", "_gone": "r", "_fine": "r", "_plain": ""}
    problems = stale_exceptions(
        reasons, lambda name: name == "_ours", "_ours _fine _plain"
    )
    assert problems == [
        "_ours is a name of the repo after all: drop it",
        "_gone is named nowhere any more: drop it",
        "_plain has no reason",
    ]


PY_SAMPLE = '''"""Module docstring that names `_ghost`."""

import os


def f(x):
    """Docstring: names ``_doc_only``."""
    # a comment naming `_comment_only`
    y = _used_in_code(x)
    return getattr(os, "_used_in_string"), y
'''


def test_python_names_and_prose_are_told_apart() -> None:
    names, prose = python_parts(PY_SAMPLE)
    assert {"_used_in_code", "_used_in_string", "f", "os"} <= names
    assert not {"_ghost", "_doc_only", "_comment_only"} & names
    text = "\n".join(t for _line, t in prose)
    for word in ("_ghost", "_doc_only", "_comment_only"):
        assert word in text


def test_python_prose_keeps_its_line() -> None:
    _names, prose = python_parts(PY_SAMPLE)
    lines = {line for line, text in prose if "_comment_only" in text}
    assert lines == {8}


SCRIPT_SAMPLE = """\
// a line comment naming `_line_only`
const x = _used_in_code("https://example.org/_url_word") /* block `_block_only` */
/* multi
   line `_multi_only` */
"""


def test_script_names_and_prose_are_told_apart() -> None:
    names, prose = script_parts(SCRIPT_SAMPLE)
    assert "_used_in_code" in names
    assert not {"_line_only", "_block_only", "_multi_only"} & names
    text = "\n".join(t for _line, t in prose)
    for word in ("_line_only", "_block_only", "_multi_only"):
        assert word in text
    assert "_url_word" in names  # a string of the code, and its ``//`` is not a comment


HASH_SAMPLE = """\
# a comment naming `_full_line`
key = "_used_in_code"  # and `_trailing` here
"""


def test_hash_names_and_prose_are_told_apart() -> None:
    names, prose = hash_parts(HASH_SAMPLE)
    assert "_used_in_code" in names
    assert not {"_full_line", "_trailing"} & names
    text = "\n".join(t for _line, t in prose)
    assert "_full_line" in text and "_trailing" in text
    assert {line for line, _t in prose} == {1, 2}


def test_the_corpus_is_what_the_check_is_about() -> None:
    names, prose = code_names_and_prose()
    assert len(prose) >= 100
    assert {"_send_single_notification", "_persist", "_watched_write_lock"} <= names
    assert "src/ai_intervention_agent/web_ui_routes/static.py" in prose
    assert "pyproject.toml" in prose
    assert any(name.endswith(".js") for name in prose)


@pytest.mark.parametrize(
    ("text", "names"),
    [
        ("see `task_changed` for it", ["task_changed"]),
        (
            "see ``AUTO_RESUBMIT_TIMEOUT_DEFAULT`` for it",
            ["AUTO_RESUBMIT_TIMEOUT_DEFAULT"],
        ),
        ("the `TaskQueue` class", ["TaskQueue"]),
        ("call `wrapBidi()` first", ["wrapBidi"]),
        ("the `Class.method` form", ["Class.method"]),
        ("the `module.some_function()` form", ["module.some_function"]),
        ("`os.environ` and `a.b.c_d`", ["os.environ", "a.b.c_d"]),
        ("`AIIA_I18N__test.clearIntlCaches`", ["AIIA_I18N__test.clearIntlCaches"]),
    ],
)
def test_an_identifier_in_backticks_is_found(text: str, names: list[str]) -> None:
    assert [name for _line, name in identifier_mentions(text)] == names


@pytest.mark.parametrize(
    "text",
    [
        "see task_changed here",
        "see `task` and `Task` and `TASK`",
        "see `README.md`, `config.toml`, `tests/test_a.py`, `config.toml.default`",
        "see `--flag_name` and `-x_y`",
        "see `a b_c` and `snake_case words`",
        "see ```task_changed``` here",
        "see ```task_changed`` here",
        "see `1.9.1` and `v1.9`",
        "see `/api/x_y` and `x_y/z`",
        "see `foo_bar(x)` here",
    ],
)
def test_text_that_is_not_an_identifier_in_backticks_is_left_alone(text: str) -> None:
    assert identifier_mentions(text) == []


def test_the_line_of_an_identifier_is_reported() -> None:
    assert identifier_mentions("a\nb `name_x` c") == [(2, "name_x")]


IDENTIFIER_PROSE = {"a.py": [(5, "see `task_changed`\nand `stale_gone_name`")]}
IDENTIFIER_PAGES = {
    "b.md": "`TaskQueue.add_stale_task` and `task_changed`\n```\n`stale_in_a_fence`\n```\n"
}


def test_an_identifier_that_nothing_has_is_reported() -> None:
    known = frozenset({"task_changed", "TaskQueue", "add_task"})
    assert unresolved_identifiers(known, IDENTIFIER_PROSE, IDENTIFIER_PAGES) == [
        "a.py:6: stale_gone_name",
        "b.md:1: TaskQueue.add_stale_task",
    ]


@pytest.mark.parametrize(
    ("name", "resolved"),
    [
        ("task_changed", True),
        ("task_status_change", False),
        ("TaskQueue.add_task", True),
        ("TaskQueue.add_stale_task", False),
        ("self._no_such_private_part", True),  # a private part is read by (B)
        ("mcp_auth", True),  # external
        ("ctx.enable_components", True),  # external, dotted
        ("ctx.disable_components", False),
        ("formatWithBidiIsolate", False),
    ],
)
def test_a_name_is_resolved_by_the_words_of_the_repo_or_the_external_list(
    name: str, resolved: bool
) -> None:
    assert is_resolved(name, known_words()) is resolved
