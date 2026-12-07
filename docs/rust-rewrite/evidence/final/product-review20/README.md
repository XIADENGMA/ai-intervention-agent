# Round 20: the review of round 19, and what it changed

The goal of this branch is a Rust program that does what the Python program does, for the user and for the clients. Round 19 put a lock on the fix of round 18, so that a test notices if someone removes the call that names the sender of the macOS banner. This round asks two reviewers from other vendors whether the lock holds. It holds less than I wrote. They also found sentences in my records that said more than the evidence. This round closes what a test can close, corrects the records, and says what stays open.

## The two reviews

Both reviewers read commit `7667138e` in a worktree of their own. The jobs were read only and isolated, ran without subagents and without Max Mode, and ran nothing: no build, no test, no probe. The first line of each job log names the model. `make-brief-r19.py.txt` made the brief.

| Reviewer | Vendor | Run time | Verdict | Findings | Report |
| --- | --- | --- | --- | --- | --- |
| GLM 5.3 Max | Z.ai | 1,539 s | Yes, would sign off | 8, all P3 | `evidence/reviews/round19-glm.md` |
| Muse Wonder Max | Meta | 651 s | No, with two conditions | 10 (2 P2, 8 P3) | `evidence/reviews/round19-muse.md` |

Neither found a P1. Both read the fix against the sources of the two libraries (notify-rust 4.19.0 and mac-notification-sys 0.6.15) and found it right. Both checked the numbers and the times of my records against the raw files, and almost all of them hold. The two conditions of Muse: close the gap of F01, or narrow the claim and record what stays open; and correct F03 and put the warning of F02 in the docs.

The 18 findings are 16 different problems. Muse F01, GLM F1 and GLM F2 are one problem: the lock stops at the wrapper.

## What each finding said, and what I did

I checked each finding against the source or the raw file before I acted on it. Of the 16 problems, 13 are true, 1 is partly true, 1 is wrong, and for 1 reading could not settle the question.

| Finding | What it said | Verdict | What changed |
| --- | --- | --- | --- |
| Muse F01 (P2), GLM F1, GLM F2 | The lock stops at the wrapper. A call that does nothing, in place of the call of the library, keeps all six desktop tests green. A change to the body of `OsNotifier::show` stays green too, because no test runs it. | True | `name_the_macos_sender_through` takes the call of the library. Two new tests see the name that the library gets and the words of a refusal. The old test of the second call now also asks the library by hand, after the product has returned, and sees that the name is taken. The body of `show` stays open (see "What this does not show"). |
| Muse F02 (P2) | The docs do not say that the first banner may never reach the screen. | True. The first Terminal record of the identity probe has the style none and is only stored. | The System row of `docs/troubleshooting.md` and of `docs/troubleshooting.zh-CN.md` says that the first banner that anything sends as Terminal makes macOS ask once, and that on macOS 27.2.1 it was filed in the history of the notification center and did not appear on the screen. |
| Muse F03 (P3) | The README of round 18 says that the setting changed at 13:05:02 and that the held banner was added again to the history "with the alert style". The file that it cites shows other times. | Partly. The change at 13:05:02.985 exists, in the window file that follows the probe file. Muse read only the probe file, which has two changes at 13:04:57.699 and 13:04:57.708. The README cited the wrong file. | The README cites both files with the exact times and says what each one shows. Row 246 of `decisions.tsv` says the same. |
| Muse F04 (P3) | The words of a refusal contradict themselves: the program says that macOS did not take Terminal as the sender, and the text of the library ends with "using default com.apple.Terminal". | True | The text is now "macOS did not take com.apple.Terminal as the sender of the banner, so no banner is sent. The library says: ..." The words of the library come last and are marked as its own. A test compares the whole text. |
| Muse F05 (P3) | The three tests of `gap_notify_system_show_through.rs` that run on every platform name the sender on macOS (a lookup of Terminal in the launch service, once for the process; no banner, no permission). A Mac without Terminal would fail them for that reason. | True | The header of the file says so. |
| Muse F06 (P3) | The sentence "a failure cannot be made on a Mac that has Terminal" says more than the evidence: the library also refuses when it cannot install its hook, and it refuses a second name. | True | The README of round 19 is corrected. The refusal now has a test through the new seam. The mutation that swallows a failure of the naming inside `show_through` still has no test. |
| Muse F07 (P3) | "The first banner of a process makes macOS ask once" reads as one question for each process. The permission belongs to Terminal, for the user. | True | The comments and the docs say "the first banner that anything sends as Terminal". |
| Muse F08 (P3) | The reason of the line "withdrawing a Bark push failed" is not checked. Cutting it alone keeps every test green. | True | The two tests that read that line check the reason now (the cut connection). Mutation K below. |
| Muse F09 (P3) | The comment on the default sender is a simplification: the library does not fall back to Finder because the program has no bundle. It asks for an application called use_default, and falls back to Finder when it finds none. | True | The comment says that. |
| Muse F10 (P3) | "The same program with a main run loop returns in 0.12 s" mixes two things. The probe is a different program, and it has no run loop of its own. It sends from the main thread, and there the library runs the run loop while it waits. | True | The README of round 18 says that. |
| GLM F3 (P3) | The audit says that the probe "popped up" a banner. Run 3 had no click, and nobody looked at the screen. | True | The two sentences of the audit say that the notification daemons released the banner, and that the basis is their log. |
| GLM F4 (P3) | The README of round 18 cites three samples of the idle time of the keyboard. They are not kept. | True | The README and row 246 of `decisions.tsv` say that I did not keep them, and that they are my word and no record. |
| GLM F5 (P3) | The README of round 19 gives 19 rustdoc warnings with no raw log. | True | Both runs at `7667138e` are kept in `evidence/final/product-review19/`. The 16 one-line edits below clear every warning of the product crates. |
| GLM F6 (P3) | The comment of the password test credits the provider with moving the user info into a header, and says that reqwest does it. | Wrong. The product does it: `httpx_url.rs` has `connect_url` and `basic_authorization`, and `bark.rs` calls both. GLM searched `bark.rs` alone. | The comment names the two functions. The behavior is the same. |
| GLM F7 (P3) | Nothing records what a click on the body of the banner does now that the sender is Terminal. | Reading cannot settle it. | See "The click question". |
| GLM F8 (P3) | The comment of `APP_NAME` says that the system shows the name. On macOS it does not. | True | The comment says which systems show it, and that macOS and Windows do not. |

