# Round 18: a real client and a real desktop banner

The goal of this branch is a Rust program that does what the Python program does, for the user and for the clients. Rounds 1 to 17 checked that with scripts and with models. Round 18 used two things that a script cannot replace: a client that other people run, and the notification service of a real Mac. The reference is the oracle, the Python program at the tag `python-oracle-final`.

The round found one defect of the product and fixed it. On macOS the desktop channel sent no banner, and the log said that it had. The fix is commit `7373a174`. The round also answered a question about a client: the CLI agent of Cursor gives up on the tool call after 60 seconds, and the Rust program and the oracle behave the same when it does.

## What I ran

1. **A real client.** The agent runtime of Cursor (Cursor SDK 1.5.2, started through the launcher `model-relay` 4.0.0, with Claude Sonnet 5.5 as the model that calls the tool) used the Rust program and the oracle, one room each, with the settings of the project only. A recording proxy sat between the client and every server (`evidence/final/scripts/r18-tee-proxy.py.txt`), so every message of the protocol is in the trace. Case a: the person answers at once. Case b: the person answers after 100 seconds, which is later than the client waits. Case b ran twice, once with a plain entry in the MCP settings and once with the extra fields of the install snippet of the docs (`timeout: 600` and `autoApprove`).
2. **The desktop banner.** I started the MCP server of each program with `system_enabled = true`, called the tool once through the TypeScript SDK client, and read the log of the two notification daemons of macOS (`usernoted` and `NotificationCenter`) for the time of the call. Before the fix: one run of the Rust program and one of the oracle. After the fix: two runs of the Rust program.

## The client

| Case | Rust program | Oracle |
| --- | --- | --- |
| a: answer at once | The client got an image block (240 characters of data) and a text block (128 characters). | The same two blocks. |
| b: answer after 100 s, plain entry | The client cancelled the call 60.06 s after it was made: the message notifications/cancelled, reason "MCP error -32001: Request timed out". | Cancelled after 60.00 s, the same reason. |
| b with `timeout: 600` and `autoApprove` | Cancelled after 60.00 s. | Cancelled after 60.00 s. |

What the table shows:

- Both programs gave the client the same blocks in case a. `cursor-client-compare-a.txt` compares them as they are, block by block: equal.
- The client identifies itself as Cursor 1.0.0 and speaks protocol 2025-11-25. It sent no progress token (the field `_meta` of the call is empty), so the server could not send progress messages. The server sent nothing between its "Waiting for human feedback" message and the cancel, and answered nothing after the cancel. The oracle did the same.
- The `timeout` field of the install snippet does not change the limit of this client. §20 of `docs/troubleshooting.md` already said that a CLI agent stops after 60 seconds. The run adds the proof for the `timeout` field, and both language files of that section now say so.
- Every run ended with exit code 0 and left no process behind (`cursor-client/summary.jsonl`).

The six rooms are in `cursor-client/`: the brief for the model, the exact command, the settings, the trace of the protocol and the answer of the model.

## The desktop banner

### Before the fix

On this Mac (macOS 27.2.1, arm64) the Rust program logged `system notification shown` and `the notification is done ... success=1`, and nothing appeared. The daemon log says why. At the time of the send `usernoted` wrote:

- "Legacy client com.apple.finder connecting to modern client. You can't mix modern clients with legacy clients."
- "Denying message 3 from connection <LegacyConnection identifier: com.apple.Finder ...>"

The first line names the process id of the Rust program (24129). The excerpt is in `desktop-notification/before-fix/daemon-excerpt.txt` and the raw lines are in `desktop-notification/before-fix/daemon-window-raw.txt`. A watcher on the process table saw the program and its Web UI child and no other child, so the program does not call osascript (`desktop-notification/before-fix/process-watch-summary.txt`).

The cause is in the two libraries under the channel. `notify-rust` 4.19 returns from `show` on macOS before it sends anything. The send happens when the handle is dropped, and the error of that send is thrown away. The library names Finder as the sender when the application has no bundle. This macOS refuses a legacy client that takes the identity of Finder, because Finder is a modern client of the notification service. So `show` returned `Ok`, the provider logged success, and the banner was gone. The health route of the Web UI could not show the failure either: it reports the manager of the Web UI process, which has no system provider, and shows `not_registered` for it (the oracle shows the same, `desktop-notification/before-fix/probe-output-oracle.txt`).

