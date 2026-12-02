"""Record vectors for `logging::sanitize`: `LogSanitizer.sanitize` and `sanitize_log_text`.

The corpus has three parts. Hand-picked lines pin the rules that matter. Generators build
secrets of every kind around their length limits, inside many contexts, next to the characters
that decide where Python's `\\b` holds. Probes then sweep every code point through the places
where the patterns look at `\\w` and `\\s`, so that Rust's Unicode tables are held to Python's.
"""

from __future__ import annotations

import random
import sys
import unicodedata
from collections.abc import Sequence
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

from _util import SPACES, TRICKY_CHARS, isolate_config, ranges, write_vectors

isolate_config()

from ai_intervention_agent.enhanced_logging import (  # noqa: E402
    LogSanitizer,
    sanitize_log_text,
)

sanitizer = LogSanitizer()

LOWER = "abcdefghijklmnopqrstuvwxyz"
UPPER = LOWER.upper()
DIGITS = "0123456789"
ALNUM = LOWER + UPPER + DIGITS
B64URL = ALNUM + "_-"
UPPER_DIGITS = UPPER + DIGITS
KEY_VALUE = ALNUM + "._-"

# (prefix, alphabet of the run after it, shortest run, run length is exact)
TOKENS = [
    ("sk-", B64URL, 24, False),
    ("xoxb-", ALNUM + "-", 20, False),
    ("xoxp-", ALNUM + "-", 20, False),
    ("xoxa-", ALNUM + "-", 20, False),
    ("xoxs-", ALNUM + "-", 20, False),
    ("xoxr-", ALNUM + "-", 20, False),
    ("ghp_", ALNUM, 36, True),
    ("ghs_", ALNUM, 36, True),
    ("gho_", ALNUM, 36, True),
    ("ghu_", ALNUM, 36, True),
    ("ghr_", ALNUM, 36, True),
    ("github_pat_", ALNUM + "_", 60, False),
    ("AKIA", UPPER_DIGITS, 16, True),
    ("AIza", B64URL, 35, True),
    ("hf_", ALNUM, 34, False),
    ("sk_live_", ALNUM, 16, False),
    ("sk_test_", ALNUM, 16, False),
    ("pk_live_", ALNUM, 16, False),
    ("pk_test_", ALNUM, 16, False),
]

# `{}` is where the secret goes. The neighbours test the word boundary: a letter, a digit in
# another script, a mark, an underscore, a dash, a line break, a backslash and an `n`.
CONTEXTS = [
    "{}",
    "key {}",
    "token={} end",
    "Authorization: Bearer {}",
    '{"token": "{}"}',
    "line one\n{}\nline three",
    "{}\n",
    "\n{}",
    "\r{}",
    "\x00{}",
    "\\n{}",
    "n{}",
    "x{}",
    "_{}",
    "-{}",
    ".{}",
    ":{}",
    "é{}",
    "中{}",
    "٣{}",
    "\u0301{}",
    "\u200b{}",
    "\u00b2{}",
    "{}x",
    "{}_",
    "{}-",
    "{}.",
    "{}é",
    "{}中",
    "{}\u0301",
    "{}\u200b",
    "{}٣",
    "{}\u00b2",
    "{}\u2160",
    "{}\u00aa",
    "{}\n",
    "{}\\n",
    "{} and {}",
    "{}{}",
    "'{}'",
    '("{}")',
]

KEY_WORDS = [
    "password",
    "passwd",
    "secret_key",
    "secretkey",
    "secret-key",
    "private_key",
    "privatekey",
    "private-key",
    "Password",
    "PASSWORD",
    "PassWord",
    "Secret_Key",
    "SECRET_KEY",
    "db_password",
    "my-passwd",
    "PASSWORD_HASH",
    "passwords",
    "pass",
    "pwd",
    "secret key",
    "secret__key",
    "secret",
    "secretkeys",
    "private_keys",
    "private key",
    "api_secret_key",
]
SEPARATORS = [
    "=",
    ":",
    " = ",
    ": ",
    " :",
    "\t=\t",
    "\n=\n",
    "\r\n:\r\n",
    "\x1f=\x1f",
    "\x1c:",
    "\x85=",
    "\u00a0=",
    "\u2028:",
    "=\u3000",
    "==",
    "::",
    "=:",
    "",
    " ",
    " is ",
]
QUOTES = ["", '"', "'", "`", "“"]
TAILS = ["", " more", "\n", ",}", "'", '"', "&x=1", ";", " ", "\u00a0x", "é", "\\n"]


