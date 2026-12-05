What the files in this folder show

The question: in round 8 the Chromium half of the browser script s10_theme.mjs failed three checks
(I-03 "old dark: the loop comes back to its first frame", I-04 light, I-04 dark). Is that the product
or the test bench, and does the fix hold?

The answer: the test bench. In Chromium, on the Mac that ran the checks, a page gets between 10 and 35
animation frames a second, and the rate changes from minute to minute. The sprout loop runs at 12 fps, and
I-03 and I-04 look at every frame of it. A page that gets too few frames skips some. The old page
(lottie-web, unchanged since the Python product) fails the same checks as the Rust page, so neither page
changed. WebKit passes in the same minutes. When Chromium starts with --disable-frame-rate-limit, a page
that draws gets its frames back to back, and the three runs in the state that made the script fail drew
the same 59 frames in both pages.

The cause of the rate is not found. The files show what was measured, not why. The built-in display of this
Mac is a Liquid Retina XDR display. I did not test whether its adaptive refresh rate is the reason.

Where the failure came from

  ../round8/Q18-browser-all-both.txt
      The full browser run of round 8: s10_theme chromium 175/178, webkit 178/178. The other 31 pairs of
      script and engine passed. The Mac was busy then (a Linux run, tests, review jobs and the owner's own
      jobs: load 12 to 15).

  before-fix/
      Three runs of s10_theme.mjs alone in each engine, on the commit of round 8 (35fcc9bb), after round 8
      ended and with nothing else of mine running (load 6 to 9). Chromium: 173/178, 175/178, 173/178. WebKit:
      178/178 three times. summary.txt has the lines of I-03 and I-04 of each run (changes a second, frames in
      both pages). chromium-run-1-s10_theme.log is the whole log of run 1. The script that ran is
      ../scripts/s10-rerun.sh.txt with 3 runs and 0 busy loops.

  probe/
      s10_probe.mjs is s10_theme.mjs plus one printed line: how many animation frames the sampler got
      (s10-probe.diff.txt). before-fix-whole-script.txt: the whole script in Chromium, 77 to 101 ticks in 7.5 s
      (10 to 13 a second); the checks fail. before-fix-two-sections-summary.txt: the sprout section together
      with one of the sections first-paint, theme, tri-state; all three runs fail, with 80 to 125 ticks.
      before-fix-ps-*.txt: the number of Playwright browser processes and their summed CPU use (ps pcpu, in
      percent of one core) every 3 seconds during those runs: 6 processes in most samples, a mean of 8.5, 9.2
      and 11.0 % in the three files and a peak of 60, 51 and 57 %, so the browser was not short of CPU.
      later-sprout-only.txt, later-sections-summary.txt, later-ps-*.txt: the same scripts about 45 minutes
      later. At 11:33 the Mac reported keyboard input (HID idle time 0.0 to 0.2 s), and `UserIsActive` was 1 at
      11:34. Every run passes, with 121 to 262 ticks in 7.5 s. The summary file lists the three cases twice.
      The command ran once and the output file holds two passes; I did not find why. Both passes are green.
      Seen on the screen and not saved: one run of the sprout section alone at 10:47 passed, and
      `pmset -g assertions` showed UserIsActive 0 at 10:57:55 and at 11:11:37.

  raf-measure.txt
      How many animation frames a second Playwright's Chromium and WebKit gave to a page that does nothing
      and to a page that draws a canvas and reads it back at every frame (what the sampler does), run by
      ../scripts/s10-raf-measure.sh.txt with ../scripts/s10-raf-probe.mjs.txt. Chromium with default flags:
      20 to 35 a second in this state. WebKit: 54 to 60. Chromium with --disable-frame-rate-limit: a page
      that draws gets more than 7,000 frames a second (back to back). --disable-gpu-vsync alone changes
      nothing. In this run UserIsActive was already 1 in every part, so parts 3 and 4 do not separate the
      states. The figure of 10 frames a second for a blank page was seen on the screen at 10:58 and was not
      saved. What was saved from that hour are the probe runs above.

  before-fix-user-active/
      The same script, Chromium, with the user declared active (caffeinate -u): 178/178, 178/178, 176/178.
      The last run has two I-04 failures, one in each theme (light: 56 frames in the Rust page, 52 in the old
      page, 49 equal; dark: 54, 57, 53). Declaring the user active was not enough. With the assertion held,
      a page that draws a canvas got 21 to 30 frames a second in raf-measure.txt (part 3), and a page that
      gets fewer than 24 can skip a frame now and then.
      This series is the second try. The first try started the script from a command that ended, and the
      script was gone before it printed a result.

The fix and its checks. The runs below were made in a worktree at 62f48208 with the edit of
s10_theme.mjs that the fix commit holds, before that commit.

  after-fix/
      The same script with the flag, Chromium, three runs in the state of the Mac that made it fail:
      178/178 each. In every comparison: 12.0 changes a second, 59 different frames, 59 equal.

  after-fix-loaded/
      With 12 busy loops beside the script (load 25 to 30): 178/178, 178/178, 177/178. In run 3 the old
      page lacked one frame in the dark theme (59 frames in the Rust page, 58 in the old page, 58 equal).
      A Mac that busy can still make a page or the sampler miss a frame. This stays a limit of a test that
      samples a running animation. The script does not retry.

  control/
      The negative control. control-run.txt: the Rust page gets a sprout.json with another red channel
      (s10-control.diff.txt), section sprout only. I-04 fails in both themes, with 0 of 59 frames equal, so
      the check still sees a real difference with the flag on. The three I-06 failures in the same run come
      from the control: its route is registered after the blocking route of I-06 and answers first, and the
      details of the three failures show a canvas and no fallback.

  ../../frame-rate-guard-mutations.txt
      Nine mutations of the test that pins the flag, the launch function and the README text. All nine are
      caught.
