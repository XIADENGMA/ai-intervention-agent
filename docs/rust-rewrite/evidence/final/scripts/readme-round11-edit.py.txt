# original first line: #!/usr/bin/env python3
"""Edit docs/rust-rewrite/evidence/final/firefox/README.md for round 11. Idempotent: each edit looks for its own marker.

usage: readme-round11-edit.py <worktree> <part> [--numbers FILE]

part f2: the section "Round 11: the second review", the counts of the guard, the new limits.
part f3: the streams-many windows and the soak (written when those runs are in).
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
PART = sys.argv[2]
NUMBERS = Path(sys.argv[sys.argv.index("--numbers") + 1]) if "--numbers" in sys.argv else Path("/private/tmp/k02/r11-numbers.json")
N = json.loads(NUMBERS.read_text())
README = ROOT / "docs" / "rust-rewrite" / "evidence" / "final" / "firefox" / "README.md"
text = README.read_text(encoding="utf-8")


def swap(old: str, new: str, marker: str | None = None) -> None:
    """Replace `old` by `new` once. Skip when the marker (or `new`) is in the text already."""
    global text
    if (marker or new) in text:
        print(f"skip (done): {old[:60]!r}")
        return
    if text.count(old) != 1:
        sys.exit(f"readme-round11-edit: {text.count(old)} matches for {old[:80]!r}")
    text = text.replace(old, new)
    print(f"edited: {old[:60]!r}")


REPEAT = (
    'Repeated with clock times (section "Network change").'
    if PART == "f3"
    else "The old outputs cannot confirm it, and the runs are being repeated with clock times."
)


def f2() -> None:
    section = f"""## Round 11: the second review

GLM 5.3 and Muse Wonder 1.0 read this folder at commit `5c323cc7` (`docs/rust-rewrite/evidence/reviews/round11-firefox-glm.md` and `round11-firefox-muse.md`). They found 11 problems (6 from GLM, 5 from Muse) and gave 4 guesses. None was rejected, and no product defect was among them. The table says what each problem was and what changed.

| Finding | What was wrong | What changed |
| --- | --- | --- |
| Muse F1 (P1) | The guard took a line for a comment when it began with `/*`, `//` or `*`. Code after a block comment, code after a `//` inside a string, `newPage( )`, a bracket or destructured `newPage` and an aliased `new CE2()` stayed green. | The test has a comment stripper (`strip_comments`). It blanks each character of a comment and keeps every other character and every line break. It knows strings, template literals (and the `${{ }}` inside them) and regular expressions, so a `//` inside one starts no comment, and code after `*/` is code. The rules read what is left. They ask for a name where they can: any `console` string that is not the event of `waitForEvent`, any mention of `newPage`, any mention of `ClipboardEvent`, any specifier that starts with `playwright`. |
| Muse F4 (P1), GLM F2 and F3 (P2), Muse F5 (P3) | Logs that this README names were on my disk and in no commit. `.gitignore` skips `*.log` and `logs/`, and `git add -A` leaves an ignored file out. Every check that I ran looked at the disk. | {N['logs_forced']} files, added with `git add -f` (`7c51ab19`). `tests/test_rust_rewrite_evidence_is_tracked.py` fails when git ignores a file under `docs/rust-rewrite/`. `tracked-check.txt` checks every file that the audit and this README name and that exists on the disk, and says whether git tracks it. |
| GLM F1 (P2) | A sentence said that 0 of 18 Firefox runs had 0 network changes inside. It read as the opposite of `exposure-final.txt`. | The sentence says that none of the final Firefox runs had a network change inside, so the final Firefox logs do not show the preference at work and only the probes do. |
| Muse F2 (P2) | The README said that a later row replaces an earlier one in the summaries of pass B. The summaries keep both rows. | The README says that a rerun appends its row and that the totals count the last row of each script. |
| Muse F3 (P2), GLM F4 (P3) | `loadPlaywright()` wraps `launch()` only. `launchPersistentContext`, `launchServer` and `connect` give a Firefox without the preference, and no rule forbade them. | The claim names `launch()`. A rule of the guard test refuses `launchPersistentContext`, `launchServer`, `connectOverCDP` and a `connect(` that is not on `net`. No script uses them. |
| GLM F5 and F6 (P3), two guesses of Muse | Three limits of K-02: which pages count, how wide a global allowance is, how exact a prefix is. | Recorded in "What K-02 does not see". No script changed. |
| Muse guess | The upper bound of `H-05` would let a timer of 2.0 s pass. | Recorded in "Limits", with the reason for the bound. |
| GLM guess | The README said that each 20-page `streams-many` run had the event of 01:04:22 in its window, and the outputs hold no clock time. | {REPEAT} |