## The change (commit `d08ab105`)

- `name_the_macos_sender_through` (macOS only) gives the name to the call that it receives and turns a refusal into words. `name_the_macos_sender` passes the call of the library, `notify_rust::set_application`. The program does the same as before on every system. Only the words of a refusal changed.
- The doc comments of `system.rs` say what the sources say: why the default sender is Finder, that the permission belongs to Terminal for the user, that the first banner is held on macOS 27.2.1, and that the name and the duration do nothing on some systems.
- `gap_notify_system_macos_sender.rs` has two new tests (the name that the library gets, and the words of a refusal) and a stronger test of the real call. After the product has returned, a call of the library by hand finds the name taken. That test fails when the product did not call the library.
- `gap_notify_bark_failure_log.rs` checks the reason of the line "withdrawing a Bark push failed", in the provider test and in the log-engine test.
- Sixteen one-line edits in twelve files of three crates turn doc links that rustdoc could not resolve into code spans, or name the module where a name is also a macro. Only comments change, and no line moves. `cargo doc` with warnings denied and private items included is clean for every crate except the probe under `tools/`.

## The mutation proof

`mutant-r20.py.txt` changes `system.rs` and `bark.rs`, runs the 13 tests (8 of the desktop channel and 5 of the Bark log), puts each file back from a copy of its bytes and checks the sha256 after each run. The four files that the script touches had these hashes at the start (the first twelve characters), and commit `d08ab105` holds the same files: `system.rs` 69209006de44, `bark.rs` 9e5cf4b2c7dc, `gap_notify_system_macos_sender.rs` ce75e2bb7bca, `gap_notify_bark_failure_log.rs` 1c487f4ee34a.

Mutations:

- F: the product passes a call that does nothing to `name_the_macos_sender_through`, in place of the call of the library.
- G: the library gets another name (Finder).
- H: the words of the library are written in the Debug form.
- I: a refusal of the library is swallowed, and the product says Ok.
- J: the call that really sends is gone from `DesktopNotifier::show`.
- K: the reason is cut from the line "withdrawing a Bark push failed", and from no other line.

