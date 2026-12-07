# Round 24: the review of rounds 21 to 23

The goal of the branch is a pure Rust AI Intervention Agent that behaves as the Python original does. After round 23 two reviewers from two vendors read the answer of round 21, the probe fix of round 22 and the records of rounds 21 to 23. Both would sign off. They made 16 findings. These are 13 problems, all P3 and all true: twelve in records and one in a doc comment of the product. This round fixes them. It also finds out why a rebuild of the same code gives a binary with another sha256.

## What I asked

- GLM 5.3 (Z.ai) and Muse Wonder 1.0 (Meta) read commit `9c720ae3`. Each worked in a worktree at that commit, read only, isolated, without subagents. Both say that they ran nothing.
- DeepSeek and Gemini were not asked. Their jobs of earlier rounds ended at the time limit and gave no final report (rounds 6, 7, 15 and 21), and `evidence/reviews/README.md` has the details.
- Both jobs ended with exit code 0. GLM took 1,416 s (160 tool calls, 82 model calls) and Muse took 656 s (149 tool calls, 54 model calls). The first line of each log names the model: `GLM 5.3 Max` and `Muse Wonder Max`. `review-jobs.txt` has the lines of both jobs, and it compares each stored report with the file of its job: the same bytes.
- The brief had seven questions: the 8 problems of round 21; the doc comments and the System rows of the troubleshooting docs; the probe and the gates; the screen check of round 23; at least ten claims of the records of rounds 21 and 22; the corrections of earlier records; and anything else.
- The reports are `evidence/reviews/round24-glm.md` and `evidence/reviews/round24-muse.md`. Both say Yes. GLM has 7 findings and Muse has 9, all P3.

## What both found true

- The 8 problems of round 21 are closed. Both say so, one by one.
- The comments of `4dbc9a21` are comments only, and they match the sources of `notify-rust` and `mac-notification-sys` that both read. The two System rows say the same in English and in Chinese, and each claim holds against the records.
- The two runs of round 23: Muse checked 16 claims and GLM checked a list of its own against the raw files (times, pids, hashes, row counts). All hold, except the one in problem 12 below.
- The split between the MCP process, which sends the banner, and the Web UI process, which has no desktop channel, is the same in the original. Both read the files of the original for it (`service_manager.py`, `notification_providers.py`, `server_feedback.py` and the route of the self-test).
- No hook, make target or CI job runs rustdoc, and none runs clippy for wasm32. Both looked for a counterexample and found none. Round 25 added both to CI and to `make ci` (`evidence/final/product-review25/README.md`).

## What they found

| # | Found by | What was wrong | What I did |
| --- | --- | --- | --- |
| 1 | Muse R24-01, GLM R24-2 | The index of the raw logs (`evidence/final/README.md`) said that `git diff --name-only 5402a2f0 HEAD -- tools` "is still empty". Since round 22 it prints the file of the probe. | The sentence says "printed nothing until round 21" and points to round 22. |
| 2 | Muse R24-01 | The row of the evidence commits in the audit said the same, in Chinese. | The same change. |
| 3 | GLM R24-3 | The limit of the Firefox paste in the audit said that the same command "stays empty". | It says that the command was empty at that time, and that it lists the probe after round 22. |
| 4 | Muse R24-02, GLM R24-1 | The README of round 19 ended a paragraph with "The 2 in the probe under tools/ stay." Round 22 closed them. The READMEs of rounds 20 and 21 and the audit had a pointer to round 22, and round 19 had none. | A pointer to round 22. |
| 5 | Muse R24-03 | The doc comment of `name_the_macos_sender` said that a change to the line which hands the call to the seam "needs a real banner to check". The records of rounds 20 and 21 name a second way: read the identifier of the main bundle. | Commit `993fd7aa`. The comment says "a real banner, or a read of the main bundle identifier". |
| 6 | Muse R24-04, GLM R24-4 | The headers of the two scripts of round 23 repeat the premise that the round showed wrong: that a new task pushes to Bark only, and that the self-test route sends the banner. The correction of round 23 named only the script of round 18. | The scripts stay as they ran. The README of round 23 has a bullet that names both. |
| 7 | Muse R24-05, GLM R24-5 | The README of round 21 said that each model reads 80,000 to 100,000 tokens at each of its calls. By `review-jobs.txt` it is about 122,000 for GLM and 154,000 for Muse. Only the DeepSeek tries fit (103,000 and 80,000; try 2 has 56,000). | The sentence has the numbers of the file. |
| 8 | Muse R24-05, GLM R24-6 | The README of round 21 said that DeepSeek streamed at about 43 tokens per second. Tries 1 and 3 did (42 and 43). Try 2 shows 220, and it had 3 stalls from the sleep. | The same sentence. |
| 9 | Muse R24-06 | The READMEs of rounds 19, 20 and 21 say "Nobody looked at a banner" and have no pointer to round 23. Each sentence was true in its own round, and GLM did not count it. | A pointer to round 23 in each of the three. |
| 10 | Muse R24-07 | The README of round 22 said that code behind `cfg(target_arch = "wasm32")` is "never read by any of them". CI and `make ci` do build the page for wasm32 (`cargo xtask build-ui`), without `-D warnings`. What no gate does is lint that code or run rustdoc on it. | The sentence says what each gate does. I read the build command in `xtask/src/ui.rs`. It passes no `-D warnings`, and neither `.cargo/config.toml` nor the workflows set RUSTFLAGS. `Cargo.toml` denies two lints (`unsafe_code` and `unused_must_use`), and not warnings in general. |
| 11 | Muse R24-08 | The README of round 21 said that 98 s and 487 s add up to 585 s, "the length of the runs of rounds 19 and 20". Those runs took 581 s and 550 s. | The sentence gives the two numbers. |
| 12 | Muse R24-09 | The README of round 23 said that I read the unified log "within 4 minutes". No kept file had a time to check it against. | `file-times-r23.txt` has the file times of the originals. The extracts were written 200 s and 61 s after the two requests. The README of round 23 cites it. |
| 13 | GLM R24-7 | The README of round 23 said that each frame is compared "with the three frames before it". The script compares each frame with the three frames that it took before the probe started, and keeps the smallest of the three counts. | Three places of the README of round 23 say "baseline frames" now. |

