"""What the rewrite has recorded: scenarios, vectors, and the Rust tests that replay them.

An artifact names the thing it locks in the units the classifier uses: product modules,
module symbols and HTTP routes. A test matches an artifact when they share such a unit.
"""

from __future__ import annotations

import json
import re
from dataclasses import dataclass, field
from pathlib import Path

from features import extract, resolve
from repo import Repo

CONTRACT = "contract"
VECTOR_RECORDERS = "tools/golden/vectors"
JS_RECORDERS = "tools/golden/js"
CRATES = "crates"

# `import` lines of a JS recorder that name a page file.
_JS_NAME = re.compile(r"""['"/]([A-Za-z0-9_.-]+\.(?:js|mjs|css|html))['"]""")
_PATH_OPS = {"request", "http", "sse_open"}
_TEMPLATE_PART = re.compile(r"<(?:[a-z_]+:)?([a-z_]+)>")


@dataclass
class Artifact:
    """One recorded scenario, vector file or replay test."""

    kind: str
    token: str
    about: str
    modules: set[str] = field(default_factory=set)
    symbols: set[str] = field(default_factory=set)
    routes: set[str] = field(default_factory=set)
    page_files: set[str] = field(default_factory=set)
    replays: list[str] = field(default_factory=list)


@dataclass
class Evidence:
    """All artifacts of a repository, with lookups by unit."""

    artifacts: list[Artifact]
    pending_http: set[str]
    pending_mcp: set[str]
    routes: list[tuple[str, str]]

    def by_kind(self, kind: str) -> list[Artifact]:
        return [item for item in self.artifacts if item.kind == kind]


def _route_regex(template: str) -> re.Pattern[str]:
    out = ["^"]
    last = 0
    for part in _TEMPLATE_PART.finditer(template):
        out.append(re.escape(template[last : part.start()]))
        out.append(r"[^/]+")
        last = part.end()
    out.append(re.escape(template[last:]))
    out.append("$")
    return re.compile("".join(out))


def _read_pending(path: Path) -> set[str]:
    if not path.is_file():
        return set()
    names = set()
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line and not line.startswith("#"):
            names.add(line)
    return names


def _routes(root: Path) -> list[tuple[str, str]]:
    path = root / CONTRACT / "routes.json"
    if not path.is_file():
        return []
    out = []
    for item in json.loads(path.read_text(encoding="utf-8")).get("routes", []):
        for method in item.get("methods", []):
            if method in {"HEAD", "OPTIONS"}:
                continue
            out.append((method, item["path"]))
    return out


def match_route(method: str, path: str, routes: list[tuple[str, str]]) -> str:
    """The route template that a concrete request path belongs to, or the path itself."""
    path = path.split("?", 1)[0]
    for route_method, template in routes:
        if route_method == method and _route_regex(template).match(path):
            return f"{route_method} {template}"
    for _, template in routes:
        if _route_regex(template).match(path):
            return f"{method} {template}"
    return f"{method} {path}"


def _walk_steps(value: object) -> list[dict[str, object]]:
    steps: list[dict[str, object]] = []
    if isinstance(value, dict):
        if "op" in value:
            steps.append(value)
        for child in value.values():
            steps.extend(_walk_steps(child))
    elif isinstance(value, list):
        for child in value:
            steps.extend(_walk_steps(child))
    return steps


def _scenarios(
    root: Path, directory: str, kind: str, routes: list[tuple[str, str]]
) -> list[Artifact]:
    out = []
    base = root / directory
    if not base.is_dir():
        return out
    for path in sorted(base.glob("*.json")):
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        if not isinstance(data, dict) or "steps" not in data:
            continue
        item = Artifact(kind, f"{kind}:{path.stem}", str(data.get("about", "")))
        for step in _walk_steps(data["steps"]):
            if step.get("op") in _PATH_OPS and isinstance(step.get("path"), str):
                method = str(step.get("method", "GET")).upper()
                item.routes.add(match_route(method, str(step["path"]), routes))
        out.append(item)
    return out


def _vectors(root: Path, repo: Repo) -> list[Artifact]:
    out = []
    base = root / CONTRACT / "vectors"
    if not base.is_dir():
        return out
    stems = sorted(
        {
            p.name.split(".", 1)[0]
            for p in base.iterdir()
            if p.suffix in {".json", ".gz"}
        }
    )
    for stem in stems:
        item = Artifact("vector", f"vector:{stem}", "")
        recorder = f"{VECTOR_RECORDERS}/{stem}.py"
        js_recorder = f"{JS_RECORDERS}/{stem}.mjs"
        if recorder in repo.file_set:
            feats = extract(root, recorder, [])
            item.about = feats.docstring
            for ref in feats.refs:
                module, symbol = resolve(ref, repo.product_modules)
                if module in repo.product_modules:
                    item.modules.add(module)
                    if symbol:
                        item.symbols.add(f"{module}.{symbol.split('.')[0]}")
            for route in feats.routes:
                item.routes.add(route)
        elif js_recorder in repo.file_set:
            text = (root / js_recorder).read_text(encoding="utf-8")
            first = text.lstrip().splitlines()[0] if text.strip() else ""
            item.about = first.lstrip("/* ").strip()
            item.page_files = set(_JS_NAME.findall(text))
        out.append(item)
    return out


def _rust_sources(root: Path) -> dict[str, str]:
    """Every Rust file under `crates/`, by repository path."""
    base = root / CRATES
    if not base.is_dir():
        return {}
    return {
        path.relative_to(root).as_posix(): path.read_text(encoding="utf-8")
        for path in sorted(base.rglob("*.rs"))
    }


def _attach_replays(vectors: list[Artifact], sources: dict[str, str]) -> None:
    """Name the Rust files that read each vector file."""
    for item in vectors:
        stem = item.token.split(":", 1)[1]
        pattern = re.compile(rf"(?<![A-Za-z0-9_]){re.escape(stem)}(?![A-Za-z0-9_])")
        item.replays = [
            path
            for path, text in sources.items()
            if "/tests/" in path and pattern.search(text)
        ]


def _rust_tests(sources: dict[str, str]) -> list[Artifact]:
    out = []
    for path, text in sources.items():
        if "/tests/" not in path:
            continue
        about = " ".join(re.findall(r"//!\s?(.*)", text)[:2])
        out.append(Artifact("rust", f"rust:{path}", about))
    return out


def load(root: Path, repo: Repo) -> Evidence:
    """Read every kind of recorded evidence of the repository."""
    routes = _routes(root)
    artifacts: list[Artifact] = []
    artifacts.extend(_scenarios(root, f"{CONTRACT}/scenarios", "scenario", routes))
    artifacts.extend(_scenarios(root, f"{CONTRACT}/mcp", "mcp", routes))
    vectors = _vectors(root, repo)
    sources = _rust_sources(root)
    _attach_replays(vectors, sources)
    artifacts.extend(vectors)
    artifacts.extend(_rust_tests(sources))
    return Evidence(
        artifacts=artifacts,
        pending_http=_read_pending(root / CONTRACT / "pending.txt"),
        pending_mcp=_read_pending(root / CONTRACT / "mcp" / "pending.txt"),
        routes=routes,
    )
