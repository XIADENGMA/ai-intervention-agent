"""Record vectors for the Bark click-URL checks and the loopback test behind them.

`_is_acceptable_bark_click_url` is a regular expression. `_bark_url_is_loopback` passes the URL
to `server_config.is_loopback_url`, which asks `urllib.parse.urlparse` for a host and
`ipaddress.ip_address` whether it is loopback. The cases join parts of a URL at random, and
mutate loopback addresses one character at a time, so that the answer depends on how each
library reads a malformed address.
"""

from __future__ import annotations

import logging
import random
import sys
from pathlib import Path
from typing import Any
from urllib.parse import quote

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, padded, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent.notification_providers import (  # noqa: E402
    _bark_url_is_loopback,
    _is_acceptable_bark_click_url,
)
from ai_intervention_agent.server_config import is_loopback_url  # noqa: E402

logging.disable(logging.CRITICAL)

SCHEMES = [
    "http",
    "http",
    "https",
    "https",
    "HTTP",
    "HtTpS",
    "ftp",
    "app",
    "x-y.z+w",
    "a1",
    "",
    "1http",
    "ht tp",
    "h_t",
    "-h",
    "é",
    "\uff48ttp",
    "http\t",
    "\thttp",
    "ht\ntp",
    "\u017ftp",
    "\u212a",
]
SEPARATORS = ["://", "://", "://", "://", ":/", ":", "//", ":///", ":\\\\", "::"]
USERINFO = [
    "",
    "",
    "",
    "",
    "",
    "u@",
    "u:p@",
    "@",
    "[x]@",
    "u[1]@",
    "a:b:c@",
    "é@",
    " @",
    # Characters that NFKC turns into `@`, `#`, `/` or `:` make urlsplit refuse the netloc.
    "u\uff20x@",
    "u\ufe5fx@",
    "\u2100@",
    "u\uff1ax@",
    "u\uff0fx@",
    "\u00e9\uff03@",
    "\uff55@",
]
HOSTS = [
    "localhost",
    "LOCALHOST",
    "LocalHost",
    "localhost.",
    "localhost.localdomain",
    "127.0.0.1",
    "127.0.0.2",
    "127.255.255.254",
    "127.1",
    "127.0.0.01",
    "127.0.0.1.",
    "0.0.0.0",
    "0.0.0.1",
    "00.0.0.0",
    "1.1.1.1",
    "192.168.1.5",
    "10.0.0.1",
    "256.0.0.1",
    "1.2.3",
    "1.2.3.4.5",
    "0x7f.0.0.1",
    "2130706433",
    "example.com",
    "EXAMPLE.com",
    "",
    "[::1]",
    "[::]",
    "[0:0:0:0:0:0:0:1]",
    "[0000:0000:0000:0000:0000:0000:0000:0001]",
    "[::0001]",
    "[0::1]",
    "[::ffff:127.0.0.1]",
    "[::ffff:7f00:1]",
    "[::ffff:0.0.0.0]",
    "[::ffff:0:0]",
    "[::ffff:8.8.8.8]",
    "[::127.0.0.1]",
    "[::1.2.3.4]",
    "[fe80::1%lo0]",
    "[fe80::1%25lo0]",
    "[::1%lo0]",
    "[::1%]",
    "[::1%a%b]",
    "[::1%LO0]",
    "[2001:db8::1]",
    "[v1.x]",
    "[V1F.abc]",
    "[v.x]",
    "[v1.]",
    "[vg.x]",
    "[127.0.0.1]",
    "[example.com]",
    "[localhost]",
    "[]",
    "[",
    "]",
    "[::1",
    "::1]",
    "[::1]]",
    "[[::1]]",
    "[::1]x",
    "x[::1]",
    "::1",
    "1::",
    "\uff11\uff12\uff17.\uff10.\uff10.\uff11",
    "\u0661\u0662\u0667.0.0.1",
    "\uff4c\uff4f\uff43\uff41\uff4c\uff48\uff4f\uff53\uff54",
    "locA\u212bhost",
    "\u2100",
    "a\u2100b",
    "ex\ufe5fample.com",
    "ex\uff20ample.com",
    "ex\uff1aample.com",
    "ex\uff0fample.com",
    "ex\uff1fample.com",
    "\u00e9xample.com",
    "127\u30020\u30020\u30021",
    "1 27.0.0.1",
    "127.0.0.1 ",
    " 127.0.0.1",
]
PORTS = ["", "", "", ":80", ":", ":0", ":65536", ":abc", ":\u0663", "80"]
TAILS = [
    "",
    "",
    "/",
    "/p",
    "/a?b#c",
    "?x",
    "#f",
    "?",
    "#",
    "/\n",
    "\n",
    " ",
    "/ x",
    "\t/p",
    "\r\n",
    "/a b",
    "/\u00e9",
    "/\x00",
    "/\u2028",
    "//",
    "/a;b=c",
]


def structured_url(rng: random.Random) -> str:
    text = (
        rng.choice(SCHEMES)
        + rng.choice(SEPARATORS)
        + rng.choice(USERINFO)
        + rng.choice(HOSTS)
        + rng.choice(PORTS)
        + rng.choice(TAILS)
    )
    roll = rng.random()
    if roll < 0.25:
        text = padded(rng, text)
    elif roll < 0.35 and text:
        cut = rng.randint(0, len(text))
        text = text[:cut] + rng.choice(["\t", "\n", "\r", "\x00", " "]) + text[cut:]
    return text