The oracle does not send a banner on this Mac either. Its desktop channel needs `plyer` and, on macOS, `pyobjus`. The Python of the probe has `plyer` and not `pyobjus`, so the oracle logs a warning at the start and skips the channel (the same file). The Rust channel needs no extra package.

### Which sender works

A small program (`evidence/final/scripts/r18-identity-probe-main.rs.txt`, built from `evidence/final/scripts/r18-identity-probe-Cargo.toml.txt`) sends one banner the way the product does, after naming a sender. The driver is `evidence/final/scripts/r18-identity-run.py.txt`. The records are in `desktop-notification/identity-probe/`.

| Sender | What the daemon did |
| --- | --- |
| Default (Finder) | Refused, as above. `show` waited 2.15 s for a confirmation that never came. |
| `com.apple.Terminal` | Accepted as a legacy client. The first banner made macOS ask whether Terminal may post notifications ("needs to ask for permissions to post notifications"). The banner was suppressed (style none) and went to the history when the setting changed. `show` returned after 0.12 s. |

I chose Terminal because it is on every Mac, the daemon accepts a legacy client under its name, and it names a place where the user finds the switch (System Settings, Notifications, Terminal).

### The fix

`crates/ai-intervention-agent/src/notify/providers/system.rs` names `com.apple.Terminal` once for the process, before the first send, through `notify_rust::set_application`. When macOS has no application with that name, the call fails, the provider logs the reason, and the channel stays off, as for any other refusal that the library reports. The code sits behind the macOS condition, so Linux and Windows build the same code as before. Two tests in `crates/ai-intervention-agent/tests/gap_notify_system_macos_sender.rs` lock the name and the once-only behavior without sending a banner. `docs/troubleshooting.md`, `docs/troubleshooting.zh-CN.md`, `docs/configuration.md` and `docs/configuration.zh-CN.md` tell the user that the banner comes from Terminal, that macOS asks once, and that a refused banner is not logged.

### After the fix

Two runs with the release binary built by the verification of this round (`evidence/final/round18/Q05-build.txt`). In both, `usernoted` took the program as a client of Terminal and logged that it presented the banner:

| Step in the daemon log | Run 1 (13:40:16) | Run 2 (13:43:51) |
| --- | --- | --- |
| Added legacy connection for com.apple.Terminal | yes (pid 88758) | yes (pid 91229) |
| Added request (the banner is held) | yes | not in the file (see below) |
| Delivering, then Presenting ... as banner | 0.13 s after the connection | 0.12 s after the connection |
| NotificationCenter takes the record (the sound step runs) | yes | yes |
| Received response, action contents | 2, at 13:40:18.14 and 13:40:19.42 | none |

The records are in `desktop-notification/after-fix-run1/` and `desktop-notification/after-fix-run2/`. The lines of the level Info were gone from the unified log a few minutes after the run, and the lines of the level Default were still there. So the later query for run 2 has no connection line and no request line. `daemon-blocks-at-run-time.txt` of run 2 was written at the time of the run and holds the connection line. The request line of run 2 is lost. For run 1 the same query ran two minutes after the run and holds both lines (`daemon-window-13-05-to-13-41.txt`).

Two events in these records are not mine.

- **The permission.** At 13:04:57 the identity probe made macOS show the permission request for Terminal (`desktop-notification/identity-probe/com.apple.Terminal.txt`). That file has two lines `Settings changed for source identifiers` (13:04:57.699 and 13:04:57.708). They come with the request, and the held banner has the style none after both of them: macOS files it without a banner. The file ends at 13:05:02 and does not hold the change that allowed Terminal. The window after it does (lines 3 to 6 of `desktop-notification/after-fix-run1/daemon-window-13-05-to-13-41.txt`): `Settings changed for source identifiers` at 13:05:02.985, and 0.1 s later the held banner is added again to the history with the visibility history, alert, lockscreen and allowsScreenWake. I did not answer the request. Someone at the Mac did, or macOS did, and the log does not say which. The setting is now "allowed" with the banner style. To undo it: System Settings, Notifications, Terminal.
- **The clicks.** Run 1 has two lines "Received response ... action: contents". They mean that something clicked the body of the banner, 1.9 s and 3.2 s after it appeared. I did not click, and run 2 has no such line, so neither the program nor macOS makes them. I took three samples of the idle time of the keyboard and mouse between 13:40 and 13:44, and each read 0.0 s to 0.2 s. I did not keep them, so that is my word and no record (the review of round 19 found this). It would mean that someone was working at the Mac. I do not know who clicked. For run 1 the clicks are a second sign that a banner was on the screen: something answered it.

