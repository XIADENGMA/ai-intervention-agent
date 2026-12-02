"""Record vectors for `web::cookie`: how Werkzeug reads a `Cookie` header and writes the session cookie.

Sets:

- `parse`: `werkzeug.sansio.http.parse_cookie` for a header text.
- `dates`: `werkzeug.http.http_date` for a Unix time.
- `dump`: `dump_cookie` for the session cookie of the Web UI.
"""

from __future__ import annotations

import random
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import tricky_strings, write_vectors
from werkzeug.http import dump_cookie, http_date
from werkzeug.sansio.http import parse_cookie

PIECES = [
    "a",
    "b=1",
    "a=1",
    " ",
    "\t",
    ";",
    "=",
    '"',
    "\\",
    "\\101",
    "\\377",
    "\\400",
    "\\\n",
    "\n",
    "x y",
    "\u00e9",
    "\u4e2d",
    "\u00c3\u00a9",
    "aiia_session_8081=abc",
    'k="v"',
    'k="a b"',
    'k="a\\"b"',
]

CURATED = [
    "",
    "a=1",
    "a=1; b=2",
    "a=1;b=2",
    "a=1 ; b = 2 ;",
    "a",
    "a;b",
    "a=;b=",
    "=",
    "=a",
    ";;;",
    "a=1;;b=2",
    "a=1,b=2",
    'a="x y"',
    'a="x y"; b=2',
    'a="x',
    'a=x"',
    'a="x"y',
    'a="x" ; b=1',
    'a="\\"q\\""',
    'a="\\101\\102"',
    'a="\\377"',
    'a="\\400"',
    'a="\\777"',
    'a="\\1"',
    'a="\\12"',
    'a="\\128"',
    'a="\\0"',
    'a="\\000"',
    'a="\\378"',
    'a="\\303\\251"',
    'a="\\xyz"',
    'a="a\\\nb"',
    'a=""',
    'a="',
    'a=" "',
    "a=b=c",
    "a=b c",
    "a=b\tc; d=e",
    " a=1",
    "\ta=1",
    "a =1",
    "a= 1",
    "aiia_session_8081=0123abcd",
    "aiia_session_8081=1; aiia_session_8081=2",
    "x=1; aiia_session_8081=0123abcd; y=2",
    "x=1,aiia_session_8081=0123abcd",
    'aiia_session_8081="0123abcd"',
    "aiia_session_8081=\u00e9",
    "\u00e9=1",
    "a=\u4e2d",
]


def record_parse(rng: random.Random) -> list[dict[str, Any]]:
    headers = [*CURATED, *tricky_strings(71, 80, 16)]
    for _ in range(1500):
        headers.append("".join(rng.choice(PIECES) for _ in range(rng.randint(0, 9))))
    return [
        {
            "header": header,
            "out": [list(pair) for pair in parse_cookie(header).items(multi=True)],
        }
        for header in headers
    ]


def record_dates(rng: random.Random) -> list[dict[str, Any]]:
    stamps = [
        0.0,
        1.0,
        59.999,
        86399.0,
        86400.0,
        951782400.0,
        951868800.0,
        1000000000.0,
        1785000000.9,
        1798761600.0,
        1767225599.999,
        4102444800.0,
        253402300799.0,
        -1.0,
        -86400.0,
        -2208988800.0,
    ]
    for _ in range(300):
        stamps.append(rng.uniform(-3e9, 4e9))
    return [{"unix": stamp, "out": http_date(stamp)} for stamp in stamps]


def record_dump() -> list[dict[str, Any]]:
    cases = []
    for name in ("aiia_session_8081", "aiia_session_1"):
        for value in ("abc", "0" * 64, "a1b2" * 16):
            for secure in (False, True):
                for stamp in (0.0, 1785000000.0, 1798761600.5):
                    cases.append(
                        {
                            "name": name,
                            "value": value,
                            "secure": secure,
                            "now": stamp,
                            "out": dump_cookie(
                                name,
                                value,
                                max_age=2592000,
                                expires=stamp + 2592000,
                                httponly=True,
                                samesite="Lax",
                                secure=secure,
                                path="/",
                            ),
                        }
                    )
    return cases


def main() -> None:
    rng = random.Random(9)
    write_vectors(
        "web_cookie",
        {
            "parse": record_parse(rng),
            "dates": record_dates(rng),
            "dump": record_dump(),
        },
    )


if __name__ == "__main__":
    main()
