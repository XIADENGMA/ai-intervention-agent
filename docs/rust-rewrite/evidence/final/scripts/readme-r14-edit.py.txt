# original first line: #!/usr/bin/env python3
"""Round 14: edit the README of the Firefox round (a section for the fifth review, the guard-test bullet and the Limits)
and the README of the reviews (a paragraph for round 14).

usage: readme-r14-edit.py <worktree>

Reads /private/tmp/k02/r14-facts.json and /private/tmp/k02/r14-rows.json. Every replacement checks that its old text is
there exactly once, or that the new text is there already, so the script can run twice.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
F = json.loads(Path("/private/tmp/k02/r14-facts.json").read_text(encoding="utf-8"))
R = json.loads(Path("/private/tmp/k02/r14-rows.json").read_text(encoding="utf-8"))
P = F["proof"]
C = F["controls"]
K = F["check"]
T = F["pytest"]
FF = ROOT / "docs/rust-rewrite/evidence/final/firefox/README.md"
RV = ROOT / "docs/rust-rewrite/evidence/reviews/README.md"


def fmt(n: int) -> str:
    return f"{n:,}"


def edit(path: Path, swaps: list[tuple[str, str]]) -> None:
    text = path.read_text(encoding="utf-8")
    for old, new in swaps:
        if new in text:
            continue
        assert text.count(old) == 1, (path.name, old[:80], text.count(old))
        text = text.replace(old, new)
    path.write_text(text, encoding="utf-8")


repeated = ", ".join(f"\"{name}\"" for name in P["repeated"])
SECTION = f"""## Round 14: the fifth review

GLM 5.3, Muse Wonder 1.0 and DeepSeek V4.1 Flash read the work of round 13 at commit `40dfe6a4` (`docs/rust-rewrite/evidence/reviews/round14-firefox-glm-partial.md`, `round14-firefox-muse.md` and `round14-firefox-deepseek-partial.md`). They gave 15 findings (3 from GLM, 4 from Muse, 8 from DeepSeek; 6 are P2 and 9 are P3) and 5 guesses (2 from GLM, 3 from Muse). Muse N1 and DeepSeek A3 are one problem, GLM T1 and DeepSeek A5 are one, and Muse N3, DeepSeek A1 and DeepSeek A2 have one root, so the 15 findings are 11 problems. All 15 are true. The forms that the reviewers named are in `rule-forms-round14.txt`: 37 forms run through the rules of `40dfe6a4` and through the rules now, and 18 of them answer differently now, in the direction that the finding asked for. The jobs of GLM and DeepSeek were stopped at about 31 minutes, when the shell that ran them was aborted at the end of my turn (the limits of the launcher were 40 and 45 minutes). They have no exit file and no verdict, and the findings file that each wrote is its report. Muse finished and would not sign off yet. The same three reviewers also read the product at that commit against the Python oracle. That is part B, and it is in `../product-review14/README.md` (`decisions.tsv:{R['review']}` to `decisions.tsv:{R['pytest']}`).