I did not look at the screen and I took no screenshot. The claim that macOS presented the banner rests on the daemon log, and for run 1 also on the two clicks.

### A cost that I left

`show` returns about 2.1 s after the send, with a banner (2.09 s and 2.07 s) and without one (2.1 to 2.2 s before the fix). The library waits up to 2 seconds for a delivery callback (`kDeliveryTimeoutSecs` in the file notify.m of mac-notification-sys 0.6.15) and the process runs no main run loop that could deliver it. The wait is on a thread of the blocking pool, and the banner is on the screen 0.13 s after the send, so the user sees no delay. The cost is one blocked worker thread for 2 seconds per banner. The identity probe sends from the main thread, and there the library runs the run loop of that thread while it waits, so the same call returns in 0.12 s.

## Checks on the fix

The full verification ran on `7373a174` (`evidence/final/round18/`, 26 stages, all with exit code 0):

- Format and clippy with `-D warnings`: clean. The release build and the size gate: pass.
- `cargo test --workspace`: 4,414 tests passed, 0 failed, 0 ignored (4,412 in round 16 plus the two new ones).
- Contract: 284 scenarios pass, 0 fail. MCP validator on the release binary: 122 scenarios pass, 0 fail. End to end: 13 pass. The SDK client for Python: every check holds. The Bark key matrix: no secret that the oracle hides is written by the Rust program.
- The macOS wheel installs into a clean environment and passes the protocol checks of its smoke test.
- Whole Python suite: 6,436 passed, 3 skipped. Pre-commit hooks: pass. Audit links: 0 problems. The scan for warnings and errors in the logs: no match.
- The product diff since round 17 is the two files of the fix and its test: `git diff --name-only 4efde898 7373a174 -- crates src contract xtask Cargo.toml Cargo.lock rust-toolchain.toml packaging` (`evidence/final/round18/Q00c-product-since-round-17.txt`).

## What this does not show

- **The screen.** Nobody on my side looked at the banner. The user should switch on `system_enabled`, allow Terminal and look once. Round 23 looked: two runs, and the screen shows the banner (`evidence/final/product-review23/README.md`).
- **Other macOS versions.** Only 27.2.1 on arm64. Another version may treat a legacy client of Terminal in another way. The docs say that a refused banner is not logged, so a user who sees nothing knows where to look.
- **Linux and Windows.** The container was off, so the two legs did not run again for this commit. The new code sits behind the macOS condition. A reader can check that in the diff of `crates/ai-intervention-agent/src/notify/providers/system.rs`.
- **Other clients.** Claude Desktop and the Cursor IDE did not run. Only the agent runtime of Cursor did. The runs used one model at the low effort level.
- **The oracle with its extra package.** I did not install `pyobjus`, so there is no banner of the oracle to compare with.
- **The GitHub Actions workflow, macOS on Intel, a real Bark server.** Not run, as in the rounds before.

## Files

- `cursor-client/`, `cursor-client-compare-a.txt`: the client runs.
- `desktop-notification/before-fix/`, `desktop-notification/identity-probe/`, `desktop-notification/after-fix-run1/`, `desktop-notification/after-fix-run2/`: the banner.
- `evidence/final/round18/`: the stage logs of the full verification.
- Scripts, all kept as they ran, in `evidence/final/scripts/`: `own-r18-cursor-client.py.txt`, `r18-cursor-run.sh.txt`, `r18-tee-proxy.py.txt`, `copy-client-evidence-r18.py.txt`, `r18-compare-a.py.txt`, `own-r18-notify-probe.mjs.txt`, `r18-notify-run.py.txt`, `r18-notify-excerpt.py.txt`, `r18-spawn-watch.py.txt`, `r18-watch-summary.py.txt`, `r18-identity-run.py.txt`, `r18-identity-probe-main.rs.txt`, `r18-identity-probe-Cargo.toml.txt`, `r18-quick.sh.txt`, `final-rerun18.sh.txt`, `copy-evidence-r18.py.txt`, `build-readme-r18.py.txt`.
- The header of `own-r18-notify-probe.mjs.txt` says that a new task pushes to Bark only and that the self-test route sends the desktop banner. Both are wrong: the banners of this round came from the task, and the self-test route sends nothing that shows. Round 23 has the proof and the correction (`evidence/final/product-review23/README.md`).
