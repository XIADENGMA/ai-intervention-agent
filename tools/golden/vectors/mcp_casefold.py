"""Record `str.casefold()` for every code point and for strings that mix them.

The Rust side keeps a generated table (`config/casefold.rs`) that the MCP code shares. This file
records the answers of the oracle on its own, so the replay test can check the table against it.
"""

from __future__ import annotations

import random

from _util import write_vectors


def main() -> None:
    changed = {}
    for code in range(0x110000):
        if 0xD800 <= code <= 0xDFFF:
            continue
        char = chr(code)
        folded = char.casefold()
        if folded != char:
            changed[f"{code:x}"] = folded

    rng = random.Random(33)
    codes = [
        *range(0x20, 0x7F),
        *(0xDF, 0x130, 0x131, 0x3A3, 0x3C2, 0x3C3, 0x1E9E, 0xFB00, 0xFB06, 0x1F88),
        *range(0x4E00, 0x4E10),
        *range(0x10400, 0x10410),
    ]
    pool = [chr(code) for code in codes]
    texts = ["", "Straße", "STRASSE", "ΟΔΥΣΣΕΥΣ", "Σίσυφος", "İstanbul", "ǅ", "ᾈ"]
    for _ in range(400):
        texts.append("".join(rng.choice(pool) for _ in range(rng.randint(0, 12))))
    write_vectors(
        "mcp_casefold",
        {
            "changed": changed,
            "texts": [{"in": text, "out": text.casefold()} for text in texts],
        },
    )


if __name__ == "__main__":
    main()
