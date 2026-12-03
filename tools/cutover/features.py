"""What a test file imports, opens and runs, read from its syntax tree.

The pass never imports or runs a test. It looks at names and string constants, so a path that
a test builds with `/` joins shows up as its parts (`"static"`, `"js"`, `"app.js"`).
"""

from __future__ import annotations

import ast
import re
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path

PACKAGE = "ai_intervention_agent"

# Directory and file names that a test spells out when it opens something of the repository.
PATH_TOKENS = (
    "static",
    "templates",
    "locales",
    "lottie",
    "icons",
    "sounds",
    "fonts",
    "packages",
    "vscode",
    "docs",
    ".github",
    "workflows",
    "scripts",
    "tools",
    "tests",
    "pyproject.toml",
    "Makefile",
    "uv.lock",
    "package.json",
    "package-lock.json",
    "pytest.ini",
    "MANIFEST.in",
    "CHANGELOG.md",
    "README.md",
    "CITATION.cff",
    "config.toml.default",
    ".pre-commit-config.yaml",
    "conftest.py",
)

_WEB_FILE = re.compile(r"[\w.-]+\.(?:min\.)?(?:js|mjs|ts|css|html)")
_MD_FILE = re.compile(r"[\w./-]*[\w-]+\.md")
_HTTP_VERBS = {"get", "post", "put", "delete", "patch", "head", "options"}
_PATCH_TARGET = re.compile(rf"{PACKAGE}\.([\w.]+)")


@dataclass
class Features:
    """The signals of one test file."""

    file: str
    cases: int
    case_names: list[str]
    docstring: str
    lines: int
    refs: Counter[str] = field(default_factory=Counter)
    routes: Counter[str] = field(default_factory=Counter)
    web_files: Counter[str] = field(default_factory=Counter)
    py_files: Counter[str] = field(default_factory=Counter)
    doc_files: Counter[str] = field(default_factory=Counter)
    tokens: set[str] = field(default_factory=set)
    scripts_imported: set[str] = field(default_factory=set)
    siblings: set[str] = field(default_factory=set)
    runs_node: bool = False
    uses_jsdom: bool = False
    uses_flask_client: bool = False
    uses_real_port: bool = False
    uses_mcp: bool = False
    runs_subprocess: bool = False
    reads_text: bool = False


def first_paragraph(text: str, limit: int = 160) -> str:
    """The first sentence or line of a docstring, cut to `limit` characters."""
    flat = " ".join(text.split())
    for stop in (". ", "。"):
        cut = flat.find(stop)
        if 0 < cut < limit:
            return flat[: cut + 1].strip()
    return flat[:limit]


def resolve(ref: str, modules: frozenset[str]) -> tuple[str, str]:
    """Split a dotted reference into the product module and the name inside it.

    `web_ui_routes.system._get_client_ip` is the module `web_ui_routes.system` and the name
    `_get_client_ip`. The longest prefix that is a module of the package wins. A reference
    that names only a module has an empty name. An unknown prefix gives the first part.
    """
    parts = ref.split(".")
    for size in range(len(parts), 0, -1):
        head = ".".join(parts[:size])
        if head in modules:
            return head, ".".join(parts[size:])
    return parts[0], ".".join(parts[1:])


def _joined_text(node: ast.JoinedStr) -> str:
    """An f-string with `{}` for each hole, so that a route keeps its shape."""
    parts = []
    for value in node.values:
        if isinstance(value, ast.Constant) and isinstance(value.value, str):
            parts.append(value.value)
        else:
            parts.append("{}")
    return "".join(parts)


def _chain(node: ast.expr) -> list[str] | None:
    """The names of `a.b.c` as `["a", "b", "c"]`, or `None` when the root is not a name."""
    names: list[str] = []
    while isinstance(node, ast.Attribute):
        names.append(node.attr)
        node = node.value
    if isinstance(node, ast.Name):
        names.append(node.id)
        return names[::-1]
    return None


