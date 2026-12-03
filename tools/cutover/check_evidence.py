#!/usr/bin/env python3
"""Check that the evidence that a judgment row names exists in the tree.

A row of `docs/rust-rewrite/cutover/judgments.tsv` names its evidence in `covered_by`, joined
with `;`, as `vector:NAME`, `scenario:NAME`, `mcp:NAME` or `rust:PATH`. A removed Python test
file is only as good as the evidence behind it. This script reads no test and runs nothing. It
reports every name that points at nothing, and every `covered` row with no evidence at all.

usage: python3 tools/cutover/check_evidence.py [--all]

Without `--all` only the rows that the cutover drops or ports (fates `drop-with-python`,
`drop-with-js`, `port-to-rust`) with status `covered` are checked. Exit code 1 when a name is
dangling.
"""

from __future__ import annotations

import argparse
import csv
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
JUDGMENTS = ROOT / "docs/rust-rewrite/cutover/judgments.tsv"


def exists(kind: str, name: str) -> bool:
    if kind == "vector":
        return any(
            (ROOT / "contract/vectors" / f"{name}{suffix}").exists()
            for suffix in (".json", ".json.gz")
        )
    if kind == "scenario":
        return (ROOT / "contract/scenarios" / f"{name}.json").exists() or (
            ROOT / "contract/mcp" / f"{name}.json"
        ).exists()
    if kind == "mcp":
        return (ROOT / "contract/mcp" / f"{name}.json").exists()
    if kind == "rust":
        return (ROOT / name).exists()
    if kind == "browser":
        return (ROOT / "tools/browser" / name).exists() or (ROOT / name).exists()
    return False


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--all", action="store_true", help="check every row, not only the dropped ones"
    )
    args = parser.parse_args()

    with JUDGMENTS.open(encoding="utf-8", newline="") as handle:
        rows = list(csv.DictReader(handle, delimiter="\t"))

    dangling: list[tuple[str, str]] = []
    bare: list[str] = []
    checked = 0
    for row in rows:
        if row["status"] != "covered":
            continue
        if not args.all and row["fate"] not in {
            "drop-with-python",
            "drop-with-js",
            "port-to-rust",
        }:
            continue
        checked += 1
        names = [part.strip() for part in row["covered_by"].split(";") if part.strip()]
        names = [name for name in names if name != "none"]
        if not names:
            bare.append(row["file"])
            continue
        for item in names:
            kind, _, name = item.partition(":")
            if not exists(kind, name):
                dangling.append((row["file"], item))

    for file, item in dangling:
        print(f"dangling  {file}: {item}")
    for file in bare:
        print(f"no-evidence  {file}")
    print(
        f"{checked} covered rows checked, {len(dangling)} dangling names, {len(bare)} rows with no evidence"
    )
    return 1 if dangling else 0


if __name__ == "__main__":
    sys.exit(main())
