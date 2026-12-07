# Round 26: the review of round 25

The goal of the branch is a pure Rust AI Intervention Agent that behaves as the Python original does, and whose code and test output show no warning. After round 25 two reviewers from two vendors read the new gates of CI, the answer to round 24 and the records of rounds 24 and 25. Both would sign off. They made 10 findings. These are 8 problems, all P3 and all true: seven in records and docs, and one in a test. None is a defect in a gate or in the product. This round fixes them. It also checks three things that the reviewers could only read: the Linux question, the plain form of rustdoc, and the toolchain that the job asks for.

## What I asked

- GLM 5.3 (Z.ai) and Muse Wonder 1.0 (Meta) read commit `ba758853`. Each worked in a worktree at that commit, read only, isolated, without subagents. Both say that they ran nothing.
- DeepSeek and Gemini were not asked. Their jobs of earlier rounds ended at the time limit and gave no final report (rounds 6, 7, 15 and 21), and `evidence/reviews/README.md` has the details.
- Both jobs ended with exit code 0. GLM took 2,208 s (147 tool calls, 78 model calls) and Muse took 864 s (167 tool calls, 70 model calls). The log of GLM shows one stall and two lost connections, and the job went on to its report. The first line of each log names the model: `GLM 5.3 Max` and `Muse Wonder Max`. `review-jobs.txt` has the lines of both jobs, and it compares each stored report with the file of its job: the same bytes.
- The brief had seven questions: the three commands and the exclude list; the tests and the docs; at least ten claims of the README of round 25 and its logs; the Linux question, with the task to find a counterexample; the 13 problems of round 24 and the claims of its records; the corrections of earlier records; and anything else.
- The reports are `evidence/reviews/round25-glm.md` and `evidence/reviews/round25-muse.md`. Both say Yes. GLM has 5 findings and Muse has 5, all P3.

## What both found true

- The three commands do what the README of round 25 says. The excludes are right. `reqwest::blocking` is not built for `wasm32-unknown-unknown`. The network of tokio pulls in `mio`, which has a `compile_error!` for that target. `xtask` is a host tool that depends on `aiia-contract`. Both read the sources in the cargo registry to show it. The seven other crates build for wasm32, and the cold run shows it.
- The `ci` recipe of the `Makefile` runs the same lines as the job, in the same order. `make lint` and the pre-push hook stay host only, and the README says so.
- The two languages say the same in every pair of docs that the commit changed. (`docs/release-checklist.md` and `scripts/README.md` have one language.)
- Both re-derived from the code which test kills each of the nine mutations. All nine are killed, with the counts of the log (2, 2, 1, 2, 2, 1, 1, 1 and 1).
- All 13 problems of round 24 are closed, one by one. Both checked the claims of the README of round 24 against its logs (the 120 bytes of the two binaries, the file times, the 15 stages, the 39 tests) and found them exact.
- Neither found a counterexample to the Linux reading. Muse says that the gate is likely to pass on Linux by reading. GLM read the registry source that the one link into an external crate points at, and found feature gates only.
- No P1 and no P2, and no defect in a gate or in the product.

## What they found

