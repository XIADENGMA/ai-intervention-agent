# Reports of the review panel

Each file is the final report of one review worker, as the worker returned it. The workers ran
through `agent-worker` (the launcher is called `model-relay` now, and the two reports of round 4 ran
through it), each in a worktree of its own at the commit that the table names, and
without Max Mode. The first line of the log of each job names the model that answered; the
`Model` column copies it. From round 30 on, `jobs/` holds the brief, the run script, the log and the exit code of each job, as `.txt` files (for example `jobs/round30-glm-log.txt`).

The findings and what was done about each are in `docs/rust-rewrite/decisions.tsv`, in the rows
whose phase starts with `review`. `docs/rust-rewrite/audit.md` summarises the rounds in
criterion 11.

| File | Round | Area | Model | Commit reviewed |
| --- | --- | --- | --- | --- |
| `round2-b-web-glm.md` | 2 | B, the HTTP surface (routes, security, SSE, static files) | GLM 5.3 Max | `627febb7` |
| `round2-b-data-claude.md` | 2 | B, the data layer (tasks, config, notification, images) | Claude Sonnet 5.5 Max | `627febb7` |
| `round3-c-glm.md` | 3 | C, the browser page | GLM 5.3 Max | `c85ea065` |
| `round3-a-muse.md` | 3 | A, the MCP server and the process coordination | Muse Wonder Max | `c85ea065` |
| `round3-e-glm.md` | 3 | E, the documents, the decision trail and the audit | GLM 5.3 Max | `34625295` |
| `round3-b-data-muse.md` | 3 | B, the data layer (tasks, config, notification, images) | Muse Wonder Max | `34625295` |
| `round4-test-fixes-glm.md` | 4 | the three test-only fixes: the port helper (`ddf6e12b`), the exit path test (`2b49b9ac`), the Bark retry (`47dba593`) | GLM 5.3 Max | `47dba593` |
| `round4-test-fixes-muse.md` | 4 | the same three fixes | Muse Wonder Max | `47dba593` |
| `round5-followups-glm.md` | 5 | the four commits after round 4: the restart story (`f0fa756b`), the port helper (`b200aa9a`), the exit path test (`2744e82a`), the Bark floor function and the wire test (`1e457d02`) | GLM 5.3 Max | `1e457d02` |
| `round5-followups-muse.md` | 5 | the same four commits | Muse Wonder Max | `1e457d02` |

The Claude report is of the same vendor as the model that wrote most of the code, so it counts as
a supplement and not as a cross-vendor review. The Muse report on the data layer is the
cross-vendor review of that area. It found one defect that was real (B1, the in-flight record
could be torn by two writers; fixed in `5b180c5e` and `4c0695c3`, with tests that fail on the old code) and three
differences from the Python version (B2, B3, B4) that are recorded as decided. Its findings were
reproduced before they were acted on.

The two reports of round 4 review commits that change tests only. Both end with the verdict
"ok with notes". GLM has six findings (four low, two nits), Muse nine (one medium, seven low, one
nit). The findings that were right led to three commits: `b200aa9a` (the port helper), `2744e82a`
(the exit path test) and `1e457d02` (the Bark floor; this one touches one product file, with the same
results for every input). What was done with each finding is in `docs/rust-rewrite/audit.md`,
criterion 11, and the evidence is in `docs/rust-rewrite/evidence/test-review-followups.txt`.
Both reports are as the workers returned them. The first line of the log of each job names the
model: `GLM 5.3 Max` and `Muse Wonder Max`.

The two reports of round 5 review the four commits that answered round 4 and the sixth Linux run: three change tests only, and
one (`1e457d02`) also moves four lines of `notify/providers/bark.rs` into a function. The reviewers read the tree at `8a92ba0d`, which
differs from `1e457d02` in docs only. Both end with the verdict "ok with notes". Both found no defect in the product and
agree that the function `retract_limit` gives, for every input, the result of the four lines that it replaced and of the Python
expression. GLM has three nits, Muse one low and three nits. Both found, on their own, that the listener test of the port helper
did not try again when another program took the number after the end of the listener, and that a comment in `ports_check.rs`
counted two child tests where there are three. The rest of the findings: the unit tests did not pin the case of a
`bark_timeout` below the floor (Muse), the refused-close test did not pin which task stays listed or that the answer for one task
wins over the answer for all (Muse), and a comment on the close budget test relied on the poll order of an HTTP time limit (GLM).
All were reproduced by reading the code before anything was changed. One commit, `6d6d00ee`, fixes the findings that were right,
with six mutation proofs (`docs/rust-rewrite/evidence/test-review-round5.txt`). The GLM finding about the comment was checked in the
source of `reqwest` and the claim of the comment holds; the comment now says why. What was done with each finding is in
`docs/rust-rewrite/audit.md`, criterion 11. Both reports are as the workers returned them. The first line of the log of each job
names the model: `GLM 5.3 Max` (788 s) and `Muse Wonder Max` (640 s). The commit `6d6d00ee` that answers round 5 has no review of
its own: it is 52 lines added and 21 removed in three files, and the six mutation proofs and the final runs cover it.

