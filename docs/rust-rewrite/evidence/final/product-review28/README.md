# Round 28: the final check on a new day, a cold build, and the browser smoke on this build

The goal of the branch is a pure Rust AI Intervention Agent that behaves as the Python original does, and whose code and test output show no warning. This round changes no product file. It checks the branch at `579b9547` once more, one day after round 27, before the branch goes to the owner for sign-off. The advisory database changes every day (row 283 of `decisions.tsv`), so the full verification of round 27 does not cover today. This round runs every stage again with a fresh pull of the database, builds the page and the release binary from a clean clone in other folders, and runs the browser smoke in three engines on the binary that the full verification tested. Two reviewers from two other vendors then read the changes and the records that nobody but me had read (the last section).

## What changed since round 27

Two commits: `b189878f` (the daily audit workflow, one line in each contributor guide, the security page, two Python tests) and `579b9547` (the records of round 27). No file in `crates`, `src`, `contract`, `xtask`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `packaging` or `tools` differs from `40812485`, the commit that round 27 verified (`round28/Q00b-product-since-round-27.txt`: 0 files). Five files outside `docs/` differ (`round28/Q00c-nondocs-since-round-27.txt`), and `b189878f` is the only commit with workflow, guide or test changes.

## The full verification of `579b9547`

`evidence/final/scripts/final-rerun28.sh.txt` is the script of round 27 with these changes. The Q00 stages compare with round 27 (three stages, Q00 to Q00c, where round 27 had five). Q05d compares the three page hashes with those of round 27 and ends with a verdict line (the same stage of round 27 ended with the last line of the file of round 24, and `product-review27/README.md` says so). Q11 prints the date after it pulls the advisory database. Q11b is new: the yanked check against the live index of crates.io, which round 27 ran by hand as a separate script. The paths and the names of the output folders say round 28. It has 31 stages, and it ran from 01:34 to 01:56 local time on 2026-12-08, 22 minutes. Thirty stages exit 0 the first time. Stage Q10c exits 1, and the notes below say why. All numbers are in `evidence/final/round28/`.

| Stage | Result |
| --- | --- |
| Q00 to Q02 | The state; the diffs against round 27 (0 product files, 5 files outside `docs/`); `main` untouched (`084c664f`, 83 changed paths, the patch of the text files and 8 of 8 untracked sources equal the packed copies); no Python file under `src` and `crates` |
| Q03 to Q04d | `cargo fmt --check`, clippy for the host and for wasm32, rustdoc for the host and for wasm32, warnings denied. All exit 0. Q04b and Q04d took 0 s because the target folder was warm; the cold build below runs the three gates again from nothing. |
| Q05 to Q05d | `cargo xtask build` (140 s), the Lottie scan, the size gate (418,803 of 430,000 bytes, brotli), the page hashes |
| Q06 | `cargo test --workspace --no-fail-fast`: 411 result lines, 4,420 passed, 0 failed, 0 ignored (528 s). The same counts as in rounds 21 and 27. |
| Q07 to Q10c | Contract replay 284 of 284 on the release binary; coverage 0 of 60 routes without a scenario; `mcp-verify --slow` 122 of 122 on the release binary; the end-to-end stories 13 of 13; the Python SDK client; the Bark key matrix (first try failed, see below) |
| Q11, Q11b | `cargo audit` with the database of today: exit 0. The control on the lock of `21960f85`: exit 1, with the two `serde_json` advisories. The yanked check against the index of crates.io (151 s): ok 442, yanked 0, checksum differs 0, not in the index 0, fetch failed 0. |
| Q12 | The macOS wheel (maturin 1.16.0, `--locked`) and its smoke test: every check holds |
| Q14 to Q17 | The cutover tools, the CI tools (0 failed commands), the whole Python suite (6,468 passed, 3 skipped, 1,342 subtests passed), all hooks |
| Q20 to Q22 | The audit links (1,421 tokens, 0 problems), the warning scan (two lines, both in the failed first try of Q10c), the tree clean |

Notes on the stages.

