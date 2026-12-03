"""Class and subject guesses for a test file, from its features.

The class rules follow the brief of the inventory. The order matters: a file that runs a
script and also reads a locale file is a `scripts` test. Every guess carries the reason, so
a reviewer can see which signal decided.
"""

from __future__ import annotations

from collections import Counter
from dataclasses import dataclass
from pathlib import PurePosixPath

from features import Features, resolve
from repo import Repo

CLASSES = (
    "backend-http",
    "backend-mcp",
    "backend-logic",
    "frontend-js-logic",
    "frontend-js-text",
    "assets",
    "vscode",
    "scripts",
    "packaging-ci-docs",
    "meta",
    "other",
)

STATIC = "src/ai_intervention_agent/static/"
STATIC_JS = STATIC + "js/"
STATIC_CSS = STATIC + "css/"
TEMPLATES = "src/ai_intervention_agent/templates/"
VSCODE = "packages/vscode/"

DOC_TOKENS = {
    "docs",
    ".github",
    "workflows",
    "pyproject.toml",
    "Makefile",
    "uv.lock",
    "package.json",
    "package-lock.json",
    "MANIFEST.in",
    "CHANGELOG.md",
    "README.md",
    "CITATION.cff",
    ".pre-commit-config.yaml",
}
ASSET_TOKENS = {"locales", "icons", "lottie", "sounds", "fonts"}

# Route-like prefixes that name an HTTP subject.
_MCP_MODULES = {"server", "server_feedback", "server_config"}


@dataclass(frozen=True)
class Verdict:
    """A guessed class and subject, with the signal that decided."""

    cls: str
    subject: str
    why: str


def _paths(feats: Features, repo: Repo) -> dict[str, Counter[str]]:
    """The repository files that the test names, by area.

    A name that two areas carry (`i18n.js` is in the page and in the extension) counts for
    an area only when the test also spells out that area's directory, or when it spells out
    neither.
    """
    areas: dict[str, Counter[str]] = {
        "webjs": Counter(),
        "webcss": Counter(),
        "webhtml": Counter(),
        "vscode": Counter(),
        "scripts": Counter(),
    }
    names: Counter[str] = Counter()
    names.update(feats.web_files)
    names.update(feats.py_files)
    tokens = feats.tokens
    wants_web = bool(tokens & {"static", "templates"})
    wants_vscode = bool(tokens & {"vscode", "packages"})
    for name, count in names.items():
        candidates = repo.by_name.get(name, ())
        areas_of = {_area_of(path) for path in candidates} - {""}
        shared = len(areas_of) > 1
        for path in candidates:
            area = _area_of(path)
            if not area:
                continue
            if shared and (wants_web or wants_vscode):
                if area in {"webjs", "webcss", "webhtml"} and not wants_web:
                    continue
                if area == "vscode" and not wants_vscode:
                    continue
            areas[area][path] += count
    for stem in feats.scripts_imported:
        for ext in (".py", ".mjs"):
            path = f"scripts/{stem}{ext}"
            if path in repo.file_set:
                areas["scripts"][path] += 1
    return areas


def _area_of(path: str) -> str:
    if path.startswith(STATIC_JS):
        return "webjs"
    if path.startswith(STATIC_CSS):
        return "webcss"
    if path.startswith(TEMPLATES):
        return "webhtml"
    if path.startswith(VSCODE):
        return "vscode"
    if path.startswith(("scripts/", "tools/")):
        return "scripts"
    return ""


def product_refs(feats: Features, repo: Repo) -> Counter[str]:
    """Reference counts per product module, with each dotted reference resolved."""
    counts: Counter[str] = Counter()
    for ref, count in feats.refs.items():
        module, _ = resolve(ref, repo.product_modules)
        if module in repo.product_modules:
            counts[module] += count
    return counts


def _short(path: str) -> str:
    return PurePosixPath(path).name


def _top(counter: Counter[str], limit: int = 2) -> list[str]:
    ranked = sorted(counter.items(), key=lambda item: (-item[1], item[0]))
    return [key for key, _ in ranked[:limit]]


def route_subject(feats: Features) -> str:
    """The most used route of a test, with each hole as `<id>`."""
    paths: Counter[str] = Counter()
    for key, count in feats.routes.items():
        _, _, path = key.partition(" ")
        paths[path.replace("{}", "<id>")] += count
    ranked = _top(paths, 2)
    return ";".join(ranked)