The two reports of round 6 review the six commits of the release flow and the first check of the Windows target
(`9f7699ab`, `c4678b49`, `4afe31a6`, `f8b35c68`, `4ba08ec1`, `ed772ff9`). The reviewers read the tree at `ed772ff9`. GLM would sign
off and has four findings (R1, R2 and D1 P3, R3 P2 in the file's own numbering). Muse would not and has six (R1 and D1 P1, R2 and R3 P2,
C1 and R4 P3). Eight distinct points came out of the ten rows, because two points were found by both reviewers. Six were right. Five are fixed in three small commits (`f4684e9d`, `b049ccce`, `9d3c9017`): `cargo-audit` was installed with no
version (GLM R1, Muse R3); the wheel-set check did not look at the package name (Muse R2); the Python SDK client lost the stderr of the
server when the SDK raised (Muse C1); the recovery page told the reader to re-run a publish job, which fails for good after a partial
upload (Muse D1); and the `make ci` row of `scripts/README.md` was stale (GLM D1). The sixth was that the decision rows of the round were
not in the reviewed commit (GLM R3; the worktrees of the reviewers were cut before the rows were committed, so this was a timing slip of
mine, answered by committing the rows in `35fcc9bb`). A fourth commit, `66e0cf6c`, answers no reviewer: it removes 24 repeated lines
from the audit that I found when I read it again. Two points were wrong, and the owner rejected them with evidence. Muse R1 (P1)
said that the Open VSX step can never run, because its `if` reads a variable that the `env:` of the same step defines. The runner source
and a real run of the Python-era workflow show that GitHub merges the `env:` of a step before it evaluates the `if`
(`docs/rust-rewrite/evidence/review6-open-vsx-if.txt`). Muse R4 and GLM R2 said that the three `Operating System ::` classifiers do not
reach the wheel. The wheels they read were built before the classifiers were added to the recipe, and a wheel built from the recipe has
them (`docs/rust-rewrite/evidence/review6-wheel-classifiers.txt`). DeepSeek V4.1 Flash and Gemini 3.1 Pro did not finish. Both runs ended
at the limit of 50 minutes (exit code 4, with 41 and 29 model calls) and wrote no report. The findings file of Gemini held one row, which
said the same as the pin finding; it is kept as `round6-release-gemini-partial.md`. The findings file of DeepSeek has a header and no
row (`round6-release-deepseek-partial.md`). Neither is a report. Both reports are as the workers returned them. The first line of the log of each job names the model:
`GLM 5.3 Max` (846 s) and `Muse Wonder Max` (626 s).

The reports of round 7 check the four commits that answered round 6. The reviewers read the tree at `66e0cf6c`. GLM would sign off and
has two P3 findings (F1, F2). Muse would not and has four (F1 and F2 P2, F3 and F4 P3). GLM and Muse agree with both rejections of
round 6; GLM checked the runner source and the wheel metadata itself. All six findings were right and are fixed in one commit
(`8c87925a`): a name with a word before the version passed the wheel-set check on a run with no tag (GLM F1); the pin guard accepted
`cargo-audit@latest` and did not see a `tool:` written as a list (GLM F2); the recovery page advised a re-run of a job whose registry
may hold files, and made a GitHub Release by hand without asking whether one existed (Muse F1, F2); the checklist and the page
disagreed on when to yank (Muse F3); and a source distribution in `dist` passed the check and would have gone to PyPI (Muse F4). The
mutation proofs are in `docs/rust-rewrite/evidence/review7-guard-mutations.txt`. DeepSeek and Gemini ended at the limit of 30 minutes
again (exit code 4, with 41 and 18 model calls) and wrote no report. This was their one retry and no other model took their place.
The findings file of DeepSeek, written while it ran, has one row: the macOS wheel patterns `macosx_*_arm64` and `macosx_*_x86_64` accept
any deployment target (P3, 90%). It is kept as `round7-fixes-deepseek-partial.md`; it is not a report. The owner accepted the finding as
a limitation: no run on a GitHub runner has shown the real tags, and a pinned guess would fail the first real run for no gain. The
recovery page tells the reader to read the two names after the first green run and pin them, and a guard keeps that paragraph in step with
the workflow. The findings file of Gemini had no row. The first line of the log of each job names the model: `GLM 5.3 Max` (338 s) and
`Muse Wonder Max` (436 s).