- **Q10c failed the first time, and the cause is the test bench.** The matrix starts the Python original (the oracle) next to the Rust program. `pair.py` takes the interpreter of the oracle from `AIIA_ORACLE_PYTHON`, and without it from a virtual environment under `/private/tmp` (`aiia-venv-cutover-ci`). That environment cannot import `flask` now (`round28/Q10c-bark-key-matrix.txt` ends in `ModuleNotFoundError: No module named 'flask'`). `pair.py` starts the Rust server first and the oracle second; the Rust server started, the oracle ended at its start, and the matrix stopped before it sent a request. The package folder of flask is still there, but the file that makes it a package and most of the other files are gone (two files and three folders are left); every folder under it has the modification time 2026-12-08 00:01:42. The environment lost files at that moment. I did not look for the cause, and a clean-up of `/private/tmp` is my guess. Round 27 ran the same line and it passed. I ran the stage again by hand with `AIIA_ORACLE_PYTHON` set to the interpreter of the worktree (it has `flask`, and the contract tools use it): exit 0 after 11 s, and the last line says that the Rust program writes 0 secrets that the oracle does not write (`round28/Q10c2-bark-key-matrix-rerun.txt`). I did not run all 31 stages again for this, and I did not edit the script or the summary. The failed log stays in the evidence, and its two `Traceback` lines are the only matches of the warning scan (Q21).
- **The end-to-end stories (Q10) run on the debug binary.** `cargo xtask e2e` builds with `cargo build` and starts the debug binary of the target folder. The release binary is the one that the contract replay (Q07), the slow MCP replay (Q09), the wheel smoke test (Q12) and the browser smoke below start.
- **Q05d is a real comparison this time.** Its last line is `verdict: the three page files have the same sha256 as in round 27`, and the three hashes above it are those of `product-review27/README.md` (`0b84f4ac…` for `app_bg.wasm`, `ee17081b…` for the script of the page, `a63f8b6e…` for `boot.js`).
- **Q11 has a fresh database.** The clone of the RustSec database was at head `3fb8d8a3c` (committed 2026-12-07T14:59:19+01:00, 1,627 advisories; round 27 had 1,626 at `a34fddc1b`). The pull said "Already up to date". After the run, at 18:23:10Z (33 minutes after the audit), `git ls-remote https://github.com/RustSec/advisory-db.git HEAD` still returns `3fb8d8a3c…` (`advisory-db/db-remote-head.txt`), so the database that the audit used was the current one. `cargo audit` runs with `--no-fetch --no-yanked`, and Q11b is what looks at yanked releases.
- **Q12 packs the binary that was tested.** The binary in the wheel has the same sha256 as the release binary of Q05 (`ced9d3e8…`), and the CycloneDX file of the wheel names `serde_json` 1.0.157 (306 components, `axum` 0.8.9, `syn` 2.0.119 and 3.0.10). The strings of the release binary name 20 paths of `serde_json-1.0.157` and none of 1.0.154, and the page names 11 and none of 1.0.154 (`shipped-bytes/`).

## The cold build

The full verification ran in a worktree with a warm target folder and a page folder that the build had filled before. A file that is needed and not tracked would hide there. `evidence/final/scripts/cold-r28.sh.txt` clones the repository at its head into a new folder (committed files only), builds there into an empty target folder, and runs the three gates for wasm32 and rustdoc from nothing. `evidence/final/scripts/cold-r28b.sh.txt` runs more checks on that build and builds again in a second clone. Every stage exits 0, and no log has a warning or error line (`cold-build/`).

| Stage | Result |
| --- | --- |
| C0 to C1 | The clone has the head `579b9547`, 0 changed paths, and an empty page folder |
| C2 | `cargo xtask build` into an empty target folder: exit 0, 293 s (cargo itself 3 min 23 s) |
| C3, C4 | The three page files have the same sha256 as in the full verification, and the size gate passes (418,803 bytes) |
| C6 to C8 | Clippy for wasm32 (47 s), rustdoc for the host (88 s) and for wasm32 (7 s), warnings denied: all exit 0 |
| C9, C10 | The clone and the worktree are clean after the stages, and no log has a warning or error line |
| D1a, D1b | The contract replay (284 of 284) and the slow MCP replay (122 of 122) on the binary of the cold build |
| D2, D3 | A second clone in a path as long as the path of the worktree (58 characters), a build with the target folder of the first clone: exit 0, 223 s, and the same three page hashes |

So the commit alone builds the page and the binary from nothing, and the page is the same in three folders (the worktree, the first clone, the second clone).

## One binary for every stage, and the same file in the wheel