| # | Found by | What was wrong | What I did |
| --- | --- | --- | --- |
| 1 | Muse R25-01 | The README of round 25 and the audit said that the seven crates have "only library targets", so that `--lib` leaves nothing out. `evidence/final/product-review25/targets-and-tests.txt` lists test targets for five of the seven crates (`aiia-types` 2, `aiia-ui` 16, `aiia-ui-core` 55, `aiia-ui-lottie` 4, `aiia-ui-render` 6). The narrower claim holds: no bin, no example, no bench, no `wasm_bindgen_test`, and no test item in the sources that only wasm32 compiles. | The row of the README, its list of limits and the audit say what the file shows. `--lib` leaves out the test targets, and the clippy of the host lints them. |
| 2 | Muse R25-02, GLM (the blind spots only) | The README and the audit said that rustdoc on macOS and on Linux differ "only" in five items behind `cfg(target_os = "macos")`, and that "only one doc comment links into an external crate". The script of that reading matched gates of one line with two names, and one form of link. Its own log also lists two items behind `cfg(target_os = "linux")`, in test files that `cargo doc` does not document, and the text did not say so. Many doc comments of `aiia-ui` link into the workspace crate `aiia-ui-core`, and the sentence meant crates outside the workspace. GLM found the paragraph true as written, and named the same blind spots in the script. | A second script reads every `cfg` attribute (the section on the Linux question). The README and the audit say what each reading showed, and that a reading is not a run. |
| 3 | Muse R25-03, GLM F3 | The test of the workflow docs checked only the fragment `--exclude ... --target wasm32-unknown-unknown` for the wasm32 rustdoc command, and the wasm32 clippy command holds the same fragment. A doc that lost `RUSTDOCFLAGS`, `--no-deps` or `--document-private-items` from that command would pass. No test read the contributor guides. | Commit `851acb31`. Both tests check the whole sentence of each doc in both languages. Four new mutations are killed. |
| 4 | Muse R25-04, GLM F2 | Row 272 of `decisions.tsv` says that commit `2c982070` changes 11 files, and its list adds up to 10: "six docs in two languages" omits `docs/release-checklist.md`. The commit changes seven docs. | The log is append-only. Row 277 is a `correction` row that says what is right. The kept script `decide-r25.py.txt` stays as it ran. |
| 5 | Muse R25-05 | The audit paragraph of round 25 said that the docs were changed "in two languages", and then listed `scripts/README.md` and `docs/release-checklist.md`, which have one language. | The sentence says which docs have an English and a Chinese version and were changed together, and which have one version. |
| 6 | GLM F1 | The audit paragraph of round 22 ends with "I did not add these commands to CI", and has no pointer to round 25. Round 25 put pointers in the READMEs of rounds 22 and 24, and none in the audit. | A pointer in the paragraph. |
| 7 | GLM F4 (low) | `cutover/ci.md` is the plan that I wrote for the new `test.yml` before the jobs existed. Its item 2 lists a `clippy` job with the host lint only. GLM says that it may be kept as history on purpose. | A sentence in item 2 says that `.github/workflows/test.yml` is what runs, and what its `clippy` job holds now. The list stays as the plan. |
| 8 | GLM F5 (low) | The numbers of the hooks and of the whole Python suite in the README of round 25 had one source, the message of commit `2c982070`, and GLM could not read a commit message. Earlier rounds kept their pytest logs. | `hooks-and-pytest/` has the hooks log and the pytest log of three commits. The README of round 25 points to it. |

Two of the problems were found by both reviewers (3 and 4), three by Muse alone (1, 2 and 5) and three by GLM alone (6, 7 and 8). No reviewer found a P1 or a P2, and none found a defect in a gate or in the product.

`records-r26.py.txt` and `audit-r26-edit.py.txt` made the edits of the records. Each edit is an exact text that the script found once. `decisions.tsv` rows 272 and 273 stay as they were written, and row 277 corrects them.

## The change of test source (commit `851acb31`)

- One file changes, `tests/test_docs_say_what_the_code_does.py` (49 insertions, 4 deletions). No Rust file, workflow or doc changes.
- `test_the_workflow_doc_lists_the_commands` now checks, in each language, the whole sentence of the doc that holds the two commands: the host command with its prefix, and the same command with the excludes and `--target wasm32-unknown-unknown` added. It also checks the wasm32 clippy command.
- A new test, `test_the_contributor_guides_say_that_ci_lints_and_documents_the_wasm32_code`, keeps one sentence of each contributor guide. It has two cases, one for each language.
- The hooks pass, and the whole Python suite has 6,459 passed, 3 skipped and 1,342 subtests passed.

The four new mutations, and the number of tests that fail for each:

| Mutation | Tests that fail |
| --- | --- |
| The English workflow doc says "a command" where it says "the same command" for the wasm32 rustdoc. | 1 |
| The Chinese workflow doc drops "run it the same way" after the wasm32 rustdoc arguments. | 1 |
| The English contributor guide stops saying that CI builds the docs of the host and of wasm32 with warnings denied. | 1 |
| The Chinese contributor guide stops saying that CI builds the docs with warnings denied. | 1 |