def run(rng: random.Random, alphabet: Sequence[str], length: int) -> str:
    """`length` picks from `alphabet`, which is a string of characters or a list of strings."""
    return "".join(rng.choice(alphabet) for _ in range(length))


def fill(template: str, secret: str) -> str:
    """The template with `secret` in each `{}`. A second slot gets the secret reversed."""
    out = template
    while "{}" in out:
        out = out.replace("{}", secret, 1)
        secret = secret[::-1]
    return out


def noise(rng: random.Random, high: int = 3) -> str:
    return "".join(rng.choice(TRICKY_CHARS) for _ in range(rng.randint(0, high)))


corpus: list[str] = []


def add(text: str) -> None:
    corpus.append(text)


HAND_PICKED = [
    "",
    "plain message with nothing secret",
    "password=hunter22",
    "password=hunter",
    "password=short",
    "Password=hunter22",
    "password: 'hunter22'",
    'password="hun ter22"',
    '{"password": "hunter2hunter2"}',
    "passwd=abcdef passwd=abcdefg",
    "password=abcdef password=ghijkl",
    "the password is hunter22",
    "password:\nhunter22",
    "password\n=hunter22",
    "password=\u3000hunter22",
    "password=\u00a0hunter22",
    "password=\x1fhunter22",
    "password=\x1chunter22",
    "password=\x85hunter22",
    "password=\u2028hunter22",
    "password=\u200bhunter22",
    "password==hunter22",
    "password=hunter22'trailing",
    'password="hunter22"trailing',
    "password='hunter22",
    "password=hunter\u0301",
    "password=中文密码很长",
    "secret_key=abcdefghijklmnop",
    "secret_key=abcdefghijklmno",
    "secretkey: 'AbCdEf.GhIj_Kl-Mn01'",
    "secret-key = abcdefghijklmnopqrstuvwxyz",
    "private_key=abcdefghijklmnop",
    "privatekey=abcdefghijklmnop",
    "private-key=abc.def.ghi.jkl.mno",
    "secret_key=abc$defghijklmnopqrstu",
    "secret_key=abcdefghijklmnop$",
    "sk-" + "a" * 23,
    "sk-" + "a" * 24,
    "sk-" + "a" * 24 + "-",
    "sk-" + "a" * 24 + "-b",
    "sk-" + "a" * 24 + "--",
    "sk-" + "a" * 30 + "_-_",
    "sk-" + "a" * 30 + "é",
    "é" + "sk-" + "a" * 30,
    "\nsk-" + "a" * 30,
    "x\nsk-" + "a" * 30,
    "ghp_" + "a" * 35,
    "ghp_" + "a" * 36,
    "ghp_" + "a" * 37,
    "ghp_" + "a" * 36 + "_",
    "ghp_" + "a" * 36 + "-",
    "ghx_" + "a" * 36,
    "github_pat_" + "a" * 59,
    "github_pat_" + "a" * 60,
    "github_pat_" + "a" * 60 + "_",
    "AKIA" + "A" * 15,
    "AKIA" + "A" * 16,
    "AKIA" + "A" * 17,
    "AKIAa" + "A" * 15,
    "akia" + "A" * 16,
    "AIza" + "a" * 34,
    "AIza" + "a" * 35,
    "AIza" + "a" * 36,
    "hf_" + "a" * 33,
    "hf_" + "a" * 34,
    "hf_" + "a" * 40,
    "hf_" + "a" * 34 + "_",
    "sk_live_" + "a" * 15,
    "sk_live_" + "a" * 16,
    "sk_test_" + "a" * 16,
    "pk_live_" + "a" * 16,
    "pk_test_" + "a" * 16,
    "pk_prod_" + "a" * 16,
    "xoxb-" + "1" * 19,
    "xoxb-" + "1" * 20,
    "xoxz-" + "1" * 20,
    "xox-" + "1" * 20,
    "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
    "eyJ.a.b",
    "eyJa.b",
    "eyJa..b",
    "eyJa.b.",
    "eyJa.b.c.d",
    "eyJa.b.c_",
    "eyJa.b.c-",
    "eyJa.b.c é",
    "https://user:pass@example.com/path",
    "http://user:pass@example.com",
    "http://user:@example.com",
    "http://:pass@example.com",
    "http://user:pa ss@example.com",
    "http://user:pa/ss@example.com",
    "http://us/er:pass@example.com",
    "http://user:pass@@example.com",
    "https://a:b@c@d",
    "HTTP://user:pass@example.com",
    "xhttps://user:pass@example.com",
    "httpss://user:pass@example.com",
    "ftp://user:pass@example.com",
    "https://user:pass",
    "https://user@example.com:8080/",
    "https://用户:密码@example.com",
    "https://user:p\u00a0ass@example.com",
    "https://user:p\x1fass@example.com",
    "https://user:p\x85ass@example.com",
    "see https://a:b@c.d and http://e:f@g.h now",
    "password=sk-" + "a" * 30,
    "https://user:sk-" + "a" * 30 + "@example.com",
    "token sk-" + "a" * 30 + " password=hunter22 https://u:p@h",
    "a\nb\rc\x00d",
    "a\\nb",
    "\x00\x00",
    "\r\n",
    "\n\n\n",
    "line\nsk-" + "a" * 30,
    "line\rghp_" + "a" * 36,
    "line\x00AKIA" + "A" * 16,
    "password=hunter22\nnext line",
    "password=hunter22\r\nnext line",
    "unicode ✓ 日本語 😀 with no secret",
    "e\u0301sk-" + "a" * 30,
    "sk-" + "a" * 30 + "\u0301",
]
for text in HAND_PICKED:
    add(text)

