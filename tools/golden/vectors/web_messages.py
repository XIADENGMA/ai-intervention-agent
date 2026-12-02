"""Record vectors for `web::messages`: the language of an answer and five server messages.

Sets:

- `normalize`: `normalize_lang`.
- `preferred`: `_preferred_request_lang`.
- `messages`: `get_locale_message` for the five keys that the request layer uses.
"""

from __future__ import annotations

import random
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent.i18n import (  # noqa: E402
    _preferred_request_lang,
    get_locale_message,
    normalize_lang,
)

TAGS = [
    "",
    " ",
    "en",
    "EN",
    "en-US",
    "en_GB.UTF-8",
    "zh",
    "ZH",
    "zh-CN",
    "zh_CN.UTF-8",
    "zh-TW",
    "zh-tw",
    "zh-HK",
    "zh-mo",
    "zh-Hant",
    "zh-hant-TW",
    "zh-Hans",
    "zh-Hans-CN",
    "zhx",
    "fr",
    "fr-CA",
    "de",
    "ja",
    "C",
    "POSIX",
    "C.UTF-8",
    "*",
    "en@euro",
    "zh_TW@x",
    "\u4e2d\u6587",
    "ens",
    "e",
    "z",
]

ACCEPT = [
    "",
    "en",
    "zh-CN",
    "zh-CN,zh;q=0.9,en;q=0.8",
    "en-US,en;q=0.9",
    "fr-FR,fr;q=0.9,en;q=0.8",
    "fr",
    "de, ja",
    "zh-TW;q=0.5, en;q=0.5",
    "en;q=0.5, zh-TW;q=0.5",
    "en;q=0, zh-CN;q=0",
    "en;q=abc, zh-CN;q=0.1",
    "en;q=, zh-CN",
    "en; q=0.2, zh-CN; q = 0.9",
    "en;Q=0.2, zh-CN;Q=0.9",
    "en;q=1.5, zh-CN",
    "en;q=-1, zh-CN",
    "en;q=nan, zh-CN;q=0.1",
    "en;q=inf, zh-CN",
    "en;x=1;q=0.9, zh-CN;q=0.1",
    "en;level=1, zh-CN",
    "zh-TW",
    "zh_TW.UTF-8",
    "zh_TW@euro",
    "zh_HK",
    "zh_Hant_TW",
    "zh-Hant.UTF-8, en",
    "en_US.UTF-8, zh_TW",
    ",,,",
    " , zh-TW",
    "*",
    "*, zh-CN",
    "zh_CN, en",
    "en;q=1_0, zh-CN",
    "en;q=\u0661, zh-CN",
    "en;q= 0.9 , zh-CN;q=0.5",
]


def record_normalize() -> list[dict[str, Any]]:
    raws = [*TAGS, *tricky_strings(91, 40, 8)]
    return [{"raw": raw, "out": normalize_lang(raw)} for raw in raws]


def record_preferred(rng: random.Random) -> list[dict[str, Any]]:
    pool = ["en", "zh-CN", "zh-TW", "fr", ";q=0.5", ";q=0", ";q=1", ",", " ", ";", "="]
    headers = [*ACCEPT, *tricky_strings(92, 30, 12)]
    for _ in range(500):
        headers.append("".join(rng.choice(pool) for _ in range(rng.randint(0, 8))))
    return [
        {"accept": header, "out": _preferred_request_lang(header)} for header in headers
    ]


def record_messages() -> list[dict[str, Any]]:
    keys = [
        "feedback.bodyMustBeJson",
        "feedback.bodyMustBeObject",
        "feedback.payloadTooLarge",
        "feedback.requestLimitsExceeded",
        "notify.invalidFieldValue",
        "notify.notInTheCatalog",
    ]
    langs = ["en", "zh-CN", "zh-TW", "fr", "", "ZH-CN"]
    arg_sets = [
        {},
        {"limit": "101 MB"},
        {"limit": "101 MB", "field_limit": "488.3 KB", "parts": "1000"},
        {"limit": "\u221e", "field_limit": "\u221e", "parts": "\u221e"},
        {"fields": "bark_url, title"},
        {"fields": ""},
        {"fields": "\u00e9, \u4e2d"},
        {"fields": "{fields}"},
        {"limit": "{field_limit}", "field_limit": "{parts}", "parts": "{limit}"},
        {"limit": "1", "field_limit": "2", "parts": "3", "fields": "4", "other": "5"},
    ]
    cases = []
    for key in keys:
        for lang in langs:
            for args in arg_sets:
                cases.append(
                    {
                        "key": key,
                        "lang": lang,
                        "args": args,
                        "out": get_locale_message(key, lang, **args),
                    }
                )
    return cases


def main() -> None:
    rng = random.Random(11)
    write_vectors(
        "web_messages",
        {
            "normalize": record_normalize(),
            "preferred": record_preferred(rng),
            "messages": record_messages(),
        },
    )


if __name__ == "__main__":
    main()
