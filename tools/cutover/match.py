"""Match a test file to the recorded evidence that locks the same thing.

A match is a guess from shared units: product symbols, product modules, routes and page
files. It says where to look. It does not say that the cases agree. A person reads the
tests and writes the verdict into `judgments.tsv`.
"""

from __future__ import annotations

from collections import Counter
from dataclasses import dataclass

from areas import template_routes
from classify import Verdict, _paths, product_refs
from evidence import Artifact, Evidence
from features import Features, resolve
from repo import Repo

MIN_SCORE = 3


@dataclass(frozen=True)
class Candidate:
    """An artifact that shares units with a test, and how many."""

    token: str
    score: int
    replayed: bool


def _symbols(feats: Features, repo: Repo) -> set[str]:
    out = set()
    for ref in feats.refs:
        module, symbol = resolve(ref, repo.product_modules)
        if module in repo.product_modules and symbol:
            out.add(f"{module}.{symbol.split('.')[0]}")
    return out


def _score(
    art: Artifact,
    symbols: set[str],
    modules: set[str],
    routes: set[str],
    pages: set[str],
) -> int:
    score = 3 * len(symbols & art.symbols) + len(modules & art.modules)
    score += 3 * len(routes & art.routes)
    score += 3 * len(pages & art.page_files)
    return score


def candidates(
    feats: Features, repo: Repo, ev: Evidence, verdict: Verdict
) -> list[Candidate]:
    """Artifacts that overlap with the test, best first."""
    refs: Counter[str] = product_refs(feats, repo)
    modules = set(refs)
    symbols = _symbols(feats, repo)
    routes = set(template_routes(feats, ev.routes))
    areas = _paths(feats, repo)
    pages = {
        path.rsplit("/", 1)[-1]
        for key in ("webjs", "webcss", "webhtml")
        for path in areas[key]
    }
    found = []
    for art in ev.artifacts:
        if art.kind not in {"vector", "scenario", "mcp"}:
            continue
        score = _score(art, symbols, modules, routes, pages)
        if score < MIN_SCORE:
            continue
        found.append(
            Candidate(art.token, score, bool(art.replays) or art.kind != "vector")
        )
    found.sort(key=lambda item: (-item.score, item.token))
    return found