| Finding | What was wrong | What changed |
| --- | --- | --- |
| Muse N1 (P2), DeepSeek A3 (P2) | The fetch of the page itself was allowed for any source that starts with `window`, `globalThis` or `self`. `const {{ fetch }} = window.first;`, `self.first`, `window?.x`, `window \\|\\| route` and `window[name]` passed. | The source is the page only when nothing goes on after its name: no dot, `?.`, bracket, call, backquote, operator, `in` or `instanceof`. `PAGE_SIDE_CONTINUATIONS` holds the 19 endings, and each has a sample. `const {{ fetch }} = window;` still passes, and so do `globalThis` and `self`. |
| Muse N3 (P2), DeepSeek A1 (P2), DeepSeek A2 (P3) | A destructuring pattern with no `=` after it was no pattern for the rules. `function g({{ fetch }}) {{}}`, `({{ fetch }}) => 1`, `catch ({{ fetch }})`, `for (const {{ fetch }} of routes)` and a method `m({{ fetch }}) {{}}` passed, and so did the same forms for `connect`. The README of round 13 listed a parameter among the forms that the rules find, and its test pinned only a parameter with a default value. | One helper reads three ends: `=`, `of` or `in`, and the end of a parameter list (`)` and then `{{` or `=>`, with no bracket in the rest of the list, so `register({{ fetch }}, other)` is no parameter list). Samples for a plain parameter, an arrow, a catch binding, both loop heads and a method, and for the forms that look like these and are none (a call in a condition, an object before a line that starts with a word like `of` or `in`, a callback). The check of the source belongs to `=` only. |
| Muse N4 (P3) | The paste rule read the name of the event from the line of the constructor. `const event =` and then `new ClipboardEvent(...)` on the next line, with the right shadow below it, was refused. | The name is read from the 300 characters before the constructor. Samples: a declaration split over two lines (the right and a wrong name), the three keywords, a statement before it on the same line, `export`, and `var x = 1, event =` (still a finding). |
| Muse N2 (P2) | The tracked check skipped a backtick token with a line number, a line range or an anchor behind the name. A file that exists nowhere could be named in that form, and the records use that form often. | `LOCATION` cuts the suffix off before the lookup. Control 13 names three missing files with a suffix and shows the failure, and shows that two existing names with a suffix pass. |
| GLM T1 (P3), DeepSeek A5 (P2) | A record that was staged for deletion (`git rm`) passed all five tests and the check. The fifth test reads `git ls-files --deleted`, which lists a deletion that is not staged. The limits of round 13 named edits and not staged deletions. | A sixth test reads `git diff --cached -M --name-only --diff-filter=D -- docs/rust-rewrite` and fails on a deletion in the index (it skips when there is no commit, and `-M` makes a rename no deletion). Control 12 stages the deletion of a record, shows the failure, and restores the file byte for byte. |
| GLM R1 (P3), DeepSeek A4 (P3) | `const {{ connect }} = net;` is a finding while `net.connect(port)` passes. A key inside the default value of a property is read as the name: `const {{ url, options = {{ fetch: true }} }} = cfg;` is a finding. Both refuse good code, and no script writes either form. | Both are pinned limits now. `test_the_destructuring_rules_keep_these_limits` holds both, and two more that I found while I fixed the rest (a parameter list with a call in a default value, and an array pattern). A change that moves a limit has to change the test and this README. |
| GLM M1 (P3) | The `--` limit of the stripper had a mutant that shows that the test reads it, and the `++` limit had none. | The proof has a mutant for each. |
| DeepSeek A6 (P3) | The audit said that `ESCAPES` holds 5 lines. It holds 5 escapes on 4 different lines in 3 scripts (`s4_submit.mjs` has one line with two escapes). | The audit says so. |
| DeepSeek A7 (P3) | Lines 94 and 145 of this README still gave the three clocked streams runs the label of round 11. | They use the label of the other lines: made after the review of round 11, kept with the record of round 12. |
| DeepSeek A8 (P3) | Four mutant names appear twice in `mutation-proof.txt` of round 13, so its {P['old_red']} red lines hold {P['old_distinct']} different names. | This README says it (below). The proof of round 14 keeps the repeats: {P['red']} lines hold {P['distinct']} different names. |
| Five guesses (GLM 2, Muse 3) | A source that is no plain name (`getWindow()`) may be refused, and the controls of the tracked check were not rerun in depth (GLM). A shadow written inside a string clears the paste rule, a name in upper case or with a space or in a Markdown link passes the tracked check, and an array pattern passes the rules (Muse). | A source that is no plain name is a finding, and a refusal fails closed. The shadow in a string, the name with a space, the Markdown link and the array pattern are limits (below). A name with an ending in upper case is read now (control 14). All {C['count']} controls ran again in this round. |

