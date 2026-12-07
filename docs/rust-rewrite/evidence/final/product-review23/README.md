# Round 23: the banner on the screen

The goal of the branch is a pure Rust AI Intervention Agent that behaves as the Python original does. In round 18 the desktop channel sent a real banner on this Mac, and the proof was the log of the notification daemons of macOS. Nobody had looked at the screen. This round looked, twice, and the screen shows the banner. No product file changed.

## What was left

- `evidence/final/product-review18/README.md` says "I did not look at the screen and I took no screenshot", and it lists the screen as the first thing that the records do not show. Rounds 19 to 22 carried that forward (item 16 of the audit).
- The proof so far was indirect: the log of the Rust program says that the library showed the banner, and the log of `usernoted` says that the daemon presented it.

## What I did

- The probe is a copy of the probe of round 18 with a new text (`own-r23-banner-probe.mjs.txt`). It starts the release binary in its own room (own HOME, own configuration, own port) with `system_enabled = true` and the other channels off. It calls the tool `interactive_feedback` once through the TypeScript client of the MCP SDK, calls the self-test route of the Web UI, answers the task and closes. The question of the task is "R23 banner on the screen 通知 ✅".
- The binary has the sha256 `4905676ffa716687e0957431a262e681c3c3d4db213026e1963f2fa80a437829`, the same as the build of the verification of round 21 (`evidence/final/round21/Q05-build.txt`). No file under `crates/` changed between `4dbc9a21`, the commit of that build, and `2c0f43b3`, the commit that the records are made on.
- The driver (`banner-screen-run.py.txt`) takes small pictures of the screen with `screencapture`: the region 1092,26,420,150 in points (840 by 300 pixels), top right under the menu bar. It takes 3 frames before it starts the probe, a frame about every 0.18 s while the probe runs, and 14 frames after. It compares each frame with the three frames that it took before it started the probe (the baseline frames), and counts the rows of the 300 that differ from them (the smallest of the three counts). The header of the two timeline files says "the frames before"; it means the baseline frames. Thirty rows or more are marked.
- The two runs are two minutes apart (18:40 and 18:42). They took 61 and 57 frames. The raw frames are BMP files of about 1 MB each, and they stay outside the repository. The sha256 of every frame is in `frames-run1.sha256.txt` and `frames-run2.sha256.txt`.
- After the runs I read the unified log with `r18-notify-excerpt.py.txt`, the script of round 18, for the window of each run, within 4 minutes (macOS keeps those lines in memory only). The two extracts were written at 18:43:31 by their file times, about 3 minutes 20 seconds and 1 minute after the two requests (`evidence/final/product-review24/file-times-r23.txt`).

## What I saw

![The banner of run 1](banner.png)

`banner.png` is frame 9 of run 1, cut to the banner (696 by 124 pixels). It shows the icon of Terminal, the title "New question from your AI" and the text of the task, "R23 banner on the screen 通知 ✅", with the Chinese word and the emoji drawn correctly. Frame 9 of run 2, cut the same way, is byte for byte the same file (`banner-crops.sha256.txt`).

The title is the string of the key notify.newRequestTitle of the Python original, and `crates/ai-intervention-agent/src/i18n/catalog.rs` has the same string. The banner is the one that macOS makes for a legacy client named Terminal, so it has no name and no icon of the product. The docs say so (`docs/troubleshooting.md`).

| Step | Run 1 | Run 2 |
| --- | --- | --- |
| Program: the task is handed to the desktop channel | 18:40:10.546 | 18:42:30.840 |
| Daemon: connect, request, then "Presenting ... as banner" | 10.550, 10.558, 10.673 | 30.846, 30.857, 30.966 |
| Screen: first frame that differs from the baseline frames | 0.19 s after the request of the self-test, 237 rows | 0.05 s, 166 rows |
| Screen: the frames after it | 241 rows for about 4.5 s | 240, then 241 rows for about 4.5 s |
| Screen: the end | 229 and 94 rows at 5.05 s and 5.24 s, then 0 from 5.43 s | 241 and 153 rows at 4.98 s and 5.17 s, then 0 from 5.38 s |
| Program: "system notification shown" | 18:40:12.583 | 18:42:32.995 |
| Daemon: a line "Received response" (a click) | none | none |

- **The three sources agree.** The daemon presents the banner 0.13 s after the program hands it over (0.127 s and 0.126 s). No frame that was taken before the line of the daemon differs from the baseline frames. The first frame that differs is 0.14 s (run 1) and 0.02 s (run 2) after that line, and the frames are about 0.18 s apart. The line of the program comes 2.0 s and 2.2 s after the hand-over, because the library waits for the delivery callback before `show` returns (round 18).
- **The banner stays about 5 s and leaves without a click.** The first and the last frame that differ are 5.05 s and 5.12 s apart. The region has the same pixels in all frames before and after, so nothing else drew in it.
- **No click reached the banner.** The daemon has no line "Received response" in either run. In run 1 of round 18 it had two, and I did not know who made them.
- **The log and the screen agree.** In round 18 the log said "shown" and no banner came, because the sender was Finder. With the sender named Terminal the log and the screen agree in both runs.

