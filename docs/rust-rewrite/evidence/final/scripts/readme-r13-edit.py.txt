# original first line: #!/usr/bin/env python3
"""Edit the README of the Firefox round for round 13: the corrections of round 12 text, the Controls bullet, the Limits,
and the new section "Round 13: the fourth review". Idempotent: the new section is replaced when it exists, and each
correction is made once (the script checks that its old text is there, or that its new text is).

usage: readme-r13-edit.py <worktree>

Reads /private/tmp/k02/r13-facts.json and /private/tmp/k02/r13-rows.json (the line numbers of the decision rows).
"""

from __future__ import annotations

import ast
import json
import re
import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
README = ROOT / "docs/rust-rewrite/evidence/final/firefox/README.md"
F = json.loads(Path("/private/tmp/k02/r13-facts.json").read_text())
R = json.loads(Path("/private/tmp/k02/r13-rows.json").read_text())
FZ = F["fuzz"]
RUNS = F["runs"]
TC = F["tracked_check"]
PY = F.get("pytest")

# The endings of the check and the entries of its list of names that are no files, read from the kept script.
tree = ast.parse((ROOT / "docs/rust-rewrite/evidence/final/scripts/tracked-check.py.txt").read_text())
consts = {
    node.targets[0].id: ast.literal_eval(node.value)
    for node in tree.body
    if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name) and node.targets[0].id in ("EXTENSIONS", "NOT_FILES")
}
N_EXT = len(consts["EXTENSIONS"])
N_NOT = len(consts["NOT_FILES"])
CONTROLS = len(re.findall(r"^## \d+\. ", (ROOT / "docs/rust-rewrite/evidence/final/firefox/tracked-test-control.txt").read_text(), re.M))

text = README.read_text(encoding="utf-8")


def swap(old: str, new: str) -> None:
    global text
    if new in text:  # also when new holds old (a sentence that is added): the swap is made once
        return
    assert text.count(old) == 1, (text.count(old), old[:90])
    text = text.replace(old, new)


# ---- the intro: three more reviews ----
swap(
    "The second part closed the holes and ran every script again. One Firefox run of that part also showed a cut event stream. The section \"Network change\" explains it.",
    "The second part closed the holes and ran every script again. One Firefox run of that part also showed a cut event stream. The section \"Network change\" explains it. Three more reviews followed, and each section below says what it found and what changed (\"Round 11\", \"Round 12\" and \"Round 13\").",
)

# ---- the clocked streams runs: a neutral label ----
swap(
    "Round 11 repeated the runs with clocks (`decisions.tsv:210`).",
    "The runs were repeated with clocks after the review of round 11 (`decisions.tsv:210`), and the commit of round 12 holds the repeat.",
)

# ---- Controls: the guard test bullet ----
old_controls = re.search(r"^- The guard test `tests/test_browser_scripts_firefox\.py` \(\d+ tests\)\..*$", text, re.M)
assert old_controls, "the Controls bullet of the guard test is not there"
if len(RUNS) == 1:
    run_history = f"The first run of that script left no mutant green: {RUNS[0]['red']} of {RUNS[0]['total']} red."
else:
    parts = []
    for i, run in enumerate(RUNS):
        parts.append(f"run {i + 1} left {len(run['green']) + len(run['wrong'])} of {run['total']} not red" if (run["green"] or run["wrong"]) else f"run {i + 1} left none")
    run_history = "The runs: " + "; ".join(parts) + "; the last run is the proof, and `superseded/mutation-proof-round13-first-run.txt` and the files named like it hold the earlier ones."
new_controls = (
    f"- The guard test `tests/test_browser_scripts_firefox.py` ({F['guard_tests']} tests). Each rule turns the test red when the form that it forbids is put back, and each restore is exact: "
    f"{F['mutants']} mutants in `mutation-proof.txt`, made by `../scripts/mutate14.py.txt` on a copy of the tree. {run_history} "
    "The proofs before it are `superseded/mutation-proof-round12.txt` (356 mutants, made by `../scripts/mutate13.py.txt`; its first and second runs are `superseded/mutation-proof-round12-first-run.txt` and `superseded/mutation-proof-round12-second-run.txt`), "
    "`superseded/mutation-proof-round11.txt` (185 mutants, made by `../scripts/mutate12.py.txt`, which does not apply to the committed test any more because a ruff rule rewrote a text that one of its swaps looks for) and `superseded/mutation-proof-round10b.txt` (93 mutants). "
    f"`decisions.tsv:{R['proof']}`, `decisions.tsv:215`."
)
text = text[: old_controls.start()] + new_controls + text[old_controls.end() :]