class _Visitor(ast.NodeVisitor):
    def __init__(self, feats: Features) -> None:
        self.f = feats
        self.alias: dict[str, str] = {}

    def visit_Import(self, node: ast.Import) -> None:
        for item in node.names:
            if item.name == PACKAGE:
                self.alias[item.asname or PACKAGE] = ""
            elif item.name.startswith(PACKAGE + "."):
                ref = item.name[len(PACKAGE) + 1 :]
                self.f.refs[ref] += 1
                if item.asname:
                    self.alias[item.asname] = ref
            elif item.name.split(".")[0] == "subprocess":
                self.f.runs_subprocess = True
            elif item.name.startswith("scripts."):
                self.f.scripts_imported.add(item.name.split(".", 1)[1])
            elif item.name.startswith("tests."):
                self.f.siblings.add(item.name.split(".", 1)[1])

    def visit_ImportFrom(self, node: ast.ImportFrom) -> None:
        base = node.module or ""
        if base == PACKAGE:
            for item in node.names:
                self.f.refs[item.name] += 1
                self.alias[item.asname or item.name] = item.name
        elif base.startswith(PACKAGE + "."):
            module = base[len(PACKAGE) + 1 :]
            for item in node.names:
                ref = f"{module}.{item.name}"
                self.f.refs[ref] += 1
                self.alias[item.asname or item.name] = ref
        elif base.split(".")[0] == "subprocess":
            self.f.runs_subprocess = True
        elif base.split(".")[0] in {"fastmcp", "mcp"}:
            self.f.uses_mcp = True
        elif base == "scripts":
            self.f.scripts_imported.update(item.name for item in node.names)
        elif base.startswith("scripts."):
            self.f.scripts_imported.add(base.split(".", 1)[1])
        elif base == "tests":
            self.f.siblings.update(item.name for item in node.names)
        elif base.startswith("tests."):
            self.f.siblings.add(base.split(".", 1)[1])
        elif node.level >= 1:
            if base:
                self.f.siblings.add(base)
            else:
                self.f.siblings.update(item.name for item in node.names)

    def visit_Attribute(self, node: ast.Attribute) -> None:
        chain = _chain(node)
        if chain and chain[0] in self.alias:
            head = self.alias[chain[0]]
            self.f.refs[".".join([p for p in [head, *chain[1:]] if p])] += 1
            return
        self.generic_visit(node)

    def visit_Constant(self, node: ast.Constant) -> None:
        if isinstance(node.value, str):
            self._scan_string(node.value)

    def visit_JoinedStr(self, node: ast.JoinedStr) -> None:
        self._scan_string(_joined_text(node))
        for value in node.values:
            if isinstance(value, ast.FormattedValue):
                self.visit(value)

    def visit_Call(self, node: ast.Call) -> None:
        func = node.func
        if isinstance(func, ast.Attribute) and func.attr in _HTTP_VERBS and node.args:
            first = node.args[0]
            route = None
            if isinstance(first, ast.Constant) and isinstance(first.value, str):
                route = first.value
            elif isinstance(first, ast.JoinedStr):
                route = _joined_text(first)
            if route and route.startswith("/"):
                self.f.routes[f"{func.attr.upper()} {route.split('?', 1)[0]}"] += 1
        name = func.attr if isinstance(func, ast.Attribute) else getattr(func, "id", "")
        if name == "which" and node.args:
            arg = node.args[0]
            if isinstance(arg, ast.Constant) and arg.value == "node":
                self.f.runs_node = True
        if name in {"patch", "setattr", "import_module", "object"}:
            for arg in node.args:
                if isinstance(arg, ast.Constant) and isinstance(arg.value, str):
                    found = _PATCH_TARGET.match(arg.value)
                    if found:
                        self.f.refs[found.group(1)] += 1
        self.generic_visit(node)

    def _scan_string(self, text: str) -> None:
        feats = self.f
        if text == "node" or text.endswith("/node"):
            feats.runs_node = True
        if "jsdom" in text:
            feats.uses_jsdom = True
        if text in PATH_TOKENS:
            feats.tokens.add(text)
        elif "/" in text and len(text) < 240:
            for token in PATH_TOKENS:
                if (
                    text.startswith(token + "/")
                    or ("/" + token + "/") in text
                    or text.endswith("/" + token)
                ):
                    feats.tokens.add(token)
        if len(text) < 120 and _WEB_FILE.fullmatch(text):
            feats.web_files[text] += 1
        elif "/" in text and len(text) < 240:
            tail = text.rsplit("/", 1)[-1]
            if _WEB_FILE.fullmatch(tail):
                feats.web_files[tail] += 1
        if len(text) < 120 and text.endswith(".py"):
            feats.py_files[text.rsplit("/", 1)[-1]] += 1
        if len(text) < 160 and _MD_FILE.fullmatch(text):
            feats.doc_files[text] += 1


