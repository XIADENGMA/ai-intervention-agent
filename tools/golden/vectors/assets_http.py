"""Record vectors for the HTTP rules behind the static routes.

The Rust port in `crates/ai-intervention-agent/src/assets/` copies Werkzeug and Flask. This recorder
calls the originals: dates, entity tags, byte ranges, the conditional check, `Accept-Encoding`, the
`flask-compress` algorithm choice, `Content-Disposition`, MIME types and path cleaning. Header values
reach WSGI code as text with one character per byte, so every input stays within U+0000 to U+00FF.
Numbers beyond 64 bits are stored as text.
"""

from __future__ import annotations

import itertools
import mimetypes
import random
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import email.utils  # noqa: E402

from flask_compress.flask_compress import _choose_algorithm  # noqa: E402
from werkzeug.http import (  # noqa: E402
    is_resource_modified,
    parse_date,
    parse_etags,
    parse_if_range_header,
    parse_range_header,
    unquote_etag,
)
from werkzeug.security import safe_join  # noqa: E402
from werkzeug.test import EnvironBuilder  # noqa: E402
from werkzeug.utils import send_file  # noqa: E402

from ai_intervention_agent.web_ui_routes import static  # noqa: E402

REPO = Path(__file__).resolve().parents[3]
PACKAGE = REPO / "src" / "ai_intervention_agent"

data: dict = {}
rng = random.Random(2026)

# The characters that header text can hold besides printable ASCII: tab, the Latin-1 white space
# (`\x85`, `\xa0`), the superscript digits that `str.isdigit` accepts, and letters whose case
# mapping is not one to one.
EXTRA = ["\t", "\x85", "\xa0", "\xb2", "\xb3", "\xb9", "\xe9", "\xdf", "\xff", "\xc0"]
PRINTABLE = [chr(c) for c in range(0x20, 0x7F)]
ALPHABET = PRINTABLE + EXTRA


def mutate(rng: random.Random, text: str, alphabet: list[str], edits: int = 1) -> str:
    chars = list(text)
    for _ in range(edits):
        op = rng.choice(["del", "ins", "sub", "dup"])
        pos = rng.randint(0, max(len(chars) - 1, 0))
        if op == "del" and chars:
            del chars[pos]
        elif op == "ins":
            chars.insert(pos, rng.choice(alphabet))
        elif op == "sub" and chars:
            chars[pos] = rng.choice(alphabet)
        elif op == "dup" and chars:
            chars.insert(pos, chars[pos])
    return "".join(chars)


# ---------------------------------------------------------------- dates

DAYS = [
    "Mon",
    "Tue",
    "Wed",
    "Thu",
    "Fri",
    "Sat",
    "Sun",
    "mon",
    "SUN",
    "Sunday",
    "Wednesday",
    "Xyz",
]
MONTHS = [
    "Jan",
    "Feb",
    "Mar",
    "Apr",
    "May",
    "Jun",
    "Jul",
    "Aug",
    "Sep",
    "Oct",
    "Nov",
    "Dec",
]
LONG_MONTHS = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
]
ZONES = [
    "GMT",
    "UTC",
    "UT",
    "Z",
    "gmt",
    "EST",
    "EDT",
    "CST",
    "CDT",
    "MST",
    "MDT",
    "PST",
    "PDT",
    "AST",
    "ADT",
    "+0000",
    "-0000",
    "+0100",
    "-0530",
    "+2359",
    "+2400",
    "-2400",
    "+9999",
    "+1",
    "-1",
    "+12",
    "1_00",
    "+0_100",
    "+1_",
    "BOGUS",
    "",
    "+",
    "-",
    "0",
    "00",
    "-00",
    "+0060",
    "+0099",
    "99999999999999999999999999",
]


def pick(rng: random.Random, good: list[str], bad: list[str], odds: float = 0.8) -> str:
    """A good component most of the time, so that many generated dates are valid."""
    return rng.choice(good) if rng.random() < odds else rng.choice(good + bad)