Three changes came from my own reading of the stripper and not from a reviewer. A `/` after the `)` that ends the head of an `if`, `while`, `for` or `with` starts a regular expression. The first version read it as a division, so `if (ready) /a\\/\\//.test(line); run();` made the code after the regular expression look like a comment. A keyword that follows a dot or `?.` is a property name, and `x.return / 2` divides. A `//` comment ends at a carriage return, at U+2028 and at U+2029 too. The test has samples of each form, and the proof has a mutant for each.

The stripper is compared with a parser in three places. A test runs acorn over the {N['acorn_scripts']} scripts of `tools/` and over each sample of the test, and the stripper must blank the characters that acorn reads as comments (the samples that acorn cannot parse are named in the test). `lexer-corpus.txt` has the same comparison on {N['corpus_files']:,} other files: the {N['corpus_repo']} tracked JavaScript files of the repository and {N['corpus_nm']:,} files of `node_modules`. It found no difference. Acorn 8.17 has one gap that the test names: it reads a regular expression after `x?.typeof`, where V8 divides, and the stripper follows V8.

"""
    swap("## Limits\n", section + "## Limits\n", marker="## Round 11: the second review")
    swap(
        "- The guard test `tests/test_browser_scripts_firefox.py`. Each rule turns the test red when the form that it forbids is put back, and each restore is exact (`mutation-proof.txt`).\n",
        f"- The guard test `tests/test_browser_scripts_firefox.py` ({N['guard_tests']} tests). Each rule turns the test red when the form that it forbids is put back, and each restore is exact: {N['mutants']} mutants in `mutation-proof.txt`, made by `../scripts/mutate12.py.txt` on a copy of the tree. The proof of round 10b (93 mutants of the guard before round 11) is `superseded/mutation-proof-round10b.txt`.\n",
        marker=f"({N['guard_tests']} tests). Each rule turns the test red",
    )
    swap(
        "- The guard test is static. A form that a script builds at run time (a name put together from parts, `eval`) or binds out of an object (`const { fetch } = route`) is outside its rules. It checks what a change is likely to bring in by accident, and it does not stop a person who means to get around it.\n",
        "- The guard test is static. A form that a script builds at run time (a name put together from parts, `eval`) or binds out of an object (`const { fetch } = route`) is outside its rules. It checks what a change is likely to bring in by accident, and it does not stop a person who means to get around it. The comparison of the stripper with acorn needs `node` and the `node_modules` of an `npm ci`, and the test skips without them. The samples still run then.\n"
        "- Firefox runs in the scripts of `tools/browser/` and `tools/ui-dev/` only. The other Playwright tools (`tools/vscode-connect/`, `tools/lottie-parity/`) start Chromium and WebKit, and `rg -i firefox tools --glob '!tools/browser/**' --glob '!tools/ui-dev/**'` finds one user agent string in a golden test and nothing else. The guard reads the scripts of `tools/browser/`, `tools/browser/k_matrix/` and `tools/ui-dev/`.\n",
        marker="- Firefox runs in the scripts of `tools/browser/` and `tools/ui-dev/` only.",
    )


if PART == "f2":
    f2()
else:
    sys.exit(f"unknown part {PART}")

README.write_text(text, encoding="utf-8")
