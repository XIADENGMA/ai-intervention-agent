# Round 25: the gates lint and document the wasm32 code

The goal of the branch is a pure Rust AI Intervention Agent that behaves as the Python original does, and whose code and test output show no warning. After round 24 one hole was left in the gates: no gate linted the code behind `cfg(target_arch = "wasm32")`, and no gate ran rustdoc. This round closes it. Commit `2c982070` adds three commands to the clippy job of `.github/workflows/test.yml` and to the `ci` recipe of the `Makefile`. No Rust file changed.

## What was left

Rounds 22 and 24 found the hole. The host build reads none of the code behind `cfg(target_arch = "wasm32")`: the Lottie probe is empty on the host, and the page crates build for wasm32 only. Until round 22 the probe had two rustdoc warnings that no gate could see. I closed them by hand, and the README of round 22 says that no gate would stop the next one. CI does build the page for wasm32 (`cargo xtask build-ui`), but without `-D warnings`.

## What I changed

| Place | Change |
| --- | --- |
| `.github/workflows/test.yml`, job `clippy` | Three steps after the clippy of the host and before the clippy of the Windows target. |
| `Makefile`, recipe `ci` | The same three lines in the same place, so that `make ci` still runs what CI runs. |
| Docs | `scripts/README.md`, `docs/workflow.md` and its Chinese mirror, `docs/release-recovery.md` and its Chinese mirror, `docs/release-checklist.md`, and the contributor guide in both languages. |
| `tests/test_docs_say_what_the_code_does.py` | The test of the `make ci` row counts the new lines. A new class keeps the job, the recipe and the docs in step (7 cases). |

The three commands, in the order of the job:

1. `cargo clippy --workspace --exclude ai-intervention-agent --exclude aiia-contract --exclude xtask --target wasm32-unknown-unknown --lib -- -D warnings`
2. `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items` (the job sets `RUSTDOCFLAGS` with `env:`)
3. The same as 2, with the three excludes and `--target wasm32-unknown-unknown` added.

Command 1 lints seven crates for wasm32: `aiia-types`, `aiia-ui-core`, `aiia-ui-render`, `aiia-ui-lottie`, `aiia-ui-web`, `aiia-ui` and the probe `aiia-lottie-probe`. The run of round 22 named four. Command 3 documents the same seven. Command 2 documents the whole workspace for the host.

Why these choices:

- Excludes, and not a list of included crates. The three crates that are left out do not build for wasm32: `aiia-contract` uses `reqwest::blocking`, the server uses the network of tokio, and `xtask` is a host tool. With excludes, a new crate that builds on the host only makes the gate fail, and a new page crate is checked without anyone remembering to add it. A list of included crates would miss the new page crate without a sound.
- `--lib`. Six crates (`aiia-types`, `aiia-ui-core`, `aiia-ui-render`, `aiia-ui-lottie`, `aiia-ui-web` and `aiia-ui`) list `aiia-contract` as a dev-dependency, and it does not build for wasm32. Clippy with `--all-targets` builds the tests and their dev-dependencies, so it fails. My first two tries failed that way, with 6 errors in `aiia-contract` (`first-tries/clippy-all-targets-two-excludes.txt` and `first-tries/clippy-all-targets-three-excludes.txt`). The tests of those crates run on the host, and the clippy of the host lints them.
- `--document-private-items`, so that rustdoc checks the private items too, as the verification of round 24 did.
- CI and `make ci` only. `make lint` and the pre-push hook lint the host only, as they did, and the Windows lint is placed in the same way.

## What I checked

| Check | Result | Files |
| --- | --- | --- |
| The three commands on a fresh target folder, at `787d62bd` (it has the same Rust code as `2c982070`) | exit 0 three times, in 32 s, 45 s and 6 s on 16 cores; no line that starts with `warning:` or `error:` | `cold-run/` |
| One fault for each gate, in a scratch worktree | each gate fails on its own fault and passes the other two (table below) | `controls/` |
| Nine mutations of the places that must stay in step | the new tests kill all nine | `mutation-of-the-gate-tests.txt` |
| actionlint 1.7.12 on the 8 workflow files | exit 0 on all | `actionlint.txt` |
| `make -n ci` | the five lint and doc lines come in the order of the job | `make-n-ci.txt` |
| The sources, read for what rustdoc on Linux sees differently (the first reading; round 26 made a wider one) | 5 links to items behind `cfg(target_os = "macos")`, all on items with the same gate | `linux-doc-read.txt` |
| The targets of the seven crates, and the tests that only a wasm32 build compiles | no bin, no example and no bench (the probe builds as `cdylib`, `aiia-ui` as `cdylib` and `rlib`); five crates have test targets that run on the host (`aiia-types` 2, `aiia-ui` 16, `aiia-ui-core` 55, `aiia-ui-lottie` 4, `aiia-ui-render` 6), and `aiia-ui-web` and the probe have none; no `wasm_bindgen_test`; 0 test items in the sources that only wasm32 compiles; so `--lib` leaves out the test targets, which the clippy of the host lints, and nothing that only wasm32 compiles | `targets-and-tests.txt` |
| Hooks on the staged files, and the whole Python suite on the tree of the commit | hooks pass; 6,456 passed, 3 skipped, 1,342 subtests passed, no warning or error line | the message of commit `2c982070`, and the logs in `evidence/final/product-review26/hooks-and-pytest/` (added in round 26) |