def extract(repo: Path, relative: str, case_names: list[str]) -> Features:
    """Features of the file `relative`, a path inside the repository."""
    path = repo / relative
    if path.suffix != ".py":
        lines = len(path.read_text(encoding="utf-8").splitlines())
        return Features(relative, len(case_names), case_names, "", lines)
    source = path.read_text(encoding="utf-8")
    tree = ast.parse(source, filename=relative)
    feats = Features(
        relative,
        len(case_names),
        case_names,
        first_paragraph(ast.get_docstring(tree) or ""),
        len(source.splitlines()),
    )
    _Visitor(feats).visit(tree)
    feats.uses_flask_client = bool(re.search(r"test_client\(|WebFeedbackUI\(", source))
    feats.uses_real_port = bool(
        re.search(
            r"urllib\.request|http\.client|HTTPConnection|requests\.(?:get|post)"
            r"|httpx\.(?:get|post|Client)|socket\.create_connection",
            source,
        )
    )
    feats.uses_mcp = feats.uses_mcp or bool(
        re.search(
            r"\bfastmcp\b|call_tool|list_tools|read_resource|ClientSession|stdio_client",
            source,
        )
    )
    feats.runs_subprocess = feats.runs_subprocess or "subprocess" in source
    feats.reads_text = bool(re.search(r"read_text\(|\.read\(\)|\bopen\(", source))
    return feats


def inherit(all_features: dict[str, Features]) -> dict[str, Features]:
    """Features with those of the helper test modules that each file imports, transitively.

    A test that calls `_run_node` from another test module runs node, even though its own
    syntax tree never names it. The result is a new mapping. The inputs stay as they are.
    """
    stems = {Path(name).stem: name for name in all_features}
    merged: dict[str, Features] = {}
    for name, feats in all_features.items():
        seen = {name}
        queue = [stems[s] for s in feats.siblings if s in stems]
        combined = _copy(feats)
        while queue:
            other = queue.pop()
            if other in seen:
                continue
            seen.add(other)
            _absorb(combined, all_features[other])
            queue.extend(stems[s] for s in all_features[other].siblings if s in stems)
        merged[name] = combined
    return merged


def _copy(feats: Features) -> Features:
    return Features(
        feats.file,
        feats.cases,
        feats.case_names,
        feats.docstring,
        feats.lines,
        Counter(feats.refs),
        Counter(feats.routes),
        Counter(feats.web_files),
        Counter(feats.py_files),
        Counter(feats.doc_files),
        set(feats.tokens),
        set(feats.scripts_imported),
        set(feats.siblings),
        feats.runs_node,
        feats.uses_jsdom,
        feats.uses_flask_client,
        feats.uses_real_port,
        feats.uses_mcp,
        feats.runs_subprocess,
        feats.reads_text,
    )


def _absorb(into: Features, other: Features) -> None:
    into.refs.update(other.refs)
    into.routes.update(other.routes)
    into.web_files.update(other.web_files)
    into.py_files.update(other.py_files)
    into.doc_files.update(other.doc_files)
    into.tokens |= other.tokens
    into.scripts_imported |= other.scripts_imported
    into.runs_node = into.runs_node or other.runs_node
    into.uses_jsdom = into.uses_jsdom or other.uses_jsdom
    into.uses_flask_client = into.uses_flask_client or other.uses_flask_client
    into.uses_real_port = into.uses_real_port or other.uses_real_port
    into.uses_mcp = into.uses_mcp or other.uses_mcp
    into.runs_subprocess = into.runs_subprocess or other.runs_subprocess
    into.reads_text = into.reads_text or other.reads_text