# ---- Round 12: file names and the mutant name that the review found wrong ----
swap(
    "A fuzz found them (`fuzz.txt`, `decisions.tsv:214`).",
    "A fuzz found them (`superseded/fuzz-round12.txt`, `decisions.tsv:214`). Round 13 replaced `fuzz.txt` and `mutation-proof.txt`; the round-12 versions are in `superseded/`.",
)
swap(
    "`fuzz.txt` has 500,000 generated programs of 10 seeds, of which 79,201 were taken by both acorn and V8: no difference.",
    "`superseded/fuzz-round12.txt` has 500,000 generated programs of 10 seeds, of which 79,201 were taken by both acorn and V8: no difference.",
)
swap(
    "The second run left 1 green: the mutant that drops the branch for a name after a dot.",
    "The second run left 1 green: the mutant \"the stripper reads a property that is called `of` as a keyword\".",
)
swap(
    "The third run is the proof: 356 of 356 red, each restore exact, 38 tests before and after.",
    "The third run is the proof (`superseded/mutation-proof-round12.txt`): 356 of 356 red, each restore exact, 38 tests before and after.",
)
swap(
    "is listed by file in `ESCAPES`: 5 escapes in 3 scripts, none inside a name that a rule reads. A new one needs a line.",
    "is listed by file in `ESCAPES`: 5 escapes in 3 scripts, none inside a name that a rule reads. A new one needs a line. (Round 13 made the table hold the line of each escape and not a count.)",
)

# ---- Limits ----
limit_old = re.search(r"^- The guard test is static\..*$", text, re.M)
assert limit_old, "the Limits bullet of the guard test is not there"
limit_new = (
    "- The guard test is static. A form that a script builds at run time (a name put together from parts, `eval`, `Reflect.get(route, \"fetch\")`, `Object.entries(engine)`) or binds out of a destructuring pattern that nests two levels deep "
    "(`const { a: { b: { fetch } } } = x`) is outside its rules. It checks what a change is likely to bring in by accident, and it does not stop a person who means to get around it. "
    "A variable that is called `net` and holds a browser type passes the launch rule. The stripper reads a regular expression as a division in three forms that `STRIPPER_LIMITS` pins: right after a prefix `++` or `--`, on the line after `break label` or `continue label`, "
    "and on the line after the string that ends an `import` or an `export ... from`. The error shows as text that stays code, so a rule can see a form that stands in a comment (a false finding) and cannot miss a call. That is an argument from the direction of the error, and it is not shown for every rule. "
    "Where acorn and V8 differ (`x?.typeof / 2`, a name `of` after a line break) the stripper follows V8. The comparison of the stripper with acorn needs `node` and the `node_modules` of an `npm ci`, and the test skips without them. The samples still run then. "
    "The fuzz and the corpus comparison are evidence of the round and no part of the test."
)
text = text[: limit_old.start()] + limit_new + text[limit_old.end() :]

tracked_limit = (
    "- The tests of the tracked records look at which files git knows and not at what is in them. A record that was edited on the disk and not staged passes, and so does a staged record whose content differs from the commit. "
    f"The check reads the audit and every `README.md` and `README.txt` under `docs/rust-rewrite`, and no other text: `PLAN.md`, the notes in `api/`, the briefs, the reports of the reviewers and `decisions.tsv` are not read. A name without a `/` is read as a file name only when it ends in one of {N_EXT} endings."
)
if tracked_limit not in text:
    anchor = limit_new
    assert text.count(anchor) == 1
    text = text.replace(anchor, anchor + "\n" + tracked_limit)

