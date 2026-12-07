# Round 19: a test that locks the call that names the macOS sender

The goal of this branch is a Rust program that does what the Python program does, for the user and for the clients. Round 18 found a defect on a real Mac and fixed it: the desktop channel sent no banner, and the log said that it had. Round 19 asks one question about that fix. Would a test notice if someone removed it? The answer was no, and this round closes the gap.

## The gap

The fix of round 18 is one call at the start of `OsNotifier::show` in `system.rs`: on macOS the sender is named (Terminal) before the first banner goes out. The two tests of round 18 (`gap_notify_system_macos_sender.rs`) check the name and that this system takes it. They call `name_the_macos_sender` and never call `show`. A change that removes the call from `show` keeps both green, and the next banner goes out as Finder again, which macOS turns down without a sign.

A mutation run shows it. In run 2 of `mutation-proof-system.txt` the call is gone from the file and the two tests of round 18 pass.

A test cannot close the gap by sending a real banner. The design decision says that the real notifier must not run in tests, because on macOS it can prompt (`decisions/notify.tsv:6`), and the first banner of a process makes the Mac ask for the permission of Terminal.

## The change (commit `64ce1d53`)

- `OsNotifier::show_through` takes the call that sends. It names the sender on macOS, builds the notification from the four values (title, message, app name, timeout) and gives it to that call. `DesktopNotifier::show` passes the real call: show the notification, drop the handle, turn an error into text. That is what `show` did before, so the program acts the same on every system.
- The answer of the first naming lives in a static of the module now, and `macos_sender_was_tried` reads it (macOS only). It exists for one test.
- Four new tests, in two files:
  - `gap_notify_system_macos_show.rs` (macOS only, one test): the sender is named when the call that sends starts. The file holds one test, because the answer of the naming lives as long as the process, and the test starts from a process that has named nothing.
  - `gap_notify_system_show_through.rs` (every platform, three tests): the title, the body, the app name and the timeout reach the notification; a timeout that does not fit in 32 bits is capped at `u32::MAX`; the error of the call that sends is the error of `show`.
- The comment of `gap_notify_system_macos_sender.rs` points to the new file.

A correction: the message of the commit and the header of `final-rerun19.sh.txt` say "three tests". There are four (one plus three). The run of `cargo test --workspace` agrees: 4,418 passed, which is 4,414 of round 18 plus 4.

## The mutation proof

`mutant-r19.py.txt` changes `system.rs`, runs the six tests of the desktop channel (the two of round 18 and the four new ones), puts the file back from a copy of its bytes and checks the sha256 after each run (`265c43e6f076` at the start and at every restore).

| Run | Change of `system.rs` | Tests that fail |
| --- | --- | --- |
| 1 | none | none (6 pass) |
| 2 | A: the call that names the sender is gone from `show_through`; only the two tests of round 18 run | none (2 pass). This is the gap. |
| 3 | A, against the six tests | `a_send_names_the_sender_before_the_banner_leaves` only |
| 4 | B: the sender is named after the call that sends | the same test only |
| 5 | C: the title and the body are swapped | `the_values_reach_the_notification` only |
| 6 | D: a timeout that does not fit in 32 bits becomes 0, not the cap | `a_timeout_that_does_not_fit_in_32_bits_is_capped` only |
| 7 | E: the error of the call that sends is thrown away | `the_error_of_the_call_that_sends_is_the_error_of_show` only |
| 8 | none | none (6 pass) |

The verdict line of the log is OK: 8 checks, 7 restores, every restore exact.

The first run of the script (`mutation-proof-system-first-run.txt` in `superseded/`) said WRONG for runs 3 and 4. The tests had behaved as expected. The script ran `cargo test` without `--no-fail-fast`, and cargo stops after the first test file that fails, so the file `gap_notify_system_show_through.rs` did not run and the check "the other five pass" saw three. I added `--no-fail-fast` to the script and ran it again. The second log is the proof; the first stays as a record of the slip.

Not mutated: the `cfg` gate itself, and `name_the_macos_sender()?` turned into `let _ = name_the_macos_sender();`. The second still names the sender before the send and only hides a failure to name it. On a Mac that has Terminal the naming does not fail in this program, so a test with the real library cannot show that mutation. Muse Wonder found that the sentence said more than that (F06 in `evidence/reviews/round19-muse.md`): the library also refuses when it cannot install its hook, and it refuses a second name. Neither can happen here, because the program names the sender before it sends anything. Round 20 moved the refusal into a seam that a test can reach. The mutation of `show_through` stays unproved.

## What I read in the libraries for this round

The reviewers of round 19 read the same files, so the list is here as a starting point and not as a proof.