The stripper did not change in round 14, so `fuzz.txt` (500,000 programs of 10 seeds, 0 different) and `lexer-corpus.txt` of round 13 stand as they are. The new rules ran next to the old ones over 2,484 JavaScript files (`rule-corpus-round14.txt`: the files of `tools/`, the tracked JavaScript of the tree and `node_modules`): no file has more findings, and none has fewer.

The mutation proof was rebuilt (`decisions.tsv:{R['proof']}`). `mutate14.py.txt` does not apply to the committed test after these fixes, because 9 of its mutants look for text that moved. `mutate15.py.txt` has {P['red']} mutants: the {P['old_red']} of round 13, by name, and {P['added']} new ones (each end of the destructuring helper, each of the 19 endings after the name of the page, the paste holder and its three keywords, the `++` limit, two pinned limits, and a copy of each helper mutant for the launch rule, since the helper serves two rules). {P['red']} of {P['red']} are red on the final text, each restore is exact, and the test has {P['tests_after']} tests before and after. The proof ran twice, with the same result for every mutant. The first run is `superseded/mutation-proof-round14-first-run.txt`. Then `ruff format` wrapped four statements of one test, so the second run, on the formatted test that the commit holds, is the kept `mutation-proof.txt`. The proof of round 13 is `superseded/mutation-proof-round13.txt`. Its {P['old_red']} lines hold {P['old_distinct']} different names, because these names appear twice: {repeated}. The proof of round 14 has the same repeats.

The tracked check has {C['count']} controls in `tracked-test-control.txt`. Controls 1 to 11 are those of round 13. Control 12 stages the deletion of a record and shows that the sixth test fails. Control 13 names three missing files with a line number, a line range and an anchor behind the name, and shows the failure; it also shows that two existing names with a suffix pass. Control 14 names a missing file with an ending in upper case. On the tree of the commit that holds this file the check names {K['named']} paths that exist: {K['untracked']} are not tracked, {K['unmatched']} match no tracked path and are not listed, and {K['stale']} listed names are stale ({K['listed']} names are listed as no files, each with its reason).

The whole Python test run on the tree of this commit is `pytest-whole-r14.txt`: {fmt(T['passed'])} passed, {T['skipped']} skipped, {fmt(T['subtests'])} subtests passed, and no line of the log holds a warning or an error. The collection grew by {T['new_ids']} ids over the commit that the round read ({T['kinds']}). The first whole run had one failure (`superseded/pytest-whole-r14-first-run.txt`): the table test of the repository on two reviewer copies, because the pipes of regular expressions stood inside table cells. They are written `\\|` now (see `docs/rust-rewrite/evidence/reviews/README.md`). The two runs after the fix have no failure, and the kept run is the third, made on the final tree.

