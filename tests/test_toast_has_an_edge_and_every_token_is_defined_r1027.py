"""``var(--name)`` in UI code must resolve.

Undefined CSS variables invalidate whole declarations. The test scans first-party assets for
``var()`` without a matching token definition.

The Rust cutover removed the Python code that this file tested. The four tests that read the removed ``app.js`` are gone. The scan of the tokens in the files that stay remains. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1] / "src" / "ai_intervention_agent"
STATIC = PACKAGE / "static"

VENDOR_JS = {"marked.js", "prism.js", "tex-mml-chtml.js"}


def _first_party_sources() -> list[Path]:
    css = [p for p in (STATIC / "css").glob("*.css") if ".min." not in p.name]
    js = [
        p
        for p in (STATIC / "js").glob("*.js")
        if ".min." not in p.name and p.name not in VENDOR_JS
    ]
    return sorted([*css, *js, *(PACKAGE / "templates").glob("*.html")])


def _tokens() -> tuple[set[str], dict[str, set[str]]]:
    """The custom properties the first-party files define, and where each ``var()`` without a
    fallback is used."""
    defined: set[str] = set()
    unguarded: dict[str, set[str]] = {}
    for path in _first_party_sources():
        text = path.read_text(encoding="utf-8", errors="replace")
        defined.update(re.findall(r"(--[\w-]+)\s*:", text))
        defined.update(re.findall(r"setProperty\(\s*['\"](--[\w-]+)['\"]", text))
        for name in re.findall(r"var\(\s*(--[\w-]+)\s*\)", text):
            unguarded.setdefault(name, set()).add(path.name)
    return defined, unguarded


class TestEveryTokenIsDefined:
    def test_control_the_scan_sees_the_tokens(self) -> None:
        defined, unguarded = _tokens()
        assert len(defined) >= 60, len(defined)
        assert len(unguarded) >= 30, len(unguarded)
        assert {"--bg-tertiary", "--border-primary", "--shadow-lg"} <= defined
        names = {path.name for path in _first_party_sources()}
        assert {"main.css", "state.js", "web_ui.html"} <= names, sorted(names)

    def test_nothing_uses_a_token_that_nobody_defines(self) -> None:
        defined, unguarded = _tokens()
        missing = {
            name: sorted(files)
            for name, files in unguarded.items()
            if name not in defined
        }
        assert not missing, missing
