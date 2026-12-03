"""Record the text rules that `local_images.py` takes from Python itself.

The image scanner leans on `re`, `str.lower`, `str.isspace`, `html.unescape`, `html.escape`,
`urllib.parse.unquote` and `urllib.parse.quote`. The Rust port has no regex for the tag and
attribute patterns, because Python's `\\w`, `\\b`, `\\s` and `re.IGNORECASE` rules are not the
rules of the `regex` crate. This recorder fixes what Python does, character by character, so that
the hand-written code can be tested against it.

Sets:

- `candidates`: `has_image_candidates` on a prompt.
- `image_url`: the URL of image `index` of a task id, which goes through `quote(safe="")`.
- `unquote`, `unescape`, `escape`: the helpers on one text.
- `numeric_refs`: every number of `&#N;` and `&#xN;` whose text is not just `chr(N)`.
- `chars`: sets of code points, as inclusive ranges, found by running the real patterns of the
  module on every code point:
  - `word`: `\\w`.
  - `space`: `\\s`.
  - `after_img`: the character after `<img` for which `<img` + c + ` >` is a tag.
  - `before_src`: the character before `src` that blocks `src=x` from being an attribute.
  - `twins`: for each letter of `img` and `src`, the characters that stand for it under
    `re.IGNORECASE`.
  - `candidate_twins`: the same for the three letters of `<img` in `has_image_candidates`.
  - `lower_to_ascii`: the characters outside ASCII whose `lower()` is ASCII.
  - `unreserved`: the characters that `quote(safe="")` leaves as they are.

Every input is the same on every run: the generators use seeded `random.Random` objects.
"""

from __future__ import annotations

import html
import html.entities
import random
import re
from typing import Any
from urllib.parse import quote, unquote

from _util import TRICKY_CHARS, isolate_config, ranges, write_vectors

isolate_config()

from ai_intervention_agent import local_images as li  # noqa: E402

ALL_CODE_POINTS = [cp for cp in range(0x110000) if not 0xD800 <= cp <= 0xDFFF]


def sweep(predicate: Any) -> list[list[int]]:
    """The code points for which `predicate(chr(cp))` holds, as inclusive ranges."""
    return ranges([cp for cp in ALL_CODE_POINTS if predicate(chr(cp))])


# --- has_image_candidates ---------------------------------------------------------------------

CANDIDATE_PIECES = [
    "![",
    "!",
    "[",
    "<img",
    "<IMG",
    "<Img",
    "<iMg",
    "<imG",
    "<\u0130mg",
    "<\u0131mg",
    "<i\u0307mg",
    "<\u212amg",
    "<im",
    "img",
    "<",
    ">",
    " ",
    "\n",
    "x",
    "\u00e9",
    "\U0001f600",
    "&lt;img",
    "<\\img",
    "<img>",
    "<img src='a.png'>",
    "![a](b.png)",
    "`",
    "\u017f",
    "\x00",
]


def record_candidates() -> list[dict[str, Any]]:
    prompts = [
        "",
        "plain text",
        "![",
        "!",
        "[",
        "![]",
        "! [",
        "<img",
        "<IMG",
        "<imG src=x>",
        "< img",
        "<im g",
        "<imag",
        "an <img> inside",
        "<\u0130mg>",
        "<\u0131mg>",
        "![a](b)",
        "text ![a](b) text",
        "\\![a](b)",
        "`![a](b)`",
        "<img\n",
        "<\nimg",
        "x" * 1000 + "![",
        "x" * 1000 + "<IMG",
        "x" * 1000,
    ]
    rng = random.Random(10)
    for _ in range(600):
        count = rng.randint(0, 8)
        prompts.append("".join(rng.choice(CANDIDATE_PIECES) for _ in range(count)))
    return [
        {"prompt": prompt, "out": li.has_image_candidates(prompt)} for prompt in prompts
    ]


# --- image_url --------------------------------------------------------------------------------


def record_image_url() -> list[dict[str, Any]]:
    ids = [
        "",
        "task-1",
        "my-project-0123456789abcdef0123456789abcdef",
        "a b",
        "a/b",
        "a?b#c",
        "a%b",
        "a%2Fb",
        "~tilde",
        "under_score.dot-dash",
        "\u00e9",
        "\u4e2d\u6587-project-1",
        "\U0001f600",
        "\u0130\u0131\u017f\u212a",
        "a\x00b",
        "a\nb",
        "a\\b",
        "a'b\"c<d>e",
        "A" * 300,
        "\u00e9" * 50,
    ]
    rng = random.Random(11)
    alphabet = TRICKY_CHARS + list("%/?#[]@!$&'()*+,;=~")
    for _ in range(300):
        ids.append("".join(rng.choice(alphabet) for _ in range(rng.randint(0, 16))))
    cases = []
    for number, task_id in enumerate(ids):
        for index in (0, 1, 7, 255, 100000):
            if number % 4 and index not in (0, 7):
                continue
            cases.append(
                {
                    "task_id": task_id,
                    "index": index,
                    "out": li.image_url(task_id, index),
                }
            )
    return cases


