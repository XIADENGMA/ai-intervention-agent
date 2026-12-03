"""Record vectors for `parse_jsonc` of `config_manager.py`.

`parse_jsonc` reads the text of an old `.json` or `.jsonc` config file. It takes out `//` and
`/* */` comments that stand outside strings, drops every comma that stands before a closing
bracket (strings included, because the second step looks at the whole text), and parses the rest
as JSON. The manager uses it for the files that it migrates and for a config file whose name
ends in `.json` or `.jsonc`.

Four sets:

`tests`: the texts that `tests/test_config_manager.py` parses, with the answers that the tests
expect.

`picked`: hand-picked texts for each branch of the stripper. Strings with escapes before a
marker, comments inside comments, a block comment that never ends, a lone slash, the white space
that the regular expression of the comma rule knows, and the comma that is inside a string.

`written`: random values written out with comments and trailing commas between the tokens, some
of them damaged by one stray character.

`soup`: random tokens joined, which is mostly invalid and shows that both sides refuse the same
texts.

A case records `{"ok": value}` or `{"error": "decode"}`. Any other exception stops the
recorder, so the corpus never holds a text that Python fails on in another way.

Run from the repository root:

    PYTHONPATH=src python tools/golden/vectors/config_jsonc.py
"""

from __future__ import annotations

import json
import random
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent.config_manager import parse_jsonc  # noqa: E402

TESTS = [
    '{"key": "value", "number": 42}',
    '\n        {\n            "key": "value", // 这是注释\n            "number": 42\n        }\n        ',
    '\n        {\n            /* 这是\n            多行注释 */\n            "key": "value"\n        }\n        ',
    '{"url": "http://example.com // not a comment"}',
    '{"message": "keep /* literal */ text"}',
    '\n{\n    // 这是注释\n    "key": "value"\n}',
    '\n{\n    /* 这是\n       多行注释 */\n    "key": "value"\n}',
    '\n{\n    "url": "http://example.com/path", // 这一行的注释会被去掉\n    "pattern": "a/*b*/c"\n}',
    "{}",
    "\n        // 这是注释\n        /* 多行注释 */\n        {}\n        ",
    "{invalid json",
]

# Every text here has a reason: the comment said what it touches.
PICKED = [
    "",
    " ",
    "\n",
    "{",
    "}",
    "5",
    "-0.0",
    "1e3",
    "1E+2",
    "0.1",
    "null",
    "true",
    '"text"',
    "[1, 2,]",
    "[1, 2, ]",
    "[1, 2,\n]",
    "[,]",
    "{,}",
    "[1,,]",
    '{"a": 1,,}',
    '{"a": 1,}',
    '{"a": 1, }',
    '{"a": 1 ,}',
    '{"a": [1, 2,],}',
    # A comma before a closing bracket inside a string is dropped too.
    '{"a": "x,}"}',
    '{"a": "x, ]"}',
    '{"a": "x,\\n]"}',
    '{"a": ",]"}',
    # The white space of the comma rule is the white space of Python's `\s`.
    "[1,\u00a0]",
    "[1,\u2003]",
    "[1,\u3000]",
    "[1,\x1c]",
    "[1,\x1f]",
    "[1,\x85]",
    "[1,\x0b]",
    "[1,\x0c]",
    "[1,\u200b]",
    "[1,\ufeff]",
    "[1,\u2028]",
    # A comment between the comma and the bracket is gone before the comma rule looks.
    "[1, /* c */ ]",
    "[1, // c\n]",
    '{"a": 1, /* c */ }',
    # A comment marker in a string stays. An escaped quote does not end the string.
    '{"a": "// x"}',
    '{"a": "/* x */"}',
    '{"a": "a\\"// still a string"}',
    '{"a": "a\\\\" // a comment\n}',
    '{"a": "a\\\\"// a comment\n}',
    '{"a": "\\\\"}',
    '{"a": "a\\/b"}',
    '{"a": "\\u00e9\\ud83d\\ude00"}',
    # Comments of both kinds, inside each other and at the ends.
    '// head\n{"a": 1}',
    '{"a": 1} // tail',
    '{"a": 1} // tail\n',
    '{"a": 1} /* tail */',
    '{"a": 1}/**/',
    '/**/{"a": 1}',
    '{"a": /**/ 1}',
    '{"a"/**/: 1}',
    '{"a": 1/**/}',
    '{/**/"a": 1}',
    '{"a": 1 // one\n, "b": 2}',
    '{"a": 1, // one\n "b": 2}',
    '{"a": 1, /* one */ "b": 2}',
    '/* // */ {"a": 1}',
    '// /* \n{"a": 1}',
    '/* a // b */ {"a": 1}',
    '// a /* b \n {"a": 1} // c */',
    '/* /* nested */ {"a": 1} */',
    '{"a": 1} /* never closed',
    '/* never closed {"a": 1}',
    "/*",
    "/*/",
    "/**/",
    "/***/",
    "/* * / */{}",
    "//",
    "//\n{}",
    "// {}",
    "/",
    "{}/",
    "/{}",
    "{/}",
    "{} *",
    "* /{}",
    "{}*/",
    "/ /{}",
    # Line ends: the comment ends at a line feed only.
    '{"a": 1} // tail\r\n',
    '// head\r\n{"a": 1}',
    '// head\r{"a": 1}',
    '{\r\n"a": 1,\r\n"b": 2\r\n}',
    # Text that is JSON before and after the stripper.
    '{"a": {"b": {"c": [1, 2, {"d": null}]}}}',
    '{"a": 1, "a": 2}',
    '{"a": 1, "b": 2, "a": 3}',
    '{"": 1}',
    '{"日本語": "中文", "emoji": "😀"}',
    '{"a": "\u2028\u2029"}',
    '\ufeff{"a": 1}',
    '{"a": 1}\ufeff',
    '{"a": "tab\tin string"}',
    '{"a": "line\nin string"}',
    '{"a": 1} {"b": 2}',
    '{"a": 1}, ',
    '[{"a": 1}, {"b": 2},]',
    "[[[[[[[[[[1]]]]]]]]]]",
    "[" * 100 + "]" * 100,
    "[" * 120 + "]" * 120,
]