Every stage of the full verification that starts the release binary ran on one file, sha256 `ced9d3e8…`. Stage Q05 printed that sha256 at 01:37 (`round28/Q05-build.txt`). Stage Q12 builds the wheel with maturin, and maturin compiled 15 crates again, the product crate among them, and wrote the file again at 01:54 (`round28/Q12-wheel-macos-arm64.txt`). The file after Q12 has the same sha256, and so does the binary inside the wheel (`shipped-bytes/3-wheel.txt`). Q07, Q09, Q10, Q10b and Q10c ran between the two builds, Q12, Q10c2 and the browser smoke after the second. The same folder, the same page files and the same compiler gave the same bytes with two different commands, so nothing here ran on a different binary than the one that ships in the wheel.

## The release binary in other folders

The three page files are byte for byte the same in every build of this round (the worktree, both clones, the two builds into empty target folders) and in round 27. The release binary is not. Its size is 20,378,832 bytes in every build, and its sha256 changes with the folder of the sources and does not change with the folder of the build output.

| Build | Source folder | Target folder | sha256 of the release binary |
| --- | --- | --- | --- |
| round 27 | the worktree | `/private/tmp/aiia-target-lead-1100` | `8af5321b…` |
| A, the full verification | the worktree (58 characters) | `/private/tmp/aiia-target-lead-1100` (34) | `ced9d3e8…` |
| X | the worktree | `/private/tmp/aiia-target-xpt-28000` (34), new and empty | `16c57cac…` |
| B, the cold build | `/private/tmp/aiia-cold-r28` (26), a clone | `/private/tmp/aiia-target-cold-r28` (33), new and empty | `477ba33e…` |
| B2 | `/private/tmp/aiia-cold-r28b-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx` (58), a second clone | the target folder of B | `bf7de810…` |
| Y | the second clone (58) | `/private/tmp/aiia-target-ypt-28000` (34), new and empty | `0cb5bc12…` |

The scripts are `cold-r28.sh.txt` and `cold-r28b.sh.txt` (B and B2), `reproduce-r28.sh.txt` (X) and `reproduce-r28b.sh.txt` (Y). I compared the files with `binary-compare-r24.py.txt` (it knows three groups of differing bytes: the build identifier, the times of the embedded files and the hashes in the code signature), `sections-compare-r28.py.txt` (it places each differing byte in a section of the Mach-O file), `decode-times-r28.py.txt` (it reads differing places as embedded file times) and `text-diff-r28.py.txt` (it classifies the instruction words that differ).

| Pair | What differs between the two builds | Bytes that differ | Where |
| --- | --- | --- | --- |
| A and X | the target folder (new and empty, 34 characters in both) | 139 | `fresh-target-build/E3-compare-A-X.txt` |
| B2 and Y | the target folder (new and empty; 33 and 34 characters) | 140 | `fresh-target-build-2/F4-compare-B2-Y.txt` |
| A and Y, A and B2 | the source folder (58 characters in each, other characters) | 84,156 and 84,136 (0.41%) | `fresh-target-build-2/F3-compare-A-Y.txt`, `cold-build-2/D4-binary-compare-same-length-path.txt`, `cold-build-2/sections-A-vs-B2.txt` |
| A and B | the source folder (the path of the product crate has 87 and 55 characters) | 7,812,268 (38%) | `cold-build/C5-binary-compare.txt`, `cold-build-2/sections-A-vs-B.txt` |

