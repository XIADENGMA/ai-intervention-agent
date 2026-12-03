#!/usr/bin/env python3
"""Check the record of what the cutover did to each Python test file.

A job of the test cutover writes one row for every file of its half in
`docs/rust-rewrite/cutover/tests-done-<half>.tsv`, with the columns `file`, `action`, `reason`
and `cases_after`. The actions are:

- `removed`: the file is gone (`git rm`). The reason names the evidence or the rule.
- `kept`: the file stays as it is.
- `rewritten`: the file stays, with a changed subject.
- `split`: the file stays with one half of its tests. The other half is gone.
- `open`: the file stays and the job could not decide. The reason says why.

This script compares that record with `tests.tsv`, `judgments.tsv` and the tree. It reads no test
and runs nothing. It fails when a file of the half has no row, when a row names a file that
`tests.tsv` does not know, when `removed` names a file that is still there, when any other action
names a file that is gone, or when a file of the half exists and has no row. It lists, for review,
the rows whose action differs from the plan: a file that the plan drops and the job kept, or a file
that the plan keeps and the job removed.

usage: python3 tools/cutover/tests_done.py --half a|b [--quiet]
"""

from __future__ import annotations

import argparse
import csv
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from tests_plan import CUTOVER, ROOT, half_of, load

ACTIONS = {"removed", "kept", "rewritten", "split", "open"}
DROPPING_FATES = {"drop-with-python", "drop-with-js", "port-to-rust"}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--half", choices=("a", "b"), required=True)
    parser.add_argument("--quiet", action="store_true", help="print errors only")
    args = parser.parse_args()

    plan = {row["file"]: row for row in load() if half_of(row["file"]) == args.half}
    path = CUTOVER / f"tests-done-{args.half}.tsv"
    if not path.exists():
        print(f"missing {path.relative_to(ROOT)}")
        return 1
    with path.open(encoding="utf-8", newline="") as handle:
        rows = list(csv.DictReader(handle, delimiter="\t"))
    missing_columns = {"file", "action", "reason", "cases_after"} - set(
        rows[0] if rows else []
    )
    if missing_columns:
        print(f"{path.name}: missing columns {sorted(missing_columns)}")
        return 1

    errors: list[str] = []
    review: list[str] = []
    done: dict[str, dict[str, str]] = {}
    for row in rows:
        file = row["file"]
        if file in done:
            errors.append(f"twice      {file}")
            continue
        done[file] = row
        if file not in plan:
            errors.append(
                f"unknown    {file}: not in tests.tsv, or not in half {args.half}"
            )
            continue
        action = row["action"]
        if action not in ACTIONS:
            errors.append(
                f"action     {file}: {action!r} is not one of {sorted(ACTIONS)}"
            )
            continue
        present = (ROOT / file).exists()
        if action == "removed" and present:
            errors.append(f"present    {file}: the row says removed")
        if action != "removed" and not present:
            errors.append(f"gone       {file}: the row says {action}")
        if action != "removed" and action != "kept" and not row["reason"].strip():
            errors.append(f"no-reason  {file}: {action} needs a reason")
        fate = plan[file]["fate"]
        status = plan[file]["status"]
        planned_drop = fate in {"drop-with-python", "drop-with-js"} or (
            fate == "port-to-rust" and status == "covered"
        )
        if planned_drop and action != "removed":
            review.append(
                f"kept-though-dropped  {file} ({fate}/{status}): {action}: {row['reason']}"
            )
        if fate == "keep" and action == "removed":
            review.append(
                f"removed-though-kept   {file} ({fate}/{status}): {row['reason']}"
            )
        if action == "removed" and not row["reason"].strip():
            errors.append(f"no-reason  {file}: removed needs the evidence or the rule")

    for file in plan:
        if file not in done:
            errors.append(f"no-row     {file}")
        elif (ROOT / file).exists() and done[file]["action"] == "removed":
            pass
    for existing in sorted((ROOT / "tests").glob("test_*.py")):
        relative = existing.relative_to(ROOT).as_posix()
        if half_of(relative) == args.half and relative not in done:
            errors.append(f"untracked  {relative}: exists, no row")

    for line in errors:
        print(line)
    if not args.quiet:
        for line in review:
            print(line)
        counts: dict[str, int] = {}
        for row in done.values():
            counts[row["action"]] = counts.get(row["action"], 0) + 1
        print(
            f"half {args.half}: {len(plan)} files in the plan, {len(done)} rows, "
            + ", ".join(f"{name} {counts[name]}" for name in sorted(counts))
            + f"; {len(review)} rows differ from the plan, {len(errors)} errors"
        )
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