rng = random.Random(1109)

# Every context around one secret per kind, at the length where it just matches.
for prefix, alphabet, shortest, _exact in TOKENS:
    secret = prefix + run(rng, alphabet, shortest)
    for context in CONTEXTS:
        add(fill(context, secret))

# Secrets at and around their length limits, with random neighbours.
for prefix, alphabet, shortest, exact in TOKENS:
    lengths = (
        [shortest - 1, shortest, shortest + 1, shortest + 2]
        if exact
        else [shortest - 2, shortest - 1, shortest, shortest + 1, shortest + 9]
    )
    for length in lengths:
        for _ in range(8):
            body = run(rng, alphabet, length)
            if rng.random() < 0.4 and body:
                cut = rng.randrange(len(body))
                body = body[:cut] + rng.choice("-_.") + body[cut + 1 :]
            secret = prefix + body
            left = noise(rng) if rng.random() < 0.6 else ""
            right = noise(rng) if rng.random() < 0.6 else ""
            add(left + secret + right)
            add(fill(rng.choice(CONTEXTS), secret))

# Assignments: every key word with separators, quotes, values and tails.
for _ in range(2200):
    key = rng.choice(KEY_WORDS)
    long_value = key.startswith(("secret", "private", "api_secret"))
    low, high = (12, 20) if long_value else (3, 9)
    value = run(rng, KEY_VALUE if long_value else TRICKY_CHARS, rng.randint(low, high))
    text = (
        rng.choice(["", "", "pre ", "{", '"', "\n"])
        + key
        + rng.choice(QUOTES)
        + rng.choice(SEPARATORS)
        + rng.choice(QUOTES)
        + value
        + rng.choice(QUOTES)
        + rng.choice(TAILS)
    )
    add(text)

# Values that stop at the first character a run does not allow.
for key in ["password", "passwd", "secret_key", "private_key"]:
    alphabet = KEY_VALUE if "key" in key else ALNUM
    for stop in [
        '"',
        "'",
        " ",
        "\t",
        "\n",
        "\x1f",
        "\x85",
        "\u00a0",
        "$",
        "é",
        "中",
        "/",
        "+",
    ]:
        for length in (4, 5, 6, 7, 15, 16, 17):
            first = run(rng, alphabet, length)
            add(f"{key}={first}{stop}{run(rng, alphabet, 8)}")
            add(f'{key}="{first}{stop}{run(rng, alphabet, 8)}"')

# URLs with credentials.
USER_CHARS = ALNUM + "._~%+-" + "用é\u0301\u00a0\x1f/:@ "
PASSWORD_CHARS = ALNUM + "!$%&*+-._~" + "密é\u0301\u00a0\x1f/:@ "
for _ in range(500):
    scheme = rng.choice(
        ["http", "https", "http", "https", "HTTP", "ftp", "httpss", "xhttp"]
    )
    user = run(rng, USER_CHARS, rng.randint(0, 6))
    password = run(rng, PASSWORD_CHARS, rng.randint(0, 8))
    separator = rng.choice(["://", "://", "://", ":/", "//", ":///"])
    tail = rng.choice(["@example.com", "@", "@@x", "", "x@y", "/@y"])
    add(
        rng.choice(["", "", "see ", "\n", "x"])
        + scheme
        + separator
        + user
        + rng.choice([":", ":", ":", ""])
        + password
        + tail
        + rng.choice(["", " tail", "\n"])
    )