The reports of round 8 check the two commits that answered round 7 (`8c87925a`, `abcf2f24`). The reviewers read the tree at `abcf2f24`.
Only GLM and Muse were asked. DeepSeek and Gemini ended at the limit in rounds 6 and 7 with no report, and a third timeout would show
nothing; the decision row says so. GLM would sign off with notes and has three P3 findings (F1 to F3). Muse would not and has four (F1 P2,
F2 to F4 P3). Six distinct points came out of the seven rows, because GLM F1 and Muse F4 are the same. All six were right. The page for
a partial upload had no case for two red publish jobs, where the advice of the two registries disagrees (Muse F1). The Open VSX bullet
could be deleted with a green test, and the page did not show how to run one job, because `gh run rerun --failed` runs every red job
(Muse F2). This README and a decision row said that six findings were fixed in four commits (Muse F3; the round 6 paragraph above says it
as it was). Two evidence paths named files of the final runs that did not exist yet (GLM F1, Muse F4; both files come with the final
runs). The guard of the macOS paragraph stayed red after the tags were pinned until the test was edited (GLM F2). The zh test split on a
marker that only the en page has (GLM F3). The page and test fixes are in `693406b6`; this text and the decision rows are in the commit
after it. The mutation proofs are in `docs/rust-rewrite/evidence/review8-guard-mutations.txt`, and the 17 of round 7 were run again on the
same tree (`review8-guard-mutations-round7-set.txt`). Three guesses of GLM are not defects and the decision row answers them. The first
line of the log of each job names the model: `GLM 5.3 Max` (614 s, 86 model calls) and `Muse Wonder Max` (431 s, 39 model calls).

