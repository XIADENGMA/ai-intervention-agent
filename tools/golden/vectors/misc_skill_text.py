"""Record vectors for the text rules of the skill catalog.

`skill_catalog.py` reads the head of a `SKILL.md` or a command file, parses a small part of YAML,
and chooses the word that goes after the `/`. The replay in
`crates/ai-intervention-agent/tests/vectors_misc_skill_text.rs` calls the Rust copies on the same
inputs.

Seven sets:

- `frontmatter`: `parse_frontmatter`, as `[text, [[key, value], ...], body]`.
- `entries`: `build_entry`, as `[text, fallback, kind, source, entry or null]`. The texts of the
  first set are reused, plus command files with a body and a `user-invocable` value.
- `tokens`: `slash_token`, as `[name, description, fallback, token]`.
- `clips`: `_clip`, as `[text, limit, clipped]`.
- `decode`: `bytes.decode("utf-8", errors="replace")`, as `[hex, text]`. It is the read of a file head.
- `classes`: the code points that the patterns of the module match, as inclusive ranges. The
  patterns use `\\s` and `IGNORECASE`, and both reach beyond ASCII.
- `letters`: the code points that match each letter of `trigger name`, as ranges.

A lone surrogate is a valid `str` in Python and no `String` in Rust. A double quoted value can
make one with an escape such as `\\ud800`. The recorder writes U+FFFD in its place, which is what
the Rust port gives (decision D1). No input here holds a lone surrogate, so the case order of
a sort is not touched by it.
"""

from __future__ import annotations

import random
import re
import sys
from pathlib import Path
from typing import Any, Literal

sys.path.insert(0, str(Path(__file__).parent))

from _util import (
    TRICKY_CHARS,
    case_mix,
    isolate_config,
    ranges,
    write_vectors,
)

isolate_config()

from ai_intervention_agent import skill_catalog as sc  # noqa: E402

rng = random.Random(2020)

_LONE_SURROGATE = re.compile("[\ud800-\udfff]")


def scrub(text: str) -> str:
    return _LONE_SURROGATE.sub("\ufffd", text)


def mutate(text: str, alphabet: list[str]) -> str:
    chars = list(text)
    for _ in range(rng.randint(1, 3)):
        op = rng.choice(["del", "ins", "sub", "dup", "swap"])
        pos = rng.randint(0, max(len(chars) - 1, 0))
        if op == "del" and chars:
            del chars[pos]
        elif op == "ins":
            chars.insert(pos, rng.choice(alphabet))
        elif op == "sub" and chars:
            chars[pos] = rng.choice(alphabet)
        elif op == "dup" and chars:
            chars.insert(pos, chars[pos])
        elif op == "swap" and len(chars) > 1:
            other = rng.randint(0, len(chars) - 1)
            chars[pos], chars[other] = chars[other], chars[pos]
    return "".join(chars)


# The parts that a front matter is built from.
KEYS = [
    "name",
    "name",
    "name",
    "description",
    "description",
    "description",
    "when_to_use",
    "user-invocable",
    "allowed-tools",
    "metadata",
    "license",
    "a",
    "a.b",
    "a_b",
    "A-1",
    "x y",
    "k:v",
    "1",
    "\u540d\u524d",
    "\u0130",
    "\u017f",
    "\u212a",
    " name",
    "- name",
    "?",
    "# name",
]
SEPARATORS = [
    ": ",
    ": ",
    ": ",
    ": ",
    ":",
    " : ",
    ":\t",
    ":  ",
    "\t:",
    " :",
    ":\u00a0",
    ": \u00a0",
]
WORDS = [
    "alpha",
    "beta gamma",
    "x",
    "Deploy the app",
    "\u4e2d\u6587 \u8bf4\u660e",
    "\U0001f600 emoji",
    "a-b_c",
    "http://x.y/z",
    "50% off",
    "it's",
    'say "hi"',
    "back\\slash",
    "tab\there",
    "nbsp\u00a0here",
    "a:b",
    "a: b",
    "a #b",
    "a# b",
    "- dash",
    "# hash",
    "-",
    "?",
    "!tag",
    "&anchor",
    "*alias",
    "`tick`",
    "|pipe",
    ">gt",
    "null",
    "true",
    "false",
    "No",
    "OFF",
    "0",
    "yes",
    "trigger name: go-now",
    "\u89e6\u53d1\u540d\uff1ashipit",
    "word " * 30,
    "w" * 70,
    "e\u0301",
    "\u3000wide\u3000",
]
ESCAPES = [
    "\\n",
    "\\t",
    "\\r",
    "\\0",
    '\\"',
    "\\\\",
    "\\/",
    "\\ ",
    "\\x41",
    "\\x4",
    "\\xZZ",
    "\\u00e9",
    "\\u00E9",
    "\\u12",
    "\\u12G4",
    "\\U0001F600",
    "\\U0001f600",
    "\\U00110000",
    "\\UFFFFFFFF",
    "\\ud800",
    "\\uDFFF",
    "\\q",
    "\\\u00e9",
    "\\u0000",
    "\\u0020",
]
COMMENTS = [" # c", "\t# c", " #c", "#c", " #", " # a # b", "  \t # x"]
CONTINUATIONS = [
    "  more words",
    "\tmore words",
    " ",
    "",
    "  # comment",
    "   ",
    "  - item",
    " k: v",
    "  'quoted'",
    '  "quoted"',
    "  more # c",
    "  \u3000x",
    "- not indented",
    "x: not indented",
    "  [flow]",
    "    deep",
]