# --- unquote ----------------------------------------------------------------------------------

UNQUOTE_PIECES = [
    "%",
    "%%",
    "%2",
    "%25",
    "%2F",
    "%2f",
    "%00",
    "%0",
    "%G0",
    "%g1",
    "%C3",
    "%A9",
    "%C3%A9",
    "%E2%82%AC",
    "%E2%82",
    "%E2",
    "%F0%9F%98%80",
    "%F0%9F",
    "%FF",
    "%FE",
    "%80",
    "%BF",
    "%C0%80",
    "%ED%A0%80",
    "%F4%90%80%80",
    "%C3%28",
    "%e2%82%ac",
    "a",
    "b",
    "/",
    ".",
    " ",
    "\u00e9",
    "\u4e2d",
    "\U0001f600",
    "\u00a0",
    "\u2028",
    "\x7f",
    "\n",
    "\t",
    "?",
    "#",
    "\ud7ff",
]


def record_unquote() -> list[dict[str, Any]]:
    texts = [
        "",
        "plain",
        "%41%42%43",
        "a%20b",
        "%",
        "100%",
        "%zz",
        "%4",
        "%4G",
        "%-1",
        "%+1",
        "%\u0661\u0662",
        "\u00e9%C3%A9",
        "%C3\u00e9",
        "\u00e9%A9",
        "%C3%A9\u00e9%C3",
        "%E2\u20ac",
        "%E2%82\u20ac",
        "..%2f..%2fetc%2fpasswd",
        "%2e%2e/%2e%2e",
        "%252e",
        "%00",
        "a%00b",
        "%0a",
        "%F0%9F%98",
        "%F0%9F%98%80%F0%9F%98%80",
        "%ff%fe%fd",
    ]
    rng = random.Random(12)
    for _ in range(1500):
        count = rng.randint(0, 9)
        texts.append("".join(rng.choice(UNQUOTE_PIECES) for _ in range(count)))
    # Bytes of all values, as `%XX`, alone and between letters.
    for value in range(256):
        texts.append(f"%{value:02X}")
        texts.append(f"a%{value:02x}b")
        texts.append(f"%{value:02X}%{value:02X}")
        texts.append(f"%{value:02X}\u00e9")
    # Two and three bytes, every pair of leading byte and next byte.
    for lead in range(0xC0, 0xF8):
        for second in (0x00, 0x7F, 0x80, 0x8F, 0x90, 0x9F, 0xA0, 0xBF, 0xC0):
            texts.append(f"%{lead:02X}%{second:02X}")
            texts.append(f"%{lead:02X}%{second:02X}%80")
            texts.append(f"%{lead:02X}%{second:02X}%80%80")
    return [{"text": text, "out": unquote(text)} for text in texts]


# --- html.unescape and html.escape -------------------------------------------------------------


def record_unescape() -> list[dict[str, Any]]:
    texts = [
        "",
        "no entity",
        "&",
        "&&",
        "&;",
        "&#",
        "&#;",
        "&#x",
        "&#X;",
        "&#65",
        "&#65;",
        "&#0065;",
        "&#x41",
        "&#X41;",
        "&#x0041;",
        "&#65x;",
        "&#xZ;",
        "&#xg1;",
        "&#9999999999;",
        "&#x110000;",
        "&#x10FFFF;",
        "&#x10ffff;",
        "&#xD800;",
        "&#xDFFF;",
        "&#0;",
        "&#13;",
        "&#128;",
        "&#129;",
        "&#159;",
        "&#160;",
        "&#1;",
        "&#11;",
        "&#127;",
        "&#xFDD0;",
        "&#xFFFE;",
        "&amp;",
        "&amp",
        "&AMP;",
        "&Amp;",
        "&amp;amp;",
        "&ampfoo",
        "&ampfoo;",
        "&amp;foo",
        "&lt",
        "&lt;",
        "&gt",
        "&gt;",
        "&quot;",
        "&quot",
        "&apos;",
        "&apos",
        "&nbsp;",
        "&nbsp",
        "&notit;",
        "&notin;",
        "&not",
        "&notit",
        "&copy",
        "&copy2025",
        "&copy;",
        "&COPY;",
        "&Copy;",
        "&reg",
        "&eacute;",
        "&eacutex",
        "&eacutex;",
        "&NotEqualTilde;",
        "&bne;",
        "&fjlig;",
        "&unknown;",
        "&unknown",
        "&x;",
        "&xx",
        "&xx;",
        "&a",
        "&a;",
        "&lt&gt",
        "&lt;&gt;",
        "&lt &gt;",
        "&lt\t&gt\n&amp\x0c&amp\x0b",
        "&\u00e9;",
        "&\u00e9",
        "&amp\u00e9",
        "a&b",
        "a & b",
        "a&b;c",
        "&" * 5,
        "&#38;#38;",
        "&amp;#38;",
        "&#x26;amp;",
        "x" * 40 + "&amp;",
        "&" + "a" * 32,
        "&" + "a" * 33,
        "&" + "a" * 32 + ";",
        "&" + "a" * 33 + ";",
        "&" + "l" * 31 + "t",
        "&lt" + "a" * 40,
        "&lt" + "a" * 40 + ";",
        "&#" + "1" * 50 + ";",
        "&#" + "0" * 50 + "65;",
        "&#x" + "0" * 50 + "41;",
        "&#" + "9" * 1000 + ";",
        "&#x" + "F" * 1000 + ";",
        "&#65;&#66;&#67;",
        "&#65;;",
        "&#65 ;",
        "&#x41;&#x42;",
        "\u00e9&amp;\u4e2d",
        "&amp;\U0001f600&lt;",
    ]
    names = sorted(html.entities.html5)
    for name in names:
        texts.append("&" + name)
        texts.append("&" + name + "x")
        texts.append("&" + name + "x;")
        texts.append("&" + name + "9")
        texts.append("&" + name + "&" + name)
    rng = random.Random(13)
    pieces = [
        "&",
        "&#",
        "&#x",
        "#",
        ";",
        "amp",
        "lt",
        "gt",
        "not",
        "copy",
        "eacute",
        "65",
        "4",
        "x",
        "X",
        "F",
        "g",
        " ",
        "\t",
        "\n",
        "\x0c",
        "\x0b",
        "<",
        "\u00e9",
        "\U0001f600",
    ]
    for _ in range(2500):
        count = rng.randint(0, 10)
        texts.append("".join(rng.choice(pieces) for _ in range(count)))
    return [{"text": text, "out": html.unescape(text)} for text in texts]