# Words in a test name that say the test checks a document or a packaging file.
_DOC_WORDS = (
    "docs",
    "readme",
    "changelog",
    "troubleshooting",
    "contributing",
    "contributor",
    "guide",
    "documented",
    "release_notes",
    "release_recovery",
    "release_checklist",
    "release_workflow",
    "workflow",
    "dependabot",
    "pyproject",
    "sdist",
    "citation",
    "grafana",
    "deployment",
    "noise_levels",
    "published_pages",
    "star_counts",
    "bilingual",
    "npm_",
    "setup_uv",
    "pre_push_hook",
    "precommit_hook",
    "dependency_audit",
    "latest_deps",
    "version_quintet",
    "lock",
)


def _name_says_docs(stem: str) -> bool:
    return any(word in stem for word in _DOC_WORDS)


def classify(feats: Features, repo: Repo) -> Verdict:
    """Guess the class of one test file."""
    name = PurePosixPath(feats.file).name
    stem = name.removesuffix(".py")
    areas = _paths(feats, repo)
    refs = product_refs(feats, repo)
    tokens = feats.tokens
    has_node = feats.runs_node or feats.uses_jsdom
    weight_web = sum(sum(areas[key].values()) for key in ("webjs", "webcss", "webhtml"))
    weight_vscode = sum(areas["vscode"].values())
    web_subject = _top(areas["webjs"] + areas["webcss"] + areas["webhtml"])
    docs_signal = bool(tokens & DOC_TOKENS) or bool(feats.doc_files)

    if feats.file.startswith("tests/data/") or name in {"__init__.py", "conftest.py"}:
        return Verdict("meta", name, "test support file")
    if "pytest" in stem or "conftest" in stem:
        return Verdict("meta", "pytest setup", "name says pytest or conftest")

    if areas["scripts"] and not feats.uses_flask_client:
        return Verdict(
            "scripts",
            ";".join(_short(p) for p in _top(areas["scripts"])),
            "names a script",
        )

    if (
        docs_signal
        and not (feats.uses_mcp or has_node)
        and (not feats.uses_flask_client or _name_says_docs(stem))
    ):
        subject = ";".join(sorted(tokens & DOC_TOKENS)[:2]) or ";".join(
            _top(feats.doc_files)
        )
        return Verdict(
            "packaging-ci-docs", subject, "reads docs, workflows or packaging files"
        )
    if _name_says_docs(stem) and not (
        has_node or feats.uses_flask_client or feats.uses_mcp
    ):
        return Verdict("packaging-ci-docs", "docs", "name says docs")

    vscode_name = "vscode" in stem or stem.startswith(("test_panel_", "test_webview_"))
    vscode_tokens = "vscode" in tokens or "packages" in tokens
    if vscode_name or weight_vscode > weight_web or (vscode_tokens and not weight_web):
        subject = (
            ";".join(_short(p) for p in _top(areas["vscode"])) or "packages/vscode"
        )
        return Verdict("vscode", subject, "names the extension")

    if has_node and (weight_web or not refs):
        return Verdict(
            "frontend-js-logic",
            ";".join(_short(p) for p in web_subject) or "page js",
            "runs node on page code",
        )

    if (tokens & ASSET_TOKENS) and not refs and not weight_web:
        return Verdict(
            "assets", ";".join(sorted(tokens & ASSET_TOKENS)), "reads asset files"
        )

    if weight_web and not (refs and (feats.uses_flask_client or not feats.reads_text)):
        return Verdict(
            "frontend-js-text",
            ";".join(_short(p) for p in web_subject),
            "reads page files as text",
        )

    if feats.uses_mcp and (set(refs) & _MCP_MODULES or not refs):
        return Verdict(
            "backend-mcp", ";".join(_top(refs)) or "mcp", "drives the MCP server"
        )
    if feats.uses_flask_client or (feats.routes and refs):
        return Verdict(
            "backend-http",
            route_subject(feats) or ";".join(_top(refs)),
            "calls the Flask test client",
        )
    if feats.uses_real_port and refs:
        return Verdict("backend-http", ";".join(_top(refs)), "opens a real port")
    if refs:
        return Verdict("backend-logic", ";".join(_top(refs)), "imports product modules")
    if tokens & ASSET_TOKENS:
        return Verdict(
            "assets", ";".join(sorted(tokens & ASSET_TOKENS)), "reads asset files"
        )
    if tokens & DOC_TOKENS:
        return Verdict(
            "packaging-ci-docs",
            ";".join(sorted(tokens & DOC_TOKENS)[:2]),
            "reads packaging files",
        )
    return Verdict("other", name.removesuffix(".py"), "no signal")
