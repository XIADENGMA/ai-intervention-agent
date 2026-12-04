# Reports of the review panel

Each file is the final report of one review worker, as the worker returned it. The workers ran
through `agent-worker`, each in a worktree of its own at the commit that the table names, and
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

The Claude report is of the same vendor as the model that wrote most of the code, so it counts as
a supplement and not as a cross-vendor review. The Muse report on the data layer is the
cross-vendor review of that area. It found one defect that was real (B1, the in-flight record
could be torn by two writers; fixed in `5b180c5e` and `4c0695c3`, with tests that fail on the old code) and three
differences from the Python version (B2, B3, B4) that are recorded as decided. Its findings were
reproduced before they were acted on.

A report of the first round (Muse Wonder, area D), the partial report of DeepSeek on area C and
the failed runs of Gemini on area A are not here. They are described in the decision rows.

Three edits were made to the copies. In `round2-b-web-glm.md` one pipe inside a table cell is
written `\|`, so that the table renders as written (a test of this repository checks that). The
text is the same. In `round3-e-glm.md` two pipes are written the same way (the two `rg` commands
in finding E6). `round3-a-muse.md` has an empty findings table because the reviewer found
nothing; it did prove three tests by mutation where the brief asked for five.
