# Cutover inventory

The cutover is the last step of the port. After the contract is green, the lead removes the Python backend and the hand-written page JavaScript, then updates the build, CI, docs and packaging. These files list what that touches. The Python baseline stays the oracle until then.

## Files

| File | Content |
| --- | --- |
| `tests.tsv` | One row per file under `tests/` (1,158 rows). Columns: `file`, `cases`, `class`, `subject`, `fate`, `covered_by`, `status`, `notes`. |
| `gaps.md` | The `port-to-rust` rows by area, then the 20 gaps to close first. Generated from `tests.tsv` and `priorities.tsv`. |
| `priorities.tsv` | The 20 test files behind the closing order, with the reason for each. |
| `files.tsv` | One rule per file pattern outside `tests/`: class, action, reason and Rust replacement. |
| `ci.md` | Each workflow, pre-commit hook and `ci_gate.py` stage with its fate, and the jobs proposed for a new `test.yml`. |
| `docs.md` | The statements in user-facing documents that the cutover makes false, with line numbers and replacement text. |
| `judgments.tsv` | The judgments that a reviewer made by reading. `run.py` reads it and never writes it. |
| `evidence-seen.txt` | The scenarios, vectors and Rust test files that existed when the rows were judged. |
| `docs-rules.tsv`, `docs-skip.tsv` | The rules of the docs scan, and the lines that a rule hits and that stay true. |

The scripts are in `tools/cutover/`. `run.py` is the entry point.

## How a row is made

`run.py tests` counts the cases of each file with `pytest --collect-only -q`. It reads each test with the `ast` module and guesses the class, the subject and the area from imports, paths and route strings. It indexes the evidence: HTTP scenarios, MCP scenarios, vector files and the Rust test files under `crates/*/tests/`. Then it lays the rows of `judgments.tsv` over the guesses. Every file has a judgment.

The reviewer judged most rows from the docstring and the test names of the file and from the evidence that matches its subject. 97 VS Code rows took a default judgment (fate `keep`, status `n/a`) because the test targets code that stays. 357 notes contain `guess`. That word marks a claim that rests on names and docstrings, not on a read of the vector cases.

## Values

| Column | Reading |
| --- | --- |
| `class` | The eleven classes of the brief. |
| `area` (in `judgments.tsv`) | Groups `gaps.md`. The brief names ten areas. Five more hold the rest: `sse`, `mdns`, `logging`, `ui` (page logic) and `misc` (small routes). |
| `covered_by` | Tokens joined with `;`. A token is `scenario:<name>`, `mcp:<name>`, `vector:<stem>` or `rust:<path>`. A Rust path names a file under a `tests/` folder. |
| `status` `covered` | A recorded artifact locks the behavior of the test. |
| `status` `partial` | An artifact locks some cases. |
| `status` `gap` | Nothing locks the behavior. |
| `status` `n/a` | The test locks no behavior that the port must keep. Examples are a source form check, a Python import rule and a test of another test. |
| `fate` `port-to-rust` | Every `partial` and `gap` row, and no other. |
| `fate` `drop-with-python` | A backend test. It goes when Python goes. |
| `fate` `drop-with-js` | A test of hand-written page JavaScript. |
| `fate` `rewrite` | A test that stays with a changed subject: the Flask client, a Rust or Cargo source, or the VS Code half. |
| `fate` `keep` | A test of a file that stays. It runs unchanged. |

The brief limits `drop-with-python` to `covered` rows and to `gap` rows with the missing behavior listed. Rows with status `n/a` also take `drop-with-python` or `drop-with-js`. They lock nothing that a drop could lose.

A `partial` row counts all of its cases in `gaps.md` and in the report, so the totals are upper bounds. A scenario in `contract/pending.txt` or `contract/mcp/pending.txt` is recorded and the Rust server may fail it. A row cites such a scenario next to other evidence or in a `partial` row. A `gap` row names it in the note and cites nothing.

Kept pytest tests still need Python and pytest. `pyproject.toml` and `uv.lock` shrink to the tools. See `files.tsv`.

## Rerun

```
python tools/cutover/run.py tests
python tools/cutover/run.py gaps
python tools/cutover/run.py stale
python tools/cutover/run.py seal
python tools/cutover/run.py stats
python tools/cutover/run.py files-check
python tools/cutover/run.py docs
```

`python` is Python 3.13. `tests` also needs the dev dependencies, because pytest imports the test files.

`tests` collects with pytest and writes `tests.tsv`. `gaps` writes `gaps.md`. `stale` lists the judgments that new evidence or a new case count may have overtaken. Run it after each merge of a slice. `seal` records the evidence that exists now, after a review. `stats` counts by class, status and fate. `files-check` fails when a tracked file has no row in `files.tsv` or a row matches no file. `docs` writes `docs.md`.

After the Python package is gone, `tests` cannot collect. The other commands read the case counts that `tests.tsv` holds.

## Spot-check miss rate

Two samples of 30 rows were read against the test source. Each held 8 `covered`, 6 `partial`, 6 `gap` and 10 `n/a` rows (seeds 24 and 7, and the second sample leaves out the files of the first). The first sample was drawn from the table as first written. It found 3 rows with a wrong status or fate and 1 with a wrong note, a miss rate of 10%. The pattern was a page test that drives the Flask client or reads a route, marked as dropped while the route half has no vector. That sample and a sweep for the pattern changed 17 rows. The second sample was drawn after the sweep. It found 3 wrong rows, again 10%: one template test marked `drop-with-python` that reads only files that stay, and two page tests marked `gap` where the live vector records the logic. Two cross-checks followed. The first compared every drop row with the files its test reads and moved 9 template tests and 3 packaging rows. The second compared the page `gap` rows with the Rust UI crates and moved 4 rows. In all, 36 rows (3%) changed after the first full table, 31 of them in status or fate. Expect about 1 row in 10 to be wrong. The errors cluster in the `gap` or `partial` call for page tests and in the fate of tests that read only files that stay. Read those rows first when you act on them.

## Weak points

- The `partial` rows of page tests were not cross-checked against the Rust UI crates. Some may be `covered` or `gap`.
- Backend `gap` rows name slices that the lead has not merged. After each merge, run `stale` and re-judge the rows it lists.
- The case totals of `partial` rows overstate the uncovered cases.
- The rows with `guess` in the note need a read of the vector cases before anyone relies on them.
- Two kept doc-guard tests read `docs/**/*.md`, so they read `docs/rust-rewrite/**`: `test_documented_commands_and_endpoints_exist_r872.py` and `test_references_into_the_code_resolve_r1088.py`. Calling their scanners, not pytest, finds 7 endpoint mentions, 19 switch names, 433 line citations and 20 unresolved paths in the other port documents. The documents of this folder add 2 switch names and 5 unresolved paths. `ci.md` names a variable of `xtask`. `docs.md` quotes other pages verbatim, with their relative paths. Exclude `docs/rust-rewrite/` in both tests, or move the folder out of `docs/`, before the cutover.
