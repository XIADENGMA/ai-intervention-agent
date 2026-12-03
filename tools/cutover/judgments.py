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


def overlay_files(folder: Path) -> list[Path]:
    """The overlay files of a folder, in name order. A folder that does not exist has none."""
    if not folder.is_dir():
        return []
    return sorted(folder.glob("*.tsv"))


def load_all(main: Path, folder: Path) -> dict[str, dict[str, str]]:
    """Read the main table and lay the overlay files over it.

    A worker that closes gaps writes its rows to `judgments.d/<slice>.tsv`, so that parallel
    branches never edit the same lines of the main table. A row of an overlay replaces the row
    of the main table that has the same file. Two overlay files that judge the same test file
    are an error. `run.py fold` moves the overlay into the main table.
    """
    out = load(main)
    taken: dict[str, str] = {}
    for path in overlay_files(folder):
        for row in read_table(path):
            key = row["file"]
            if key in taken:
                raise ValueError(f"{path}: {key} is also judged in {taken[key]}")
            taken[key] = path.name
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