BASE_ADDRESSES = [
    "::1",
    "::",
    "0:0:0:0:0:0:0:1",
    "0:0:0:0:0:0:0:0",
    "::ffff:127.0.0.1",
    "::ffff:7f00:1",
    "::ffff:7f00:0001",
    "::ffff:0.0.0.0",
    "::ffff:0:0",
    "0:0:0:0:0:ffff:7f00:1",
    "::0:1",
    "0::1",
    "0000::0001",
    "::127.0.0.1",
    "127.0.0.1",
    "127.255.0.9",
    "0.0.0.0",
    "1::",
    "::2",
    "fe80::1%lo0",
    "::1%1",
    "::ffff:127.0.0.1%2",
    "ffff::ffff",
    "1:2:3:4:5:6:7:8",
    "1:2:3:4:5:6:7::",
    "::2:3:4:5:6:7:8",
    "1:2:3:4:5:6:1.2.3.4",
    "::1.2.3.4",
    "v1.x",
]
MUTATION_CHARS = [*"0123456789abcdefABCDEFgG:.%[]/ x-+_", "\t", "\u0663", "\uff11"]


def mutate(rng: random.Random, text: str) -> str:
    out = text
    for _ in range(rng.randint(1, 2)):
        position = rng.randint(0, len(out))
        action = rng.choice(["insert", "delete", "replace", "double"])
        if action == "insert":
            out = out[:position] + rng.choice(MUTATION_CHARS) + out[position:]
        elif action == "delete" and out:
            position = min(position, len(out) - 1)
            out = out[:position] + out[position + 1 :]
        elif action == "replace" and out:
            position = min(position, len(out) - 1)
            out = out[:position] + rng.choice(MUTATION_CHARS) + out[position + 1 :]
        elif out:
            position = min(position, len(out) - 1)
            out = out[: position + 1] + out[position:]
    return out


def address_urls(rng: random.Random, address: str) -> list[str]:
    return [
        f"http://{address}/",
        f"http://[{address}]/",
        f"https://u:p@[{address}]:8080/x",
        f"http://{address}:80",
    ]


rng = random.Random(53)
urls: list[str] = [
    "",
    "http://localhost",
    "http://localhost:8080/path",
    "https://example.com/t/abc",
    "myapp://open?x=1",
    "http://127.0.0.1:8080/",
    "http://[::1]:8080/",
    "http://0.0.0.0:8080/",
    "http://[::]:8080/",
    "HTTP://LOCALHOST/",
    "localhost",
    "127.0.0.1",
    "//localhost/x",
    "///localhost",
    "http:///localhost",
    "http:localhost",
    "http://",
    "http://:80",
    "http://@",
    "http://user@",
    "http://u:p@localhost",
    "http://u@x@localhost",
    "http://localhost@evil.test",
    "http://evil.test@localhost",
    "http://evil.test#@localhost",
    "http://evil.test?@localhost",
    "http://localhost#evil.test",
    "http://localhost\\@evil.test",
    "http://u\uff20x@localhost/",
    "http://\u2100@127.0.0.1/",
    "http://u\uff1ax@[::1]/",
    "http://\uff55@localhost/",
    "http://\uff55\uff20@localhost/",
    "https://a.b/c d",
    "https://a.b/c\u3000d",
    "https://a.b/\x1fc",
    "https://a.b/\x85",
    "https://a.b/c\n",
    "https://a.b/c\n\n",
    "https://a.b/c\r\n",
    "https://a.b/c\u2028",
    "https://a.b/c\n d",
    "x://y",
    "x://y\n",
    "x://",
    "x:// ",
    "://y",
    "a:b://c",
    "a+b://c",
    "a.b://c",
    "a-b://c",
    "a_b://c",
    "9a://c",
    "a b://c",
    "é://c",
    "a://é",
    "a://\u00a0",
    "a://\x1c",
    "a://\x7f",
    "a://\x00",
    *tricky_strings(61, 300, max_len=14),
    *[structured_url(rng) for _ in range(3500)],
]
for _ in range(1400):
    address = mutate(rng, rng.choice(BASE_ADDRESSES))
    urls.extend(rng.sample(address_urls(rng, address), 2))
for address in BASE_ADDRESSES:
    urls.extend(address_urls(rng, address))

data: dict[str, Any] = {
    "urls": [
        {
            "in": url,
            "acceptable": _is_acceptable_bark_click_url(url),
            "bark_loopback": _bark_url_is_loopback(url),
            "loopback": is_loopback_url(url),
        }
        for url in urls
    ],
    "quote": [
        {"in": text, "out": quote(text, safe="")}
        for text in [
            "",
            "abc",
            "a b",
            "a/b",
            "a+b",
            "100%",
            "~._-",
            "é",
            "中文",
            "😀",
            "a#b&c=d?e",
            "\n\t\x00",
            *tricky_strings(67, 300, max_len=12),
        ]
    ],
}

write_vectors("notify_urls", data)
