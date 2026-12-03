#!/usr/bin/env python3
"""List the rows of parity-checklist.md that no browser script, no evidence page, or only an
evidence line that names a stand-in, stands behind.

A script covers a row when its text holds the id of the row (`B-07`). An evidence page covers a row
when one of its lines holds the id, or a range such as `G-01 to G-05` that includes it. The check is
a lookup of names, so a row that a script proves under another name shows up here too, and the
reader decides.

usage: python3 tools/ui-dev/checklist-xref.py [REPO]
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

STAND_IN = re.compile(
    r"stand-in|stopgap|fails until|until S\d|when S\d|can go when", re.I
)


def checklist_rows(repo: Path) -> list[dict]:
    rows = []
    path = repo / "docs/rust-rewrite/frontend/parity-checklist.md"
    for line in path.read_text().splitlines():
        if not re.match(r"^\| [A-K]-\d+ \|", line):
            continue
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")] + [""] * 5
        rows.append(
            {
                "id": cells[0],
                "action": cells[1],
                "expect": cells[2],
                "how": cells[3],
                "mode": cells[4],
            }
        )
    return rows


def covered_by_range(row_id: str, text: str) -> bool:
    letter, number = row_id.split("-")
    pattern = rf"{letter}-(\d+)\s*(?:to|-|and)\s*(?:{letter}-)?(\d+)"
    return any(
        int(m.group(1)) <= int(number) <= int(m.group(2))
        for m in re.finditer(pattern, text)
    )


def main() -> int:
    repo = (
        Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parents[2]
    )
    scripts = {
        p.name: p.read_text() for p in sorted((repo / "tools/browser").glob("*.mjs"))
    }
    pages = {
        p.name: p.read_text().splitlines()
        for p in sorted((repo / "docs/rust-rewrite/frontend/evidence").glob("*.md"))
    }
    rows = checklist_rows(repo)
    flagged = 0
    print("| Row | Mode | Script | Evidence | Stand-in |")
    print("| --- | --- | --- | --- | --- |")
    for row in rows:
        row_id = row["id"]
        found = [
            name
            for name, text in scripts.items()
            if re.search(rf"\b{re.escape(row_id)}\b", text)
        ]
        lines = []
        for name, text_lines in pages.items():
            for number, line in enumerate(text_lines, 1):
                if re.search(rf"\b{re.escape(row_id)}\b", line) or (
                    line.startswith("|") and covered_by_range(row_id, line)
                ):
                    lines.append((name, number, line))
        stand = sorted(
            {
                f"{name}:{number}"
                for name, number, line in lines
                if STAND_IN.search(line)
            }
        )
        if found and lines and not stand:
            continue
        flagged += 1
        mode = row["mode"] or "-"
        scripts_cell = ", ".join(found) or "none"
        pages_cell = ", ".join(sorted({name for name, _, _ in lines})) or "none"
        stand_cell = ", ".join(stand) or "-"
        print(f"| {row_id} | {mode} | {scripts_cell} | {pages_cell} | {stand_cell} |")
    print(f"\n{flagged} of {len(rows)} rows are flagged.", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
