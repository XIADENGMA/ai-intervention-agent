"""Record vectors for `web::accept`: the best media type of an `Accept` header.

The set `best` holds `parse_accept_header(value, MIMEAccept).best` for a header text, which is
what `wants_json_error` in `web_ui.py` reads.
"""

from __future__ import annotations

import random
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import tricky_strings, write_vectors
from werkzeug.datastructures import MIMEAccept
from werkzeug.http import parse_accept_header

CURATED = [
    "",
    " ",
    "*/*",
    "application/json",
    "application/json, text/plain, */*",
    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
    "text/html, application/json;q=0.9",
    "application/json;q=0.9, text/html",
    "text/*, application/json",
    "*/*, text/html",
    "*/*;q=0.1, text/html;q=0.1",
    "application/json;q=0",
    "application/json;q=0, text/html;q=0",
    "application/json;q=1.0",
    "application/json;q=1.5, text/html",
    "application/json;q=-1, text/html",
    "application/json;q=abc, text/html",
    "application/json;q=, text/html",
    "application/json;q=0.5;q=0.7",
    "application/json; q=0.5",
    "application/json ;q=0.5",
    "application/json;Q=0.5",
    "application/ld+json",
    "text/x-json",
    "application/vnd.api+json;version=1",
    "text/html;level=1",
    "text/html; level=1, application/json",
    'text/html;x="a b"',
    'text/html;x="a\\"b"',
    'text/html;x="json"',
    'text/html;x="a%22b"',
    "text/html;x=a%22b",
    "text/html;x=json",
    "text/html;x=",
    "text/html;=x",
    "text/html;;x=1",
    "text/html;x=1;",
    "text/html ; x=1",
    "TEXT/HTML, Application/JSON",
    "application/json,,text/html",
    ",,,",
    ",application/json",
    "application/json,",
    '"application/json"',
    '"application/json", text/html',
    '"application/json',
    "text/html, application/json;q=0.5, */*;q=0.1",
    "image/png, image/*",
    "a/b;c=d, a/b",
    "a/b, a/b;c=d",
    "a/*;q=0.5, */json;q=0.9",
    "*/json",
    "json",
    "json, text/html",
    "\u00e9/\u00e8",
    "application/json\t",
    "\tapplication/json",
    "application/json;\tq=0.4",
]

PIECES = [
    "application/json",
    "text/html",
    "text/plain",
    "*/*",
    "text/*",
    "image/png",
    ";q=0.5",
    ";q=0",
    ";q=1",
    ";q=1.5",
    ";q=abc",
    ";q=0.",
    ";q=.5",
    "; q = 0.3",
    ",",
    ", ",
    " ",
    "\t",
    ";",
    "=",
    ";level=1",
    ';x="a b"',
    ";x=json",
    '"',
    "\\",
    "/",
    "json",
]


def record_best(rng: random.Random) -> list[dict[str, Any]]:
    headers = [*CURATED, *tricky_strings(81, 60, 14)]
    for _ in range(3000):
        headers.append("".join(rng.choice(PIECES) for _ in range(rng.randint(0, 8))))
    return [
        {"header": header, "out": parse_accept_header(header, MIMEAccept).best}
        for header in headers
    ]


def main() -> None:
    rng = random.Random(10)
    write_vectors("web_accept", {"best": record_best(rng)})


if __name__ == "__main__":
    main()
