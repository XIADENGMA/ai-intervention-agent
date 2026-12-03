"""Record `_classify_last_error` of `web_ui_routes/system.py`.

The function turns the text of the last error of a notification channel into one of six words.
It lower-cases the text, looks for an HTTP status in two regular expressions, and then for
keywords. The Rust port has no regular expression engine behind it, so the recorder hunts for the
places where a hand-written matcher goes wrong:

* the three forms of the first expression (`status code: 502`, `http 404`, `http/1.1 500`) with
  every separator it allows and some it does not;
* digits of other scripts, which `\\d` and `int()` accept;
* the second expression, a status at the start of the text, where only `4` and `5` are ASCII;
* the lower-casing of letters that have case twins;
* two statuses in one text, where the first match wins and a match that is no 4xx or 5xx ends the
  search for a status.
"""

from __future__ import annotations

import random
from typing import Any

from _util import SPACES, case_mix, isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent.web_ui_routes import system as S  # noqa: E402

SCRIPTS = {
    "ascii": "0123456789",
    "arabic": "\u0660\u0661\u0662\u0663\u0664\u0665\u0666\u0667\u0668\u0669",
    "persian": "\u06f0\u06f1\u06f2\u06f3\u06f4\u06f5\u06f6\u06f7\u06f8\u06f9",
    "fullwidth": "\uff10\uff11\uff12\uff13\uff14\uff15\uff16\uff17\uff18\uff19",
    "devanagari": "\u0966\u0967\u0968\u0969\u096a\u096b\u096c\u096d\u096e\u096f",
}

CODES = [
    "500",
    "502",
    "503",
    "599",
    "400",
    "401",
    "404",
    "499",
    "200",
    "301",
    "100",
    "600",
    "999",
    "000",
    "418",
]

HANDWRITTEN = [
    None,
    "",
    " ",
    "provider_not_registered",
    "Provider_Not_Registered",
    "prefix provider_not_registered suffix",
    "{'status_code': 401, 'detail': 'Bark API returned 401: unauthorized'}",
    "{'status_code': 502, 'detail': 'bad gateway'}",
    '{"status_code": 429}',
    "{'status_code': 200}",
    "{'status_code': 200, 'detail': 'timeout while reading'}",
    "TimeoutError: timed out",
    "TimeoutError: The read operation timed out",
    "ConnectionError: Connection refused",
    "ConnectError: All connection attempts failed",
    "Connection timeout",
    "dns lookup failed",
    "Name resolution failed",
    "Network is unreachable",
    "host unreachable",
    "HTTPError: 500 Server Error",
    "HTTP/1.1 404 Not Found",
    "HTTP/2 503",
    "HTTP/2.0 503 Service Unavailable",
    "http 418",
    "404 Not Found",
    "  404 not found",
    "500 internal server error",
    "503 service unavailable",
    "404 n",
    "404 no",
    "404  x ",
    "500",
    "500 ",
    "6xx not found",
    "a 404 not found",
    "status code 500",
    "status_code:500",
    "status code'500'",
    'status_code"502',
    "statuscode 502",
    "status   code   502",
    "status code=502",
    "status code 50",
    "status code 5000",
    "http500",
    "http  500",
    "http/ 500",
    "http/1. 500",
    "http/1.1500",
    "http/x.y 500",
    "RuntimeError: boom",
    "ValueError: bad value",
    "unknown",
    "\u00e9tat 500",
]


def number_text(rng: random.Random, code: str, script: str) -> str:
    table = str.maketrans("0123456789", SCRIPTS[script])
    return code.translate(table)


def maybe_case(rng: random.Random, text: str) -> str:
    return case_mix(rng, text) if rng.random() < 0.4 else text


def spaces(rng: random.Random, low: int, high: int) -> str:
    return "".join(rng.choice(SPACES) for _ in range(rng.randint(low, high)))


