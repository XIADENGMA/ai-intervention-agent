"""Regenerate the tables of the cutover inventory.

Run from anywhere. The repository is found from the location of this file.

    python tools/cutover/run.py tests --collected /tmp/collect.txt
    python tools/cutover/run.py tests --python .venv/bin/python
    python tools/cutover/run.py gaps
    python tools/cutover/run.py stale
    python tools/cutover/run.py fold
    python tools/cutover/run.py seal
    python tools/cutover/run.py stats
    python tools/cutover/run.py files-check
    python tools/cutover/run.py docs

`tests` writes `docs/rust-rewrite/cutover/tests.tsv`. It guesses the class, the subject and
the coverage of every test file, then lays the judgments of `judgments.tsv` over the guesses.
It never changes `judgments.tsv` (only `fold` does). `stale` lists the judgments that new evidence or a new test
count may have overtaken. `fold` moves the rows of `judgments.d/*.tsv`, which workers write,
into `judgments.tsv`. `seal` records the evidence that exists now, after a review.
`files-check` reads `files.tsv` and fails when a tracked file outside `tests/` has no row, or
when a row matches no file. `docs` reads `files.tsv`, `tests.tsv`, `docs-rules.tsv` and
`docs-skip.tsv`, scans the user-facing documents and writes `docs.md`.
"""

from __future__ import annotations

import argparse
import os
import sys
from collections import Counter
from pathlib import Path

import collect
import docs_scan
import evidence
import features
import files as files_module
import gaps
import judgments
import repo as repo_index
import rows as rows_module
from classify import CLASSES
from tsv import read_table, write_table

ROOT = Path(__file__).resolve().parents[2]
OUT = "docs/rust-rewrite/cutover"
SEALED = "evidence-seen.txt"


def _paths(out: Path) -> dict[str, Path]:
    return {
        "tests": out / "tests.tsv",
        "judgments": out / "judgments.tsv",
        "overlay": out / "judgments.d",
        "priorities": out / "priorities.tsv",
        "gaps": out / "gaps.md",
        "sealed": out / SEALED,
    }


def _listing(
    args: argparse.Namespace, root: Path, out: Path, *, fresh: bool
) -> dict[str, list[str]]:
    """The case names of every test file.

    A command that writes `tests.tsv` collects them. The others reuse the case counts that
    `tests.tsv` holds, so that they need no pytest run. `--collected` overrides both.
    """
    if args.collected:
        return collect.parse_listing(Path(args.collected).read_text(encoding="utf-8"))
    saved = _paths(out)["tests"]
    if not fresh and saved.is_file():
        return {
            item["file"]: [f"case {number}" for number in range(int(item["cases"]))]
            for item in read_table(saved)
        }
    python = args.python or os.environ.get("AIIA_ORACLE_PYTHON") or sys.executable
    return collect.parse_listing(collect.run_collect(root, python))


def _rows(
    args: argparse.Namespace, root: Path, out: Path, *, fresh: bool = False
) -> list[rows_module.Row]:
    paths = _paths(out)
    index = repo_index.load(root)
    cases = _listing(args, root, out, fresh=fresh)
    raw = {
        name: features.extract(root, name, cases.get(name, []))
        for name in index.files
        if name.startswith("tests/")
    }
    merged = features.inherit(raw)
    found = judgments.load_all(paths["judgments"], paths["overlay"])
    for line in judgments.problems(found, CLASSES):
        print(f"judgments: {line}", file=sys.stderr)
    for name in sorted(set(found) - set(merged)):
        print(f"judgments: {name} is not a test file any more", file=sys.stderr)
    ev = evidence.load(root, index)
    sealed = _read_sealed(paths["sealed"])
    return rows_module.build(index, ev, merged, found, sealed)


def _read_sealed(path: Path) -> set[str]:
    if not path.is_file():
        return set()
    return {
        line.strip()
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    }


def cmd_tests(args: argparse.Namespace) -> int:
    out = ROOT / args.out
    table = _rows(args, ROOT, out, fresh=True)
    write_table(
        _paths(out)["tests"], rows_module.HEADER, [row.cells() for row in table]
    )
    print(f"wrote {len(table)} rows to {_paths(out)['tests'].relative_to(ROOT)}")
    guessed = sum(1 for row in table if not row.judged)
    print(f"{len(table) - guessed} rows have a judgment, {guessed} are guesses")
    return 0


def cmd_gaps(args: argparse.Namespace) -> int:
    out = ROOT / args.out
    table = _rows(args, ROOT, out)
    text = gaps.render(table, _paths(out)["priorities"])
    _paths(out)["gaps"].write_text(text, encoding="utf-8")
    print(f"wrote {_paths(out)['gaps'].relative_to(ROOT)}")
    return 0