FILLERS = [
    "",
    "",
    " ",
    "\n",
    "\t",
    "\r\n",
    "  ",
    " /* c */ ",
    " // c\n",
    "/**/",
    "/* a\n b */",
    "//\n",
    "/* // */",
    "// /* \n",
    '/* " */',
    '// "\n',
]

STRINGS = [
    "",
    "a",
    "key",
    "a, ]",
    "x,}",
    "// not",
    "/* not */",
    "http://e.com/a//b",
    "a\\/b",
    'q"uote',
    "back\\",
    '\\"',
    "日本語",
    "😀",
    "\u2028",
    "a,\n]",
    "{,}",
    "[,]",
    ", }",
    "*/",
    "/*",
]

SOUP = [
    "{",
    "}",
    "[",
    "]",
    ",",
    ":",
    '"a"',
    '"b/*c*/"',
    '"//"',
    '"\\""',
    '"',
    "\\",
    "1",
    "2.5",
    "true",
    "null",
    "//x\n",
    "/*y*/",
    "/*",
    "*/",
    "/",
    "*",
    "\n",
    " ",
    "\r\n",
]


def run(text: str) -> dict[str, Any]:
    try:
        return {"ok": parse_jsonc(text)}
    except json.JSONDecodeError:
        return {"error": "decode"}


def dump_string(rng: random.Random, text: str) -> str:
    return json.dumps(text, ensure_ascii=rng.random() < 0.5)


def filler(rng: random.Random) -> str:
    return rng.choice(FILLERS)


def random_value(rng: random.Random, depth: int) -> Any:
    kinds = ["int", "float", "bool", "null", "str"]
    if depth < 4:
        kinds += ["list", "dict", "list", "dict"]
    kind = rng.choice(kinds)
    if kind == "int":
        return rng.choice([0, 1, -1, 42, 65535, -90210, 2**40])
    if kind == "float":
        return rng.choice([0.5, 1.5, -2.25, 1000.0, 0.1, 3.0e-5])
    if kind == "bool":
        return rng.random() < 0.5
    if kind == "null":
        return None
    if kind == "str":
        return rng.choice(STRINGS)
    if kind == "list":
        return [random_value(rng, depth + 1) for _ in range(rng.randint(0, 4))]
    keys = rng.sample(STRINGS, rng.randint(0, 4))
    return {key: random_value(rng, depth + 1) for key in keys}


def emit(rng: random.Random, value: Any, out: list[str]) -> None:
    """Write `value` as text with fillers between the tokens and sometimes a last comma."""
    if isinstance(value, dict):
        out.append("{")
        items = list(value.items())
        for index, (key, item) in enumerate(items):
            out.append(filler(rng))
            out.append(dump_string(rng, key))
            out.append(filler(rng))
            out.append(":")
            out.append(filler(rng))
            emit(rng, item, out)
            if index < len(items) - 1:
                out.append(filler(rng))
                out.append(",")
        if rng.random() < 0.3:
            out.append(filler(rng))
            out.append(",")
        out.append(filler(rng))
        out.append("}")
    elif isinstance(value, list):
        out.append("[")
        for index, item in enumerate(value):
            out.append(filler(rng))
            emit(rng, item, out)
            if index < len(value) - 1:
                out.append(filler(rng))
                out.append(",")
        if rng.random() < 0.3:
            out.append(filler(rng))
            out.append(",")
        out.append(filler(rng))
        out.append("]")
    elif isinstance(value, str):
        out.append(dump_string(rng, value))
    else:
        out.append(json.dumps(value))


def damage(rng: random.Random, text: str) -> str:
    """One stray character put in, or one character taken out."""
    if not text:
        return text
    spot = rng.randrange(len(text))
    if rng.random() < 0.5:
        return text[:spot] + text[spot + 1 :]
    return text[:spot] + rng.choice(['"', "/", "*", ",", "\\", "{", "]"]) + text[spot:]


def written(rng: random.Random, count: int) -> list[str]:
    out = []
    for _ in range(count):
        value = random_value(rng, 0)
        if not isinstance(value, (dict, list)):
            value = [value]
        parts: list[str] = [filler(rng)]
        emit(rng, value, parts)
        parts.append(filler(rng))
        text = "".join(parts)
        out.append(damage(rng, text) if rng.random() < 0.3 else text)
    return out


def soup(rng: random.Random, count: int) -> list[str]:
    return [
        "".join(rng.choice(SOUP) for _ in range(rng.randint(1, 12)))
        for _ in range(count)
    ]


def main() -> None:
    rng = random.Random(20261203)
    sets = {
        "tests": TESTS,
        "picked": PICKED,
        "written": written(rng, 500),
        "soup": soup(rng, 500),
    }
    data = {
        name: [{"in": text, "out": run(text)} for text in texts]
        for name, texts in sets.items()
    }
    write_vectors("config_jsonc", data)


main()
