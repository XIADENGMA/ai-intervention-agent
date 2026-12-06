# original first line: #!/usr/bin/env python3
"""Edit docs/rust-rewrite/evidence/final/firefox/README.md for the streams-many windows of round 11. Idempotent.

usage: readme-r11-f3-edit.py <worktree> <decision row of the streams runs>

Each edit has an old text that occurs once, or a new text that is in the file already (then it does nothing).
The numbers in the new text are read from probes/streams-many-windows.txt of the worktree, so that the README says what the file says.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
ROW = sys.argv[2]
FOLDER = ROOT / "docs" / "rust-rewrite" / "evidence" / "final" / "firefox"
README = FOLDER / "README.md"
WINDOWS = (FOLDER / "probes" / "streams-many-windows.txt").read_text(encoding="utf-8")

# the facts, from the file
starts = set(re.findall(r"\| (?:firefox|chromium|webkit) \| (\d{4}-\d\d-\d\d \d\d:\d\d:\d\d) \|", WINDOWS))
ends = re.findall(r"\| (?:firefox|chromium|webkit) \| \d{4}-\d\d-\d\d \d\d:\d\d:\d\d \| \d{4}-\d\d-\d\d (\d\d:\d\d:\d\d) \|", WINDOWS)
events = re.findall(r"^  \d{4}-\d\d-\d\d (\d\d:\d\d:\d\d)\.\d{3} ", WINDOWS, re.M)
offsets = re.findall(r"inside the window, the first at (\d\d:\d\d:\d\d), ([\d,]+) s after the start", WINDOWS)
samples = re.findall(r"Samples \(every 60 s\) after the first event: (\d+), of which (\d+) show 20 open and 0 ended", WINDOWS)
assert len(starts) == 1 and len(ends) == 3 and len(offsets) == 3 and len(samples) == 3, (starts, ends, offsets, samples)
assert len({e for e in events}) == 1, events
assert all(a == b for a, b in samples), samples
START = next(iter(starts)).split(" ")[1]
EVENT = events[0]
END_FIRST, END_LAST = min(ends), max(ends)
OFFSET = offsets[0][1]
assert all(o[1] == OFFSET for o in offsets), offsets
AFTER = samples[0][0]
assert "Result: a network change of the host fell inside the window of each of the three runs." in WINDOWS
C429 = {}
for engine in ("chromium", "webkit", "firefox"):
    out = (FOLDER / "probes" / f"streams-many-{engine}.out.txt").read_text(encoding="utf-8")
    last = re.findall(r"console lines (\d+)", out)[-1]
    c429 = len(re.findall(r"console error: Failed to load resource: the server responded with a status of 429", out))
    assert int(last) == c429, (engine, last, c429)  # every counted console line is a 429
    C429[engine] = int(last)

# the audit edit reads the same facts from the numbers file
import json

NUMBERS_FILE = Path("/private/tmp/k02/r11-numbers.json")
numbers = json.loads(NUMBERS_FILE.read_text())
numbers["streams_facts"] = {
    "start": START, "end_first": END_FIRST, "end_last": END_LAST, "event": EVENT, "offset": OFFSET, "after": AFTER,
    "c429": C429,
}
NUMBERS_FILE.write_text(json.dumps(numbers, indent=1) + "\n")

text = README.read_text(encoding="utf-8")


def swap(old: str, new: str) -> None:
    global text
    if new in text:
        print(f"skip (done): {old[:60]!r}")
        return
    if text.count(old) != 1:
        sys.exit(f"readme-r11-f3-edit: {text.count(old)} matches for {old[:80]!r}")
    text = text.replace(old, new)
    print(f"edited: {old[:60]!r}")


# 1. the table row of the probes
swap(
    "| `streams-many` | 20 or 30 Rust pages that hold an event stream for 22 to 30 minutes, with a network change of the host in the window | ",
    "| `streams-many` | 20 or 30 Rust pages that hold an event stream for 30 to 35 minutes, with a network change of the host in the window | ",
)
swap(
    "Firefox with the preference of the harness, Chromium and WebKit, 20 pages, 22 min, with the event of 01:04:22 inside: 20 of 20 streams stayed open in each engine, and no page wrote the line. |",
    f"Firefox with the preference of the harness, Chromium and WebKit, 20 pages each, 35 min, started together at {START} (round 11): the event of {EVENT} fell {OFFSET} s into each run, 20 of 20 streams stayed open in each engine to the end, "
    f"all {AFTER} samples after the event show 20 open and 0 ended, and no page wrote the line (`probes/streams-many-windows.txt`). |",
)

# 2. the evidence bullet
OLD_BULLET_START = "- `probes/streams-many-firefox.out.txt`, `streams-many-chromium.out.txt` and `streams-many-webkit.out.txt`: 20 Rust pages in each engine for 22 minutes, with the event of 01:04:22 in the window."
new_bullet = (
    f"- `probes/streams-many-firefox.out.txt`, `streams-many-chromium.out.txt` and `streams-many-webkit.out.txt`: 20 Rust pages in each engine for 35 minutes, started together at {START} and ended at {END_FIRST} to {END_LAST}. "
    f"Firefox ran with the preference of the harness. `probes/streams-many-host-events.txt` is the record of `log stream` on `configd` for the same time: one network change of the host at {EVENT}, {OFFSET} s after the start of each run. "
    "`probes/streams-many-windows.txt` lists the windows and the samples around the event. "
    f"In all three engines 20 of 20 streams were open at the end, each of the {AFTER} samples after the event shows 20 open and 0 ended, the proxy saw no stream end, and no page wrote an interruption line. "
    f"The {C429['chromium']} lines of Chromium and the {C429['webkit']} lines of WebKit are status 429 answers of the old server to the first loads (the probe opens its pages in a few seconds). They are not about streams, and the Firefox run printed none. "
    f"The first runs of this kind (22 minutes, `superseded/streams-many-<engine>-noclock.out.txt`) printed no clock time, so their outputs do not show that an event fell inside the window. They said 20 of 20 streams stayed open, and the text that cited them said that the event of 01:04:22 was inside. Round 11 repeated the runs with clocks (`decisions.tsv:{ROW}`)."
)
start = text.find(OLD_BULLET_START)
if new_bullet in text:
    print("skip (done): bullet")
elif start >= 0:
    end = text.index("\n", start)
    text = text[:start] + new_bullet + text[end:]
    print("edited: bullet")
else:
    sys.exit("readme-r11-f3-edit: the bullet of the streams runs is not found")

# 3. what this does not cover
swap(
    "none in 20 streams of each engine across the event of 01:04:22.",
    f"none in 20 streams of each engine across the event of {EVENT} (the runs of round 11, which have clock times).",
)

# 4. the answer to the guess of GLM, in the table of round 11
swap(
    "The old outputs cannot confirm it, and the runs are being repeated with clock times. |",
    f"The old outputs cannot confirm it. The runs were repeated with clock times and the record of the host events (`probes/streams-many-windows.txt`): the event of {EVENT} fell {OFFSET} s into each run, and 20 of 20 streams stayed open in each engine. |",
)

README.write_text(text, encoding="utf-8")
print("README written" if text else "")