All four are killed, and none survives (`mutation-of-the-new-tests.txt`). I also ran the nine mutations of round 25 again on the tree of `851acb31`. All nine are killed, with the same counts, and `git status --short` is the same before and after the run (`mutation-of-the-nine-at-851acb31.txt`). So 13 of 13 are killed by the tests as they stand.

## The Linux question again

Round 25 said that rustdoc on macOS and on Linux differ only in five items. The script behind it was too narrow. `evidence/final/scripts/linux-doc-read-r26.py.txt` reads every `cfg` attribute in the Rust sources instead. It evaluates each attribute for the two systems, with the values of `rustc --print cfg` for `aarch64-apple-darwin` and for `x86_64-unknown-linux-gnu`. It handles `all`, `any` and `not`, attributes that span lines, `cfg_attr`, three forms of doc link (in backticks, with a path in brackets, and with an explicit target) and block docs. The output is `linux-doc-read-b.txt`.

| What it counts | Result |
| --- | --- |
| `cfg` attributes in the sources that rustdoc documents | 296 |
| Of these, attributes with another value on macOS than on Linux | 7, all in `crates/ai-intervention-agent/src/notify/providers/system.rs`: six items (a `use`, a `const`, a `static` and three `fn`) and one statement in the body of a function, which rustdoc does not document |
| `cfg_attr` attributes in the documented sources | 0 |
| Files that only one of the two systems compiles | 0 |
| Doc lines that link to the name of an item behind such a gate | 5, and each sits on an item with the same gate |
| Doc lines in the crates that mention `OnceLock`, the name that the differing `use` brings in | 0 (`rg -n '^\s*//[/!].*OnceLock' crates` prints nothing) |
| Doc links into a crate outside the workspace | 1, `leptos::reactive::owner::Owner` in `crates/aiia-ui/src/app_ctx.rs` (GLM read its target in the registry: feature gates only) |
| Doc in other forms (block docs and `#[doc]`) | 0 |
| Attributes in the test targets and the build scripts, which `cargo doc` does not document | 145, of which 6 differ (in four test files) |

So the first reading was wrong in two small ways. It counted five items where there are six, because it missed the `use`, and it said that nothing else differs, but a statement in a function body does too. Neither touches a doc link: a link needs an item, and no doc line names the `use`. The result of the first reading stands as far as it goes. No doc link breaks on Linux.

It is still a reading and not a run. It cannot see a difference inside a dependency, and the one place where a doc link leaves the workspace is the `leptos` link that GLM read. It cannot see a lint that only one system raises, such as dead code behind a gate. The host clippy of CI runs on Linux for that.

A run from this Mac is not possible. `linux-cross-check.txt` shows what stops it. The toolchain has no standard library for the Linux target. There is no C compiler for it (no `x86_64-linux-gnu-gcc`, no `zig`). `aws-lc-sys` is in the dependency tree for that target, through `aws-lc-rs`, `rustls` and `reqwest`, and its build script builds a C library with `cc` and `cmake`. `cargo doc` runs that script. I did not try the build and I did not install the target. OrbStack is off, and I did not start it. The first push will be the first run.

## Other checks

| Check | Result | Files |
| --- | --- | --- |
| The two rustdoc commands in the plain form that a contributor types (`cargo doc --workspace --no-deps`, no `--document-private-items`), warnings denied, on a fresh target folder | host: exit 0 in 46 s; wasm32: exit 0 in 34 s; no line that starts with `warning` or `error`; the tree is the same before and after | `plain-doc/` |
| The components of the pinned toolchain on this Mac | `rustc` (which holds `rustdoc`), `cargo`, `clippy` and `rustfmt`, the standard library of `wasm32-unknown-unknown` (the file asks for it), and that of `aarch64-apple-darwin` and of `x86_64-pc-windows-gnu` (the second was added by a command and is not in the file). No `rust-docs`. `rust-toolchain.toml` asks for the profile `minimal` and two components, and `rustup toolchain install --no-self-update` reads it, so a runner gets the same programs. | `toolchain-components.txt` |
| What stops a rustdoc run for the Linux target on this Mac | no standard library and no C compiler for the target, and a C library in the tree (the section above) | `linux-cross-check.txt` |
| Hooks on the staged files and the whole Python suite, for the three commits that round 25 and this round made | hooks pass three times; the suite passes three times (the next table) | `hooks-and-pytest/` |

