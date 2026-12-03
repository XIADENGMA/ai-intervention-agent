"""Record vectors for `web::uploads::options`, from Werkzeug 3.1.9 and `urllib.parse`.

Sets:

- `options`: `werkzeug.http.parse_options_header` for header values of every shape that the form
  reader meets: content types, `Content-Disposition` values and the charset of a part. They cover
  quoting, backslash and `%22` escapes, RFC 2231 charsets and continuations, keys given twice,
  and text that is not a header at all. The parameters are written in the order of their keys.
- `qsl`: `parse_qsl(text, keep_blank_values=True, errors="werkzeug.url_quote")`, which reads a
  urlencoded body. They cover separators, plus signs, bad escapes and bytes that are not UTF-8.

Every input is the same on every run: the generators use a seeded `random.Random`.
"""

from __future__ import annotations

import random
import sys
from pathlib import Path
from typing import Any
from urllib.parse import parse_qsl

sys.path.insert(0, str(Path(__file__).parent))

import werkzeug.urls  # noqa: F401  (registers the `werkzeug.url_quote` error handler)
from _util import write_vectors
from werkzeug.http import parse_options_header

OPTION_TEXTS: list[str | None] = [
    None,
    "",
    ";",
    " ; ",
    "a",
    "a;",
    "a; ",
    " a ; b=c",
    "\ta\t;\tb=c\t",
    "text/html; charset=UTF-8",
    "TEXT/HTML; CHARSET=UTF-8",
    "multipart/form-data; boundary=----WebKitFormBoundary7MA4YWxkTrZu0gW",
    'multipart/form-data; boundary="a b"',
    'multipart/form-data; boundary="a;b"',
    "multipart/form-data; boundary=a=b",
    "multipart/form-data; boundary=",
    'multipart/form-data; boundary=""',
    "multipart/form-data; boundary",
    "multipart/form-data;boundary=x",
    "multipart/form-data;;boundary=x",
    "multipart/form-data; ; boundary=x",
    "multipart/form-data; boundary=x; boundary=y",
    "multipart/form-data; Boundary=x",
    "multipart/form-data; boundary=é",
    'multipart/form-data; boundary="é"',
    'form-data; name="a"',
    'form-data; name="a"; filename="b.txt"',
    'form-data; name="a"; filename=""',
    'form-data; name="a"; filename=',
    "form-data; name=a; filename=b.txt",
    'form-data; name="a\\"b"',
    'form-data; name="a%22b"',
    'form-data; name="a\\\\b"',
    'form-data; name="a\\nb"',
    'form-data; name="a\\\nb"',
    'form-data; name="a\\',
    'form-data; name="a\\"',
    'form-data; name="unterminated',
    'form-data; name="unterminated; filename="x"',
    'form-data; name=a"b',
    'form-data; name="a"b"',
    'form-data; name="a" b; filename="c"',
    'form-data; "name"="a"',
    'form-data; name = "a"',
    'form-data; name="a" ; filename="b"',
    'form-data; name="a";filename="b"',
    'form-data; name="a";\tfilename="b"',
    'form-data; name="a"; ; filename="b"',
    'form-data; name="a"; =x; filename="b"',
    "form-data; name=a; name=b",
    'form-data; NAME="a"; FileName="b"',
    'form-data; name="中"; filename="文.png"',
    'form-data; name="%e4%b8%ad"',
    'form-data; name="a"; filename="C:\\\\dir\\\\f.png"',
    'form-data; name="a"; filename="dir\\f.png"',
    'form-data; name="a"; filename="a\\"b.png"',
    'form-data; name="a"; filename="a%22b.png"',
    'form-data; name="a"; filename="a%2"',
    "form-data; filename*=utf-8''%e4%b8%ad.png",
    "form-data; filename*=UTF-8''%E4%B8%AD.png",
    "form-data; filename*=utf-8'en'%e4%b8%ad.png",
    "form-data; filename*=utf-8'en-us'%e4%b8%ad.png",
    "form-data; filename*=iso-8859-1''%e9.png",
    "form-data; filename*=ISO-8859-1''%e9.png",
    "form-data; filename*=us-ascii''%e9.png",
    "form-data; filename*=ascii''%41%e9.png",
    "form-data; filename*=latin-1''%e9.png",
    "form-data; filename*=utf8''%e4%b8%ad.png",
    "form-data; filename*=''%e4%b8%ad.png",
    "form-data; filename*='%e4%b8%ad.png",
    "form-data; filename*=utf-8'%e4%b8%ad.png",
    "form-data; filename*=utf-8''",
    "form-data; filename*=utf-8''%",
    "form-data; filename*=utf-8''%e4",
    "form-data; filename*=utf-8''%ff%fe",
    "form-data; filename*=utf-8''a'b",
    "form-data; filename*=\"utf-8''a.png\"",
    "form-data; filename*=a.png",
    "form-data; filename*=a%20b.png",
    "form-data; filename*=utf-8''a b.png",
    "form-data; filename*0=a; filename*1=b",
    "form-data; filename*1=b; filename*0=a",
    "form-data; filename*0=a; filename*0=b",
    'form-data; filename*0="a b"; filename*1="c d"',
    "form-data; filename*0*=utf-8''%e4; filename*1*=%b8; filename*2*=%ad",
    "form-data; filename*0*=utf-8''%e4%b8%ad; filename*1*=%e6%96%87",
    "form-data; filename*0*=utf-8''a; filename*1=%20b",
    "form-data; filename*0*=latin-1''a; filename*1*=%e9",
    "form-data; filename*0*=iso-8859-1''a; filename*1*=%e9",
    "form-data; filename*0*=a; filename*1*=b",
    "form-data; filename*0*=''a; filename*1*=b",
    "form-data; filename*0*=utf-8''a; filename*1*=''b",
    "form-data; filename*0*=utf-8''a; filename*1*=utf-8''%e9",
    "form-data; filename=x; filename*0=a",
    "form-data; filename*0=a; filename=x",
    "form-data; filename*0=a; filename*=utf-8''b",
    "form-data; filename*=utf-8''b; filename*0=a",
    "form-data; filename*0*=utf-8''a; filename=b; filename*1*=c",
    "form-data; filename*0*=utf-8''a; filename*0=b; filename*1*=%c3%a9",
    "form-data; a*0=1; b*0=2; a*1=3; b*1=4",
    "form-data; a**=b",
    "form-data; a***=b",
    "form-data; a*1**=b",
    "form-data; a*1*2=b",
    "form-data; a*b*0=c",
    "form-data; a*b*=c",
    "form-data; a*x=b",
    "form-data; *=b",
    "form-data; *0=b",
    "form-data; *0*=utf-8''b",
    "form-data; a*00=b; a*01=c",
    "form-data; a*٣=b",
    "form-data; a*0*=utf-8''%e4%b8%ad; a*1=%e4%b8%ad",
    "a=b",
    "=b",
    "a; b",
    "a; b=",
    "a; b=c; d",
    "a; b=c; d=",
    "a; b=c; d=e",
    "a; b=c;d=e;f=g",
    "a;b=c   ;   d=e",
    "a; b=c\nd=e",
    "a; b=c; d=e\n",
    "a\n; b=c",
    'a; b="c\nd"',
    'a; b="c\r\nd"',
    "a; b=c\x00d",
    "a; b=\x00",
    "a; b=é",
    "a; é=b",
    "a; b='c'",
    "a; b=c'd",
    "a; b=!#$%&'*+-.^_`|~",
    "a; b=c(d)",
    "a; b=c/d",
    "a; b=c,d",
    "a; b=c@d",
    "a; b=[c]",
    "a; b={c}",
    "a; b=c<d>",
    "a; b=c?d",
    "a; b=c:d",
]