def word() -> str:
    return rng.choice(WORDS)


def double_quoted() -> str:
    parts = []
    for _ in range(rng.randint(0, 4)):
        parts.append(rng.choice(ESCAPES) if rng.random() < 0.6 else word())
    text = "".join(parts)
    tail = rng.choice(['"', '"', '"', '" tail', '" # c', "", '"\\', '"x"'])
    return '"' + text + tail


def single_quoted() -> str:
    parts = []
    for _ in range(rng.randint(0, 3)):
        parts.append(rng.choice(["''", "'' ", word().replace("'", "''")]))
    tail = rng.choice(["'", "'", "' tail", "' # c", "", "''", "'x'"])
    return "'" + "".join(parts) + tail


def scalar_form() -> tuple[str, list[str]]:
    kind = rng.choice(
        [
            "plain",
            "plain",
            "plain",
            "comment",
            "double",
            "double",
            "single",
            "single",
            "block",
            "flow",
            "empty",
            "empty",
            "spaced",
        ]
    )
    first = ""
    if kind == "plain":
        first = word()
    elif kind == "comment":
        first = word() + rng.choice(COMMENTS)
    elif kind == "double":
        first = double_quoted()
    elif kind == "single":
        first = single_quoted()
    elif kind == "block":
        first = rng.choice(["|", ">", "|-", ">+", "|2", "> # c", "|x"])
    elif kind == "flow":
        first = rng.choice(["[a, b]", "{a: b}", "[", "{", "[a,\n", "{ x }"])
    elif kind == "spaced":
        first = (
            rng.choice(["\u00a0", "\u3000", "\u2003"])
            + word()
            + rng.choice(["", "\u00a0"])
        )
    continuation = [
        rng.choice(CONTINUATIONS) for _ in range(rng.choice([0, 0, 1, 1, 2, 3]))
    ]
    if kind == "empty" and rng.random() < 0.7:
        nested = rng.choice(
            ["  " + word(), "\t" + word(), "  - a", "  k: v", "  k:", "  -"]
        )
        continuation = [nested, *continuation]
    return first, continuation


def document() -> str:
    lines = []
    for _ in range(rng.choice([0, 1, 1, 2, 2, 3, 3, 4, 5])):
        key = rng.choice(KEYS)
        first, continuation = scalar_form()
        separator = rng.choice(SEPARATORS)
        lines.append(key + separator + first)
        lines.extend(continuation)
        if rng.random() < 0.15:
            lines.append(rng.choice(["", "# note", "  ", "   # x", "\t"]))
    opener = rng.choice(
        ["---"] * 45
        + [
            "--- ",
            "---\t",
            "----",
            "-- -",
            "---x",
            "...",
            "",
            "\ufeff---",
            "\ufeff\ufeff---",
            " ---",
            "---\u00a0",
            "---\x1c",
        ]
    )
    closer = rng.choice(
        ["---"] * 8 + ["..."] * 2 + ["--- ", "...\t", "----", ".. .", "", None, None]
    )
    parts = [opener, *lines]
    if closer is not None:
        parts.append(closer)
    newline = rng.choice(["\n"] * 7 + ["\r\n", "\r", "\n"])
    text = newline.join(parts)
    body = rng.choice(
        [
            "",
            "",
            "body text",
            "# Title\n\nmore",
            "\n\n  indented",
            "---\nnot a fence",
            "\r\nmixed\rends\n",
        ]
    )
    if body:
        text += newline + body
    if rng.random() < 0.1:
        text = "".join(
            ch if ch != "\n" else rng.choice(["\n", "\r\n", "\r"]) for ch in text
        )
    return text