- **The target folder does not matter.** The 139 bytes of A and X are 15 bytes of the build identifier (`LC_UUID`), 64 bytes in two hashes of the code signature and 60 bytes in the ten embedded file times. Each `cargo xtask build` writes the page files again, with the same content and a new time, and the binary embeds the times (`fresh-target-build/decode-times-A-vs-X.txt` reads all ten places: A holds 17:35:13 to 17:35:19 UTC, X 19:13:38 to 19:13:44). The 140 bytes of B2 and Y are the same three groups (`fresh-target-build-2/`). These are the three groups that round 24 found. The code and the data are the same in every other byte of the file. `binary-compare-r24.py.txt` calls the 60 bytes unexplained, because it looks for two differing bytes in each time, and here three differ.
- **One source folder gives one binary.** A is the Q05 build, and Q12 built it again with maturin in the same folder and the same target folder with the same result. X was built from an empty target folder and differs in the 139 bytes above and in nothing else. So a build is reproducible in one source folder, from a warm target folder and from an empty one.
- **The source folder changes the binary.** With a path of another length (A and B), 7,812,268 bytes differ: 7,600,244 in `__TEXT,__const` (84% of the section), 122,856 in `__LINKEDIT`, 72,656 in `__text`, 16,357 in `__DATA_CONST,__const`. The printable strings of A and B differ in one line, the absolute path of the product crate (`/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/crates/ai-intervention-agent` against `/private/tmp/aiia-cold-r28/crates/ai-intervention-agent`; the file holds it once, between two other strings), and the two dumps of strings differ by 32 bytes in size, the difference of the two lengths. My reading is that everything behind the path moves by 32 bytes. I did not check that every byte is explained that way.
- **A path of the same length still changes 0.41% of the file.** The strings of A and B2 differ in the same one line, the characters of the path, and no length changes, so nothing is shifted. 84,136 bytes differ (A and Y, 84,156 in the same places): `__text` 52,321 (0.6% of the section), `__LINKEDIT` 21,868 (3,320 of them are hashes in the signature), `__TEXT,__const` 7,753, `__DATA_CONST,__const` 2,040 (2,060 for Y) and 154 in the other sections. The three groups explain 3,376 of them (16 + 3,320 + 40), and I cannot explain the rest. `cold-build-2/text-diff-A-vs-B2.txt` reads the code: 15,430 of 2,247,853 instruction words differ, and most of them are address operands (`adrp`, `add`) and branch offsets that move by a few words. Of the 251 branches that stay branches, 109 move by 2 words, and the first differing `bl` is `9403bca3` against `9403bca1`. That looks like a different layout of the code. It does not say why the layout depends on the path, and I did not look for the cause.
- **The cold binary does what the contract says.** B passes the contract replay (284 of 284) and the slow MCP replay (122 of 122) (`cold-build-2/D1a-contract-verify-cold-binary.txt`, `D1b-mcp-verify-slow-cold-binary.txt`). I did not run the end-to-end stories, the wheel smoke test or the browser smoke on B, B2, X or Y.

What it means. The sha256 of a release binary names one build in one source folder. Round 24 said that it does not name a source tree, because of the times of the embedded files. This round adds the folder. A binary that CI builds in another folder is not expected to have the sha256 of the one built here, and the same is true of a binary that another developer builds in another folder. The page does not have this problem. I did not change the build and I did not try `--remap-path-prefix` or another option. Whether to look for the cause is a decision for the owner (item 17 of the list in `audit.md`).

## The browser smoke on this build

`evidence/final/scripts/browser-r28.sh.txt` is the script of round 27 (`browser-r27.sh.txt`) with the paths of this round. It runs the seven browser scripts (`s1_foundation`, `s1b_server`, `s2_live`, `s4_submit`, `s5_composer`, `s10_theme`, `s11_story`) in Chromium, WebKit and Firefox, one engine after the other, against the release binary `ced9d3e8…` at commit `579b9547`. It started at 02:14:32 and ended at 03:10:48. The header (`browser-smoke/header.txt`) holds the three page hashes, wasm-opt 134 and the sha256 of the binary, and says that the tree had 0 changed paths before and after (`progress.txt`: 0 expected).

| Engine | Scripts | Checks | Time | Round 27 |
| --- | --- | --- | --- | --- |
| Chromium | 7 of 7 | 1,005 | 1,109 s | 7 of 7, 1,005 checks |
| WebKit | 7 of 7 | 996 | 1,143 s | 6 of 7, `s10_theme` 176 of 178 |
| Firefox | 7 of 7 | 996 | 1,124 s | 7 of 7, 996 checks |

The checks of each script are the numbers of round 27: 67, 85, 45, 168 (164 in WebKit and Firefox), 385 (380), 178 and 77. The check K-02 of every script reports 0 errors, 0 warnings and 0 page errors that no check allowed, in all 21 runs (7 scripts, 3 engines). The number of console lines that a check allows differs from round 27 in a few places (`s10_theme` in Chromium 30 against 12, in WebKit 23 against 11; `s2_live` in WebKit 78 against 80; `s11_story` in Firefox 9 against 8), and those lines are counted, not hidden.

WebKit `s10_theme` passed 178 of 178 this time. In round 27 it failed two I-04 checks, because the frame sampler saw 10.2 to 11.4 changes per second instead of 12.0 while the Mac was busy, and it passed three times when it ran alone. I do not know why it passed in this run. The check depends on the load, a pass in one run does not change that, and I did nothing to the check or to the page.

