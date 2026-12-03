"""Read and write the tab-separated tables of the cutover inventory.

A cell never holds a tab or a line break, so a row is one line. An empty cell is written as
`-`, because the pre-commit hook strips trailing tabs and a table with an empty last column
would change under it.
"""

from __future__ import annotations

from collections.abc import Iterable, Sequence
from pathlib import Path

EMPTY = "-"


def clean(cell: str) -> str:
    """The cell with tabs and line breaks turned into single spaces."""
    text = " ".join(cell.replace("\t", " ").splitlines()).strip()
    return text or EMPTY


def write_table(
    path: Path, header: Sequence[str], rows: Iterable[Sequence[str]]
) -> None:
    """Write the header and the rows. Every row must have as many cells as the header."""
    lines = ["\t".join(header)]
    for row in rows:
        if len(row) != len(header):
            raise ValueError(
                f"{path.name}: row has {len(row)} cells, want {len(header)}"
            )
        lines.append("\t".join(clean(cell) for cell in row))
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def read_table(path: Path) -> list[dict[str, str]]:
    """Read a table into dicts keyed by the header. `-` becomes the empty string."""
    text = path.read_text(encoding="utf-8")
    lines = [
        line for line in text.splitlines() if line.strip() and not line.startswith("#")
    ]
    if not lines:
        return []
    header = lines[0].split("\t")
    rows = []
    for number, line in enumerate(lines[1:], start=2):
        cells = line.split("\t")
        if len(cells) != len(header):
            raise ValueError(
                f"{path.name}:{number}: {len(cells)} cells, want {len(header)}"
            )
        rows.append(
            {
                name: ("" if cell == EMPTY else cell)
                for name, cell in zip(header, cells, strict=True)
            }
        )
    return rows