HAND_DOCUMENTS = [
    "",
    "---",
    "---\n",
    "---\n---",
    "---\n---\n",
    "---\r\n---\r\nbody",
    "\ufeff---\nname: bom\n---\n",
    "no fence\nname: x\n",
    "---\nname: pdf\ndescription: Use this skill whenever the user wants to do anything with PDF files.\nlicense: Proprietary\n---\n\n# PDF\n",
    "---\nname: demo\ndescription: >-\n  A folded\n  description that\n  spans lines.\nallowed-tools:\n  - Read\n  - Write\nmetadata:\n  author: someone\n  version: '1.0'\n---\nbody\n",
    "---\nname: demo\ndescription: |\n  Literal block\n\n  with a gap\n---\n",
    "---\nname: 'single ''quoted'' name'\ndescription: \"double \\\"quoted\\\" \\u00e9\"\n---\n",
    "---\nname: demo # trailing comment\ndescription: has # inside and 'quotes'\n---\n",
    "---\nname: first\nname: second\n---\n",
    "---\nname: [list]\nname: fallback\n---\n",
    "---\ndescription:\n  starts on the next line\n---\n",
    "---\ndescription:\n  - not\n  - a scalar\n---\n",
    "---\nuser-invocable: false\nname: hidden\n---\n",
    "---\nname: x\n...\nbody after dots\n",
    "---\nname: x\n--- \nbody after spaced fence\n",
    "---\nname: x\n----\nstill front matter\n---\n",
    "---\n\n\nname: x\n\n\n---\n",
    "---\n# only a comment\n---\n",
    "---\n\tname: tab indented\n---\n",
    "---\nname:x\ndescription:\n---\n",
    '---\nname: "unterminated\ndescription: next\n---\n',
]


def frontmatter_cases() -> list[str]:
    texts = list(HAND_DOCUMENTS)
    generated = [document() for _ in range(2000)]
    texts.extend(generated)
    alphabet = [
        *TRICKY_CHARS,
        "-",
        ":",
        "#",
        "'",
        '"',
        "\\",
        "\n",
        "\r",
        "\t",
        " ",
        "|",
        ">",
        "[",
        "{",
        "\ufeff",
        ".",
    ]
    for _ in range(1000):
        texts.append(mutate(rng.choice(generated + HAND_DOCUMENTS), alphabet))
    return texts


def frontmatter_set(texts: list[str]) -> list[list[Any]]:
    out = []
    for text in texts:
        meta, body = sc.parse_frontmatter(text)
        out.append(
            [text, [[key, scrub(value)] for key, value in meta.items()], scrub(body)]
        )
    return out


NAMES = [
    "dir",
    "my skill",
    "a/b",
    "back\\slash",
    "x" * 64,
    "x" * 65,
    "\u4e2d" * 64,
    "\u4e2d" * 65,
    "",
    ".hidden",
    "\u00fcn\u00ef",
    "\u0130x",
    "tab\there",
    "ctl\x01x",
    "nbsp\u00a0x",
    "ws\x1cx",
    "--",
    "-a-",
    "a" * 70 + "/" + "b" * 70,
    "\u3000",
    "\U0001f600",
]
SOURCES = ["~/.cursor/skills", "./docs/skills", "shared/skills", "//skills", "label"]


Kind = Literal["skill", "command"]
KINDS: list[Kind] = ["skill", "skill", "command"]


