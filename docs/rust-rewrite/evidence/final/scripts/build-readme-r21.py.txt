# original first line: #!/usr/bin/env python3
"""Write the README of the records of round 21 (the re-read of the answer to round 19, and what it changed).

usage: build-readme-r21.py <worktree>

The text is in this script, so that the record of how it was made is kept with it. The numbers of the verification are the
ones that the logs of evidence/final/round21/ hold.
"""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
DEST = ROOT / "docs/rust-rewrite/evidence/final/product-review21/README.md"

DEEPSEEK_ROW = (
    "| DeepSeek V4.1 Flash 1017 Max | DeepSeek | 2,696 s, 2,396 s and 2,396 s (each cancelled at its limit) | No report | None | None |"
)
DEEPSEEK3 = """## DeepSeek wrote no report

DeepSeek V4.1 Flash 1017 Max (DeepSeek) read the same commit in three jobs with the same brief. None of them ended with a report. `review-jobs.txt` has the lines of each job.

| Try | Job | Limit | What happened | Cause |
| --- | --- | --- | --- | --- |
| 1 | `p0wt91` | 45 min | Cancelled at 2,696 s, exit code 4, no report. 91 tool calls, 54 model calls, 5.6 million tokens read, 90,803 written. | The worker. The Mac was awake (longest silence 1.5 s). |
| 2 | `8tW6xS` | 40 min | Cancelled at 2,396 s, exit code 4, no report. 54 tool calls, 29 model calls. | The sleep of the Mac. The log shows 3 stalls and a longest silence of 971 s, and the exit file is dated 17:18:44, a second after the Mac woke. |
| 3 | `yuMdYF` | 40 min | Cancelled at 2,396 s, exit code 4, no report. 90 tool calls, 33 model calls, 2.6 million tokens read, 92,178 written. | The worker. The Mac was awake (`caffeinate` held it, and the longest silence was 1.2 s). |

The rule of this review process is to retry a failed worker once. I ran a third time on purpose, because the second try was lost to the sleep and not to the worker. It failed the way the first one did. In these jobs DeepSeek streamed at about 43 tokens per second. GLM streamed at 58 and Muse at 320, and each model reads 80,000 to 100,000 tokens at each of its calls. I did not give DeepSeek's part to another model, and I did not shrink the brief for it. The review of this round has two vendors that are not Claude: GLM and Muse."""

N = {
    "STAGES": "29",
    "TESTS": "4,420",
    "CONTRACT": "284",
    "MCP": "122",
    "E2E": "13",
    "PYTEST": "6,441 passed, 3 skipped and 1,342 subtests",
    "DEEPSEEK3": DEEPSEEK3,
    "DEEPSEEK_ROW": DEEPSEEK_ROW,
    "RERUN": "it ended with exit code 0 after 599 s, and 4,420 passed, 0 failed and 0 ignored in the same 411 test programs as stage Q06. The test programs report 584 s of their own time, and the compile took 1.66 s because the target folder was warm. So the pass of stage Q06 was not an artifact of the sleep.",
}