- `set_application` runs once for the process (a `Once` in the file lib.rs of mac-notification-sys 0.6.15). Later calls return an error that says it was set already. The code keeps the first answer in a `OnceLock`, so a later call gives the same answer and does not ask the library again.
- When nobody names a sender, the first send names Finder (`ensure_application_set`, `get_bundle_identifier_or_default`).
- `setApplication` (in the file notify.m of the same crate) returns NO when LaunchServices knows no application with that identifier. It also installs a swap of `-[NSBundle bundleIdentifier]` for the main bundle (in the file notify.h), for the whole process. The swap ran before round 18 too, at the first send, with Finder as the name. The change swaps one name for another.
- The comment above `setApplication` says that it must be called at most once and before the first send. The code does that.

## Verification of round 19

The full verification ran on `64ce1d53` (`round19/`, 26 stages, every one with exit code 0, the script is `final-rerun19.sh.txt`):

- Format and clippy with `-D warnings`: clean. The release build, the size gate and the scan of the animation files: pass.
- `cargo test --workspace`: 4,418 tests passed, 0 failed, 0 ignored.
- Contract: 284 scenarios pass, 0 fail. MCP validator on the release binary: 122 pass, 0 fail. End to end: 13 pass. The SDK client for Python: every check holds. The Bark key matrix: no secret that the Rust program writes and the oracle does not (0).
- The macOS wheel installs into a clean environment and passes the protocol checks of its smoke test.
- Whole Python suite: 6,437 passed, 3 skipped, 1,342 subtests. Pre-commit hooks: pass. Audit links: 0 problems. The scan for warnings and errors in the logs: no match.
- The product diff since round 18 is `system.rs` and three test files (`evidence/final/round19/Q00c-product-since-round-18.txt`).

## The banner with the binary of round 19

One more run of the probe of round 18 (`after-fix-run3/`), with the release binary that the verification built (sha256 `eebf1120d9dd` in `evidence/final/round19/Q05-build.txt`). The refactor does not change what the program does, so this run asks only that the real service still takes the banner.

| Step in the daemon log | Run 3 (14:34:12) |
| --- | --- |
| Added legacy connection for com.apple.Terminal | 14:34:12.495 (pid 56583) |
| Added request | 14:34:12.508 |
| Delivering, then Presenting ... as banner | 14:34:12.636, 0.14 s after the connection |
| NotificationCenter takes the record (the sound step runs) | 14:34:12.638 |
| Received response (a click) | none |
| A refusal (Denying message) | none |

The program queued the send at 14:34:12.480 and logged "system notification shown" at 14:34:14.567, so the call took 2.09 s, as in round 18 (the library waits for a delivery callback that never comes in a process without a main run loop). I did not look at the screen and I took no screenshot, as before. This run left one more banner on the Mac of the owner.

## What this does not show

- **The screen.** Nobody looked at a banner. The records of rounds 18 and 19 rest on the log of the notification daemons. Round 23 looked at the screen (`evidence/final/product-review23/README.md`).
- **Linux and Windows.** The container was off, and this Mac has no compiler for the C code of the TLS crate on the Windows target. The new code uses only the public fields of `Notification` that the crate does not gate by platform (`appname`, `summary`, `body`, `timeout`), and the one macOS-only item and its caller share a gate. That is a reading, not a run.
- **The same limits as round 18:** other macOS versions, the Cursor IDE and Claude Desktop, GitHub Actions, macOS on Intel, a real Bark server.

## Found on the side

`cargo doc --workspace --no-deps` prints 19 warnings in 4 crates (broken or ambiguous links in doc comments: 11 in `ai-intervention-agent`, 4 in `aiia-ui`, 2 in `aiia-ui-core` and 2 in a probe under `tools/`). None is in a file of this round, and the CI workflows do not run `cargo doc`. I did not change them in this round. The numbers had no raw log (F5 of GLM in `evidence/reviews/round19-glm.md`). Round 20 ran `cargo doc` on the tree of that commit and kept the logs in this folder (`rustdoc-public-at-7667138e.txt`: 2 + 2 + 4 + 11 = 19 warnings; `rustdoc-private-at-7667138e.txt`: the stricter run, which adds private items and leaves out the probe, 4 + 2 + 12 = 18 warnings). Round 20 fixed the warnings in the 3 crates of the product, which clears both runs. The 2 in the probe under tools/ stay. Round 22 closed them (commit `f64096c5`, `evidence/final/product-review22/README.md`).

## Files

- `mutation-proof-system.txt` and, in `superseded/`, `mutation-proof-system-first-run.txt`: the mutation proof.
- `after-fix-run3/`: the banner with the binary of round 19.
- `round19/`: the stage logs of the full verification.
- Scripts, all kept as they ran, in `evidence/final/scripts/`: `mutant-r19.py.txt`, `final-rerun19.sh.txt`, `make-final19.py.txt`, `copy-evidence-r19.py.txt`, `build-readme-r19.py.txt`. The probe and the excerpt script are the ones of round 18 (`r18-notify-run.py.txt`, `own-r18-notify-probe.mjs.txt`, `r18-notify-excerpt.py.txt`).