The reports of round 9 check the five commits after the target of round 8 (`693406b6`, `c8ada8e7`, `62f48208`, `e749f241`, `3458e4c9`).
The reviewers read the tree at `3458e4c9`. Only GLM and Muse were asked, for the reason given for round 8. Both would sign off. GLM has three
P3 findings (R9-1 to R9-3). Muse has two P2 findings (F1, F4) and four P3 (F2, F3, F5, F6). Seven distinct points came out of the nine rows,
because GLM R9-1 and Muse F5 are the same (the README guard pinned no figure) and so are GLM R9-2 and Muse F6 (the last run with the user
declared active has two I-04 failures, and the README said one). All seven were right. Muse F1 and F2: the recovery page guard looked for a
marker and not for the advice after it, so an answer of 200 that said to run the job again passed, and so did a page without the PyPI-first
sentence or without the place of the macOS names. Muse F3: the NASM guard looked for substrings, so a README that said NASM is not needed
passed. Muse F4: the guard of the browser start matched `playwright[...].launch(` only, so `playwright.chromium.launch()` on a line of its
own passed. GLM R9-3: the CPU figure of the probe was "a mean of 8 %", and the three files give 8.5, 9.2 and 11.0. The fixes are in `ae818fa0`:
the guards pin the sentences and figures, every `launch(` is counted, and the pages say the yank step (Muse's first guess) and the set command
of PowerShell and cmd (its second). While checking GLM R9-2 I found a figure in the same README that had no raw file ("23 to 31 frames a
second"), and replaced it with the range of `raf-measure.txt`. GLM's guess about "fewer than about 24 frames a second" is answered in the
README and the script comment: it is twice the rate of the loop, and a page below it can skip frames. The mutation proofs are in
`docs/rust-rewrite/evidence/review9-guard-mutations.txt`: 36 mutations in two scripts, all caught. The first run of the second script missed
one, a Chinese README that said NASM is not needed, because the needle was a substring of the negation, and the file keeps that run. The
first line of the log of each job names the model: `GLM 5.3 Max` (256 s, 54 model calls) and `Muse Wonder Max` (408 s, 43 model calls).

The reports of rounds 10 to 13 are about the Firefox round. The README of that round (`docs/rust-rewrite/evidence/final/firefox/README.md`) has a section for each review, with a table of what each finding was and what changed. Round 10 read the first two commits of the round (`2a0fa153`, `95149e7f`), round 11 read `5c323cc7`, round 12 read `41c8b05c` and round 13 read `22c5dd7c`. GLM and Muse were asked in each of the four rounds. DeepSeek and Gemini were last asked in round 7 (both had timed out in rounds 6 and 7), and neither was asked in rounds 8 to 12. In round 13 DeepSeek was asked and Gemini was not. The job of DeepSeek ended at the limit of 30 minutes (exit code 4), and its file, `round13-firefox-deepseek-partial.md`, is the findings file that the worker wrote while it ran, as it was returned: it has 8 rows and no verdict, and it is not a final report. The findings are 15 in round 10 (GLM 7, Muse 8), 11 in round 11 (GLM 6, Muse 5), 14 in round 12 (GLM 6, Muse 8) and 18 in round 13 (GLM 4, Muse 6, DeepSeek 8, where DeepSeek S1 is Muse F1). None was rejected. The first line of the log of each job of round 13 names the model: `GLM 5.3 Max` (1,350 s), `Muse Wonder Max` (488 s) and `DeepSeek V4.1 Flash 1017 Max` (the limit of 30 minutes).

The reports of round 14 are two sets from one commit (`40dfe6a4`). Part A is about the Firefox round, as an answer to round 13: `round14-firefox-muse.md`, `round14-firefox-glm-partial.md` and `round14-firefox-deepseek-partial.md`. Part B is about the Rust product at that commit, read against the Python oracle: `round14-product-glm.md`, `round14-product-muse.md` and `round14-product-deepseek-partial.md`; its README is `docs/rust-rewrite/evidence/final/product-review14/README.md`. Part B was my addition, as owner under the delegation, because no vendor other than Claude had read the product as a whole since the final verification. GLM, Muse and DeepSeek were asked in both parts, and Gemini was not. Muse finished both jobs (504 s and 978 s), and GLM finished part B (1,370 s). The jobs of GLM part A, DeepSeek part A and DeepSeek part B were stopped at about 31 minutes, when the shell that ran them was aborted at the end of my turn. They have no exit file and no verdict, so `partial` is in their names, and each file is the findings file that the worker wrote while it ran, as it was returned. Part A gave 15 findings (GLM 3, Muse 4, DeepSeek 8; 11 different problems). In part B GLM and Muse would sign off, and no reviewer found a product defect. None was rejected. The first line of the log of each job names the model: `GLM 5.3 Max`, `Muse Wonder Max` and `DeepSeek V4.1 Flash 1017 Max`.

The reports of round 15 are three sets. Set 1 is a pre-mortem of the first Rust release, read at `8e0c74c5`: `round15-premortem-glm.md`, `round15-premortem-muse.md` and `round15-premortem-deepseek-partial.md`; its README is `docs/rust-rewrite/evidence/final/product-review15/README.md`. Set 2 reads the fix of the leak that DeepSeek found in set 1 (`af988028`): `round15-fix-glm.md` and `round15-fix-muse.md`. Set 3 reads the answer to set 2 (`a9967801`): `round15-fix2-glm.md` and `round15-fix2-muse.md`. GLM and Muse were asked in all three sets, and both finished all of their jobs (set 1: 395 s and 530 s; set 2: 921 s and 763 s; set 3: 1,094 s and 360 s). DeepSeek and Gemini were asked in set 1 only, and both ended at the limit of 45 minutes (exit code 4, after 2,730 s and 2,697 s). The file of DeepSeek, `round15-premortem-deepseek-partial.md`, is the findings file that the worker wrote while it ran, as it was returned: it has 10 rows and no verdict, and it is not a final report. Gemini wrote nothing, so there is no file of it here. I did not retry them. Set 1 gave 6 ranked causes (GLM), 7 (Muse) and 10 (DeepSeek), and one product defect: DeepSeek P1, a failed Bark push wrote the address of the server, with the key in it, into the log. Set 2 gave 9 findings (GLM 5, Muse 4; 7 different problems), and one of them, GLM T2, was wrong: I ran the test without the call that GLM called a no-op, and the second request did not happen. Set 3 gave 6 findings (GLM 4, Muse 2; 5 different problems, all P3). The first line of the log of each job names the model: `GLM 5.3 Max`, `Muse Wonder Max`, `DeepSeek V4.1 Flash 1017 Max` and `Gemini 3.1 Pro`.

The reports of round 19 are a fourth set in the series that began with the review of round 15: `round19-glm.md` and `round19-muse.md`. They read commit `7667138e`: the fix of the macOS banner sender of round 18, the lock of round 19, and the records of rounds 15 to 19. The README of that review is `docs/rust-rewrite/evidence/final/product-review20/README.md`. GLM and Muse were asked, and DeepSeek and Gemini were not. Both jobs finished with exit code 0 (GLM 1,539 s, Muse 651 s). They ran read only and isolated, without subagents, in a worktree at that commit, and ran nothing. The first line of the log of each job names the model: `GLM 5.3 Max` and `Muse Wonder Max`. GLM would sign off and has 8 findings, all P3. Muse would not, on two conditions, and has 10 findings (F01 and F02 P2, F03 to F10 P3). The 18 findings are 16 problems: 13 true, 1 partly true (Muse F03), 1 wrong (GLM F6) and 1 that reading cannot settle (GLM F7). The answers are in commit `d08ab105`. Both reports are as the workers returned them: the copy changed no pipe in a table row, and no other byte.

The reports of round 21 are a fifth set in the series: `round21-glm.md` and `round21-muse.md`. They read commit `f6009d8b`: the answer of round 20 (`d08ab105`) and its records. The README of that review is `docs/rust-rewrite/evidence/final/product-review21/README.md`. Both jobs finished with exit code 0 (GLM 1,323 s, Muse 533 s). They ran read only and isolated, without subagents, in a worktree at that commit, and ran nothing. The first line of the log of each job names the model: `GLM 5.3 Max` and `Muse Wonder Max`. Both would sign off. GLM has 4 findings and Muse has 5, all P3. The 9 findings are 8 problems, all true. The answers are in commit `4dbc9a21` and in the records of round 21. DeepSeek was asked in three jobs and wrote no report: each was cancelled at its time limit (exit code 4), and `review-jobs.txt` has their lines. Both reports are as the workers returned them: the copy changed no pipe in a table row, and no other byte (`review-jobs.txt` in the folder of the README compares each copy with the file of its job).

The reports of round 24 are a sixth set in the series: `round24-glm.md` and `round24-muse.md`. They read commit `9c720ae3`: the answer of round 21 (`4dbc9a21`), the probe fix of round 22 (`f64096c5`) and the records of rounds 21 to 23. The README of that review is `docs/rust-rewrite/evidence/final/product-review24/README.md`. GLM and Muse were asked, and DeepSeek and Gemini were not. Both jobs finished with exit code 0 (GLM 1,416 s, Muse 656 s). They ran read only and isolated, without subagents, in a worktree at that commit, and ran nothing. The first line of the log of each job names the model: `GLM 5.3 Max` and `Muse Wonder Max`. Both would sign off. GLM has 7 findings and Muse has 9, all P3. The 16 findings are 13 problems, all true. The answers are in commit `993fd7aa` (one doc line) and in the records of round 24. Both reports are as the workers returned them: the copy changed no pipe in a table row, and no other byte (`review-jobs.txt` in the folder of the README compares each copy with the file of its job).

The reports of round 25 are a seventh set in the series: `round25-glm.md` and `round25-muse.md`. They read commit `ba758853`: the three new commands of the clippy job (`2c982070`), the doc line of round 24 (`993fd7aa`) and the records of rounds 24 and 25. The README of that review is `docs/rust-rewrite/evidence/final/product-review26/README.md`. GLM and Muse were asked, and DeepSeek and Gemini were not. Both jobs finished with exit code 0 (GLM 2,208 s, Muse 864 s). They ran read only and isolated, without subagents, in a worktree at that commit, and ran nothing. The first line of the log of each job names the model: `GLM 5.3 Max` and `Muse Wonder Max`. Both would sign off. GLM has 5 findings and Muse has 5, all P3. The 10 findings are 8 problems, all true. The answers are in commit `851acb31` (one test file) and in the records of round 26. Both reports are as the workers returned them: the copy changed no pipe in a table row, and no other byte (`review-jobs.txt` in the folder of the README compares each copy with the file of its job).

The reports of round 28 are an eighth set in the series: `round28-glm.md` and `round28-muse.md`. They read commit `0b1d5ed9`: the lock change of round 27 (`40812485`), the daily audit workflow (`b189878f`), the records of rounds 27 and 28 and the decision rows 284 to 290. The README of that review is `docs/rust-rewrite/evidence/final/product-review28/README.md`. GLM and Muse were asked, and DeepSeek and Gemini were not. Both jobs finished with exit code 0 (GLM 2,006 s, Muse 367 s). They ran read only and isolated, without subagents, in a worktree at that commit, and ran nothing. The first line of the log of each job names the model: `GLM 5.3 Max` and `Muse Wonder Max`. Both would sign off. GLM has 8 findings and Muse has 8, all P3. The 16 findings are 12 problems, all true. The answers are in commit `2f475b29` (tests, texts and one row of the inventory) and in the records of round 28. Both reports are as the workers returned them: the copy changed no pipe in a table row, and no other byte (`review-jobs.txt` in the folder of the README compares each copy with the file of its job).

The reports of round 30 are a ninth set in the series: `round30-glm.md` and `round30-muse.md`. They read commit `6224099d`, the first drain of a refused upload, with its scenario `gap_transport_refused_upload`. The README of that review is `docs/rust-rewrite/evidence/final/product-review31/README.md`, which covers rounds 30 to 32. GLM and Muse were asked, and DeepSeek and Gemini were not. Both jobs finished with exit code 0 (GLM 2,288 s, Muse 715 s). They ran read only and isolated, without subagents, in a worktree at that commit, and ran nothing. The first line of the log of each job names the model: `GLM 5.3 Max` and `Muse Wonder Max`. GLM would sign off with notes and has 10 findings (8 P3, 2 nit). Muse would not sign off and has 10 findings (1 P1, 2 P2, 7 P3). The answers are in commit `edbe1f4c` and in the README of round 31, which says which finding each change answers. Both reports are as the workers returned them: the copy changed no byte.

The reports of round 31 are a tenth set in the series: `round31-glm.md` and `round31-muse.md`. They read commit `edbe1f4c`, the bounded drain and the framing that answered round 30. The README of that review is `docs/rust-rewrite/evidence/final/product-review31/README.md`. GLM and Muse were asked, and DeepSeek and Gemini were not. Both jobs finished with exit code 0 (GLM 1,169 s, Muse 764 s). They ran read only and isolated, without subagents, in a worktree at that commit, and ran nothing. The first line of the log of each job names the model: `GLM 5.3 Max` and `Muse Wonder Max`. Both would sign off with notes. GLM has 5 findings (3 P3, 2 nit) and Muse has 5 (4 P3, 1 nit). Nine of the ten are fixed in commit `197ed1b9`, and one nit is accepted as a trade-off. Both reports are as the workers returned them: the copy changed no byte.

The reports of round 32 are an eleventh set in the series: `round32-glm.md` and `round32-muse.md`. They read commit `197ed1b9`, the end of the wait for good and the limit on every line. The README of that review is `docs/rust-rewrite/evidence/final/product-review31/README.md`. GLM and Muse were asked, and DeepSeek and Gemini were not. Both jobs finished with exit code 0 (GLM 2,686 s, Muse 474 s). They ran read only and isolated, without subagents, in a worktree at that commit, and ran nothing. The first line of the log of each job names the model: `GLM 5.3 Max` and `Muse Wonder Max`. Both would sign off with notes. GLM has 3 findings (2 P3, 1 nit) and Muse has 3 (2 P3, 1 nit). All six are fixed in commit `d9ab5bc3`, and no reviewer read that commit. The Muse report is as the worker returned it. The GLM report is as the worker returned it with one edit: two pipes in a table cell of its R3 row are written `\|`, so that the table renders as written, as in `round2-b-web-glm.md` and `round3-e-glm.md`; the text is the same.

A report of the first round (Muse Wonder, area D), the partial report of DeepSeek on area C and
the failed runs of Gemini on area A are not here, and neither is a report of Gemini in round 15, whose job wrote no file. They are described in the decision rows.

Three edits were made to the copies. In `round2-b-web-glm.md` one pipe inside a table cell is
written `\|`, so that the table renders as written (a test of this repository checks that). The
text is the same. In `round3-e-glm.md` two pipes are written the same way (the two `rg` commands
in finding E6). `round3-a-muse.md` has an empty findings table because the reviewer found
nothing; it did prove three tests by mutation where the brief asked for five.

Two copies of round 14 were edited the same way. In `round14-firefox-deepseek-partial.md` the six pipes of the two regular expressions in finding A3 are written `\|`, and in `round14-firefox-muse.md` the two pipes of the regular expression in finding N1 are written the same way. The text is the same.

Two copies of round 15 were edited. In `round15-fix-muse.md` two pipes inside code spans of table rows are written `\|`. In `round15-premortem-muse.md` the delimiter row under the header of the table of ranked causes had ten cells for a header of nine, so a renderer does not show the table as a table; it has nine cells now. The words are the same.