def make_date(rng: random.Random) -> str:
    day = pick(
        rng,
        ["1", "01", "6", "06", "15", "28", "29", "30", "31"],
        ["32", "0", "00", "+5", "1_5", "", "1\xb2"],
    )
    month = pick(
        rng,
        MONTHS
        + LONG_MONTHS
        + [m.upper() for m in MONTHS]
        + [m.lower() for m in MONTHS],
        ["Foo", "sept", "ma", ""],
    )
    year = pick(
        rng,
        [
            "1994",
            "94",
            "68",
            "69",
            "99",
            "00",
            "2026",
            "2000",
            "1970",
            "9999",
            "123",
            "0",
            "0000",
        ],
        ["10000", "-5", "+2020", "2_0", "1\xb2", ""],
    )
    hh = pick(rng, ["00", "08", "8", "23", "12"], ["24", "25", "-1", "ab", "1_0", ""])
    mm = pick(rng, ["00", "49", "59", "7", "30"], ["60", "x", ""])
    ss = pick(rng, ["00", "37", "59", "7", "30"], ["60", "61", "x", ""])
    zone = pick(
        rng,
        [
            "GMT",
            "UTC",
            "UT",
            "Z",
            "gmt",
            "EST",
            "EDT",
            "CST",
            "PST",
            "PDT",
            "+0000",
            "-0000",
            "+0100",
            "-0530",
            "+2359",
            "+1",
            "+12",
        ],
        ZONES,
    )
    time_form = rng.choice(
        ["hms", "hms", "hms", "hms", "hm", "dots", "dots2", "odd"]
        if rng.random() < 0.9
        else ["odd", "hm"]
    )
    if time_form == "hms":
        clock = f"{hh}:{mm}:{ss}"
    elif time_form == "hm":
        clock = f"{hh}:{mm}"
    elif time_form == "dots":
        clock = f"{hh}.{mm}.{ss}"
    elif time_form == "dots2":
        clock = f"{hh}.{mm}"
    else:
        clock = rng.choice(["08:49:37:11", "08", "08:49:37,", ":49:37", "08::37"])
    shape = rng.choice(
        ["rfc1123", "rfc1123", "rfc850", "asctime", "bare", "comma", "mixed", "noday"]
    )
    dayname = pick(
        rng,
        [
            "Mon",
            "Tue",
            "Wed",
            "Thu",
            "Fri",
            "Sat",
            "Sun",
            "mon",
            "SUN",
            "Sunday",
            "Wednesday",
        ],
        ["Xyz"],
    )
    sep = rng.choice([" ", " ", " ", " ", " ", "  ", "\t", "\xa0", " \x85 "])
    if shape == "rfc1123":
        parts = [f"{dayname},", day, month, year, clock, zone]
    elif shape == "rfc850":
        parts = [f"{dayname},", f"{day}-{month}-{year}", clock, zone]
    elif shape == "asctime":
        parts = [dayname, month, day, clock, year]
    elif shape == "bare":
        parts = [day, month, year, clock, zone]
    elif shape == "comma":
        parts = [f"{dayname},{day}", month, year, clock, zone]
    elif shape == "noday":
        parts = [month, day, year, clock, zone]
    else:
        parts = [dayname, f"{day},", month, f"{year},", clock + ",", zone]
    text = sep.join(p for p in parts if rng.random() > 0.01)
    if rng.random() < 0.1:
        text = mutate(rng, text, ALPHABET, rng.randint(1, 3))
    if rng.random() < 0.1:
        text = " " * rng.randint(1, 3) + text + " " * rng.randint(0, 3)
    return text