## Where the banner comes from

- The MCP process sends it when the task is made: the log has `event=task.notified`, then "a send is queued provider=system" (`mcp-log-run1.txt`). In run 1 the daemon names the process 33979 as the client, and the Web UI process is 33981. In run 2 the numbers are 36647 and 36648. The Web UI process is a child of the MCP process.
- The text on the screen is the text of the task. I looked at frame 9 of each run, and for the other frames I counted rows. The count stays at 241 of 300, so no second banner came below the first, and the text of the self-test ("AIIA screen check") did not appear.
- The self-test route sends nothing that shows. Its answer is HTTP 200 with `success=true` and `providers_dispatched` set to system. The Web UI process logs "no provider is registered provider=system", then three retries with a WARNING each (`web-ui-log-run1.txt`). The health route says `not_registered` and `providers_count` 0 (`probe-run1.txt`).
- The Python original does the same. The health line of its run in round 18 is the same line (`evidence/final/product-review18/desktop-notification/before-fix/probe-output-oracle.txt`), and `docs/rust-rewrite/api/mcp-notifier.md` writes the design down, in the row of `init_notification_fn`: the desktop and sound channels are registered only in the process that starts the Web UI. I did not look in the history of the original for the reason of this split, and I changed nothing.

## Corrections of earlier records

- The header of the kept script `own-r18-notify-probe.mjs.txt` says: "A new task of the MCP tool pushes to Bark only, so the script uses the self-test route of the Web UI ..., which really sends one desktop notification when the channel is on". Both halves are wrong. A new task goes to the desktop channel as well (the Python original lists the system, sound and Bark channels for a new task in `server_feedback.py`, and the Rust program sends it, as the log shows), and the self-test route sends nothing that shows. The banners of rounds 18 and 19 came from the task. The script stays as it ran. `evidence/final/product-review18/README.md` has a sentence that points here.
- The headers of the two scripts of this round say the same two things. `own-r23-banner-probe.mjs.txt` is a copy of the header of the round-18 probe, and `banner-screen-run.py.txt` says that the self-test route "sends one desktop notification through the same channel that a real task uses". I wrote both before the runs, and the runs showed the premise wrong: the banner on the screen came from the task. Both scripts stay as they ran. The review of round 24 found that this correction named only the script of round 18 (`evidence/final/product-review24/README.md`).
- That README said "The screen. Nobody on my side looked at the banner". It still says so, as the record of that day, and now has a sentence that says round 23 looked.
- Item 16 of the audit said that nobody looked at the screen. It now says that round 23 did.

## What this round does not show

- One Mac, macOS 27.2.1 on arm64, two runs. Terminal was allowed since round 18, the daemon says `alertStyle:"banner"`, and a Focus mode did not hide the banner, because it was on the screen.
- The first banner on a Mac that has not decided about Terminal. Round 18 found that on macOS 27.2.1 it goes to the history of the notification center and not to the screen (`docs/troubleshooting.md` says so). This round did not repeat it.
- A click. Nobody clicked, and I did not click.
- A long text, Markdown in the text, and the sound. The probe turns the sound off.
- Other macOS versions, Linux and Windows.
- A second reader. Nobody but me looked at the frames, and no reviewer read this round.
- The rest of the screen. The raw frames hold the region under the menu bar, which has a part of a browser window. Only the banner is kept in the repository.

## Files

- `banner.png`, `banner-crops.sha256.txt`: the banner, and the sha256 of the two crops.
- `timeline-run1.txt`, `timeline-run2.txt`: the table of frames of each run, with the rows that differ.
- `frames-run1.sha256.txt`, `frames-run2.sha256.txt`: the sha256 of the raw frames.
- `probe-run1.txt`, `probe-run2.txt`: the output of the probe, with the health line and the lines of the server about notifications.
- `daemon-run1.txt`, `daemon-run2.txt`: the lines of `usernoted` and `NotificationCenter` that mark the steps of the banner.
- `mcp-log-run1.txt`, `mcp-log-run2.txt`: the standard error of the MCP process, the log of the Rust program.
- `web-ui-log-run1.txt`, `web-ui-log-run2.txt`: the log of the Web UI process.
- Scripts, all kept as they ran, in `evidence/final/scripts/`: `banner-screen-run.py.txt`, `own-r23-banner-probe.mjs.txt`, `prepare-r23.py.txt`, `records-r23.py.txt`, `decide-r23.py.txt`, `audit-r23-edit.py.txt` and `records-fix-r23.py.txt` (the corrections that I made after my own read, before a reviewer saw the README). The extracts of the daemons were made with `r18-notify-excerpt.py.txt`.