| Run | What runs | Result |
| --- | --- | --- |
| 1 | the tree as it is | 13 pass |
| 2 | F, with the sender tests of `7667138e` | 2 pass. This is the gap of F01. |
| 3 | K, with the Bark test file of `7667138e` | 5 pass. This is the gap of F08. |
| 4 | F, 13 tests | `the_sender_is_taken_on_the_first_call_and_the_answer_holds_on_the_next` fails, and no other |
| 5 | G, 13 tests | `the_library_gets_the_name_of_the_sender` fails, and no other |
| 6 | H, 13 tests | `a_refusal_is_told_with_the_words_of_the_library_marked_as_its_own` fails, and no other |
| 7 | I, 13 tests | the same test fails, and no other |
| 8 | K, 13 tests | `a_failed_withdrawal_does_not_log_the_secrets_of_the_address` and `the_log_engine_of_the_web_ui_keeps_the_secrets_out_of_its_file_and_its_ring` fail, and no other |
| 9 | J, 13 tests | 13 pass. J survives. |
| 10 | the tree as it is | 13 pass |

The verdict line of the log is OK: 10 checks, 14 restores, every restore exact.

J survives, as I expected. The call that sends is the only line of `DesktopNotifier::show` that matters, and a test that runs `show` sends a real banner. A change to the body of `show` is the same case: GLM F2 and the second half of Muse F01. The tests see everything around that line, and nothing in it.

## The click question

Run 1 of round 18 holds two clicks on the body of the banner (13:40:18.140 and 13:40:19.419; not mine). GLM F7 asked what such a click does now that the sender is Terminal. A notification of the old kind can start the application that sent it, so a click might open Terminal.

`r20-click-window.sh.txt` asks the unified log of the Mac for the nine seconds around the clicks: every message that names Terminal, and every message of the launch service (`click-window/`). The only lines that name Terminal are the two responses of the clicks, from the notification daemon and the notification center. The launch service logs no launch and no activation of Terminal in those seconds. It logs the front application changing between other applications; none of them is Terminal (`click-window/front-processes.txt`). That file checks the three pids with `ps` two hours after the clicks, so round 21 asked the log of those seconds instead, and checked each name against the UUID of the program image and against `ps`: Antigravity, ego lite and Cursor (the log itself labels the first one Notion, which is wrong), and no line from Terminal (`evidence/final/product-review21/front-pids-at-click-time.txt`).

So in the one case that the log holds, a click on the banner did not open Terminal. This rests on one run, on clicks that I did not make, and on the log alone. I did not see the screen. The docs say nothing about a click, and I left them so.

## The page of round 20

Stage Q05d prints the hashes of the three files of the page. The wasm file is the same as in round 19. The glue file app.js is not. wasm-bindgen copies the doc comment of an exported function into the glue, and one of the 16 edits changed the doc comment of `animation_call` (it lost one pair of brackets). `glue-comment-check.txt` shows that this is the whole difference: with the old words put back in memory, the hash of the file is the hash of round 19. The wasm did not change, so the behavior of the page did not change, and I did not run the browser tests again.

## Verification of round 20

The full verification ran on `d08ab105` (`round20/`, 27 stages, the script is `final-rerun20.sh.txt`):

- Every one of the 27 stages ended with exit code 0 (`round20/summary.txt`). The log of stage Q06 has the lines "test <name> ... ok" cut, as in the rounds before.
- Format and clippy with `-D warnings`: clean. Rustdoc with warnings denied and private items included (stage Q04b): clean. The release build, the size gate and the scan of the animation files: pass.
- `cargo test --workspace`: 4,420 tests passed, 0 failed, 0 ignored. That is the 4,418 of round 19 and the 2 new tests.
- Contract: 284 scenarios pass, 0 fail. MCP validator on the release binary: 122 pass, 0 fail. End to end: 13 pass. The SDK client for Python: every check holds. The Bark key matrix: no secret that the Rust program writes and the oracle does not (0).
- The macOS wheel installs into a clean environment and passes the protocol checks of its smoke test.
- Whole Python suite: 6,440 passed, 3 skipped, 1,342 subtests. That is 3 more than in round 19: one new README (`product-review19/README.md`, written after the run of round 19) and the two reports, each with one test of the heading outline. Pre-commit hooks: pass. Audit links: 0 problems. The scan for warnings and errors in the logs: no match.
- The product diff since round 19 is 16 files: `system.rs`, 12 files with doc comments and three test files, and none under `tools/` (`round20/Q00c-product-since-round-19.txt`). Since round 8 the product diff is 18 files (`round20/Q00b-rust-diff.txt`).