QSL_TEXTS: list[str] = [
    "",
    "a",
    "a=",
    "=b",
    "=",
    "==",
    "a=b",
    "a=b=c",
    "a==b",
    "a=b&c=d",
    "a=b&a=c",
    "a=b&&c=d",
    "&a=b&",
    "&",
    "&&",
    "a&b",
    "a&b=",
    "a=b;c=d",
    "a=b&c",
    "a+b=c+d",
    "a%20b=c%20d",
    "a%2Bb=c%2bd",
    "%41=%42",
    "%61%62=%63%64",
    "%7e%7E",
    "%",
    "%4",
    "%zz",
    "%4z",
    "%z4",
    "a%=b%",
    "a%%41",
    "%%41%",
    "%2",
    "%25",
    "%2541",
    "%00",
    "a=%00b",
    "%0a%0d",
    "%e4%b8%ad",
    "%E4%B8%AD=%E6%96%87",
    "%c3%a9",
    "%c3",
    "%c3%28",
    "%c3%a9%c3",
    "%80",
    "%bf%80",
    "%e2%82",
    "%e2%82%ac",
    "%e2%28%a1",
    "%f0%9f%98",
    "%f0%9f%98%80",
    "%f0%9f%98%80%f0",
    "%f4%90%80%80",
    "%f8%88%80%80%80",
    "%fe%ff",
    "%ff",
    "%c0%80",
    "%c0%af",
    "%e0%80%af",
    "%ed%a0%80",
    "%ed%bf%bf",
    "%ef%bf%bd",
    "%41%ff%42",
    "a=%ff&b=%fe",
    "é",
    "é=ü",
    "é%41",
    "%41é",
    "é%e9",
    "中%e4%b8%ad文",
    "😀=%f0%9f%98%80",
    "a=😀%ff",
    "%ff😀",
    "a b=c d",
    "a\tb=c\nd",
    "a=b\r\nc=d",
    "a=b\x00",
    "\x00=\x00",
    "a=b#c",
    "a=b?c",
    "a=/b/c",
    "?a=b",
    "+",
    "++=++",
    "+%2b+",
    "a=+",
    "a=%2b",
    "%3d=%3d",
    "%26=%26",
    "k=v&" * 20,
]

