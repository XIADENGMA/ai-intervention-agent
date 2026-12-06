# original first line: #!/usr/bin/env python3
"""Add the paragraph about rounds 10 to 13 (the Firefox round) to docs/rust-rewrite/evidence/reviews/README.md.
Idempotent: the paragraph is replaced when it exists.

usage: reviews-readme-r13-edit.py <worktree>
"""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
README = ROOT / "docs/rust-rewrite/evidence/reviews/README.md"
text = README.read_text(encoding="utf-8")

paragraph = (
    "The reports of rounds 10 to 13 are about the Firefox round. The README of that round (`docs/rust-rewrite/evidence/final/firefox/README.md`) has a section for each review, "
    "with a table of what each finding was and what changed. Round 10 read the first two commits of the round (`2a0fa153`, `95149e7f`), round 11 read `5c323cc7`, round 12 read `41c8b05c` and round 13 read `22c5dd7c`. "
    "GLM and Muse were asked in each of the four rounds. DeepSeek and Gemini were last asked in round 7 (both had timed out in rounds 6 and 7), and neither was asked in rounds 8 to 12. In round 13 DeepSeek was asked and Gemini was not. The job of DeepSeek ended at the limit of 30 minutes (exit code 4), and its file, "
    "`round13-firefox-deepseek-partial.md`, is the findings file that the worker wrote while it ran, as it was returned: it has 8 rows and no verdict, and it is not a final report. "
    "The findings are 15 in round 10 (GLM 7, Muse 8), 11 in round 11 (GLM 6, Muse 5), 14 in round 12 (GLM 6, Muse 8) and 18 in round 13 (GLM 4, Muse 6, DeepSeek 8, where DeepSeek S1 is Muse F1). None was rejected. "
    "The first line of the log of each job of round 13 names the model: `GLM 5.3 Max` (1,350 s), `Muse Wonder Max` (488 s) and `DeepSeek V4.1 Flash 1017 Max` (the limit of 30 minutes)."
)
marker = "The reports of rounds 10 to 13 are about the Firefox round."
anchor = "A report of the first round (Muse Wonder, area D), the partial report of DeepSeek on area C and"
assert text.count(anchor) == 1
if marker in text:
    begin = text.index(marker)
    end = text.index("\n\n", begin)
    text = text[:begin] + paragraph + text[end:]
else:
    text = text.replace(anchor, paragraph + "\n\n" + anchor)
README.write_text(text, encoding="utf-8")
print("reviews README edited")