FIXED_DATES = [
    "",
    " ",
    "\t",
    "garbage",
    '"etag"',
    'W/"etag"',
    "Sun, 06 Nov 1994 08:49:37 GMT",
    "Sunday, 06-Nov-94 08:49:37 GMT",
    "Sun Nov  6 08:49:37 1994",
    "Wed, 02 Dec 2026 03:09:43 GMT",
    "Thu, 01 Jan 1970 00:00:00 GMT",
    "Tue, 29 Feb 2000 00:00:00 GMT",
    "Mon, 29 Feb 1900 00:00:00 GMT",
    "Fri, 31 Dec 9999 23:59:59 GMT",
    "Mon, 01 Jan 0001 00:00:00 GMT",
    "06 Nov 1994 08:49:37 +0100",
    "06 Nov 1994 08:49:37 -0000",
    "Sun, 06 Nov 1994 08:49:37",
    "Sun, 06 Nov 1994 08:49 GMT",
    "Sun, 06 Nov 1994 08.49.37 GMT",
    "Sun,06 Nov 1994 08:49:37 GMT",
    "Sun, 06 Nov 1994 08:49:37 +2359",
    "Sun, 06 Nov 1994 08:49:37 +2400",
    "Sun, 6 November 1994 8:9:3 UTC",
    "1994-11-06T08:49:37Z",
    "784111777",
]
dates = list(FIXED_DATES)
while len(dates) < 5000:
    dates.append(make_date(rng))


def call_date(text: str):
    try:
        parsed = parse_date(text)
    except Exception as exc:
        return {"error": type(exc).__name__}
    return None if parsed is None else int(parsed.timestamp())


data["parse_date"] = [[text, call_date(text)] for text in dates]
errors = [case for case in data["parse_date"] if isinstance(case[1], dict)]
data["parse_date_errors"] = len(errors)

epochs = [
    0,
    1,
    59,
    60,
    3599,
    86399,
    86400,
    951782400,
    1796180983,
    4102444800,
    253402300799,
    -1,
    -86400,
    -62135596800,
]
epochs += [rng.randint(-62135596800, 253402300799) for _ in range(400)]
data["format_date"] = [[e, email.utils.formatdate(e, usegmt=True)] for e in epochs]

# ---------------------------------------------------------------- entity tags

TAGS = [
    '"a"',
    '"abc"',
    'W/"a"',
    'w/"b"',
    "abc",
    "W/abc",
    "W/",
    "w/",
    "*",
    '""',
    'W/""',
    '"a,b"',
    '"a b"',
    '"',
    'a"b',
    '"a"b',
    "é",
    '"é"',
]
SEPS = [",", ", ", " , ", ",,", "\t,\t", " ", ""]


def make_etags(rng: random.Random) -> str:
    count = rng.randint(0, 4)
    out = ""
    for index in range(count):
        out += rng.choice(TAGS)
        if index + 1 < count:
            out += rng.choice(SEPS)
    if rng.random() < 0.3:
        out = " " * rng.randint(0, 2) + out + " " * rng.randint(0, 2)
    if rng.random() < 0.25:
        out = mutate(rng, out, ALPHABET, rng.randint(1, 2))
    return out


etag_inputs = [
    "",
    "*",
    " *",
    "* ",
    '"abc"',
    'W/"abc"',
    '"abc", W/"abc"',
    "abc",
    ",",
    ",,,",
    " ",
    "W/",
]
while len(etag_inputs) < 2500:
    etag_inputs.append(make_etags(rng))


def etag_view(text: str | None):
    tags = parse_etags(text)
    key = lambda x: (x is None, x or "")  # noqa: E731
    return {
        "set": bool(tags),
        "star": tags.star_tag,
        "strong": sorted(tags._strong, key=key),
        "weak": sorted(tags._weak, key=key),
    }


data["parse_etags"] = [[text, etag_view(text)] for text in etag_inputs]
data["parse_etags_none"] = etag_view(None)
data["unquote_etag"] = [
    [text, None if unquote_etag(text)[0] is None else list(unquote_etag(text))]
    for text in [*TAGS, "", 'W/"', '"abc', 'abc"', "w/x", '"""', 'W/"a"b"']
]

# ---------------------------------------------------------------- ranges

RANGE_ITEMS = [
    "0-0",
    "0-",
    "-1",
    "-0",
    "-",
    "5-3",
    "1-2",
    "0-4",
    "5-",
    "2-6",
    "10-12",
    "a-b",
    "1",
    "+1-2",
    "1_0-20",
    " 1 - 2 ",
    "\t3-4",
    "-5",
    "--5",
    "5--7",
    "0-99999999999999999999999",
    "99999999999999999999999-99999999999999999999999",
    "00-01",
    "",
]
UNITS = ["bytes", "Bytes", " bytes ", "items", "", "BYTES\t"]


