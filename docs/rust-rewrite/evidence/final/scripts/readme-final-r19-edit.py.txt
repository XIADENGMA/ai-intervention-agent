# original first line: #!/usr/bin/env python3
"""Round 19: bring the folder table of docs/rust-rewrite/evidence/final/README.md up to date.

usage: readme-final-r19-edit.py <worktree>

It adds a row for round19/ and product-review19/ before the row of scripts/, and adds the count of the passing tests of round 19 to the
sentence about the cut lines of Q06-test.txt. It refuses to run twice.
"""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
README = ROOT / "docs" / "rust-rewrite" / "evidence" / "final" / "README.md"
text = README.read_text(encoding="utf-8")
assert "`round19/`" not in text, "the rows of round 19 are in the README already"


def replace_once(old: str, new: str) -> None:
    global text
    assert text.count(old) == 1, (text.count(old), old[:80])
    text = text.replace(old, new)


ROWS = """| `round19/` | `64ce1d53` | The Mac verification after the lock on the call that names the sender of the macOS banner (`OsNotifier::show_through` and four tests): 26 stages, all with exit code 0, 4,418 tests passed. `Q06-test.txt` has the lines `test <name> ... ok` cut, as in the rounds before. |
| `product-review19/` | `64ce1d53` | Round 19: the gap in the tests of the macOS sender (a mutation that the tests of round 18 did not see), the mutation proof of the new tests, and a third run of the banner with the binary of the round. `README.md` first. |
"""

anchor = "| `scripts/` | | The scripts that produced the logs"
replace_once(anchor, ROWS + anchor)

replace_once(
    "and 4,409, 4,412, 4,412 and 4,414 in Mac rounds 15, 16, 17 and 18)",
    "and 4,409, 4,412, 4,412, 4,414 and 4,418 in Mac rounds 15, 16, 17, 18 and 19)",
)

README.write_text(text, encoding="utf-8")
print("edited docs/rust-rewrite/evidence/final/README.md")