def entry_cases(texts: list[str]) -> list[list[Any]]:
    out: list[tuple[str, str, Kind, str]] = []
    pool = texts[: len(HAND_DOCUMENTS)] + [rng.choice(texts) for _ in range(1400)]
    for text in pool:
        out.append((text, rng.choice(NAMES), rng.choice(KINDS), rng.choice(SOURCES)))
    # Command files: a body with headings, and the values of `user-invocable`.
    for _ in range(400):
        lines = [
            rng.choice(
                [
                    "",
                    "#",
                    "##  ",
                    "# Title",
                    "  ## indented heading",
                    "\u3000# wide",
                    "plain line",
                    "#hash",
                    "\x1c",
                    " \t ",
                ]
            )
            for _ in range(rng.randint(0, 5))
        ]
        newline = rng.choice(["\n", "\r\n", "\r"])
        body = newline.join(lines)
        if rng.random() < 0.4:
            invocable = rng.choice(
                [
                    "false",
                    "False",
                    "FALSE",
                    " no ",
                    "off",
                    "0",
                    "true",
                    "yes",
                    "",
                    "'false'",
                    '"off"',
                    "nope",
                    "\u212a",
                    "[false]",
                ]
            )
            head = f"---{newline}user-invocable: {invocable}{newline}name: n{newline}---{newline}"
            body = head + body
        out.append((body, rng.choice(NAMES), rng.choice(KINDS), "src"))
    rows = []
    for text, fallback, kind, source in out:
        entry = sc.build_entry(text, fallback, kind, source)
        shown = (
            None
            if entry is None
            else {key: scrub(str(value)) for key, value in entry.items()}
        )
        rows.append([text, fallback, kind, source, shown])
    return rows


TRIGGER_LABELS = [
    "trigger name",
    "\u89e6\u53d1\u540d",
    "trigger  name",
    "trigger\tname",
    "triggername",
    "trigger\u3000name",
    "trigger\u00a0name",
    "trigger_name",
    "Trigger Name",
]
TRIGGER_MARKS = [
    ":",
    "\uff1a",
    "=",
    ": ",
    " : ",
    ":  ",
    "\t=\t",
    ";",
    "-",
    "",
    "::",
    ":\u3000",
    ":\n",
]
TRIGGER_QUOTES = ["", "", "`", "'", '"', "``", "\u201c"]
TRIGGER_TOKENS = [
    "go",
    "go-now",
    "A1",
    "a.b:c_d",
    "-bad",
    "_bad",
    ".bad",
    ":bad",
    "9lives",
    "x" * 63,
    "x" * 64,
    "x" * 65,
    "x" * 80,
    "ok\u0130\u0131\u017f\u212a",
    "\u0130start",
    "\u212astart",
    "\u4e2dx",
    "x\u4e2d",
    "x y",
    "x/y",
    "a-",
    "",
]


def trigger_description() -> str:
    label = rng.choice(TRIGGER_LABELS)
    if rng.random() < 0.7:
        label = case_mix(rng, label)
    text = (
        label
        + rng.choice(TRIGGER_MARKS)
        + rng.choice(TRIGGER_QUOTES)
        + rng.choice(TRIGGER_TOKENS)
    )
    if rng.random() < 0.5:
        text = rng.choice(["", "see ", "Use when. ", "\u7528\u4e8e ", "x" * 5]) + text
    if rng.random() < 0.3:
        text += rng.choice([" trailing", " trigger name: second", "\n", "`"])
    return text


def token_cases() -> list[list[str]]:
    rows = []
    descriptions = [
        "",
        "plain description",
        "uses a trigger without a name",
        "trigger name",
        "trigger name:",
        "\u89e6\u53d1\u540d",
    ]
    for _ in range(3000):
        name = (
            rng.choice(NAMES)
            if rng.random() < 0.7
            else "".join(rng.choice(TRICKY_CHARS) for _ in range(rng.randint(0, 12)))
        )
        fallback = (
            rng.choice(NAMES)
            if rng.random() < 0.7
            else "".join(rng.choice(TRICKY_CHARS) for _ in range(rng.randint(0, 12)))
        )
        description = (
            trigger_description() if rng.random() < 0.6 else rng.choice(descriptions)
        )
        rows.append([name, description, fallback])
    # The cut at 64 characters can end on a dash, and the token must not keep it. The random names
    # above almost never put a separator or a dash at that place. The name and the fallback take
    # the same path, so each text goes in both slots.
    for tail in [" ", "/", "\\", "\t", "-", " - ", "--", " / ", "\u3000"]:
        for text in [
            "a" * 62 + tail + "b" * 9,
            "a" * 63 + tail + "b" * 9,
            "a" * 64 + tail + "b",
            "-" + "a" * 63 + tail + "b",
        ]:
            rows.append([text, "", ""])
            rows.append(["", "", text])
    out = []
    for name, description, fallback in rows:
        out.append(
            [name, description, fallback, sc.slash_token(name, description, fallback)]
        )
    return out