def make_range(rng: random.Random) -> str:
    items = ",".join(
        rng.choice(["", " ", "\t"]) + rng.choice(RANGE_ITEMS)
        for _ in range(rng.randint(1, 3))
    )
    text = rng.choice(UNITS) + rng.choice(["=", "=", "=", " = ", ""]) + items
    if rng.random() < 0.2:
        text = mutate(rng, text, ALPHABET, 1)
    return text


range_inputs = [
    "",
    "bytes",
    "bytes=",
    "bytes=0-4",
    "bytes=0-4,6-",
    "bytes=-5",
    "=0-1",
    "bytes=0-1=2",
]
while len(range_inputs) < 3000:
    range_inputs.append(make_range(rng))

LENGTHS = [1, 2, 10, 1000]


def range_view(text: str):
    try:
        parsed = parse_range_header(text)
    except Exception as exc:
        return {"error": type(exc).__name__}
    if parsed is None:
        return None
    lengths = {}
    for length in LENGTHS:
        found = parsed.range_for_length(length)
        lengths[str(length)] = None if found is None else [found[0], found[1]]
    return {
        "units": parsed.units,
        "ranges": [[str(b), None if e is None else str(e)] for b, e in parsed.ranges],
        "for_length": lengths,
    }


data["parse_range"] = [[text, range_view(text)] for text in range_inputs]
data["range_lengths"] = LENGTHS

# ---------------------------------------------------------------- if-range

if_range_inputs = [
    "",
    '"abc"',
    'W/"abc"',
    "abc",
    "Sun, 06 Nov 1994 08:49:37 GMT",
    "garbage",
    '"',
    'W/"',
    "w/",
    '""',
    "Wed, 02 Dec 2026 03:09:43 GMT",
]


def if_range_view(text: str):
    parsed = parse_if_range_header(text)
    date = parsed.date
    return {
        "etag": parsed.etag,
        "date": None if date is None else int(date.timestamp()),
    }


data["parse_if_range"] = [[text, if_range_view(text)] for text in if_range_inputs]

# ---------------------------------------------------------------- conditional requests

LAST_MODIFIED = 1796180983
LM_TEXT = email.utils.formatdate(LAST_MODIFIED, usegmt=True)
OLDER = email.utils.formatdate(LAST_MODIFIED - 5, usegmt=True)
NEWER = email.utils.formatdate(LAST_MODIFIED + 5, usegmt=True)
ABSENT = None
OPT_RANGE = [ABSENT, "bytes=0-1", "bytes=5-", "", "garbage"]
OPT_IF_RANGE = [
    ABSENT,
    "",
    '"abc"',
    'W/"abc"',
    '"zzz"',
    LM_TEXT,
    OLDER,
    NEWER,
    "garbage",
]
OPT_IMS = [ABSENT, LM_TEXT, OLDER, NEWER, "garbage", ""]
OPT_INM = [
    ABSENT,
    '"abc"',
    'W/"abc"',
    "*",
    '"zzz"',
    '"abc", "zzz"',
    "",
    'W/"zzz", "abc"',
]
OPT_IM = [ABSENT, '"abc"', 'W/"abc"', "*", '"zzz"', ""]
OPT_ETAG = ['"abc"', None, 'W/"abc"']
OPT_LM = [LM_TEXT, None]