The faults and the exit codes (0 passes, 101 fails):

| Fault, appended to a file of a copy of the tree | Clippy for wasm32 | Rustdoc for the host | Rustdoc for wasm32 |
| --- | --- | --- | --- |
| none | 0 | 0 | 0 |
| a clippy lint in the probe (`let_and_return` and `identity_op`) | 101 | 0 | 0 |
| a broken doc link in the probe | 0 | 0 | 101 |
| a broken doc link in the server crate | 0 | 101 | 0 |

The probe is empty on the host, so the rustdoc of the host does not see a fault in it. The server crate does not build for wasm32, so the wasm32 gates do not see a fault in it. The failures name the fault. The clippy run says `returning the result of a let binding from a block` and `this operation has no effect`, and the rustdoc runs say `unresolved link to NoSuchItemForTheGateControl`.

The nine mutations, and the number of tests that fail for each:

| Mutation | Tests that fail |
| --- | --- |
| The `ci` recipe loses the wasm32 clippy line. | 2 |
| The host `cargo doc` line of the recipe loses `RUSTDOCFLAGS`. | 2 |
| The host doc step of the job loses its `env`. | 1 |
| The wasm32 clippy step of the job loses `--lib`. | 2 |
| The wasm32 clippy step of the job loses one exclude. | 2 |
| The Chinese workflow doc loses the wasm32 clippy command. | 1 |
| The English workflow doc loses the host rustdoc command. | 1 |
| The Chinese release recovery doc forgets rustdoc. | 1 |
| The row of the scripts README forgets the wasm32 rustdoc command. | 1 |

## The Linux question

The new rustdoc step runs on a Linux runner, and I ran it on macOS only. OrbStack is off, and I did not start it. I read the sources to see what rustdoc on Linux would see differently. `linux-doc-read-r25.py.txt` made the first reading. It matched gates of one line that name `target_os` or `windows`, one form of link, and a fixed list of crate names, so it could not carry a word like "only". It found five items behind `cfg(target_os = "macos")`, all in `system.rs`. Five doc lines link to those items, and each of the five sits on an item that has the same gate, so on Linux the link and its target are gone together. The `cfg(unix)` gates are true on both systems. One doc comment links into a crate outside the workspace (`leptos::reactive::owner::Owner`, in the page crate). The wasm32 rustdoc resolves it, and it has no operating system gate. Round 26 made a second reading that covers every `cfg` attribute (`evidence/final/product-review26/README.md`). It found a sixth item and a statement that also differ, and the same five links. This is a reading and not a run.

## What this does not show

- No GitHub runner has run the three steps. The first run after a push is the first run on the runner image, with its own rust-cache.
- The 83 seconds of the three commands (32, 45 and 6) are from a Mac with 16 cores, and a runner has fewer. The comment of the job says so. The timeout of 30 minutes is far above this and the 5 minutes of the cold build of 2026-12-03 added together.
- Clippy for wasm32 lints the libraries only (`--lib`). Today that leaves out the test targets of five crates, which run on the host and which the clippy of the host lints. The seven crates have no bin, no example and no bench, and no test exists for wasm32 only (`targets-and-tests.txt`). A test for wasm32 only that someone adds later would not be linted by this step.
- Rustdoc for the Windows target does not run.
- Two reviewers have read commit `2c982070` since. Round 26 reports it (`evidence/final/product-review26/README.md`).

## Files

- `cold-run/`, `controls/` and `first-tries/`: the logs. The logs of `first-tries/` are the output of commands that I typed by hand in round 24, and no script made them. Each log is a copy of the raw output with blank space taken off the end of every line and of the file, as the hooks of the repository do.
- `mutation-of-the-gate-tests.txt`, `actionlint.txt`, `make-n-ci.txt`, `linux-doc-read.txt` and `targets-and-tests.txt`: the output of the scripts below.
- Scripts, all kept as they ran, in `evidence/final/scripts/`: `gate-cold-r25.sh.txt`, `gate-control-r25.sh.txt`, `mutate-gate-tests-r25.py.txt`, `small-checks-r25.sh.txt`, `linux-doc-read-r25.py.txt`, `targets-r25.py.txt`, `collect-r25.py.txt`, `records-r25.py.txt`, `decide-r25.py.txt`, `audit-r25-edit.py.txt` and `records-fix-r25.py.txt`.
- The decision rows are 272 and 273 of `decisions.tsv`. Row 277 corrects the file count of row 272 and the word "only" of row 273.
