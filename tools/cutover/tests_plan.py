#!/usr/bin/env python3
"""Print what each Python test file becomes at the cutover.

The fate of a test file is in two tables under `docs/rust-rewrite/cutover/`: `tests.tsv` (the
case count, the class and a first guess) and `judgments.tsv` (the judgment that a reader made,
which wins). This script lays one over the other, as `run.py tests` does, and prints one line per
file. It runs no test and needs no Python package of the product.

usage: python3 tools/cutover/tests_plan.py [--half a|b] [--fate FATE] [--status STATUS]
                                           [--guess] [--summary]

`--half a` is the files `tests/test_0*` to `tests/test_m*`, `--half b` is `tests/test_n*` to
`tests/test_z*`. The files that are not named `test_*.py` (`__init__.py`, `conftest.py`, `data/`)
belong to no half. `--guess` keeps the rows whose note says `guess`: a claim that rests on names
and docstrings, not on a read of the cases. `--summary` counts by fate and status.

Columns: file, cases, class, fate, status, covered_by, notes.
"""

from __future__ import annotations

import argparse
import csv
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CUTOVER = ROOT / "docs/rust-rewrite/cutover"


def load() -> list[dict[str, str]]:
    """The rows of `tests.tsv` with the fields that `judgments.tsv` overrides."""
    with (CUTOVER / "tests.tsv").open(encoding="utf-8", newline="") as handle:
        tests = list(csv.DictReader(handle, delimiter="\t"))
    with (CUTOVER / "judgments.tsv").open(encoding="utf-8", newline="") as handle:
        judged = {row["file"]: row for row in csv.DictReader(handle, delimiter="\t")}
    rows: list[dict[str, str]] = []
    for test in tests:
        row = dict(test)
        verdict = judged.get(test["file"])
        if verdict is not None:
            for field in ("fate", "status", "covered_by", "notes"):
                if verdict.get(field):
                    row[field] = verdict[field]
        rows.append(row)
    return rows


def half_of(path: str) -> str | None:
    name = path.rsplit("/", 1)[-1]
    if not name.startswith("test_") or len(name) < 6:
        return None
    return "a" if name[5].lower() <= "m" else "b"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--half", choices=("a", "b"))
    parser.add_argument("--fate")
    parser.add_argument("--status")
    parser.add_argument("--guess", action="store_true")
    parser.add_argument("--summary", action="store_true")
    args = parser.parse_args()

    rows = load()
    if args.half:
        rows = [row for row in rows if half_of(row["file"]) == args.half]
    if args.fate:
        rows = [row for row in rows if row["fate"] == args.fate]
    if args.status:
        rows = [row for row in rows if row["status"] == args.status]
    if args.guess:
        rows = [row for row in rows if "guess" in row["notes"].lower()]

    if args.summary:
        counts: Counter[tuple[str, str]] = Counter()
        cases: Counter[tuple[str, str]] = Counter()
        for row in rows:
            key = (row["fate"], row["status"])
            counts[key] += 1
            cases[key] += int(row["cases"] or 0)
        print("fate\tstatus\tfiles\tcases")
        for key in sorted(counts):
            print(f"{key[0]}\t{key[1]}\t{counts[key]}\t{cases[key]}")
        print(f"total\t\t{len(rows)}\t{sum(cases.values())}")
        return 0

    for row in rows:
        print(
            "\t".join(
                row[column].replace("\t", " ").replace("\n", " ")
                for column in (
                    "file",
                    "cases",
                    "class",
                    "fate",
                    "status",
                    "covered_by",
                    "notes",
                )
            )
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