def status_word_form(rng: random.Random, digits: str) -> str:
    gap = rng.choice(["", "_", " ", "  ", "\t", "__", "_ _", "\u2003", "-", "."])
    middle = rng.choice(
        ["'", '"', ":", " ", ": ", "':", '": ', "'' ", "", "-", "=", ":=", "\u3000"]
    )
    return maybe_case(rng, "status") + gap + maybe_case(rng, "code") + middle + digits


def http_space_form(rng: random.Random, digits: str) -> str:
    gap = rng.choice([" ", "  ", "\t", "", "_", "\u00a0", "\n"])
    return maybe_case(rng, "http") + gap + digits


def http_version_form(rng: random.Random, digits: str) -> str:
    version = rng.choice(
        ["1.1", "1", "2", "2.0", "3", "1.0.", ".", "", "\u0661.\u0661", "x"]
    )
    gap = rng.choice([" ", "  ", "\t", "", "_", "\u2003"])
    return maybe_case(rng, "http/") + version + gap + digits


def prefix_form(rng: random.Random, digits: str) -> str:
    lead = spaces(rng, 0, 2)
    gap = rng.choice([" ", "  ", "\t", "", "-", "\u00a0"])
    word = rng.choice(
        [
            "not found",
            "no",
            "n",
            "x ",
            "bad gateway",
            "Server Error",
            "x1",
            "1x",
            "",
            " ",
            "\u00e9",
        ]
    )
    return lead + digits + gap + word


def noise(rng: random.Random, pool: list[str]) -> str:
    return rng.choice(
        ["", "", " ", "error: ", "{'detail': 'x'} ", "failed ", rng.choice(pool)]
    )


def keyword_noise(rng: random.Random) -> str:
    return rng.choice(
        [
            "",
            "",
            " timeout",
            " timed out",
            " network",
            " DNS",
            " unreachable",
            " connection refused",
            " ConnectionError",
            " connecterror",
            " name resolution",
            " Time\u212aout",
            " networ\u212a",
            " \u0130timeout",
            " T\u0130MEOUT",
            " provider_not_registered",
        ]
    )


def structured(rng: random.Random, pool: list[str]) -> str:
    kind = rng.choice(["word", "space", "version", "prefix", "two", "plain"])
    script = rng.choice(["ascii"] * 6 + list(SCRIPTS))
    digits = number_text(rng, rng.choice(CODES), script)
    if rng.random() < 0.08:
        digits = rng.choice(
            ["50", "5", "", "5000", "5a0", "abc", "\u0665\u0660\u0660x", "5\u0660 0"]
        )
    if kind == "word":
        core = status_word_form(rng, digits)
    elif kind == "space":
        core = http_space_form(rng, digits)
    elif kind == "version":
        core = http_version_form(rng, digits)
    elif kind == "prefix":
        core = prefix_form(rng, digits)
    elif kind == "two":
        first = rng.choice(
            [status_word_form, http_space_form, http_version_form, prefix_form]
        )
        second = rng.choice(
            [status_word_form, http_space_form, http_version_form, prefix_form]
        )
        other = number_text(
            rng, rng.choice(CODES), rng.choice(["ascii", "ascii", "arabic"])
        )
        core = (
            first(rng, digits) + rng.choice([" ", " / ", ", ", ""]) + second(rng, other)
        )
    else:
        core = rng.choice(pool)
    text = noise(rng, pool) + core + keyword_noise(rng)
    if rng.random() < 0.3:
        text += rng.choice(pool)
    return text


def main() -> None:
    rng = random.Random(14003)
    pool = [
        "boom",
        "x",
        "\u4e2d\u6587",
        "\U0001f600",
        "ERROR",
        "Timeout",
        *tricky_strings(14004, 80, 12),
    ]
    inputs: list[str | None] = [*HANDWRITTEN]
    inputs += [structured(rng, pool) for _ in range(3500)]
    inputs += tricky_strings(14005, 300, 30)
    cases: list[dict[str, Any]] = [
        {"in": text, "out": S._classify_last_error(text)} for text in inputs
    ]
    write_vectors("system_obs_classify", {"cases": cases})


if __name__ == "__main__":
    main()