# JWTs: segment lengths, forbidden characters and the boundary after the last segment.
for _ in range(400):
    parts = [
        run(rng, B64URL + rng.choice(["", "+", "/", "=", "é"]), rng.randint(0, 6))
        for _ in range(rng.randint(2, 4))
    ]
    text = "eyJ" + ".".join(parts)
    add(
        rng.choice(["", " ", "\n", "x", "é", "_", "-", ".", "\u0301"])
        + text
        + noise(rng)
    )

# Several secrets in one line, so that the patterns run on each other's output.
snippets = [
    "password=hunter22",
    "passwd: 'abcdefg'",
    "secret_key=abcdefghijklmnopqrst",
    "private-key: abcdefghijklmnop",
    "sk-" + "b" * 30,
    "xoxb-" + "c" * 25,
    "ghp_" + "d" * 36,
    "github_pat_" + "e" * 65,
    "AKIA" + "F" * 16,
    "AIza" + "g" * 35,
    "hf_" + "h" * 40,
    "sk_live_" + "i" * 20,
    "https://user:pass@host",
    "eyJabc.def.ghi",
    "plain words",
    "***REDACTED***",
]
for _ in range(500):
    parts = [rng.choice(snippets) for _ in range(rng.randint(2, 4))]
    joiners = [
        rng.choice([" ", "\n", ",", "", "\t", "=", ":", "\r\n", "é"]) for _ in parts
    ]
    add("".join(p + j for p, j in zip(parts, joiners, strict=True)))

# Random text from the tricky characters with secret-looking pieces dropped in.
PIECES = [
    "password",
    "passwd",
    "secret_key",
    "private_key",
    "sk-",
    "xoxb-",
    "ghp_",
    "github_pat_",
    "AKIA",
    "AIza",
    "hf_",
    "sk_live_",
    "http://",
    "https://",
    "eyJ",
    "=",
    ":",
    "@",
    '"',
    "'",
    *SPACES,
]
for _ in range(900):
    pieces = []
    for _ in range(rng.randint(1, 8)):
        if rng.random() < 0.55:
            pieces.append(rng.choice(PIECES))
        else:
            pieces.append(
                run(rng, rng.choice([ALNUM, B64URL, TRICKY_CHARS]), rng.randint(1, 30))
            )
    add("".join(pieces))

unique = list(dict.fromkeys(corpus))
data: dict = {
    "unidata_version": unicodedata.unidata_version,
    "redacted": "***REDACTED***",
    "cases": [
        {
            "in": text,
            "sanitize": sanitizer.sanitize(text),
            "text": sanitize_log_text(text),
        }
        for text in unique
    ],
}

# Probes. Each builds a text around one code point. If the code point is a word character,
# or white space, the answer changes. The recorded answer is the set of code points for which
# the text came back different. Rust builds the same texts and must change the same ones.
# Code points that this Python does not know are left out: a newer Rust may know more of them.
# The word probes cover every known code point except the private use planes. White space is
# the same list that the `pycompat` vectors already hold Rust to, so the space probes cover
# the code points around it and a sample of the rest, enough to show that each pattern asks.
KEY_RUN = "a" * 34
WORD_PROBES = {
    "word_after_token": lambda c: "hf_" + KEY_RUN + c,
    "word_before_token": lambda c: c + "hf_" + KEY_RUN,
}
SPACE_PROBES = {
    "space_before_separator": lambda c: "password" + c + "=abcdefg",
    "space_after_separator": lambda c: "password=" + c + "abcdef",
    "space_is_not_value": lambda c: "password=" + c + "abcde",
    "space_inside_value": lambda c: "password=x" + c + "yyyyy",
    "space_in_url_user": lambda c: "http://u" + c + ":p@h",
    "space_in_url_password": lambda c: "http://u:p" + c + "q@h",
}
known = [
    cp for cp in range(0x110000) if unicodedata.category(chr(cp)) not in ("Cn", "Cs")
]
words = [cp for cp in known if not 0xF0000 <= cp <= 0x10FFFF]
spaces = [cp for cp in known if chr(cp).isspace()]
near_spaces = {n for cp in spaces for n in (cp - 1, cp, cp + 1)}
space_domain = sorted({*range(0x100), *near_spaces, *known[::499]} & set(known))
data["unassigned"] = ranges(
    [cp for cp in range(0x110000) if unicodedata.category(chr(cp)) == "Cn"]
)
data["probes"] = {}
for probes, domain in ((WORD_PROBES, words), (SPACE_PROBES, space_domain)):
    for name, build in probes.items():
        changed = []
        for cp in domain:
            text = build(chr(cp))
            if sanitizer.sanitize(text) != text:
                changed.append(cp)
        data["probes"][name] = {"domain": ranges(domain), "changed": ranges(changed)}

write_vectors("logging_sanitize", data)