grid = list(
    itertools.product(
        OPT_RANGE,
        OPT_IF_RANGE,
        OPT_IMS,
        OPT_INM,
        OPT_IM,
        OPT_ETAG,
        OPT_LM,
        [True, False],
    )
)
rng.shuffle(grid)
conditional = []
for range_, if_range, ims, inm, im, etag, lm, ignore in grid[:5000]:
    headers = {}
    if range_ is not None:
        headers["Range"] = range_
    if if_range is not None:
        headers["If-Range"] = if_range
    if ims is not None:
        headers["If-Modified-Since"] = ims
    if inm is not None:
        headers["If-None-Match"] = inm
    if im is not None:
        headers["If-Match"] = im
    environ = EnvironBuilder(headers=list(headers.items())).get_environ()
    modified = is_resource_modified(
        environ, etag, last_modified=lm, ignore_if_range=ignore
    )
    conditional.append(
        {
            "range": range_,
            "if_range": if_range,
            "if_modified_since": ims,
            "if_none_match": inm,
            "if_match": im,
            "etag": etag,
            "last_modified": None if lm is None else LAST_MODIFIED,
            "ignore_if_range": ignore,
            "modified": modified,
        }
    )
data["conditional"] = conditional

# ---------------------------------------------------------------- Accept-Encoding

CODINGS = [
    "br",
    "gzip",
    "deflate",
    "zstd",
    "identity",
    "*",
    "compress",
    "GZIP",
    "Br",
    "",
    "x-gzip",
    "BR",
]
PARAMS = [
    "",
    "",
    ";q=0",
    ";q=1",
    ";q=0.5",
    ";q=0.0",
    ";Q=0",
    "; q=0",
    ";q= 0",
    ";q=abc",
    ";q=",
    ";level=1;q=0",
    ";q=1;level=2",
    ";q=1e-9",
    ";q=-1",
    ";q=inf",
    ";q=1_0",
    ";q=0.5=0.7",
    ";x=1",
]
ACCEPT_SEPS = [",", ", ", " , ", ",,", "\t,", ", \x85"]


def make_accept(rng: random.Random) -> str:
    parts = [rng.choice(CODINGS) + rng.choice(PARAMS) for _ in range(rng.randint(0, 4))]
    text = ""
    for index, part in enumerate(parts):
        text += part
        if index + 1 < len(parts):
            text += rng.choice(ACCEPT_SEPS)
    if rng.random() < 0.15:
        text = mutate(rng, text, ALPHABET, 1)
    return text


accept_inputs = [
    "",
    "br",
    "gzip",
    "br, gzip",
    "gzip, deflate, br, zstd",
    "*",
    "identity",
    "deflate",
    "gzip;q=0",
    "*;q=0",
]
while len(accept_inputs) < 2200:
    accept_inputs.append(make_accept(rng))

ENABLED = ("zstd", "br", "gzip", "deflate")
STREAMING = ("zstd", "br", "deflate")


def accepted(text: str):
    request = SimpleNamespace(headers={"Accept-Encoding": text})
    return sorted(static._parse_accept_encoding(request))


def chosen(algorithms, text: str):
    try:
        return _choose_algorithm(algorithms, text)
    except Exception as exc:
        return {"error": type(exc).__name__}


data["accept_encoding"] = [[text, accepted(text)] for text in accept_inputs]
data["choose_algorithm"] = {
    "enabled": list(ENABLED),
    "streaming": list(STREAMING),
    "cases": [
        [text, chosen(ENABLED, text), chosen(STREAMING, text)] for text in accept_inputs
    ],
}

# ---------------------------------------------------------------- Content-Disposition

NAMES = [
    "main.css",
    "deng[噔].mp3",
    "é.txt",
    "a b.txt",
    "噔.txt",
    'a"b.txt',
    "a\\b.txt",
    "ﬁle.txt",
    "Å.png",
    "ｆｕｌｌ.txt",
    "a;b.txt",
    "a,b.txt",
    "x'y.txt",
    "%20.txt",
    "①.txt",
    "ø.js",
    "日本語.json",
    "😀.png",
    "a=b.txt",
    "(x).txt",
    "x\u0301.txt",
    "tab\tname.txt",
]
dispositions = []
with tempfile.TemporaryDirectory() as tmp:
    for name in NAMES:
        path = Path(tmp) / name
        path.write_bytes(b"x")
        response = send_file(
            path, EnvironBuilder().get_environ(), mimetype="text/plain"
        )
        dispositions.append([name, response.headers["Content-Disposition"]])
        response.close()
data["content_disposition"] = dispositions