TEXT = """# Round 21: a re-read of the answer to round 19, and what it changed

The goal of this branch is a Rust program that does what the Python program does, for the user and for the clients. Round 20 answered the review of round 19, and no other vendor had read the answer. This round asks readers from other vendors whether it holds. Two readers wrote a report, and both would sign off. Between them they found eight different problems, all small (class P3). This round closes what a change can close, and names what stays open. A third reader, DeepSeek, wrote no report.

## The reviews

The jobs read commit `f6009d8b` in a worktree of their own. It holds the answer of round 20 (`d08ab105`) and the records of round 20. The jobs were read only and isolated, ran without subagents and without Max Mode, and ran nothing: no build, no test, no probe. `make-brief-r20.py.txt` made the brief. Its name says what it asks about, the answer of round 20. The brief has the whole diff of the crates since the commit that the reviewers of round 19 read (`7667138e`), and seven questions.

`review-jobs.txt` keeps what the job files say about themselves: the first line of each log (it names the model), the run time, the exit code, the size and the sha256 of each report, and whether the copy in the tree is the same file. Both reviewers of round 21 noted that these facts rested on my word before. The file covers the jobs of round 19 and the jobs of round 21.

| Reviewer | Vendor | Run time | Verdict | Findings | Report |
| --- | --- | --- | --- | --- | --- |
| GLM 5.3 Max | Z.ai | 1,323 s | Yes, would sign off | 4, all P3 | `evidence/reviews/round21-glm.md` |
| Muse Wonder Max | Meta | 533 s | Yes, would sign off | 5, all P3 | `evidence/reviews/round21-muse.md` |
@@DEEPSEEK_ROW@@

Neither reviewer found a P1 or a P2. Muse checked the two conditions of its own review of round 19 and wrote that both are met. GLM wrote that it was not one of the two authors of the reports of round 19, and that the chain was new to it. It reached the same verdict as the GLM run of round 19. Muse's conditions are follow-ups that do not block: correct the three wordings R21-01 to R21-03, and keep the two recorded limits (mutation J and the naming failure inside `show_through`) on the books. Of the 16 problems of round 20, Muse marked 14 closed and 2 not closed (the body of `show`, and the click). GLM marked 15 closed and 1 closed with a new problem (the composition site, GLM NEW-1 below). Both agreed with my three verdicts that were not "true": Muse F03 partly true, GLM F6 wrong, GLM F7 not settled by reading.

Each reviewer checked a long list of claims against the raw files (question 4 of each report): the 27 stages and their exit codes, the counts of tests, the page hashes, the click files, the two runs of `cargo doc`, the hashes of the mutation proof. All of them held. The reviewers said where a claim rested on my word: the model names, the run times and the claim that a copy of a report changed no byte. `review-jobs.txt` answers that.

@@DEEPSEEK3@@

## What each finding said, and what I did

I checked each finding against the source or the raw file before I acted on it. The 9 findings are 8 different problems (Muse R21-02 and GLM NEW-3 are one). All 8 are true.

| Finding | What it said | Verdict | What changed |
| --- | --- | --- | --- |
| Muse R21-01 (P3) | The sentence "the first banner makes macOS ask once" has no condition. macOS asks only a user who has not decided. On a Mac where Terminal is allowed, denied or managed, the first banner asks nothing. | True | The doc comment of `MACOS_SENDER` and the System row of `docs/troubleshooting.md` and `docs/troubleshooting.zh-CN.md` make the question conditional ("when the user has not yet decided", "if you have not yet decided"). The row tells a user whose banner does not come where the switch is. |
| Muse R21-02 (P3), GLM NEW-3 (P3) | The comment of the seam says that a refusal is one "which a Mac that has Terminal never gives". The library also refuses when it cannot install its hook, and when a name is taken already. The Errors line of `name_the_macos_sender` names only the first case. | True. This is the over-statement that Muse F06 found in the README of round 19, in a new place. | "does not give in normal use". The Errors line names the second cause. |
| Muse R21-03 (P3) | The comment of `DISPLAY_DURATION` says that the notification stays on the screen that long on Linux and Windows. On Windows, notify-rust makes a short toast for any timeout below 25 seconds. | True. I read the Windows code of notify-rust 4.19.0: a timeout of 25,000 ms or more gives the long toast, and a smaller one gives the short toast. | The comment says what each system does with the value. |
| Muse R21-04 (P3) | The README of round 18 says that macOS "put the banner on the screen" in both runs, and that "the clicks show that the banner was on the screen". Run 2 has no click, and nobody looked. | True. The sentences read as an observation of the screen. | Three sentences say now that `usernoted` logged the presentation, that the clicks of run 1 are a second sign, and that nobody saw the screen. |
| Muse R21-05 (P3) | The list of cut counts in the index of the final evidence stops at round 19. | True | The list has the counts of rounds 20 and 21. |
| GLM NEW-1 (P3) | The lock does not see the composition. A closure that names Finder to the library, in place of the call of the library, keeps all 13 tests green, and every banner goes out as Finder again. | True. I ran it (mutation L below): 13 pass. | No test closes it here (see "The mutation proof of round 21"). The list of what round 20 does not show has it. The doc comment of `name_the_macos_sender` says that no test sees the line. |
| GLM NEW-2 (P3) | The two logs of `cargo doc` "at `d08ab105`" have no record of the commit or of the state of the tree. The before logs have one. | True. The script wrote both files, and I did not copy them. | `rustdoc-at-d08ab105-tree.txt` in `evidence/final/product-review20/`. |
| GLM NEW-4 (P3) | The check that none of the three front processes is Terminal ran with `ps` two hours after the clicks. A pid can go to another program in that time. | True | `front-pids-at-click-time.txt` asks the unified log for the lines that each process wrote in the seconds of the clicks, and checks each name against the UUID of the program image and against `ps` (see below: one label of the log is wrong). |

## The change (commit `4dbc9a21`)

- Four doc comments of `system.rs` (`DISPLAY_DURATION`, `MACOS_SENDER`, `name_the_macos_sender`, the seam) and one sentence in each of the two troubleshooting files. Nothing else of the product changed. Stage Q00e of the verification removes every comment line from `system.rs` at `f6009d8b` and at `4dbc9a21` and compares what is left: the same 171 lines.
- The test files did not change, so the line numbers in the mutation log of round 20 are still right.

## The mutation proof of round 21

`mutant-r21.py.txt` runs the 13 tests of round 20 on the tree as it is (run 1), with one mutation (run 2), and on the tree again (run 3). It writes `system.rs` back from a copy of its bytes after the mutated run and checks the sha256.

- L: `name_the_macos_sender` hands the seam a closure that names Finder to the library, whatever name it is given, in place of the call of the library.

All 13 tests pass under L. GLM said so by reading, and the run agrees. The tests see each side of that line. The test of the real call asks the library by hand after the product has returned, and the library answers "taken" for any first name, so it sees that a name is taken and not which. The verdict line is OK: 3 checks, 2 restores, every restore exact. `system.rs` had the sha256 b89004a65a2a (the first twelve characters) in all three runs, the file of `4dbc9a21`.

A test could close L. After the naming, the library has replaced the method that gives the identifier of the main bundle, and the replaced method returns the name that was set. A test could read that identifier. The read needs the Objective-C runtime, and a new dev dependency for macOS (the lock file has `objc2-foundation` already, through `mac-notification-sys`). The test would also depend on an inner detail of the library. I did not add it. The line is one line, and a reader sees it in a diff.

## The names of the processes at the time of the clicks

`front-processes.txt` of round 20 checks the three processes that the launch service put in the front with `ps`, two hours after the clicks. GLM NEW-4 pointed out that a pid can go to another program in that time. `r21-front-pids.py.txt` checks the three pids again, from the unified log of the Mac for the window of the clicks (13:40:15 to 13:40:30, 13,376 lines from every process). `front-pids-at-click-time.txt` has the answers:

- Each pid wrote lines of its own in the window: 51 for pid 44671, 77 for pid 53876, 41 for pid 56323. Every line carries the UUID of the program image that wrote it. None of those UUIDs is a UUID of the Terminal binary (the Mac has two, one for each architecture of the binary). No line of the whole window has one, and no line has Terminal in its label.
- The program on this Mac that has the UUID of each pid: Antigravity for pid 44671, ego lite for pid 53876, Cursor for pid 56323.
- `ps` now: pid 44671 (Antigravity) and pid 53876 (ego lite) are running, and they started at 08:15:02 and 09:17:19, before the window. A pid stays with its process while that process runs, so these two are the processes of the window. Pid 56323 has ended since, so `ps` cannot name it, and its name rests on the UUID and on the label.

One label is wrong. The log labels every line of pid 44671 as Notion, including the lines at 08:15 when the process started. The image UUID and `ps` both say Antigravity, and Notion's binary has another UUID (the file shows it). I do not know why the log labels the pid so, and I did not look further, because the UUID and `ps` agree with each other and neither points to Terminal. The first version of the script trusted the label. It printed "Notion", and I wrote that name into my draft of this README. I asked `ps` about the pid before I committed the records, found Antigravity, and wrote the script again. The kept script is the second one, and the file above is its output.

So the three front processes were not Terminal, by the UUID of each, by `ps` for two of them, and by the label for all three but one. This closes the question of the pids. It does not change what the click evidence shows: one run, clicks that I did not make, and the log alone.

## A sleep in the middle of the verification

The Mac went to sleep at 16:41:36 and woke at 17:18:43 (`sleep-and-wake.txt`, from `pmset -g log`, made by `r21-sleep-log.sh.txt`). It was on battery, and the first sleep came from a software request, not from idleness. Two things of this round ran across the sleep:

- Stage Q06 of the verification (`cargo test --workspace`) took 2,724 s by the clock. Rounds 19 and 20 took 581 s and 550 s. The compile took 98 s, and the 411 test programs report 487 s of their own time. Those two add up to 585 s, the length of the runs of rounds 19 and 20, and the other 2,139 s are the sleep (the three dark wakes, 88 s, fall in the 585 s). The stage ended with exit code 0 and 4,420 passed.
- The second try of the DeepSeek review (see below) started at 16:38:39. Its timer of 40 minutes ran out at 17:18:44, one second after the Mac woke. It ran for three minutes before the sleep (16:38:39 to 16:41:36), and for 88 s of dark wake.

A sleep can make a test fail by a timeout. It cannot make a test fail to pass, but a test that checks a lower bound of elapsed time could pass for the wrong reason. So stage Q06b runs the same command again with the Mac held awake (`test-rerun-r21.sh.txt`, and I ran `caffeinate -i -s -t 3300` for the rest of the work): @@RERUN@@

## Verification of round 21

The full verification ran on `4dbc9a21` (`round21/`, @@STAGES@@ stages, the script is `final-rerun21.sh.txt`). It is the 27 stages of round 20 and two new ones: Q00d lists the files that changed since `f6009d8b` (3), and Q00e is the comparison of comment lines above.

- Every stage ended with exit code 0 (`round21/summary.txt`). The log of stage Q06 has the lines "test <name> ... ok" cut, as in the rounds before.
- `main` is on the commit that the rewrite started from (`084c664f`), and the tree is clean at `4dbc9a21` (stages Q01 and Q22).
- Format and clippy with `-D warnings`: clean. Rustdoc with warnings denied and private items included (stage Q04b): clean. The release build, the size gate and the scan of the animation files pass.
- `cargo test --workspace`: @@TESTS@@ tests passed, 0 failed, 0 ignored. That is the same count as round 20, as it must be: no test changed.
- Contract: @@CONTRACT@@ scenarios pass, 0 fail. MCP validator on the release binary: @@MCP@@ pass, 0 fail. End to end: @@E2E@@ pass. The SDK client for Python: every check holds. The Bark key matrix: no secret that the Rust program writes and the oracle does not (0). The macOS wheel installs into a clean environment and passes the protocol checks of its smoke test.
- Whole Python suite: @@PYTEST@@. Pre-commit hooks: pass. Audit links: 0 problems. The scan for warnings and errors in the logs: no match.
- The page of this round is the page of round 20: the wasm file and the glue file have the same hashes (stage Q05d), because no code and no doc comment of the page changed.
- The product diff since round 19 is still 16 files, and since round 8 still 18 files. None is under `tools/`.

The whole Python suite also ran on the staged tree that became `f6009d8b`, the commit that the reviewers read: 6,441 passed, 3 skipped, 1,342 subtests (`pytest-whole-at-f6009d8b-tree.txt`), with the hooks on the same files (`precommit-at-f6009d8b-tree.txt`). Both logs start from the commit before it (`d08ab105`) with 52 files staged, because I ran them before I made the commit.

## What this does not show

- **The screen.** Nobody looked at a banner. The records of rounds 18 to 21 rest on the log of the notification daemons, and in run 1 of round 18 also on two clicks.
- **Three lines that no test can reach.** The call that really sends in `DesktopNotifier::show` (mutation J of round 20), the swallowing of a failure of the naming inside `show_through`, and the call that `name_the_macos_sender` hands to the seam (mutation L). All three need a real banner or a read of the main bundle.
- **Linux and Windows.** The container was off, and this Mac has no compiler for the C code of the TLS crate on the Windows target. The change of this round is comments and two docs, so a reading is enough for the code. It is still a reading, not a run.
- **The same limits as rounds 18 to 20:** other macOS versions, the Cursor IDE and Claude Desktop, GitHub Actions, macOS on Intel, a real Bark server.
- **The probe under `tools/`.** `cargo doc` still prints 2 warnings for it, because nothing under `tools/` changes.
- **A reading of this round.** Nobody has read `4dbc9a21` or these records.
- **A third vendor.** DeepSeek wrote no report (see above).

## Corrections of earlier records

- `product-review18/README.md`: three sentences that said the banner "was on the screen" (Muse R21-04).
- `product-review20/README.md`: the list of what the round does not show (the composition site), the click paragraph (the names from the log), the list of files (`rustdoc-at-d08ab105-tree.txt`), and the line that said another vendor had not read `d08ab105`.
- `evidence/final/README.md`: the list of cut counts (Muse R21-05).
- `audit.md`: the paragraph and the table rows of round 21, and the list of my slips at the end.

## Files

- `mutation-proof-r21.txt`: the mutation proof of the composition site.
- `front-pids-at-click-time.txt`: the names of the processes at the time of the clicks.
- `review-jobs.txt`: what the job files of the reviews say about themselves.
- `sleep-and-wake.txt`: the sleep of the Mac.
- `pytest-whole-at-f6009d8b-tree.txt` and `precommit-at-f6009d8b-tree.txt`: the whole Python suite and the hooks on the staged tree of `f6009d8b`.
- `round21/`: the stage logs of the full verification, and `Q06b-test-rerun.txt`.
- Scripts, all kept as they ran, in `evidence/final/scripts/`: `make-brief-r20.py.txt`, `make-brief-r20-retry.py.txt`, `copy-reports-r21.py.txt`, `review-jobs-r21.py.txt`, `mutant-r21.py.txt`, `r21-front-pids.py.txt`, `r21-sleep-log.sh.txt`, `comment-only-r21.py.txt`, `final-rerun21.sh.txt`, `test-rerun-r21.sh.txt`, `records-fix-r21.py.txt`, `copy-evidence-r21.py.txt`, `build-readme-r21.py.txt`, `decide-r21.py.txt`, `audit-r21-edit.py.txt`, `index-r21-edit.py.txt`.
"""


def main() -> None:
    text = TEXT
    for key, value in N.items():
        text = text.replace(f"@@{key}@@", value)
    if "@@" in text:
        raise SystemExit("a number is still missing")
    DEST.parent.mkdir(parents=True, exist_ok=True)
    DEST.write_text(text, encoding="utf-8")
    print(f"wrote {DEST} ({len(text)} bytes)")


if __name__ == "__main__":
    main()