The three commits, with the hooks and the whole Python suite on the staged tree of each:

| Commit | What it is | Whole Python suite | Files |
| --- | --- | --- | --- |
| `2c982070` | the three gates | 6,456 passed, 3 skipped, 1,342 subtests passed, in 67 s | `hooks-and-pytest/gate-commit-2c982070-hooks.txt`, `hooks-and-pytest/gate-commit-2c982070-pytest.txt` |
| `ba758853` | the records of round 25 (it amends `f85482a0`, and the log says `f85482a0` as its parent) | 6,457 passed, 3 skipped, 1,342 subtests passed, in 77 s | `hooks-and-pytest/records-round25-ba758853-hooks.txt`, `hooks-and-pytest/records-round25-ba758853-pytest.txt` |
| `851acb31` | the test fix of this round | 6,459 passed, 3 skipped, 1,342 subtests passed, in 61 s | `hooks-and-pytest/test-fix-851acb31-hooks.txt`, `hooks-and-pytest/test-fix-851acb31-pytest.txt` |

The hooks log of each commit ends with `pre-commit exit 0`, and the pytest log ends with `pytest exit 0`. No log has a line that starts with `warning` or `error`. The records of this round have their own hooks and suite run, and the message of their commit has the numbers.

## What this does not show

- No GitHub runner has run the three steps. The first run after a push is the first run on the runner image, with its own rust-cache.
- Rustdoc on Linux is still a reading, now a wider one. A difference inside a dependency is outside it.
- The plain form of rustdoc is clean today, and no gate runs it. The gates run the form with `--document-private-items`.
- Clippy for wasm32 leaves out the test targets of five crates (the clippy of the host lints them), and it would leave out a test for wasm32 only that someone adds later.
- Nobody but me has read commit `851acb31` and the records of this round. The reviewers read `ba758853`.
- Each review of the records found a few P3 slips of wording in the records that the round before had added: 13 in round 24 and 8 here. I expect another review to find a few more. I do not plan one for the records of this round unless the code changes.

## Files

- `review-jobs.txt`: the lines of both jobs, from their own files.
- `mutation-of-the-new-tests.txt`, `mutation-of-the-nine-at-851acb31.txt`, `linux-doc-read-b.txt`, `linux-cross-check.txt` and `toolchain-components.txt`: the output of the scripts below. The scripts of the mutations print the name of a parametrized test up to its first space, so some names are cut. That is how they ran.
- `plain-doc/` and `hooks-and-pytest/`: the logs. Each log is a copy of the raw output with blank space taken off the end of every line and of the file, as the hooks of the repository do.
- Scripts, all kept as they ran, in `evidence/final/scripts/`: `make-brief-r25.py.txt` (the brief of the review), `linux-doc-read-r26.py.txt`, `mutate-gate-tests-r26.py.txt`, `mutate-nine-again-r26.sh.txt` (it runs `mutate-gate-tests-r25.py.txt`), `plain-doc-r26.sh.txt`, `toolchain-components-r26.sh.txt`, `linux-cross-r26.sh.txt`, `collect-r26.py.txt`, `collect-r26b.py.txt`, `records-r26.py.txt`, `decide-r26.py.txt` and `audit-r26-edit.py.txt`. The first run of `toolchain-components-r26.sh.txt` looked for the files of `rust-docs` in the wrong folder (the folder share/doc/rust of the toolchain holds licence files). I fixed the test and ran it again, and the kept script is the second.
- The decision rows are 274 to 277 of `decisions.tsv`.