"""

edit(
    FF,
    [
        (
            "\n## Limits\n",
            "\n" + SECTION + "## Limits\n",
        ),
        (
            "- The guard test `tests/test_browser_scripts_firefox.py` (40 tests). Each rule turns the test red when the form that it forbids is put back, and each restore is exact: 390 mutants in `mutation-proof.txt`, made by `../scripts/mutate14.py.txt` on a copy of the tree. The first run of that script left no mutant green: 390 of 390 red. The proofs before it are `superseded/mutation-proof-round12.txt` (356 mutants,",
            f"- The guard test `tests/test_browser_scripts_firefox.py` ({P['tests_after']} tests). Each rule turns the test red when the form that it forbids is put back, and each restore is exact: {P['red']} mutants in `mutation-proof.txt`, made by `../scripts/mutate15.py.txt` on a copy of the tree. The first full run of that script left no mutant green: {P['red']} of {P['red']} red. The proofs before it are `superseded/mutation-proof-round13.txt` ({P['old_red']} mutants, made by `../scripts/mutate14.py.txt`), `superseded/mutation-proof-round12.txt` (356 mutants,",
        ),
        (
            "`superseded/mutation-proof-round10b.txt` (93 mutants). `decisions.tsv:222`, `decisions.tsv:215`.",
            f"`superseded/mutation-proof-round10b.txt` (93 mutants). `decisions.tsv:{R['proof']}`, `decisions.tsv:222`, `decisions.tsv:215`.",
        ),
        (
            "or binds out of a destructuring pattern that nests two levels deep (`const { a: { b: { fetch } } } = x`) is outside its rules.",
            "or binds out of a destructuring pattern that nests two levels deep (`const { a: { b: { fetch } } } = x`) is outside its rules. "
            "Four more limits are pinned by `test_the_destructuring_rules_keep_these_limits`: a key inside the default value of a property is read as the name (`const { url, options = { fetch: true } } = cfg;` is a finding), "
            "`const { connect } = net;` is a finding although `net.connect(port)` passes, a parameter list with a call in a default value (`function f({ fetch }, x = g()) {}`) is not read, and an array pattern (`const [fetch] = route;`) is not read. "
            "The source of a destructured `fetch` is the page only as a plain name, so `getWindow()` is a finding. A shadow of the clipboard data that is written inside a string clears the paste rule, because the stripper keeps strings as text.",
        ),
        (
            "A name without a `/` is read as a file name only when it ends in one of 43 endings.",
            "A name without a `/` is read as a file name only when it ends in one of 43 endings. "
            "The check reads backtick tokens only: a name in a Markdown link without backticks, a name with a space, and a bare name with an ending outside the list are not read. "
            "The sixth test looks at the index. It is red between `git rm` and the commit that drops a record, and it has nothing to find after that commit.",
        ),
    ],
)

edit(
    RV,
    [
        (
            "\nA report of the first round (Muse Wonder, area D),",
            "\nThe reports of round 14 are two sets from one commit (`40dfe6a4`). Part A is about the Firefox round, as an answer to round 13: `round14-firefox-muse.md`, `round14-firefox-glm-partial.md` and `round14-firefox-deepseek-partial.md`. "
            "Part B is about the Rust product at that commit, read against the Python oracle: `round14-product-glm.md`, `round14-product-muse.md` and `round14-product-deepseek-partial.md`; its README is `docs/rust-rewrite/evidence/final/product-review14/README.md`. "
            "Part B was my addition, as owner under the delegation, because no vendor other than Claude had read the product as a whole since the final verification. "
            "GLM, Muse and DeepSeek were asked in both parts, and Gemini was not. Muse finished both jobs (504 s and 978 s), and GLM finished part B (1,370 s). "
            "The jobs of GLM part A, DeepSeek part A and DeepSeek part B were stopped at about 31 minutes, when the shell that ran them was aborted at the end of my turn. They have no exit file and no verdict, so `partial` is in their names, and each file is the findings file that the worker wrote while it ran, as it was returned. "
            "Part A gave 15 findings (GLM 3, Muse 4, DeepSeek 8; 11 different problems). In part B GLM and Muse would sign off, and no reviewer found a product defect. None was rejected. "
            "The first line of the log of each job names the model: `GLM 5.3 Max`, `Muse Wonder Max` and `DeepSeek V4.1 Flash 1017 Max`.\n\n"
            "A report of the first round (Muse Wonder, area D),",
        ),
        (
            "nothing; it did prove three tests by mutation where the brief asked for five.",
            "nothing; it did prove three tests by mutation where the brief asked for five.\n\n"
            "Two copies of round 14 were edited the same way. In `round14-firefox-deepseek-partial.md` the six pipes of the two regular expressions "
            "in finding A3 are written `\\|`, and in `round14-firefox-muse.md` the two pipes of the regular expression in finding N1 are written the same way. "
            "The text is the same.",
        ),
    ],
)
print("edited", FF.name, RV.name)
