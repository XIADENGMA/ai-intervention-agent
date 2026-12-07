# Round 22: the last two rustdoc warnings

The goal of the branch is a pure Rust AI Intervention Agent that behaves as the Python original does. The owner asked that code and test results show no warning and no error. After round 21 one documented command still printed warnings: `cargo doc --workspace`. This round closes them. It changes two doc lines in one file, and it shows that the compiled output does not change.

## What was left

- At `69786a66`, `cargo doc -p aiia-lottie-probe --no-deps --document-private-items` prints 2 warnings (`rustdoc-probe-host-at-69786a66.txt`). Both are in the module doc of `tools/lottie-parity/probe/src/lib.rs`. The links to `Probe` (line 4) and `Mounted` (line 5) have no item to point at. On the host the crate is empty (`#![cfg(target_arch = "wasm32")]`), so rustdoc sees neither name.
- Rounds 20 and 21 left the two warnings on purpose. The reason was "nothing under `tools/` changes", and stage Q04b ran with `--exclude aiia-lottie-probe`.
- I changed my mind for two reasons. The owner asked for no warning, and that outranks a rule that I made. And the rule has a purpose that this file does not touch: it keeps the 51 logs of the browser scripts valid. No file under `tools/` outside `tools/lottie-parity/` names the probe or the parity tool, and only the parity tool builds the probe for the one target where it has code.

## The change (commit `f64096c5`)

- Two doc lines of one file: the two links become code spans. The file has 126 lines before and after, and no line moves.
- Stage Q00e removes every line that starts with `//` from the file at `69786a66` and at `f64096c5` and compares the rest: 97 lines and 97 lines, the same.

## What I checked

| Check | Before (`69786a66`) | After (`f64096c5`) | Files |
| --- | --- | --- | --- |
| rustdoc of the probe on the host | 2 warnings | none | `rustdoc-probe-host-at-69786a66.txt`, `rustdoc-workspace-host-before-commit.txt` |
| rustdoc of the whole workspace on the host, warnings denied, private items included, no `--exclude` | not run | exit 0 | `rustdoc-workspace-host-before-commit.txt`, `Q04b-rustdoc-host.txt` |
| the raw module that the parity tool builds (`cargo build -p aiia-lottie-probe --target wasm32-unknown-unknown --profile release-wasm`) | sha256 `8162b1512b98c7f330410433c137a35ed95d84eafa3b5a196914bd97941ccb50`, 991,534 bytes | the same sha256 and size | `probe-wasm-before-at-69786a66.txt`, `probe-wasm-after-before-commit.txt`, `Q05e-probe-wasm.txt` |
| clippy for wasm32, four crates, warnings denied | exit 0 | exit 0 | `wasm32-clippy-at-69786a66.txt`, `clippy-wasm32-before-commit.txt`, `Q04d-clippy-wasm32.txt` |
| rustdoc for wasm32, four crates, warnings denied, private items included | exit 0, no warning | exit 0 | `wasm32-doc-at-69786a66.txt`, `rustdoc-wasm32-before-commit.txt`, `Q04c-rustdoc-wasm32.txt` |
| clippy for the host, whole workspace, all targets, warnings denied | exit 0 in round 21 | exit 0 | `Q04-clippy.txt` |
| format | exit 0 in round 21 | exit 0 | `Q03-fmt.txt`, `hooks-of-commit-f64096c5.txt` |

The raw module is the file that `tools/lottie-parity/run.mjs` builds first. The tool then runs wasm-bindgen on it. Both builds ran in the same worktree path, so a path inside the module cannot differ. The build before the edit compiled `aiia-ui-lottie` and the probe (16 s). The build after the edit compiled the probe (2 s). The module has the same hash, so the edit changed nothing that the parity runs measure.

## The wasm32 code that no host gate reads

The hooks and `make lint` lint the host. CI and `make ci` lint the host and the Windows target. None of them runs rustdoc, and none of them runs clippy for `wasm32-unknown-unknown`. CI and `make ci` do build the page for wasm32 (`cargo xtask build-ui`), but without `-D warnings`, so a warning in that code prints and fails nothing. None of them builds the probe. So no gate lints or documents the code behind `cfg(target_arch = "wasm32")`: the module `web` of `aiia-ui-lottie`, parts of `aiia-ui`, and the whole probe. So I ran clippy with warnings denied, and rustdoc, for `wasm32-unknown-unknown` on the four crates that have such code (`aiia-ui`, `aiia-ui-web`, `aiia-ui-lottie` and `aiia-lottie-probe`) at `69786a66`, before the edit. Both are clean (`wasm32-clippy-at-69786a66.txt`, `wasm32-doc-at-69786a66.txt`). The probe was the only place with a warning.

