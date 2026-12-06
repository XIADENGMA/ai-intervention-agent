# original first line: #!/usr/bin/env python3
"""Edit docs/rust-rewrite/evidence/final/firefox/README.md for round 12 (the answer to the third review). Idempotent.

usage: readme-r12-edit.py <worktree> <first decision row of round 12> [--numbers FILE]

Run readme-r11-f3-edit.py first (the streams windows). The numbers come from /private/tmp/k02/r12-facts.json, which
r12-facts.py writes from the evidence files, and the row numbers from the first row (the streams row is first, then soak,
brotli, review, fuzz, mutation proof).
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
FIRST = int(sys.argv[2])
F = json.loads(Path("/private/tmp/k02/r12-facts.json").read_text())
README = ROOT / "docs/rust-rewrite/evidence/final/firefox/README.md"
ROW = {"streams": FIRST, "soak": FIRST + 1, "brotli": FIRST + 2, "review": FIRST + 3, "fuzz": FIRST + 4, "mutation": FIRST + 5}
d = lambda name: f"`decisions.tsv:{ROW[name]}`"  # noqa: E731

text = README.read_text(encoding="utf-8")


def swap(old: str, new: str) -> None:
    global text
    if new in text:
        print(f"skip (done): {old[:60]!r}")
        return
    if text.count(old) != 1:
        sys.exit(f"readme-r12-edit: {text.count(old)} matches for {old[:80]!r}")
    text = text.replace(old, new)
    print(f"edited: {old[:60]!r}")


# 1. the control of the guard test
swap(
    "- The guard test `tests/test_browser_scripts_firefox.py` (34 tests). Each rule turns the test red when the form that it forbids is put back, and each restore is exact: 185 mutants in `mutation-proof.txt`, "
    "made by `../scripts/mutate12.py.txt` on a copy of the tree. The proof of round 10b (93 mutants of the guard before round 11) is `superseded/mutation-proof-round10b.txt`.",
    f"- The guard test `tests/test_browser_scripts_firefox.py` ({F['guard_tests']} tests). Each rule turns the test red when the form that it forbids is put back, and each restore is exact: {F['mutants']} mutants in `mutation-proof.txt`, "
    f"made by `../scripts/mutate13.py.txt` on a copy of the tree. The first run of that script left {len(F['first_run_green'])} of {F['first_run_total']} mutants green and the second run left 1 of {F['mutants']} "
    "(`superseded/mutation-proof-round12-first-run.txt`, `superseded/mutation-proof-round12-second-run.txt`), and the third run is the proof. "
    "The proofs before it are `superseded/mutation-proof-round11.txt` (185 mutants, made by `../scripts/mutate12.py.txt`, which does not apply to the committed test any more because a ruff rule rewrote a text that one of its swaps looks for) "
    f"and `superseded/mutation-proof-round10b.txt` (93 mutants). {d('mutation')}.",
)

# 2. the section of round 12, before the limits
SECTION = f"""## Round 12: the third review

GLM 5.3 and Muse Wonder 1.0 read the work of round 11 at commit `41c8b05c` (`docs/rust-rewrite/evidence/reviews/round12-firefox-glm.md` and `round12-firefox-muse.md`). They found 14 problems (6 from GLM, 8 from Muse) and gave 4 guesses. GLM would sign off with notes. Muse would not sign off until three holes were closed (a `connect` taken as a value, a regular expression after `export default`, and a record file that a commit can still leave out). None was rejected, and no product defect was among them. The table says what each problem was and what changed ({d('review')}).

| Finding | What was wrong | What changed |
| --- | --- | --- |
| GLM S1 (P2), Muse F-strip-2 (P2) | The stripper read every `/` after a `}}` as the start of a regular expression. After the `}}` of an object literal, a function expression or a class expression the engine divides, and a `//` or `/*` in the text up to the next slash stayed code. A name `of` that divides had the same fault. | `strip_comments` keeps a stack of its `{{` and knows whether each held an expression or a block. A `/` after the `}}` of an expression divides. `of` is a keyword only after what a `for` head iterates over. |
| GLM S2 (P2) | Two unary operators (`x + +/a/`) were taken for a postfix `++`. | `++` and `--` are one token only when the two characters touch. A regular expression right after a prefix `++` is a limit (`STRIPPER_LIMITS`). |
| Muse F-strip-1 (P2) | A regular expression after `export default` was read as a division. | `default` starts an expression. |
| GLM M1 (P3) | The branch that reads regular expression flags was pinned by no sample and no mutant. | The branch was dead and is gone: the flags are read as a name, and a `/` divides after a name. |
| Muse F-rule-1 (P2), GLM R1 (P3) | A `connect` taken as a value (`.bind`, `.call`, an alias, a destructure) stayed green. | Any `.connect` or `["connect"]` whose receiver is not `net`, and any destructured `connect`, is a finding. A variable that is called `net` and holds a browser type is a limit. |
| Muse F-rule-2 (P2) | `import {{ allowNoise as quiet }}` handed out the allowance under a name that no rule read. | A rule refuses a renamed import of `allowNoise`, `allowNoiseIn` or `explainNoise`. |
| Muse F-rule-3 (P3), GLM R2 (P3) | A `\\u` escape writes a name that no pattern matches. | Every escape in a script (`\\u`, `\\x`, a backslash before a line break) is listed by file in `ESCAPES`: {F['escapes']} escapes in {F['escape_files']} scripts, none inside a name that a rule reads. A new one needs a line. |
| Muse F-rule-4 (P3) | The claim 'any specifier that starts with `playwright`' was wider than its pattern, which needed a `-` or a `/` after the name. | The pattern takes any name that starts with `playwright` or `@playwright`. |
| Muse F-tracked-1 (P2), GLM T1 (P3) | An untracked file under `docs/rust-rewrite/` passed the test. A path that a text names and that exists nowhere was only informational. | A second test fails on an untracked file. `tracked-check.py` fails on a named path that matches no tracked path, unless the path is on its list of names that are no files (each with its reason), and it fails on a listed name that no text names. |
| Muse F-tracked-2 (P3) | The check did not look in the folder above the Firefox folder, so `scripts/firefox-round-xdiff2.py.txt` was never in its count. | The folder `evidence/final` is a candidate. |
| Muse guess | The clipboard rule did not check the order: a shadow that follows `dispatchEvent` might pass. | True. The shadow must come before the first `dispatchEvent`. |
| Muse guess | The audit said that the output of the first mutation run of round 11 was kept, and the reviewer found only the final one. | True. The report file of that run was overwritten. The audit says so now. All three runs of round 12 are kept. |
| GLM guesses | A corner of the stripper could blank code and not only keep a comment. How likely a script is to use a form that gets past a rule. | The first is true: Muse F-strip-1 is such a case (the `//` inside a regular expression after `export default` blanked the code after it). It is fixed, and the fuzz found no other. The second cannot be shown. It is a limit ("Limits"). |