## What this does not show

- **The screen.** Nobody looked at a banner. The records of rounds 18 to 20 rest on the log of the notification daemons, and in run 1 also on two clicks. Round 23 looked at the screen (`evidence/final/product-review23/README.md`).
- **The call that sends.** No test runs `DesktopNotifier::show`, because that would send a banner. Mutation J survives, and so would any other change inside `show`.
- **A failure of the naming inside `show_through`.** The refusal path has a test, but only through the seam. The mutation that swallows that failure inside `show_through` has no test, because on a Mac that has Terminal the naming does not fail.
- **The call that `name_the_macos_sender` hands to the seam.** No test sees which call that is. A closure that names Finder to the library, in place of the call of the library, keeps all 13 tests green (mutation L of round 21, `evidence/final/product-review21/mutation-proof-r21.txt`). GLM found it in round 21, and the doc comment of `name_the_macos_sender` says so now.
- **Linux and Windows.** The container was off, and this Mac has no compiler for the C code of the TLS crate on the Windows target. The changes of this round that those systems compile are comments. The new code and its tests are macOS only. That is a reading, not a run.
- **The same limits as rounds 18 and 19:** other macOS versions, the Cursor IDE and Claude Desktop, GitHub Actions, macOS on Intel, a real Bark server.
- **The probe under `tools/`.** `cargo doc` still prints 2 warnings for it (`rustdoc-public-after.txt`), because nothing under `tools/` changes. No CI job runs `cargo doc`; stage Q04b of the verification does. Round 22 closed this (commit `f64096c5`, `evidence/final/product-review22/README.md`).
- **A reading of this round.** When this README was written, another vendor had not read commit `d08ab105` or these records. GLM and Muse read them in round 21 (`evidence/final/product-review21/README.md`), and both would sign off.

## Corrections of earlier records

- `product-review18/README.md`: the bullet on the permission (the two files and the exact times), the sentence on the run loop of the probe, and the sentence on the idle samples.
- `product-review19/README.md`: the paragraph "Not mutated", and the paragraph "Found on the side" (the raw logs, and what round 20 did).
- `decisions.tsv`, row 246: the idle samples and the time of the change.
- `audit.md`: two sentences of the list at the end that said a banner "popped up". They say now that the notification daemons released it.
- A slip in this round: the header of `final-rerun20.sh.txt` says "twelve files of four crates". The edits are in three crates. The script is kept as it ran.

## Files

- `mutation-proof-r20.txt`: the mutation proof.
- `click-window/`: the queries of the click question.
- `glue-comment-check.txt`: the check of the glue of the page.
- `rustdoc-public-after.txt` and `rustdoc-private-after.txt`: the two runs of `cargo doc` at `d08ab105`, to compare with the two logs at `7667138e` in `evidence/final/product-review19/` (`rustdoc-at-7667138e-tree.txt` there names the commit and the state of the tree of those two runs). `rustdoc-at-d08ab105-tree.txt` here names them for the two runs at `d08ab105`; round 21 added it.
- `round20/`: the stage logs of the full verification.
- Scripts, all kept as they ran, in `evidence/final/scripts/`: `mutant-r20.py.txt`, `records-fix-r20.py.txt`, `rustdoc-links-r19.py.txt`, `rustdoc-before-r20.sh.txt`, `rustdoc-after-r20.sh.txt`, `show-withdrawal-lines-r20.py.txt`, `r20-click-window.sh.txt`, `glue-comment-r20.py.txt`, `make-final20.py.txt`, `final-rerun20.sh.txt`, `copy-evidence-r20.py.txt`, `build-readme-r20.py.txt`, `decide-r20.py.txt`, `audit-r20-edit.py.txt`, `index-r20-edit.py.txt`. The reports were copied by `copy-reports-r19.py.txt`, which changes no byte of a report except a pipe inside a code span of a table row (it changed none).
