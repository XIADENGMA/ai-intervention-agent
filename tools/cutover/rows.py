"""One row of `tests.tsv` per test file: guesses first, then the judgments laid over them."""

from __future__ import annotations

from dataclasses import dataclass, field

from areas import area_of
from classify import Verdict, classify
from evidence import Evidence
from features import Features
from match import Candidate, candidates
from repo import Repo

HEADER = ("file", "cases", "class", "subject", "fate", "covered_by", "status", "notes")

# Classes whose tests lock no behavior of the product that the contract could record.
_NO_CONTRACT = {"assets", "vscode", "scripts", "packaging-ci-docs", "meta", "other"}
_BACKEND = {"backend-http", "backend-mcp", "backend-logic"}
_PAGE_JS = {"frontend-js-logic", "frontend-js-text"}
_MAX_TOKENS = 4


@dataclass
class Row:
    """A test file with the cells of the table and where each cell came from."""

    file: str
    cases: int
    cls: str
    subject: str
    area: str
    fate: str
    covered_by: str
    status: str
    notes: str
    judged: bool
    stale: list[str] = field(default_factory=list)

    def cells(self) -> list[str]:
        return [
            self.file,
            str(self.cases),
            self.cls,
            self.subject,
            self.fate,
            self.covered_by,
            self.status,
            self.notes,
        ]


def _guess_status(cls: str, found: list[Candidate]) -> str:
    if cls in _NO_CONTRACT:
        return "n/a"
    if cls in _BACKEND or cls in _PAGE_JS:
        return "partial" if found else "gap"
    return "n/a"


def _guess_fate(cls: str, status: str) -> str:
    if cls in _BACKEND:
        return "drop-with-python" if status in {"covered", "n/a"} else "port-to-rust"
    if cls in _PAGE_JS:
        return "drop-with-js" if status in {"covered", "n/a"} else "port-to-rust"
    if cls in {"assets", "vscode"}:
        return "keep"
    if cls == "packaging-ci-docs":
        return "rewrite"
    return "drop-with-python"


def _tokens(found: list[Candidate]) -> str:
    good = [item.token for item in found if item.replayed][:_MAX_TOKENS]
    return ";".join(good) if good else "none"


def build(
    repo: Repo,
    ev: Evidence,
    features: dict[str, Features],
    judgments: dict[str, dict[str, str]],
    sealed: set[str],
) -> list[Row]:
    """The rows for every test file, sorted by file.

    `sealed` holds the evidence tokens that existed when the judgments were last reviewed.
    A judged gap or partial row is stale when a token outside that set now matches it.
    """
    rows = []
    for file in sorted(features):
        feats = features[file]
        verdict: Verdict = classify(feats, repo)
        judged = judgments.get(file, {})
        cls = judged.get("class") or verdict.cls
        found = candidates(feats, repo, ev, verdict)
        area = judged.get("area") or area_of(
            feats, repo, Verdict(cls, verdict.subject, ""), ev.routes
        )
        status = judged.get("status") or _guess_status(cls, found)
        fate = judged.get("fate") or _guess_fate(cls, status)
        covered = judged.get("covered_by") or (
            _tokens(found) if status != "n/a" else "none"
        )
        notes = judged.get("notes") or _guess_note(status, found)
        row = Row(
            file=file,
            cases=feats.cases,
            cls=cls,
            subject=judged.get("subject") or verdict.subject,
            area=area,
            fate=fate,
            covered_by=covered,
            status=status,
            notes=notes,
            judged=bool(judged),
        )
        row.stale = _stale(row, judged, found, ev, sealed)
        rows.append(row)
    return rows


def _guess_note(status: str, found: list[Candidate]) -> str:
    if status == "n/a":
        return "guess: no product behavior"
    if status == "gap":
        return "guess: no vector or scenario shares a symbol or route"
    return "guess: shares units with " + (found[0].token if found else "none")


def _stale(
    row: Row,
    judged: dict[str, str],
    found: list[Candidate],
    ev: Evidence,
    sealed: set[str],
) -> list[str]:
    """Why a judgment may no longer hold."""
    if not judged:
        return []
    out = []
    seen = judged.get("seen_cases", "")
    if seen and seen != str(row.cases):
        out.append(f"cases changed from {seen} to {row.cases}")
    known = {item.token for item in ev.artifacts}
    for token in row.covered_by.split(";"):
        if token not in {"none", ""} and token not in known:
            out.append(f"evidence {token} is gone")
    if row.status in {"gap", "partial"}:
        fresh = [
            item.token for item in found if item.replayed and item.token not in sealed
        ]
        if fresh:
            out.append("new evidence may close the gap: " + ";".join(fresh[:3]))
    return out