Two classes of stripper error did not come from a reviewer. A regular expression after the `/` that divides (`b / /'/.source`) and a regular expression after the head of `for await (...)` were read wrongly by the stripper of `41c8b05c`. A fuzz found them (`fuzz.txt`, {d('fuzz')}).

The stripper is compared with a parser in four places. A test runs acorn over the 108 scripts of `tools/` and over each of the {F['samples']} samples of the test, and the stripper must blank the characters that acorn reads as comments. `lexer-corpus.txt` has the same comparison on {F['corpus_files']:,} other files: the {F['corpus_repo']} tracked JavaScript files of the repository and {F['corpus_nm']:,} files of `node_modules` (acorn cannot parse {F['corpus_nm_unparsed']} of them). It found no difference. `fuzz.txt` has {F['fuzz']['programs']:,} generated programs of {F['fuzz_seeds']} seeds, of which {F['fuzz']['both']:,} were taken by both acorn and V8: no difference. The same fuzz on the stripper of `41c8b05c` finds {F['fuzz_old']['different']} different programs of {F['fuzz_old']['both']:,}, and {F['old_wrong']} of the {F['samples']} samples fail on it, so the comparison can fail. Acorn and V8 disagree on a few forms (`x?.typeof / 2`, a name `of` after a line break). There the stripper follows V8, {F['acorn_cannot_parse']} samples that acorn cannot parse run through V8 only, and the fuzz drops a program that either parser rejects. The first run of the fuzz had one difference of that kind (seed 53), which is why V8 is a second reference in it.

The mutation proof was rebuilt ({d('mutation')}). `mutate12.py.txt` of round 11 does not apply to the committed test, because a ruff rule rewrote a text that one of its swaps looks for. `mutate13.py.txt` has {F['mutants']} mutants. The first run left {len(F['first_run_green'])} of {F['first_run_total']} green. Three of them were guards that no input can reach, and they are gone from the code. Four needed a sample. The second run left 1 green: the mutant that drops the branch for a name after a dot. The sample that I had added for it (a property called `of`) could not tell the code from the mutant, because another guard (`before != "."`) hides the difference for `of`. The branch is live for `class` only, so two samples (`x.class` and `x?.class`) were added and the mutant was renamed. The third run is the proof: {F['mutants']} of {F['mutants']} red, each restore exact, {F['guard_tests']} tests before and after.

The soak test of the server is in `../soak/README.md` ({d('soak')}, {d('brotli')}). It is not about Firefox. It is here because the streams runs above hold streams for 35 minutes and read no memory of the server, and the soak does.

"""
ANCHOR = "## Limits\n"
if "## Round 12: the third review" in text:
    print("skip (done): section")
else:
    if text.count(ANCHOR) != 1:
        sys.exit("readme-r12-edit: the Limits heading occurs %d times" % text.count(ANCHOR))
    text = text.replace(ANCHOR, SECTION + ANCHOR)
    print("edited: section")

# 3. the limits
swap(
    "It checks what a change is likely to bring in by accident, and it does not stop a person who means to get around it. The comparison of the stripper with acorn needs `node` and the `node_modules` of an `npm ci`, and the test skips without them. The samples still run then.",
    "It checks what a change is likely to bring in by accident, and it does not stop a person who means to get around it. A variable that is called `net` and holds a browser type passes the launch rule, "
    "and a regular expression right after a prefix `++` or `--` is read as a division (`STRIPPER_LIMITS`). Where acorn and V8 differ (`x?.typeof / 2`, a name `of` after a line break) the stripper follows V8. "
    "The comparison of the stripper with acorn needs `node` and the `node_modules` of an `npm ci`, and the test skips without them. The samples still run then. The fuzz and the corpus comparison are evidence of the round and no part of the test.",
)

README.write_text(text, encoding="utf-8")
print("README written")