Five of the problems were found by both reviewers (1, 4, 6, 7 and 8), six by Muse alone (2, 5, 9, 10, 11 and 12) and two by GLM alone (3 and 13). No reviewer found a P1 or a P2, and none found a defect in the product.

`records-fix-r24.py.txt` made the edits of the records (15 texts, each found once). `decisions.tsv` row 265 says "No frame before the line of the daemon differs from the frames before it". The row stays as it was written, and row 270 says that it means the baseline frames.

## The change of product source (commit `993fd7aa`)

- One doc line of `crates/ai-intervention-agent/src/notify/providers/system.rs` changes. The file has 240 lines before and after, so no line moves.
- The short verification has 15 stages (`round24/`, `final-rerun24.sh.txt`). All have exit code 0, and the run took 2 min 29 s.

| Check | Result | Files |
| --- | --- | --- |
| Files outside `docs/` since `4dbc9a21`, the last full verification | 2: `system.rs` and the probe. Product source, lock files, xtask, packaging, contract and the toolchain file: 1 (`system.rs`). Under `tools/` since `5402a2f0`: 1 (the probe). | `round24/Q00b-since-round-21.txt`, `round24/Q00c-product-since-round-21.txt` |
| Files changed since `9c720ae3`, the commit that the reviewers read | 1 (`system.rs`) | `round24/Q00d-since-the-reviewed-commit.txt` |
| Only comment lines of `system.rs` differ from `9c720ae3`, from `f6009d8b` and from `4dbc9a21` | 171 and 171 lines that are not comment lines, each time. The file had 240, 233 and 240 lines, and has 240. | `round24/Q00e-comment-only.txt` |
| format; clippy for the whole workspace and all targets, warnings denied; rustdoc, warnings denied, private items, no `--exclude` | exit 0, no warning | `round24/Q03-fmt.txt`, `round24/Q04-clippy.txt`, `round24/Q04b-rustdoc-host.txt` |
| the three page files of the build | the same sha256 as in round 21 | `round24/Q05d-page-hashes.txt` |
| five test programs that touch the desktop channel | 39 tests passed (24, 7, 4, 1 and 3) | `round24/Q06-system-tests.txt` |
| scan of the logs for warning and error lines | none | `round24/Q21-warning-scan.txt` |
| `main`, and the tree after the stages | `main` untouched with the same 83 paths; the tree was clean | `round24/Q01-main-untouched.txt`, `round24/Q22-state-after.txt` |
| the release binary | the sha256 is not the one of round 21 | the next section |

Not run again, and why: the other tests of the workspace, the contract check, the MCP check, the end-to-end run, the wheel, the browser scripts, the wasm32 lints and the Python suite. A comment is not code, and the next section shows that the compiled code is the same. The Python suite and the hooks ran on the staged tree of the records commit, and the message of that commit has the numbers.