No gate runs these two commands. This round does not add one: a change to the CI jobs needs its own review. Round 25 added them to CI and to `make ci` (`evidence/final/product-review25/README.md`).

## Why this verification is short

The last full verification (29 stages) is on `4dbc9a21`. Since then one commit changed only docs (`69786a66`, 64 files) and one changed the probe (`f64096c5`). Stages Q00b and Q00c show it: 1 file outside `docs/`, and 0 files in product source, lock files, xtask, packaging, contract and the toolchain file.

The short verification has 14 stages (`round22/`, `final-rerun22.sh.txt`). All have exit code 0, and the run took 15 s. The scan of the logs for warning and error lines (Q21) finds none. Stage Q01 finds `main` on `084c664f` with the same 83 changed paths.

Not run again, and why: the tests of the workspace, the contract check, the MCP check, the end-to-end run, the wheel, the browser scripts and the build of the page. None of them builds the probe for wasm32, and on the host the crate is empty. The Python suite and the hooks ran on the staged tree of the records commit, and the message of that commit has the numbers.

## The tree of the records of round 21

The whole Python suite ran on the staged tree that became `69786a66`: 6,444 passed, 3 skipped, 1,342 subtests passed, and the log has no warning or error line (`pytest-whole-at-69786a66-tree.txt`). The hooks passed on the same staged files (`precommit-at-69786a66-tree.txt`). I ran both a second time after I added one sentence to the tail list of the audit, so the two logs are of the final staged tree.

## What this round does not show

- Nobody but me has read `f64096c5`. It is two doc lines, and the compiled module is byte for byte the same. I did not ask a reviewer.
- The parity tool itself (`tools/lottie-parity/run.mjs`) did not run. Its input from the probe is the module, and the module is the same.
- The logs of stages Q04b, Q04c, Q04d and Q05e on the committed tree are replays. Cargo found the artifacts of the runs before the commit fresh, because the files are the same, and printed `Finished` only. The runs that compiled are `rustdoc-workspace-host-before-commit.txt`, `rustdoc-wasm32-before-commit.txt`, `clippy-wasm32-before-commit.txt` and `probe-wasm-after-before-commit.txt` (which has `Compiling aiia-lottie-probe`). Stage Q04 checked the probe again on the committed tree.
- Only macOS 27.2.1 on arm64. The Linux container and the Windows target did not run again.

## Corrections of earlier records

- `product-review20/README.md` and `product-review21/README.md` say that the two warnings stay "because nothing under `tools/` changes". Each now says that round 22 closed them.
- The audit paragraph of round 20 says the same, and it has the same pointer.
- `git diff --name-only 5402a2f0 HEAD -- tools` prints one file now, the file of the probe. Before this round it printed nothing. The scripts of the browser logs did not change (stage Q00c).

## Files

- `rustdoc-probe-host-at-69786a66.txt`: the two warnings.
- `wasm32-clippy-at-69786a66.txt`, `wasm32-doc-at-69786a66.txt`, `wasm32-lint-summary-at-69786a66.txt`: clippy and rustdoc for wasm32 before the edit, with the time of each run.
- `probe-wasm-before-at-69786a66.txt`, `probe-wasm-after-before-commit.txt`: the two builds of the raw module, with the sha256 of the source file and of the module.
- `rustdoc-workspace-host-before-commit.txt`, `rustdoc-wasm32-before-commit.txt`, `clippy-wasm32-before-commit.txt`: the three runs after the edit, before the commit.
- `hooks-of-commit-f64096c5.txt`: the hooks of the commit.
- `pytest-whole-at-69786a66-tree.txt`, `precommit-at-69786a66-tree.txt`: the whole Python suite and the hooks on the staged tree that became the records commit of round 21.
- `round22/`: the 14 stages of the short verification, `Q05e-build.txt` (the build inside stage Q05e) and `summary.txt`.
- Scripts, all kept as they ran, in `evidence/final/scripts/`: `final-rerun22.sh.txt`, `probe-wasm-hash.sh.txt`, `probe-after.sh.txt`, `wasm-lint-probe.sh.txt`, `records-r22.py.txt`, `decide-r22.py.txt` and `audit-r22-edit.py.txt`.
