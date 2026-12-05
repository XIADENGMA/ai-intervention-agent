"""The theme script of the browser tests gives Chromium all the frames that the sprout loop draws.

`tools/browser/s10_theme.mjs` samples the sprout loop at every animation frame (checks I-03 and I-04). On the
Mac that ran the checks, Chromium gave a page between 10 and 35 frames a second. The loop runs at 12 fps, so a
page that gets too few frames skips some, and the old page and the Rust page draw different sets of frames with
no change in either page. The script starts Chromium with the frame rate limit off. These tests pin that, and
that the README says why.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "tools" / "browser" / "s10_theme.mjs"
README = ROOT / "tools" / "browser" / "README.md"
FLAG = "--disable-frame-rate-limit"


def _script() -> str:
    return SCRIPT.read_text(encoding="utf-8")


def test_chromium_starts_without_the_frame_rate_limit_and_webkit_as_before() -> None:
    text = _script()
    found = re.search(
        r"function launchOptions\(engine\) \{\n(?P<body>.*?)\n\}\n", text, re.DOTALL
    )
    assert found, "the script has no function launchOptions(engine)"
    body = " ".join(found["body"].split())
    assert body == f'return engine === "chromium" ? {{ args: ["{FLAG}"] }} : {{}};', (
        body
    )


def test_every_browser_start_of_the_script_goes_through_launch_options() -> None:
    # Every call of `launch(`, in the bracket form, the dot form (`playwright.chromium.launch`)
    # and a call that the line breaks, not only the one that is there now.
    text = _script()
    starts = re.findall(r"\blaunch\(", text)
    assert len(starts) == 1, f"the script starts a browser {len(starts)} times"
    launches = re.findall(r"\blaunch\(([^\n]*)\)", text)
    assert launches == ["launchOptions(engine)"], launches


def _readme_section() -> str:
    text = README.read_text(encoding="utf-8")
    section = text.split("## Frames in Chromium", 1)
    assert len(section) == 2, "the README has no section 'Frames in Chromium'"
    return section[1].split("\n## ", 1)[0]


def test_the_readme_names_the_flag_the_script_and_the_test() -> None:
    body = _readme_section()
    for needle in (
        FLAG,
        "s10_theme.mjs",
        "launchOptions",
        "I-03",
        "I-04",
        "tests/test_browser_scripts_frame_rate.py",
    ):
        assert needle in body, f"the section does not mention {needle}"


def test_the_readme_keeps_the_figures_and_names_a_folder_that_exists() -> None:
    body = _readme_section()
    for figure in (
        "between 10 and 35 frames a second",
        "54 to 60",
        "12 fps",
        "59 frames in both pages",
        "7,000 a second",
        "12 busy loops",
    ):
        assert figure in body, f"the section lost the figure {figure!r}"
    named = re.search(r"`(docs/rust-rewrite/evidence/final/[^`]+/)`", body)
    assert named, "the section names no folder of evidence"
    assert (ROOT / named[1] / "README.txt").is_file(), named[1]