def cmd_stale(args: argparse.Namespace) -> int:
    out = ROOT / args.out
    table = _rows(args, ROOT, out)
    stale = [row for row in table if row.stale]
    for row in stale:
        print(f"{row.file}: {'; '.join(row.stale)}")
    print(f"{len(stale)} judgments may be stale")
    return 1 if stale else 0


def cmd_fold(args: argparse.Namespace) -> int:
    """Move the rows of `judgments.d/*.tsv` into `judgments.tsv`.

    The rows keep the place of the row they replace. The overlay files stay where they are:
    the lead removes them with `git rm` after the fold.
    """
    paths = _paths(ROOT / args.out)
    files = judgments.overlay_files(paths["overlay"])
    if not files:
        print("no overlay files")
        return 0
    merged = judgments.load_all(paths["judgments"], paths["overlay"])
    base = read_table(paths["judgments"])
    order = [row["file"] for row in base]
    extra = sorted(set(merged) - set(order))
    rows = [
        [merged[name].get(col, "") for col in judgments.COLUMNS]
        for name in order + extra
    ]
    write_table(paths["judgments"], judgments.COLUMNS, rows)
    changed = sum(1 for row in base if merged[row["file"]] != row)
    print(
        f"folded {len(files)} overlay files: {changed} rows changed, {len(extra)} added"
    )
    for path in files:
        shown = path.relative_to(ROOT) if path.is_relative_to(ROOT) else path
        print(f"git rm {shown}")
    return 0


def cmd_seal(args: argparse.Namespace) -> int:
    index = repo_index.load(ROOT)
    ev = evidence.load(ROOT, index)
    tokens = sorted({item.token for item in ev.artifacts if item.kind != "rust"})
    path = _paths(ROOT / args.out)["sealed"]
    path.write_text("\n".join(tokens) + "\n", encoding="utf-8")
    print(f"sealed {len(tokens)} evidence tokens in {path.relative_to(ROOT)}")
    return 0


def cmd_stats(args: argparse.Namespace) -> int:
    out = ROOT / args.out
    table = _rows(args, ROOT, out)
    print_stats(table)
    return 0


def cmd_files_check(args: argparse.Namespace) -> int:
    out = ROOT / args.out
    path = out / "files.tsv"
    index = repo_index.load(ROOT)
    rules = files_module.load(path)
    report = files_module.check(rules, files_module.tracked(index.files))
    print(files_module.render(report, rules if args.verbose else None))
    return 0 if report.clean else 1


def cmd_docs(args: argparse.Namespace) -> int:
    out = ROOT / args.out
    index = repo_index.load(ROOT)
    rules = files_module.load(out / "files.tsv")
    resolver = docs_scan.Resolver(index, rules, read_table(out / "tests.tsv"))
    found = docs_scan.scan(
        ROOT,
        index,
        resolver,
        docs_scan.load_rules(out / "docs-rules.tsv"),
        docs_scan.load_skips(out / "docs-skip.tsv"),
    )
    path = out / "docs.md"
    path.write_text(docs_scan.render(found, index), encoding="utf-8")
    files = {item.file for item in found}
    print(
        f"wrote {path.relative_to(ROOT)}: {len(found)} statements in {len(files)} files"
    )
    return 0


def print_stats(table: list[rows_module.Row]) -> None:
    """Print the counts that the report of the inventory quotes."""
    by_class: Counter[str] = Counter()
    cases_by_class: Counter[str] = Counter()
    for row in table:
        by_class[row.cls] += 1
        cases_by_class[row.cls] += row.cases
    print("class\tfiles\tcases")
    for name in CLASSES:
        print(f"{name}\t{by_class[name]}\t{cases_by_class[name]}")
    print(f"total\t{len(table)}\t{sum(cases_by_class.values())}")
    for key in ("status", "fate"):
        files: Counter[str] = Counter()
        cases: Counter[str] = Counter()
        for row in table:
            value = getattr(row, key)
            files[value] += 1
            cases[value] += row.cases
        print(f"\n{key}\tfiles\tcases")
        for value in sorted(files):
            print(f"{value}\t{files[value]}\t{cases[value]}")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--out", default=OUT, help="output directory, relative to the repository"
    )
    parser.add_argument(
        "--collected", help="a saved `pytest --collect-only -q` listing"
    )
    parser.add_argument("--python", help="Python that runs `pytest --collect-only`")
    sub = parser.add_subparsers(dest="command", required=True)
    for name, func in (
        ("tests", cmd_tests),
        ("gaps", cmd_gaps),
        ("stale", cmd_stale),
        ("fold", cmd_fold),
        ("seal", cmd_seal),
        ("stats", cmd_stats),
        ("files-check", cmd_files_check),
        ("docs", cmd_docs),
    ):
        command = sub.add_parser(name)
        command.set_defaults(func=func)
        if name == "files-check":
            command.add_argument(
                "-v",
                "--verbose",
                action="store_true",
                help="list how many paths each row decides",
            )
    args = parser.parse_args(argv)
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