## What this does not show

- The two workflows `rustsec-audit.yml` and `release.yml` have never run on GitHub. A scheduled run starts only after the branch is merged into `main`.
- No Linux run and no Windows run was made for this commit. OrbStack is off and stays off, and the Mac has no mingw compiler for the TLS crate.
- The end-to-end stories ran on the debug binary only. The release binary is covered by the contract replay, the slow MCP replay, the wheel smoke test and the browser smoke.
- The release binary of the worktree and the release binaries of the clones are not the same file. The contract replay and the slow MCP replay pass on both kinds. The end-to-end stories, the wheel smoke test and the browser smoke ran on A only.
- Binaryen is version 134 here and 133 in the workflows, so the page that CI builds probably differs in bytes from the page here.
- A database is a statement about one day. The result of `cargo audit` today says nothing about tomorrow.
- No other model has read this commit when I write these lines. The review by GLM 5.3 and Muse Wonder 1.0 follows, and its reports go in the next commit. Gemini 3.1 Pro and DeepSeek V4.1 Flash are not asked: their runs timed out or returned partial files in rounds 6, 7, 14 and 15. What I fix after the review is read by nobody else.

## Process notes

- An early attempt to start a long script with `nohup … &` inside a background shell failed: the child ended when the command that started it returned. I do not keep a log of it. The full verification, both cold-build scripts, the browser smoke and the build of the third comparison all ran as the foreground command of a background shell.
- The full verification, the cold builds and the browser smoke ran with nothing else started by me, except one mistake. During the WebKit run, at about 02:34 (it had started at 02:33:01), I started a `find` over `/private/tmp` to look for old wheel files, saw that it was scanning the build folders, and killed it after less than a minute. The WebKit scripts that ran at that time (`s1_foundation` and `s1b_server`) passed. Every other command during the smoke read a log or a draft.
- The two clones, the three target folders (the largest is 3.5 GB), the unpacked wheels and the copies of the five binaries stay in `/private/tmp` while the review runs. I move them to `~/.Trash` afterwards, and the commit that records the review says what was moved.

## Files

- `docs/rust-rewrite/evidence/final/round28/`: the 31 stages of the full verification (`Q00` to `Q22`), `summary.txt`, `control-cargo-audit-before.txt` (the lock from before round 27, which must fail) and `Q10c2-bark-key-matrix-rerun.txt` (the rerun by hand).
- `cold-build/`: stages `C0` to `C10` and `summary.txt` of `cold-r28.sh.txt` (a clean clone, an empty target folder, the page build, the gates, the comparison of the binary with A).
- `cold-build-2/`: stages `D0` to `D6` and `summary.txt` of `cold-r28b.sh.txt` (the replays on the cold binary, a second clone with a path of the same length), the section tables `sections-A-vs-B.txt`, `sections-A-vs-B2.txt` and `sections-B-vs-B2.txt`, and `text-diff-A-vs-B2.txt`.
- `fresh-target-build/` and `fresh-target-build-2/`: stages `E0` to `E4` of `reproduce-r28.sh.txt` and `F0` to `F5` of `reproduce-r28b.sh.txt`, with `decode-times-A-vs-X.txt` and `decode-times-B2-vs-Y.txt`.
- `shipped-bytes/`: the versions of `serde_json` in the release binary, in the page and in the wheel. `advisory-db/db-remote-head.txt`: the head of the advisory database on GitHub, asked after the audit.
- `browser-smoke/`: `header.txt`, `progress.txt`, the three summaries, and the log of every script in each engine.
- `docs/rust-rewrite/evidence/final/scripts/`: `final-rerun28.sh.txt`, `cold-r28.sh.txt`, `cold-r28b.sh.txt`, `reproduce-r28.sh.txt`, `reproduce-r28b.sh.txt`, `browser-r28.sh.txt`, `sections-compare-r28.py.txt`, `decode-times-r28.py.txt`, `text-diff-r28.py.txt`, `collect-r28.py.txt`, `decide-r28.py.txt` (it wrote the rows of the decision log) and `audit-r28-edit.py.txt` (it wrote the paragraph and item 17 of the audit). A script whose first line was a shebang has it as a comment (`# original first line: …`).
- `docs/rust-rewrite/decisions.tsv`: the rows 284 to 290.