# ---- the new section ----
fz12, fz13 = F["fuzz_r12_version"], F["fuzz_r13_version"]
FIRST_RUN = ROOT / "docs/rust-rewrite/evidence/final/firefox/superseded/pytest-whole-r13-first-run.txt"
pytest_paragraph = (
    f"The whole Python test run on the tree of this commit is `pytest-whole-r13.txt`: {PY['passed']:,} passed, {PY['skipped']} skipped, {PY['subtests']:,} subtests passed, and no line of the log holds a warning or an error. "
    "The first whole run of the round had one failure (`superseded/pytest-whole-r13-first-run.txt`): the row for Muse F3 in this section named two file endings as examples, csv and png written with a dot in front. "
    "The tracked check reads such a name as a file name, found no tracked file of that name, and the test failed, as it is made to. The text was at fault, so the endings are written in words now, and everything ran again.\n\n"
    if PY and FIRST_RUN.exists()
    else ""
)
section = f"""## Round 13: the fourth review

GLM 5.3, Muse Wonder 1.0 and DeepSeek V4.1 Flash read the work of round 12 at commit `22c5dd7c` (`docs/rust-rewrite/evidence/reviews/round13-firefox-glm.md`, `round13-firefox-muse.md` and `round13-firefox-deepseek-partial.md`). They found 18 problems (4 from GLM, 6 from Muse, 8 from DeepSeek) and gave 4 guesses. DeepSeek S1 is Muse F1, so 17 of the problems differ. GLM would sign off with two small conditions. Muse would not sign off yet. The job of DeepSeek ended on its timeout of 30 minutes (exit 4), and the findings file that it wrote is its report, so it has no verdict. None of the 18 was rejected, and no product defect was among them. The table says what each problem was and what changed (`decisions.tsv:{R['review']}` to `decisions.tsv:{R['correction']}`).

| Finding | What was wrong | What changed |
| --- | --- | --- |
| GLM F1 (P2) | After `break`, `continue` or `debugger` a line break ends the statement, so a `/` on the next line starts a regular expression. The stripper read a division, took the `'` of `/'/` for a string, and kept the `// c` after it as code. | The three words start a regular expression after them. As a property name a `/` still divides (`x.break / 2`). 7 new samples. Three forms stay wrong on purpose and are pinned in `STRIPPER_LIMITS`: `break label` and `continue label`, the end of an `import` or an `export ... from`, and a prefix `++` or `--`. |
| GLM F2 (P2) | The grammar of the fuzz never wrote those words, so its \"0 differences\" did not reach them. The 228 samples had none. | The grammar writes them. On the new grammar the stripper of `22c5dd7c` differs on {fz13['different']} of {fz13['both']:,} programs (seed 51) and reads {F['r13_version_wrong_samples']} of the {F['samples']} samples wrongly. The final stripper differs on 0 of {FZ['programs']:,}. |
| GLM F3 (P2) | `const {{ fetch }} = route;` passed the fetch rule. Round 12 had closed the same form for `connect` only. | A destructured `fetch` is a finding (plain, renamed, nested one level, an assignment, a default value, a parameter, over lines), unless its source is `window`, `globalThis` or `self`, the fetch of the page itself. The source must be that name: `selfish` is a finding. |
| GLM F4 (P3) | The rule for a destructured `connect` read one level of braces: `const {{ firefox: {{ connect }} }} = playwright;` passed. | One helper reads the name at its own level and in one nested pattern, and counts the braces of a default value. `fetch` and `connect` use it. A pattern nested two levels deep is a pinned limit. |
| Muse F1 (P2), DeepSeek S1 (P1) | The dip table of the soak README printed the dip value in its column \"RSS before\" (24,384 to 24,384 to 32,496, where the RSS before the first dip was 32,304 KB). | The generator had read the file of the rise. It reads the file of the fall, and it stops unless the value is more than 7,000 KB above the RSS in the dip. All 7 rows are right, and the README says that the first version was wrong. |
| Muse F2 (P2), DeepSeek S2 (P2) | The check read two texts, so a missing path named in the README of the soak stayed green (Muse). A record that was deleted, or only added with `git add -N`, passed all tests (DeepSeek). | The check reads the audit and every README. Two new tests fail on a deleted record (`git ls-files --deleted`) and on an intent to add (`git diff --diff-filter=A`). An edited record that is not staged still passes. That is a limit (\"Limits\"). |
| Muse F3 (P2) | A bare name with an ending that was not on the closed list (a png, a csv or a gz file) was skipped. | The list has {N_EXT} endings. On the day it was written it held the ending of every file under `docs/rust-rewrite`, and no test keeps it so. A bare name with another ending is still skipped, and the script says so. |
| Muse F4 (P2) | `ESCAPES` counted the escapes of each file. An escape that moved into a name that a rule reads kept the count. | The table holds the line of each escape. A test builds Muse's attack (the listed emoji written as a character, and `conso\\u006ce` added) and shows that the lines change though the count stays. |
| Muse F5 (P3) | The thread rule is worded as \"those of the start\", and the driver allows 2 more. Each run ended with 1 more (18 to 19). | The README says what the rule allows and what the runs showed. The names of the rules stay as the driver wrote them. |
| Muse F6 (P2) | The paste rule searched the four lines below the constructor. A dispatch on the line of the constructor made a later shadow too late, and the rule did not see it. | The window starts at the rest of the line of the constructor. |
| DeepSeek S3 (P3), S4 (P3) | \"Run 1 ended its load, and run 2 ended its cool-down, in different states\" is wrong: both ended high. The counts of samples in the low state took in the warm-up. | The README compares the two ends of the cool-down and counts dips after the first two minutes: 1 (1 sample of 120), 17 (20 of 357) and 1 (1 of 180). |
| DeepSeek S5 (P3), two guesses of Muse | Run 2 has no clock inside its files, and the first writing of the prediction of run 3 has none either. The order of a prediction and its run rested on times that only the README and a generator held. | `../soak/file-times.txt` lists the birth and modification times from the file system. The launch time that `vmmap` printed for the server of run 3 (20:00:28.208) agrees with the folder of run 3. Run 2 has no other clock. |
| DeepSeek S6 (P3) | The three clocked streams runs were called round 11 here and were listed under round 12 in the audit. | A neutral label: made after the review of round 11, kept with the record of round 12. |
| DeepSeek S7 (P3) | `net?.connect(port)` was a finding, and `net.connect(port)` and `net . connect (port)` passed. | `net?.connect`, `net ?. connect` and `net?.[\"connect\"]` pass like the others. A name that only ends in `net` (`mynet?.connect`) is a finding. |
| DeepSeek S8 (P3) | This README named the green mutant of the second run of round 12 wrongly. | It uses the name from the report. |
| GLM guesses | The error of the stripper always gives a false finding and never hides a call. `Reflect.get(route, \"fetch\")` and `Object.entries` forms pass. | The first is argued from the direction of the error and not shown for every rule. The second is true and stands next to the run-time limit that is recorded. |

The fuzz with the new grammar finds one class of error in the stripper of `22c5dd7c`: the class that GLM named ({fz13['different']} of {fz13['both']:,} programs, each with `break`, `continue` or `debugger`). It finds no class that no reviewer named. The comparison of the stripper with a parser is now these four places. A test runs acorn over the 108 scripts of `tools/` and over each of the {F['samples']} samples ({F['acorn_cannot_parse']} that acorn cannot parse run through V8 only). `lexer-corpus.txt` compares {F['corpus_files']:,} other files ({F['corpus_repo']} tracked JavaScript files and {F['corpus_nm']:,} files of `node_modules`; acorn cannot parse {F['corpus_nm_unparsed']}): 0 different. `fuzz.txt` has {FZ['programs']:,} generated programs of {F['fuzz_seeds']} seeds, of which {FZ['both']:,} were taken by both acorn and V8: 0 different. The same fuzz on the stripper of `41c8b05c` finds {fz12['different']} different programs of {fz12['both']:,} (seed 11), and {F['r12_version_wrong_samples']} of the {F['samples']} samples fail on it. The fuzz does not write the forms that `STRIPPER_LIMITS` pins.

The mutation proof was rebuilt (`decisions.tsv:{R['proof']}`). `mutate13.py.txt` does not apply to the committed test after these fixes, because 15 of its mutants look for text that changed. `mutate14.py.txt` has {F['mutants']} mutants: {F['mutants_kept']} of round 12 and {F['mutants_new']} new ones for the three words, the three limits, the destructuring rules at each level, the destructured reads in comments, the fetch finder and its exemption, the socket receiver, the paste window and the escape table. {RUNS[-1]['red']} of {RUNS[-1]['total']} are red on the final text, each restore is exact, and the test has {F['guard_tests']} tests before and after. Two mutants that I wrote did not test what I meant, and I replaced them: a paste window counted from the start of the line (it cannot change a result, because the holder must start the line) and a mutant that was to read two nested levels (it changed the flat part of the pattern only).

The tracked check has {CONTROLS} controls in `tracked-test-control.txt`. Controls 1 to 8 and 10 make a check fail on purpose and show the pass after the file is moved away: 7 is a tracked record that is gone, 8 is a record that is only an intent to add, and 10 is a README of another folder that names a missing path. Control 9 shows that a text given as a relative path works now. The first version of my check crashed on it when the script started in another folder. Control 11 shows that a name that ends in the list is read and that a name with another ending is not, which is the limit. On the tree of the commit that holds this file the check names {TC['paths']} paths that exist: {TC['untracked']} are not tracked, {TC['unmatched']} match no tracked path and are not listed, and {TC['stale']} listed names are stale ({N_NOT} names are listed as no files, each with its reason).

{pytest_paragraph}The soak folder has the fixes of its records (`../soak/README.md`, `decisions.tsv:{R['soak']}`). No run was repeated and no rule was changed.

"""
start = text.find("## Round 13: the fourth review\n")
limits = text.find("\n## Limits\n")
assert limits != -1
if start != -1:
    text = text[:start] + section.rstrip("\n") + "\n" + text[limits:]
else:
    text = text[:limits].rstrip("\n") + "\n\n" + section.rstrip("\n") + "\n" + text[limits:]

README.write_text(text, encoding="utf-8")
print("README edited:", len(text.splitlines()), "lines")
