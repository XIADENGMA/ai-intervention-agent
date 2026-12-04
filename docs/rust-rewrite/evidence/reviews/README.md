# Reports of the review panel

Each file is the final report of one review worker, as the worker returned it. The workers ran
through `agent-worker` (the launcher is called `model-relay` now, and the two reports of round 4 ran
through it), each in a worktree of its own at the commit that the table names, and
without Max Mode. The first line of the log of each job names the model that answered; the
`Model` column copies it.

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

A report of the first round (Muse Wonder, area D), the partial report of DeepSeek on area C and
the failed runs of Gemini on area A are not here. They are described in the decision rows.

Three edits were made to the copies. In `round2-b-web-glm.md` one pipe inside a table cell is
written `\|`, so that the table renders as written (a test of this repository checks that). The
text is the same. In `round3-e-glm.md` two pipes are written the same way (the two `rg` commands
in finding E6). `round3-a-muse.md` has an empty findings table because the reviewer found
nothing; it did prove three tests by mutation where the brief asked for five.
