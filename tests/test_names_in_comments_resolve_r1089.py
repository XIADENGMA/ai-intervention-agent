"""Comments and living docs must name routes, private symbols and identifiers that exist.

(A) Routes and asset URLs in prose match the Web UI URL map; named files under served folders exist in
 the package.
(B) Private ``_names`` in backticks in code comments or living docs are real symbols, not comment-only mentions.
(C) Other identifiers in backticks resolve in repo code, data files, metrics, or an explicit allowlist.

``tests/``, changelogs, dated records and generated pages are excluded. Scanner tests use samples so an
empty pin cannot pass.

The Rust cutover removed the Python code that this file tested. Only the checks over files that stay remain. The checks of routes and files of the removed package are gone. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import ast
import functools
import importlib
import inspect
import io
import re
import tokenize
from collections.abc import Callable, Mapping
from pathlib import Path

import pytest

from tests.test_references_into_the_code_resolve_r1088 import (
    is_ours,
    line_of,
    read,
    rel,
    repo_files,
    unfenced,
)

REPO = Path(__file__).resolve().parents[1]

Mention = tuple[int, str]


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


#: ``_name``, ``Class._name`` or ``self._name``, with or without ``()``, between backticks.
PRIVATE_NAME = re.compile(
    r"(?<!`)(`{1,2})(?:[A-Za-z_]\w*\.)*(?P<name>_[A-Za-z][A-Za-z0-9_]{2,})(?:\(\))?\1(?!`)"
)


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


def private_names(text: str) -> list[Mention]:
    return [
        (line_of(text, m.start()), m.group("name")) for m in PRIVATE_NAME.finditer(text)
    ]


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


def _rust_says(path: str, word: str) -> Callable[[], bool]:
    """Whether the Rust source file at ``path`` (from the repository root) contains ``word``."""
    return lambda: word in (REPO / path).read_text(encoding="utf-8")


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
    "UnsupportedMediaType": (
        "the werkzeug exception for a 415",
        _importable("werkzeug.exceptions.UnsupportedMediaType"),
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
    "ClassName.method_name": ("a placeholder in a docstring", None),
    "vX.Y.Z": ("the placeholder for the name of a release tag", None),
    "backend_wait": (
        "the name the configuration template and pages give to the first wait of a call, which "
        "``calculate_backend_timeout`` computes",
        _rust_says(
            "crates/ai-intervention-agent/src/mcp/settings.rs",
            "pub fn calculate_backend_timeout(",
        ),
    ),
}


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


class TestPrivateNamesNamedAreUsed:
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
    @pytest.mark.parametrize(
        "name", [name for name, (_reason, check) in EXTERNAL.items() if check]
    )
    def test_an_external_name_that_can_be_looked_up_is_in_the_library(
        self, name: str
    ) -> None:
        check = EXTERNAL[name][1]
        assert check is not None
        assert check() is True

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
