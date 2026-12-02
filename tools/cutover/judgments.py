"""The judgments of a person, which the tool reads and never writes.

One row per test file. An empty cell means that the judgment has no opinion and the tool
guesses. The columns:

    file         the test file, as in tests.tsv (the key)
    class        override of the guessed class
    subject      override of the guessed subject
    area         override of the guessed area
    fate         drop-with-python, drop-with-js, keep, port-to-rust or rewrite
    status       covered, partial, gap or n/a
    covered_by   evidence tokens joined with `;`, or `none`
    notes        one short phrase; `guess` when the cell is a guess
    seen_cases   the case count when the person read the file; a change makes the row stale
"""

from __future__ import annotations

from pathlib import Path

from tsv import read_table

COLUMNS = (
    "file",
    "class",
    "subject",
    "area",
    "fate",
    "status",
    "covered_by",
    "notes",
    "seen_cases",
)
FATES = ("drop-with-python", "drop-with-js", "keep", "port-to-rust", "rewrite")
STATUSES = ("covered", "partial", "gap", "n/a")


def load(path: Path) -> dict[str, dict[str, str]]:
    """Read the judgments, keyed by file. A file that does not exist has none."""
    if not path.is_file():
        return {}
    table = read_table(path)
    out: dict[str, dict[str, str]] = {}
    for row in table:
        key = row["file"]
        if key in out:
            raise ValueError(f"{path}: two judgments for {key}")
        out[key] = row
    return out


def problems(
    judgments: dict[str, dict[str, str]], classes: tuple[str, ...]
) -> list[str]:
    """Cells that hold a value the tool does not know."""
    out = []
    for key, row in judgments.items():
        if row.get("class") and row["class"] not in classes:
            out.append(f"{key}: unknown class {row['class']}")
        if row.get("fate") and row["fate"] not in FATES:
            out.append(f"{key}: unknown fate {row['fate']}")
        if row.get("status") and row["status"] not in STATUSES:
            out.append(f"{key}: unknown status {row['status']}")
    return out