def clip_cases() -> list[list[Any]]:
    out = []
    for _ in range(600):
        limit = rng.choice([1, 2, 3, 4, 5, 10, 64, 300])
        length = max(0, limit + rng.randint(-3, 4))
        pieces = [
            "a",
            "b",
            " ",
            "  ",
            "\t",
            "\u3000",
            "\u4e2d",
            "\U0001f600",
            "e\u0301",
            "\n",
            "\x1c",
        ]
        text = "".join(rng.choice(pieces) for _ in range(length))
        out.append([text, limit, sc._clip(text, limit)])
    return out


def byte_pieces() -> list[bytes]:
    return [
        b"a",
        b"abc",
        b"\n",
        "\u00e9".encode(),
        "\u4e2d".encode(),
        "\U0001f600".encode(),
        b"\x80",
        b"\xbf",
        b"\xc0\x80",
        b"\xc1\xbf",
        b"\xc2",
        b"\xe0\x80\x80",
        b"\xe0\xa0",
        b"\xed\xa0\x80",
        b"\xed\xbf\xbf",
        b"\xef\xbf\xbd",
        b"\xf0\x80\x80\x80",
        b"\xf0\x90\x80",
        b"\xf4\x90\x80\x80",
        b"\xf5\x80\x80\x80",
        b"\xf8\x88\x80\x80\x80",
        b"\xff",
        b"\xfe",
        b"\xe2\x82",
        b"\xf0\x9f\x98",
    ]


def decode_cases() -> list[list[str]]:
    out = []
    pieces = byte_pieces()
    for _ in range(1500):
        data = b"".join(rng.choice(pieces) for _ in range(rng.randint(0, 8)))
        if rng.random() < 0.3 and data:
            data = data[: rng.randint(0, len(data))]
        out.append([data.hex(), data.decode("utf-8", errors="replace")])
    for _ in range(800):
        data = bytes(rng.randrange(256) for _ in range(rng.randint(0, 12)))
        out.append([data.hex(), data.decode("utf-8", errors="replace")])
    return out


def class_ranges() -> dict[str, list[list[int]]]:
    members: dict[str, list[int]] = {
        "trigger_start": [],
        "trigger_continue": [],
        "slash_safe": [],
        "control": [],
        "separator": [],
    }
    for cp in range(0x110000):
        if 0xD800 <= cp <= 0xDFFF:
            continue
        ch = chr(cp)
        if sc._TRIGGER_NAME_RE.search("trigger name: " + ch):
            members["trigger_start"].append(cp)
        match = sc._TRIGGER_NAME_RE.search("trigger name: a" + ch)
        if match is not None and len(match.group(1)) == 2:
            members["trigger_continue"].append(cp)
        if sc._SLASH_SAFE_RE.fullmatch(ch):
            members["slash_safe"].append(cp)
        if sc._CONTROL_RE.fullmatch(ch):
            members["control"].append(cp)
        if sc._TOKEN_SEPARATOR_RE.fullmatch(ch):
            members["separator"].append(cp)
    return {name: ranges(values) for name, values in members.items()}


def letter_ranges() -> dict[str, list[list[int]]]:
    word_text = "trigger name"
    out: dict[str, list[list[int]]] = {}
    for position, letter in enumerate(word_text):
        if letter == " ":
            continue
        hits = []
        for cp in range(0x110000):
            if 0xD800 <= cp <= 0xDFFF:
                continue
            text = word_text[:position] + chr(cp) + word_text[position + 1 :] + ": x"
            if sc._TRIGGER_NAME_RE.search(text):
                hits.append(cp)
        out[f"{position}{letter}"] = ranges(hits)
    return out


def main() -> None:
    texts = frontmatter_cases()
    data = {
        "frontmatter": frontmatter_set(texts),
        "entries": entry_cases(texts),
        "tokens": token_cases(),
        "clips": clip_cases(),
        "decode": decode_cases(),
        "classes": class_ranges(),
        "letters": letter_ranges(),
    }
    write_vectors("misc_skill_text", data)


if __name__ == "__main__":
    main()