def record_numeric_refs() -> dict[str, Any]:
    """The numbers whose reference does not give `chr(N)`, for decimal and for hex."""
    decimal: list[list[Any]] = []
    hexadecimal: list[list[Any]] = []
    for number in range(0x110000 + 16):
        wanted = chr(number) if number <= 0x10FFFF else None
        out = html.unescape(f"&#{number};")
        if out != wanted:
            decimal.append([number, out])
        out_hex = html.unescape(f"&#x{number:x};")
        if out_hex != wanted:
            hexadecimal.append([number, out_hex])
    assert decimal == hexadecimal
    # Without the closing `;` the reference reads the same.
    for number, out in decimal[:64]:
        assert html.unescape(f"&#{number}") == out
    return {"last": 0x110000 + 15, "exceptions": decimal}


def record_escape() -> list[dict[str, Any]]:
    texts = [
        "",
        "plain",
        "&",
        "<",
        ">",
        '"',
        "'",
        "&amp;",
        "&lt;b&gt;",
        "<img src=\"a.png\" alt='x'>",
        "a&b<c>d\"e'f",
        "\u00e9\u4e2d\U0001f600",
        "\U0001f5bc\ufe0f (image not shown: file not found) /a b/c.png",
    ]
    rng = random.Random(14)
    alphabet = [*"&<>\"'ab;#x ", "\u00e9", "\U0001f600"]
    for _ in range(200):
        texts.append("".join(rng.choice(alphabet) for _ in range(rng.randint(0, 14))))
    return [{"text": text, "out": html.escape(text)} for text in texts]


# --- the sets of characters --------------------------------------------------------------------


def record_chars() -> dict[str, Any]:
    word = re.compile(r"\w")
    space = re.compile(r"\s")
    out: dict[str, Any] = {
        "word": sweep(lambda c: word.match(c) is not None),
        "space": sweep(lambda c: space.match(c) is not None),
        "after_img": sweep(
            lambda c: li._IMG_TAG_RE.match("<img" + c + " >") is not None
        ),
        "before_src": sweep(lambda c: li._SRC_ATTR_RE.search(c + "src=x") is None),
    }
    twins: dict[str, list[list[int]]] = {}
    for letter, template in (
        ("i", "<{}mg>"),
        ("m", "<i{}g>"),
        ("g", "<im{}>"),
    ):
        twins[letter] = sweep(
            lambda c, t=template: li._IMG_TAG_RE.match(t.format(c)) is not None
        )
    for letter, template in (
        ("s", "{}rc=x"),
        ("r", "s{}c=x"),
        ("c", "sr{}=x"),
    ):
        twins[letter] = sweep(
            lambda c, t=template: li._SRC_ATTR_RE.search(t.format(c)) is not None
        )
    out["twins"] = twins
    out["candidate_twins"] = {
        letter: sweep(
            lambda c, t=template: li.has_image_candidates(t.format(c)) is True
        )
        for letter, template in (
            ("i", "<{}mg"),
            ("m", "<i{}g"),
            ("g", "<im{}"),
            ("lt", "{}img"),
        )
    }
    out["lower_to_ascii"] = sweep(
        lambda c: not c.isascii() and c.lower().isascii() and c.lower() != ""
    )
    out["unreserved"] = sweep(lambda c: quote(c, safe="") == c)
    return out


def main() -> None:
    data = {
        "candidates": record_candidates(),
        "image_url": record_image_url(),
        "unquote": record_unquote(),
        "unescape": record_unescape(),
        "numeric_refs": record_numeric_refs(),
        "escape": record_escape(),
        "chars": record_chars(),
    }
    write_vectors("local_images_text", data)


if __name__ == "__main__":
    main()