OPTION_PIECES: list[str] = [
    "form-data",
    "multipart/form-data",
    "text/plain",
    "a",
    "name",
    "filename",
    "boundary",
    "charset",
    "NAME",
    "x",
    "=",
    "=",
    "=",
    ";",
    ";",
    ";",
    "; ",
    ";\t",
    " ",
    "\t",
    '"',
    '"',
    "\\",
    "\\\\",
    '\\"',
    "%22",
    "%",
    "%e4%b8%ad",
    "%e9",
    "%ff",
    "*",
    "*",
    "*0",
    "*1",
    "*12",
    "'",
    "''",
    "utf-8",
    "UTF-8",
    "iso-8859-1",
    "us-ascii",
    "ascii",
    "latin-1",
    "en",
    "0",
    "1",
    "-",
    ".",
    "_",
    "~",
    "é",
    "中",
    "\n",
    "\r\n",
    "\x00",
    "(",
    ",",
]

QSL_PIECES: list[str] = [
    "a",
    "b",
    "key",
    "=",
    "=",
    "&",
    "&",
    "+",
    "%",
    "%41",
    "%2b",
    "%2B",
    "%20",
    "%26",
    "%3d",
    "%00",
    "%0a",
    "%c3",
    "%a9",
    "%c3%a9",
    "%e4%b8%ad",
    "%e2%82",
    "%e2%82%ac",
    "%f0%9f%98%80",
    "%f0%9f%98",
    "%ff",
    "%fe",
    "%80",
    "%bf",
    "%c0",
    "%ed%a0%80",
    "%zz",
    "%4",
    "é",
    "中",
    "😀",
    ";",
    " ",
    "\n",
    "\x00",
    "#",
    "?",
    "/",
]


def soup(rng: random.Random, pieces: list[str], low: int, high: int) -> str:
    return "".join(rng.choice(pieces) for _ in range(rng.randint(low, high)))


def option_value(rng: random.Random) -> str:
    """A parameter value: a token, a quoted string, or an RFC 2231 charset value."""
    kind = rng.randrange(6)
    token = rng.choice(
        ["a", "b.png", "x-y", "1", "~", "utf-8", "ABC", "a%20b", "%e4%b8%ad"]
    )
    if kind == 0:
        return token
    if kind == 1:
        return (
            '"'
            + rng.choice(["a b", "a;b", 'a\\"b', "a\\\\b", "a%22b", "a\\nb", "é", ""])
            + '"'
        )
    if kind == 2:
        charset = rng.choice(
            ["utf-8", "UTF-8", "iso-8859-1", "us-ascii", "ascii", "latin-1", "", "x"]
        )
        language = rng.choice(["", "en", "en-us"])
        data = rng.choice(
            ["%e4%b8%ad", "%e9", "a%20b", "%ff", "plain", "%c3%a9", "%", "%e4"]
        )
        return f"{charset}'{language}'{data}"
    if kind == 3:
        return rng.choice(["", " ", "'", "''", "é", '"', '"a', 'a"'])
    return token + rng.choice(["", "%22", '"', "'"])


def option_key(rng: random.Random) -> str:
    base = rng.choice(["name", "filename", "boundary", "charset", "a", "NAME", "x.y"])
    mark = rng.choice(["", "", "*", "*0", "*1", "*0*", "*1*", "**", "*2", "*0*0"])
    return base + mark


def structured_option_text(rng: random.Random) -> str:
    head = rng.choice(["form-data", "multipart/form-data", "text/plain; x", "a", ""])
    pieces = [head]
    for _ in range(rng.randint(0, 5)):
        separator = rng.choice(["; ", "; ", ";", ";\t", " ; ", ";  "])
        pieces.append(separator + option_key(rng) + "=" + option_value(rng))
    return "".join(pieces)


def sorted_options(options: dict[str, str]) -> dict[str, str]:
    return dict(sorted(options.items()))


def record_options() -> list[dict[str, Any]]:
    rng = random.Random(20260302)
    texts: list[str | None] = list(OPTION_TEXTS)
    texts += [structured_option_text(rng) for _ in range(2500)]
    texts += ["form-data; " + soup(rng, OPTION_PIECES, 1, 14) for _ in range(1500)]
    texts += [soup(rng, OPTION_PIECES, 0, 20) for _ in range(500)]
    out = []
    for text in texts:
        value, options = parse_options_header(text)
        out.append({"in": text, "out": [value, sorted_options(options)]})
    return out


def record_qsl() -> list[dict[str, Any]]:
    rng = random.Random(20260303)
    texts = list(QSL_TEXTS)
    texts += [soup(rng, QSL_PIECES, 1, 12) for _ in range(2500)]
    out = []
    for text in texts:
        pairs = parse_qsl(text, keep_blank_values=True, errors="werkzeug.url_quote")
        out.append({"in": text, "out": [list(pair) for pair in pairs]})
    return out


def main() -> None:
    write_vectors(
        "uploads_options",
        {
            "options": record_options(),
            "qsl": record_qsl(),
        },
    )


if __name__ == "__main__":
    main()
