"""The page CSP forbids `new Function`, so notification stripping must not compile JavaScript.

`boot.js` defines `globalThis.AIIA_stripMarkdown` from the same rules as
`strip_markdown.inc.js`. The wasm glue calls that global. A missing helper fails closed.
"""

from __future__ import annotations

from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
INC = ROOT / "crates" / "aiia-ui" / "src" / "notifications" / "strip_markdown.inc.js"
BOOT = ROOT / "crates" / "aiia-ui" / "loader" / "boot.js"
PLAIN = ROOT / "crates" / "aiia-ui" / "src" / "notifications" / "plain.rs"


def _compact(source: str) -> str:
    return "".join(source.split())


def _rules(source: str) -> str:
    start = source.index("const NOTIFICATION_MARKDOWN_FENCE")
    found = source.find("\nfunction stripMarkdown")
    if found < 0:
        found = source.find("\n  function stripMarkdown")
    if found < 0:
        found = source.find("\nexport function stripMarkdown")
    if found < 0:
        raise AssertionError("stripMarkdown function is missing")
    end = found
    return _compact(source[start:end])


def test_plain_rs_does_not_compile_javascript() -> None:
    text = PLAIN.read_text(encoding="utf-8")
    assert "Function::new_no_args" not in text
    assert "AIIA_stripMarkdown" in text
    assert "unwrap_or_default" in text


def test_boot_defines_the_same_strip_rules() -> None:
    boot = BOOT.read_text(encoding="utf-8")
    inc = INC.read_text(encoding="utf-8")
    assert "globalThis.AIIA_stripMarkdown = stripMarkdown" in boot
    assert boot.index("globalThis.AIIA_stripMarkdown = stripMarkdown") < boot.index(
        "await import("
    )
    assert _rules(boot) == _rules(inc)
    body = inc[inc.index("export function stripMarkdown") :].replace(
        "export function stripMarkdown", "function stripMarkdown", 1
    )
    assert _compact(body) in _compact(boot)
