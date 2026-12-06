# Findings review14a-glm (round 14), commit 40dfe6a4

## Reproductions (all five fixed)
- GLM F1 (break/continue/debugger + line break + regex): FIXED. lexer-compare on `while (x) break\n/'/.test(s); // c`, `for (;;) continue\n/'/...`, `debugger\n/'/...` -> `same`. The label and import/export-from forms still differ (by design): pinned in STRIPPER_LIMITS (7 entries, AST-verified) and in README Limits and the test docstring.
- GLM F2 (fuzz grammar never wrote the words): FIXED. fuzz-lexer.py has `jump_statement` (break/continue/debugger + line break + regex), reachable from `stmt`. Ran seed 51 with 20,000: final stripper 3,415 valid, 0 different; 22c5dd7c stripper 208 different, all 208 hold one of the three words (captured with --out). Matches fuzz.txt section 3 exactly.
- GLM F3 (destructured fetch passed): FIXED. `member_fetches("const { fetch } = route;")` -> finding; window/globalThis/self pass; `({ fetch } = route)`, `({ fetch } = {}) => 1`, `{ fetch: f }`, one nested level all found; two levels pass (pinned limit).
- GLM F4 (connect one level down passed): FIXED. `other_browser_starts("const { firefox: { connect } } = playwright;")` -> finding; two levels pass (pinned limit, README names it).
- DeepSeek S7 (`net?.connect` was a finding): FIXED. `other_browser_starts("net?.connect(port);")` -> []; `net.connect`, `net . connect`, `net?.["connect"]` -> []; `x.net.connect` stays a finding.

## Findings
| ID | Severity | Confidence | Where | What is wrong | How I know | Suggested fix |
|---|---|---|---|---|---|---|
| T1 | P3 | 90% | tests/test_rust_rewrite_evidence_is_tracked.py | A staged deletion (index and disk) of a record that no text names passes all five tests and tracked-check; the next commit drops the record silently. The recorded limit names edits ("a staged record whose content differs"), not deletions. | `git rm -q docs/rust-rewrite/evidence/final/firefox/csp-probe.txt && pytest ...tracked...` -> 5 passed; restored (git reset + checkout). | Name staged deletions in the limit text, or add a test on `git status --porcelain` `D` lines. |
| R1 | P3 | 80% | other_browser_starts / CONNECT_DESTRUCTURED | `const { connect } = net; connect(port);` is a finding while `net.connect(port)` passes; the socket allowance for `net` does not reach the destructured form. Fails closed; no script does it; the README limits do not name it. | `other_browser_starts("const { connect } = net;\nconnect();")` -> ['const { connect } = net;'] | Apply the socket allowance to the destructured form too, or name it in the limits. |
| M1 | P3 | 75% | STRIPPER_LIMITS vs mutants14-block.txt | The `--` limit entry has a "reads right" mutant ("a prefix -- before a regular expression") but the `++` limit entry has none; the `++` entry is only covered by the limit test itself, not by a data mutant. Both share one code path. | `rg 'prefix' evidence/final/firefox/mutation-proof.txt` -> only the `--` mutant; mutants14-block.txt has no `++` entry. | Add the symmetric `++` mutant. |

## Verified fine
- Guard tests: 45 passed (15s). Counts by AST: 40 test functions, 235 samples, 7 limits, 7 ACORN_CANNOT_PARSE, 6 NOT_JAVASCRIPT.
- 20 hand stripper attacks (case/in/instanceof/do/else/await/throw/with/template ${}/class/nested-limits/default-value braces/x.break / 2/while-head): all `same` where acorn parses. `async\n/re/` and `get\n/re/`: rejected by acorn AND V8 (script and module) -> no valid code misread.
- `<!--`: differs from acorn's script reading but is a syntax error in modules; no sample contains it; recorded as by design.
- Mutation proof: 390 red, 390 `restore exact: True`, 0 other; baseline 40 passed, after restores 40 passed; 31 block entries + 3 generated word mutants = 34 new; fixes14-block.txt = 15 re-anchored; 356+34=390. Runner demands the named test among the failures (WRONG TEST otherwise), rejects green, rejects inexact restore, rejects no-change; a collection error yields no FAILED lines, so a syntax-error mutant cannot pass as red.
- fuzz.txt sections: seed 51/20,000 -> 3,415/0 for final (reproduced), 208 for 22c5dd7c (reproduced); 41c8b05c wrong on 60 of 235 samples (reproduced), class sum 45+5+2+2+1+1+4=60; 22c5dd7c wrong on exactly the 4 samples the file lists (reproduced).
- Whole-run: pytest-whole-r13.txt 6418 passed, 3 skipped, 1340 subtests, 186.30s, exit 0; superseded first run 1 failed (tracked check, `.csv`/`.png` not in EXTENSIONS), 6417 passed; r12 run 6411 passed; 6418-6411=7 new ids = 2 guard (38->40) + 2 tracked (3->5) + 3 heading-outline (the three new round13-firefox-*.md pages).
- Owner's facts: 1739 tracked under docs/rust-rewrite, 0 ignored, `git diff 5402a2f0 HEAD -- tools` empty, `git diff 3772a2e8 HEAD -- crates xtask Cargo.toml Cargo.lock packaging src contract config.toml.default` empty.
- README Limits names all new limits (two-level destructure, ++/--, labeled break/continue, import/export-from ends, net variable, edited/staged records).
- No em dash in the changed files except the DeepSeek review report (data, not the owner's prose).
- Worktree clean after all experiments (only the node_modules symlink untracked, as at start).

## Guesses
- `_destructured` may over-flag a computed key `{ "fetch": f }` destructure from a page-side wrapper like `getWindow()` (fails closed, not tested for every form).
- tracked-test-control.txt's 11 controls and tracked-check.txt's 487/36/43 numbers not re-run in depth.

## Not reviewed
- Item 6 (soak corrections) in depth; decision rows 216-224 and the audit's `第 13 轮` paragraphs beyond the numbers above; lexer-corpus.txt's 2,426 files (not rerun); the prose sweep of every new paragraph.
