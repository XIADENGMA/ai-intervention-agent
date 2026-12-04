# original first line: #!/usr/bin/env python3
"""Edit docs/rust-rewrite/evidence/final/README.md for Linux run 8, Mac round 7 and the round 5 mutation logs.

usage: final-readme-edit.py
Idempotent: a replacement whose new text is already in the file is skipped. The numbers come from the logs.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path("/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust")
FINAL = ROOT / "docs/rust-rewrite/evidence/final"
README = FINAL / "README.md"
text = README.read_text()


def replace(old, new):
    global text
    if new in text:
        return
    if text.count(old) != 1:
        sys.exit(f"found {text.count(old)} times: {old[:90]}")
    text = text.replace(old, new)


def passed_in(path):
    return sum(int(m.group(1)) for m in re.finditer(r"^test result: (?:ok|FAILED)\. (\d+) passed;", pathlib.Path(path).read_text(errors="replace"), re.M))


l8_passed = passed_in(FINAL / "linux-run8/06-test.log")
m7_commit = (FINAL / "round7/Q00-state.txt").read_text().splitlines()[0].strip()
if not re.fullmatch(r"[0-9a-f]{40}", m7_commit):
    sys.exit("round7/Q00-state.txt does not start with a commit")
M7 = m7_commit[:8]

# the folder table
replace(
    "| `linux-run7/` | `1e457d02` | The seventh Linux run, on the last commit of code. All 12 stages exit 0. |",
    "| `linux-run7/` | `1e457d02` | The seventh Linux run, on the last commit of code before the second review round. All 12 stages exit 0. |\n"
    "| `linux-run8/` | `6d6d00ee` | The eighth Linux run, on the last commit of code (the fixes of the second review round). All 12 stages exit 0. |",
)
round6_row_start = "| `round6/` | `f0d20b3c` |"
start = text.index(round6_row_start)
end = text.index("\n", start)
round7_row = (
    f"| `round7/` | `{M7}` | The seventh Mac round, a partial one, on a commit that differs from the last code commit (`6d6d00ee`) in docs only: "
    "the same stages as round 6. Only `bark.rs` and files under `tests/` differ from round 4 (stage `Q00-state` lists them). All stages exit 0. |"
)
mutations_row = (
    "| `round5-mutations/` | `6d6d00ee` | The logs of the six mutation proofs of the second review round: `first-run.txt` (its mutation 4 was wrong), `second-run.txt` "
    "(the run that counts) and `mutation-2-loop.txt` (ten runs of mutation 2). `../test-review-round5.txt` quotes them. |"
)
if round7_row not in text:
    text = text[: end + 1] + round7_row + "\n" + mutations_row + "\n" + text[end + 1:]

# how the audit was filled
replace(
    "The blocks of the third to seventh Linux runs and of the fourth to sixth Mac rounds were written by `scripts/audit-round6-blocks.py.txt` from the logs here "
    "(`scripts/copy-linux-logs.py.txt` copied the Linux logs; `audit-round4-blocks.py.txt` is the earlier version). "
    "The text about these runs was edited into the audit by `scripts/audit-round6-edit.py.txt`, which reads the numbers from the logs and stops when a run is not what the text says.",
    "The blocks of the third to eighth Linux runs and of the fourth to seventh Mac rounds were written by `scripts/audit-round7-blocks.py.txt` from the logs here "
    "(`scripts/copy-linux-logs.py.txt` copied the Linux logs and `scripts/copy-mac-logs.py.txt` those of round 7; `audit-round6-blocks.py.txt` and `audit-round4-blocks.py.txt` are the earlier versions). "
    "The text about these runs was edited into the audit by `scripts/audit-round6-edit.py.txt` (runs 5 to 7, rounds 5 and 6) and `scripts/audit-round7-edit.py.txt` "
    "(run 8, round 7 and the second review round). Both read the numbers from the logs and stop when a run is not what the text says.",
)

# the commits after the last code commit
replace(
    "The audit lists the files in the row \"取证提交\". The commits after `1e457d02` change docs and evidence only.",
    "The audit lists the files in the row \"取证提交\". The last commit of code is `6d6d00ee` (two test files, and one doc line and one unit test in `bark.rs`; the body of the function did not change). "
    "The commits after it change docs and evidence only.",
)

# the cuts
replace(
    "- In the `06-test` logs, the lines `test <name> ... ok` are removed.",
    "- In the `06-test` logs (Linux) and the `Q06-test.txt` logs (Mac), the lines `test <name> ... ok` are removed.",
)
replace(
    "4,392 in the fourth, 4,406 in the seventh)",
    f"4,392 in the fourth, 4,406 in the seventh, {l8_passed:,} in the eighth)",
)

# the scripts
replace(
    "`final-rerun5.sh.txt` and `final-rerun6.sh.txt` are the six Mac rounds.",
    "`final-rerun5.sh.txt`, `final-rerun6.sh.txt` and `final-rerun7.sh.txt` are the seven Mac rounds.",
)
replace(
    "`followups-mutations.sh.txt` puts a wrong product or helper in place, runs the named test, and puts the file back with `git checkout --`.",
    "`followups-mutations.sh.txt` puts a wrong product or helper in place, runs the named test, and puts the file back with `git checkout --`. "
    "`round5-mutations.sh.txt` does the same for the six mutations of the second review round, `round5-mutation-2-loop.sh.txt` repeats mutation 2 ten times, "
    "and `round5-evidence.py.txt` wrote `../test-review-round5.txt`.",
)

replace(
    "Both read the numbers from the logs and stop when a run is not what the text says.",
    "Both read the numbers from the logs and stop when a run is not what the text says. `scripts/final-readme-edit.py.txt` edited this README in the same way.",
)

README.write_text(text)
print(f"readme edited; commit of round 7 {M7}; eighth Linux run {l8_passed:,} passed")