## The release binary has another sha256

Stage Q05 builds the release binary the way that round 21 did (`cargo xtask build`) and compares its sha256 with the build of round 21. I wrote the header of the script, and the stage, in the belief that the file would be the same, byte for byte, because the doc line moves no line. The stage says DIFFERENT (`round24/Q05-build.txt`): `fdb1f2b8` against `4905676f`, and the same size, 20,378,832 bytes. My belief was wrong. The stage log stays as it ran.

To find out why, I took the old binary from the wheel that the verification of round 21 built. It has the sha256 that `round21/Q05-build.txt` recorded (`old-binary-from-wheel.txt`). I needed it because the rebuild had replaced the file in the target folder. `binary-compare-r24.py.txt` then compared the two files byte by byte. The result is in `binary-compare.txt`: 120 bytes differ, in 13 ranges.

| Ranges | Bytes | What they are |
| --- | --- | --- |
| 1 | 16 | `LC_UUID`, the identifier of the build in the Mach-O header. |
| 10 | 40 | The times of 10 page files that the binary embeds. rust-embed keeps two times for each file, the last change and the creation. The script finds the same second in both, 16 bytes apart, in all ten places, and the two low bytes of each differ. In the build of round 21 the times are 16:33:17 to 16:33:25, and now they are 19:29:30 to 19:29:35. |
| 2 | 64 | Two hashes of the code signature: the hash of page 0 of the file, which holds the identifier, and the hash of page 4,819, which holds the ten times. I computed both again, and they equal the new signature. |

The slots of the signature that differ are exactly the slots of the two pages that hold a difference. No byte of code differs, and no byte of the content of the page files differs.

Why the times change: `cargo xtask build` writes the files of the page again each time, with the same content and a new time. The server sends that time as `Last-Modified`, and it mixes the time with the size and a checksum of the path into the ETag, as the original does (`crates/ai-intervention-agent/src/assets/serve.rs`). So the sha256 of a release binary names one build, and not one source tree.

What this changes in the records: nothing that was true. Rounds 21 and 23 name `4905676f` for the file that they ran, and that is still true. The file in the target folder is `fdb1f2b8` now (a copy is outside the tree), and the next build will give a third sha256. I did not change the build. A constant time would weaken the ETag and `Last-Modified`, and I did not look at what that does to conditional requests.

## What the reviewers said that is not a finding

- GLM: the sentence "A user who decided before is not asked" (the doc comment and the System rows) has a record only for the allowed case. GLM did not count it as a defect. I did not change the sentence, and I did not test a Terminal that is denied. It is in the list below.
- Muse read no image, and GLM could not look at `banner.png`. Both checked the picture through the hash lists and the timelines. So nobody but me has seen it.

## What this round does not show

- Nobody but me has read `993fd7aa` and the records of this round. The commit is one doc line, and the compiled code is the same by the comparison above.
- Only 5 test programs ran for this change (39 tests). The whole workspace did not run again.
- A Terminal that is denied, and the permission prompt of a first banner on a Mac that has not decided (round 23 did not repeat it).
- The same limits as before: one Mac (macOS 27.2.1 on arm64), two runs for the screen, no click, no long text, no sound, Linux and Windows not run again, the two mutations that survive (J, the call that sends, and L, the line that hands the call to the seam), and no report from DeepSeek in round 21.
- Every review so far has found wording problems in the records that the round before had added. The last two found nothing worse than P3. Another round will probably find a few more.

## Files

- `review-jobs.txt`: the job files of the two reviews (first line and done line of the log, exit code, size and sha256 of each report, and the comparison with the copy in the tree).
- `file-times-r23.txt`: the file times of the outputs of round 23.
- `old-binary-from-wheel.txt`, `binary-compare.txt`: the old binary and the comparison of the two binaries.
- `round24/`: the 15 stages of the short verification and `summary.txt`. `Q05d-now.txt` is the side file of stage Q05d.
- The decision rows are 267 to 271 of `decisions.tsv`: the review, the fix, the verification, the correction of the frame comparison, and the finding about the binary.
- Scripts, all kept as they ran, in `evidence/final/scripts/`: `make-brief-r24.py.txt` (the brief and the two jobs), `review-jobs-r21.py.txt` (run again for these jobs), `final-rerun24.sh.txt`, `old-binary-r24.sh.txt`, `binary-compare-r24.py.txt`, `file-times-r24.py.txt`, `records-fix-r24.py.txt`, `records-r24.py.txt`, `decide-r24.py.txt` and `audit-r24-edit.py.txt`.