# ---------------------------------------------------------------- MIME types and paths

MIME_NAMES = []
for stem in ["a", "app.min", "A", "x.y", "deng[噔]", ".hidden", "a."]:
    for ext in [
        ".css",
        ".CSS",
        ".js",
        ".json",
        ".JSON",
        ".webmanifest",
        ".png",
        ".PNG",
        ".jpg",
        ".jpeg",
        ".gif",
        ".svg",
        ".ico",
        ".mp3",
        ".wav",
        ".ogg",
        ".woff",
        ".woff2",
        ".WOFF2",
        ".html",
        ".txt",
        ".zzz",
        "",
        ".css.br",
        ".css.gz",
        ".js.gz",
        ".json.br",
        ".svgz",
        ".SVGZ",
        ".gz",
        ".br",
        ".Z",
        ".GZ",
        ".js.GZ",
        ".mp3.gz",
    ]:
        MIME_NAMES.append(stem + ext)
extras = [
    str(path.relative_to(root)).replace("\\", "/")
    for root in [PACKAGE / "static", PACKAGE / "icons", PACKAGE / "sounds"]
    for path in sorted(root.rglob("*"))
    if path.is_file()
]
data["guess_type"] = [
    [name, list(mimetypes.guess_type(name))]
    for name in [*MIME_NAMES, *(path.rsplit("/", 1)[-1] for path in extras)]
]

PATHS = [
    "a.css",
    "a/b.css",
    "a/../b.css",
    "a/./b.css",
    "a//b.css",
    "css/",
    "css",
    "",
    ".",
    "..",
    "../x",
    "a/../../x",
    "a/..",
    "/etc/passwd",
    "//x",
    "///x",
    "...",
    ".../x",
    "a\\b",
    "%2e%2e/x",
    "a\x00b",
    "噔/b",
    "a/b/../../c",
    "./a",
    "a/b/..",
]
safe = []
for path in PATHS:
    joined = safe_join("D", path)
    safe.append([path, None if joined is None else joined])
data["safe_join"] = safe

data["copy_is_stale"] = [
    [copy, source, static.copy_is_stale(copy, source)]
    for copy, source in [
        (100.0, 100.0),
        (100.0, 110.0),
        (100.0, 110.001),
        (100.0, 110.5),
        (200.0, 100.0),
        (0.0, 0.0),
        (1796180983.5, 1796180993.4),
        (1796180983.4, 1796180993.5),
    ]
]
data["COPY_MTIME_SLACK_SECONDS"] = static.COPY_MTIME_SLACK_SECONDS

# ---------------------------------------------------------------- the URL map

from flask import Flask, Request  # noqa: E402
from werkzeug.exceptions import MethodNotAllowed, NotFound  # noqa: E402
from werkzeug.routing import RequestRedirect  # noqa: E402

# The rules of the file routes and the index, with Flask's own `static` rule. Flask makes the
# URL map the same way for the real app, and no other rule has a converter at the root.
ROUTE_APP = Flask("recorded", static_folder=str(PACKAGE / "static"))
for rule_text, endpoint_name in [
    ("/", "index"),
    ("/favicon.ico", "favicon"),
    ("/manifest.webmanifest", "serve_webmanifest"),
    ("/notification-service-worker.js", "serve_notification_service_worker"),
    ("/offline.html", "serve_offline_html"),
    ("/fonts/<filename>", "serve_fonts"),
    ("/icons/<filename>", "serve_icons"),
    ("/sounds/<filename>", "serve_sounds"),
    ("/static/css/<filename>", "serve_css"),
    ("/static/js/<filename>", "serve_js"),
    ("/static/locales/<filename>", "serve_locales"),
    ("/static/lottie/<filename>", "serve_lottie"),
]:
    ROUTE_APP.add_url_rule(rule_text, endpoint_name, view_func=lambda **_: "")


