"""Write `config/casefold.rs`: the table of `str.casefold()` of the Python baseline.

Python folds with Unicode 15.1 in the baseline interpreter. Rust's standard library has no case
folding, and the tables of a crate follow another Unicode version. So the table is taken from
the interpreter itself. Run from the repository root:

    PYTHONPATH=src python tools/golden/gen_casefold.py
"""

from __future__ import annotations

import sys
import unicodedata
from pathlib import Path

TARGET = (
    Path(__file__).resolve().parents[2]
    / "crates"
    / "ai-intervention-agent"
    / "src"
    / "config"
    / "casefold.rs"
)

HEADER = """//! `str.casefold()` of Python, from a table made by `tools/golden/gen_casefold.py`.
//!
//! Case folding is what the matching of suffix presets uses. It is not `to_lowercase`: `ß` folds
//! to `ss`, the final sigma folds to the plain sigma, and the Cherokee small letters fold to the
//! capitals. The table holds every code point that the baseline interpreter folds to something
//! else (Unicode {version}), so a character that is new in a later Unicode version stays as it is,
//! as it does in Python.

/// The folded text of `text`.
pub fn casefold(text: &str) -> String {{
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {{
        match TABLE.binary_search_by_key(&c, |(from, _)| *from) {{
            Ok(index) => out.push_str(TABLE[index].1),
            Err(_) => out.push(c),
        }}
    }}
    out
}}

#[rustfmt::skip]
static TABLE: [(char, &str); {count}] = [
"""


def rust_char(c: str) -> str:
    return f"'\\u{{{ord(c):x}}}'"


def rust_text(text: str) -> str:
    return '"' + "".join(f"\\u{{{ord(c):x}}}" for c in text) + '"'


def main() -> None:
    rows = []
    for code in range(0x110000):
        if 0xD800 <= code <= 0xDFFF:
            continue
        ch = chr(code)
        folded = ch.casefold()
        if folded != ch:
            rows.append((ch, folded))
    body = HEADER.format(version=unicodedata.unidata_version, count=len(rows))
    for ch, folded in rows:
        body += f"    ({rust_char(ch)}, {rust_text(folded)}),\n"
    body += "];\n"
    TARGET.write_text(body, encoding="utf-8")
    print(f"{TARGET}: {len(rows)} entries", file=sys.stderr)


main()
