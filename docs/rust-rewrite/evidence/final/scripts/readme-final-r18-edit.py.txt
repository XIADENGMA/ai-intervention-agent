# original first line: #!/usr/bin/env python3
"""Round 18: bring the folder table of docs/rust-rewrite/evidence/final/README.md up to date.

usage: readme-final-r18-edit.py <worktree>

The table stopped at round 9 and the first browser round. This adds a row for each folder that came after it and that the table did not
name (round15/ to round18/, product-review14/, product-review15/, product-review18/, soak/), and adds the count of the passing tests of
round 18 to the sentence about the cut lines of Q06-test.txt. It refuses to run twice.
"""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
README = ROOT / "docs" / "rust-rewrite" / "evidence" / "final" / "README.md"
text = README.read_text(encoding="utf-8")
assert "`round18/`" not in text, "the rows of round 18 are in the README already"


def replace_once(old: str, new: str) -> None:
    global text
    assert text.count(old) == 1, (text.count(old), old[:80])
    text = text.replace(old, new)


ROWS = """| `soak/` | | The records of the long-running test of the Rust server: three runs of the release binary under steady churn on one Mac, a six minute probe, and a test that finds what the RSS steps are. `README.md` first. |
| `product-review14/` | `40dfe6a4` | Round 14: the product at the tip, read against the oracle by three reviewers, and the probes that I ran for each finding. `README.md` first. |
| `round15/` | `af988028` | The first Mac verification after a change of product source since round 8 (the first form of the fix of the Bark failure log): 24 stages, all with exit code 0. |
| `round16/` | `a9967801` | The same verification on the second form of the fix: 25 stages, all with exit code 0. |
| `round17/` | `4efde898` | A partial verification (14 stages): since round 16 only one test file and three lines of docs changed. `Q00c` lists the 4 files that changed, none of them product source. |
| `product-review15/` | `8e0c74c5` | Round 15: a pre-mortem of the first Rust release (four reviewers asked, two finished), the Bark address in the log (before and after the fix, the mutation proof), the replay of the quick start, the browser smoke on the page that this Mac builds, and the probe of the TypeScript SDK client. `README.md` first. |
| `round18/` | `7373a174` | The Mac verification after the fix of the desktop banner (macOS sends it as Terminal): 26 stages, all with exit code 0, 4,414 tests passed. `Q06-test.txt` has the lines `test <name> ... ok` cut, as in the rounds before. |
| `product-review18/` | `7373a174` | Round 18: a real client and a real desktop banner. `README.md` first. It holds the six rooms of the runs with the agent runtime of Cursor, the comparison of the answers of the two programs, the logs of the macOS notification daemons before and after the fix, and the identity probe. |
"""

anchor = "| `scripts/` | | The scripts that produced the logs"
replace_once(anchor, ROWS + anchor)

replace_once(
    "and 4,409, 4,412 and 4,412 in Mac rounds 15, 16 and 17)",
    "and 4,409, 4,412, 4,412 and 4,414 in Mac rounds 15, 16, 17 and 18)",
)

README.write_text(text, encoding="utf-8")
print("edited docs/rust-rewrite/evidence/final/README.md")