def route(path_info: str, method: str, host: str, query: str):
    environ = EnvironBuilder(
        path="/", method=method, headers=[("Host", host)]
    ).get_environ()
    # The development server hands WSGI text with one character per byte.
    environ["PATH_INFO"] = path_info.encode().decode("latin1")
    environ["QUERY_STRING"] = query.encode().decode("latin1")
    adapter = ROUTE_APP.create_url_adapter(Request(environ))
    assert adapter is not None
    try:
        rule, values = adapter.match(return_rule=True)
    except RequestRedirect as redirect:
        response = redirect.get_response(environ)
        location = response.get_wsgi_headers(environ)["Location"]
        return ["redirect", redirect.new_url, location, response.get_data(as_text=True)]
    except MethodNotAllowed as error:
        return ["notallowed", sorted(error.valid_methods or [])]
    except NotFound:
        return ["notfound"]
    return ["found", rule.endpoint, values.get("filename", "")]


ROUTE_BASES = [
    "",
    "/",
    "//",
    "/favicon.ico",
    "/manifest.webmanifest",
    "/notification-service-worker.js",
    "/offline.html",
    "/fonts/a.woff2",
    "/fonts/",
    "/fonts",
    "/icons/icon.svg",
    "/icons/a/b.svg",
    "/sounds/deng.wav",
    "/sounds/deng[噔].mp3",
    "/static/css/main.css",
    "/static/css/",
    "/static/css",
    "/static/js/app.js",
    "/static/js/input/tex/extensions/ams.js",
    "/static/locales/en.json",
    "/static/locales/_pseudo/pseudo.json",
    "/static/lottie/x.json",
    "/static/other.txt",
    "/static/",
    "/static",
    "/static/a\nb",
    "/static/\n",
    "/static/ ",
    "/static/噔.css",
    "/offline.html/",
    "/favicon.ico/",
    "/static/css/main.css/",
    "/nowhere",
    "/a/b/c",
]
ROUTE_HOSTS = [
    "127.0.0.1:18765",
    "127.0.0.1:18765",
    "Example.COM:80",
    "example.com",
    "localhost:8080",
    "HOST:8080",
]
ROUTE_QUERIES = [
    "",
    "",
    "",
    "",
    "v=1",
    "a=b&c=d",
    'x="1"&y=<z>',
    "q=%E5%99%94",
    "a b",
    "p=%",
    "\xe9=1",
]
ROUTE_METHODS = ["GET", "GET", "GET", "HEAD", "OPTIONS", "POST", "DELETE"]


def make_route_path(rng: random.Random) -> str:
    text = rng.choice(ROUTE_BASES)
    for _ in range(rng.choice([0, 1, 1, 2, 2, 3])):
        op = rng.choice(
            ["double", "double", "double", "triple", "lead", "tail", "insert"]
        )
        slashes = [i for i, c in enumerate(text) if c == "/"]
        if op in ("double", "triple") and slashes:
            at = rng.choice(slashes)
            text = text[:at] + "/" * (1 if op == "double" else 2) + text[at:]
        elif op == "lead":
            text = "/" * rng.choice([1, 2, 3]) + text
        elif op == "tail":
            text += rng.choice(["/", "//", "/x", "x", "\n"])
        else:
            pos = rng.randint(0, len(text))
            text = (
                text[:pos] + rng.choice(["\n", " ", "%", "\x00", "a", "."]) + text[pos:]
            )
    return text


route_cases = []
for base in ROUTE_BASES:
    for method in ["GET", "POST"]:
        route_cases.append(
            [base, method, ROUTE_HOSTS[0], "", route(base, method, ROUTE_HOSTS[0], "")]
        )
while len(route_cases) < 2500:
    path_info = make_route_path(rng)
    method = rng.choice(ROUTE_METHODS)
    host = rng.choice(ROUTE_HOSTS)
    query = rng.choice(ROUTE_QUERIES)
    route_cases.append(
        [path_info, method, host, query, route(path_info, method, host, query)]
    )
data["route"] = route_cases

write_vectors("assets_http", data)
print(
    "date parse errors:",
    data["parse_date_errors"],
    "| dates parsed:",
    sum(1 for _, v in data["parse_date"] if isinstance(v, int)),
    "of",
    len(data["parse_date"]),
    file=sys.stderr,
)
