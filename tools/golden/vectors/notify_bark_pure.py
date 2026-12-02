"""Record vectors for the two pure parts of the Bark channel.

`httpx_url`: the address of a push as `httpx` reads it. The recorder builds a real request and
writes what the transport is given: scheme, host, port, request target, the `Host` value and the
`Authorization` header. An address that `httpx` refuses is an error. One that it turns into a
relative URL (no scheme or no host) is `relative`: the transport then fails for lack of a
protocol, and the Rust side refuses it too.

`sanitize`: `BarkNotificationProvider._sanitize_error_text`, which cuts tokens out of error texts.
"""

from __future__ import annotations

import logging
import random
from typing import Any

import _notify  # noqa: F401  (points the baseline at a temp config)
import httpx
from _util import write_vectors

from ai_intervention_agent.notification_providers import BarkNotificationProvider

logging.disable(logging.CRITICAL)

rng = random.Random(11)
data: dict[str, Any] = {}

client = httpx.Client(trust_env=False)


def request_view(url: str) -> dict[str, Any]:
    try:
        request = client.build_request("POST", url, json={})
    except httpx.InvalidURL:
        return {"error": True}
    target = request.url
    if not target.raw_scheme or not target.raw_host:
        return {"relative": True}
    auth = client._build_request_auth(request)
    flow = auth.sync_auth_flow(request)
    signed = next(flow)
    return {
        "scheme": target.raw_scheme.decode(),
        "host": target.raw_host.decode(),
        "port": target.port,
        "netloc": target.netloc.decode(),
        "raw_path": target.raw_path.decode(),
        "authorization": signed.headers.get("authorization"),
    }


FIXED_URLS = [
    "http://127.0.0.1:8080/push",
    "https://api.day.app/push",
    "https://api.day.app",
    "https://api.day.app/",
    "http://192.168.1.2:8080/push/",
    "HTTPS://API.DAY.APP/Push",
    "HTTP://h:80/push",
    "http://h:80/push",
    "https://h:443/",
    "https://h:80/",
    "http://h:8080",
    "http://h:8080?x=1",
    "http://h?x=1#frag",
    "http://h/push?token=a b&x='y'",
    "http://h/push#frag",
    "http://h/a b/c",
    "http://h/a/../b",
    "http://h/./x/./y/",
    "http://h/a/b/../../..",
    "http://h/../x",
    "http://h//a//b",
    "http://h/中文?q=中",
    "http://h/%7Efoo/%zz/%2f/%41",
    "http://h/a%2",
    "http://h/a;b/c=d/e,f",
    "http://h/a[b]/c|d/e^f/g\\h",
    "http://h/{x}/`y`/<z>",
    "http://user@h/push",
    "http://user:pass@h/push",
    "http://user:p%40ss@h/push",
    "http://us er:pa ss@h/push",
    "http://ü:p@h/push",
    "http://:pass@h/push",
    "http://@h/push",
    "http://a:b@c:d@h/push",
    "http://[::1]:8080/push",
    "http://[::1]/push",
    "http://[fe80::1%eth0]:80/x",
    "http://[::ffff:1.2.3.4]/x",
    "http://[1.2.3.4]/x",
    "http://[::1/x",
    "http://::1/x",
    "http://[]/x",
    "http://[v1.x]/x",
    "http://127.0.0.1:99999/push",
    "http://127.0.0.1:65535/push",
    "http://127.0.0.1:0/push",
    "http://127.0.0.1:-1/push",
    "http://127.0.0.1:+80/push",
    "http://127.0.0.1: 80/push",
    "http://127.0.0.1:8_0/push",
    "http://127.0.0.1:\u0668\u0660/push",
    "http://127.0.0.1:abc/push",
    "http://127.0.0.1:/push",
    "http://127.0.0.1::80/push",
    "http://256.1.1.1/push",
    "http://01.2.3.4/push",
    "http://1.2.3/push",
    "http://1.2.3.4.5/push",
    "http://127.1/push",
    "http://LOCALHOST:8080/push",
    "http://a b/push",
    "http://a^b/push",
    "http://a%20b/push",
    "http://-a.example/push",
    "http://a..b/push",
    "http://a_b/push",
    "http://bark.\u4f8b\u3048.jp/push",
    "http://m\u00fcnchen.de/push",
    "http://B\u00dcCHER.example/push",
    "http://xn--e1afmkfd.com/push",
    "http://\u0645\u062b\u0627\u0644.com/x",
    "http://",
    "http:///push",
    "http://:80/push",
    "http:push",
    "http:/push",
    "http:",
    "https",
    "//h/push",
    "/push",
    "push",
    "h:80/push",
    "localhost:8080/push",
    "127.0.0.1:8080/push",
    ":80",
    "?x",
    "#f",
    "",
    "ftp://h/push",
    "ws://h/push",
    "wss://h:443/push",
    "file:///etc/passwd",
    "custom+scheme://h/x",
    "1http://h/",
    "ht tp://h/",
    "http://h/\tx",
    "http://h/\nx",
    "http://h/\x00x",
    "http://h/\x7fx",
    "http://h/\u2028x",
    "http://h/\u0085x",
    "http://h/\xa0x",
    "http://h/" + "a" * 70000,
    "http://" + "h" * 300 + "/x",
    # The limit counts characters, not bytes.
    "http://h/" + "a" * (65535 - len("http://h/")),
    "http://h/" + "a" * (65536 - len("http://h/")),
    "http://h/" + "a" * (65537 - len("http://h/")),
    "http://h/" + "\u4e2d" * (65536 - len("http://h/")),
    "http://h/" + "\u4e2d" * (65537 - len("http://h/")),
    "http://h/~a/b~c?q=~&r=a~b#f~g",
    "http://a~b/push",
    'http://h/push?a=<b>&c=>d&e="f"&g=`h`&i={j}',
    'http://h/push#<b>"`{}',
]

SCHEMES = ["http", "https", "HTTP", "Https", "ftp", "ws", "", "x-y.z"]
USERINFOS = ["", "u", "u:p", "u:p@x", "us er", "\u00fc:p", "a%40b:c%3Ad", ":", "u:"]
HOSTS = [
    "127.0.0.1",
    "192.168.1.2",
    "999.1.1.1",
    "01.2.3.4",
    "1.2.3",
    "localhost",
    "LOCALHOST",
    "[::1]",
    "[::ffff:1.2.3.4]",
    "[fe80::1%eth0]",
    "[::1",
    "::1]",
    "bark.example.com",
    "BARK.Example.COM",
    "a b",
    "a^b",
    "bark.\u4f8b\u3048.jp",
    "xn--e1afmkfd.com",
    "",
    ".",
    "a..b",
    "-a",
    "a_b",
    "[v1.x]",
    "[]",
    "a%2Fb",
    "a\u00e9b",
]
PORTS = [
    "",
    ":",
    ":80",
    ":443",
    ":8080",
    ":0",
    ":65535",
    ":65536",
    ":99999",
    ":-1",
    ":+80",
    ": 80",
    ":8_0",
    ":\u0668\u0660",
    ":abc",
    "::80",
    ":80:80",
]
PATHS = [
    "",
    "/",
    "/push",
    "/push/",
    "/a/../b",
    "/./x",
    "/a b",
    "/\u4e2d\u6587",
    "/%7E",
    "/%zz",
    "/a?b",
    "/a?b#c",
    "?q",
    "#f",
    "//x",
    "x",
    "/a;b",
    "/a'b",
    "/a[b]",
    "/a\\b",
    "/a|b",
    "/{x}",
    "/a`b",
    "/a<b>c",
    '/a"b',
]

urls: list[str] = list(FIXED_URLS)
for _ in range(1500):
    scheme = rng.choice(SCHEMES)
    userinfo = rng.choice(USERINFOS)
    text = scheme + ("://" if rng.random() < 0.9 else ":")
    if userinfo and rng.random() < 0.6:
        text += userinfo + "@"
    text += rng.choice(HOSTS) + rng.choice(PORTS) + rng.choice(PATHS)
    urls.append(text)

# Every printable ASCII character in each place of an address. A character that is not safe
# there is written as `%XX`. One that ends the place (`@`, `/`, `?`, `#`) changes the split.
for code in range(0x20, 0x7F):
    char = chr(code)
    urls.extend(
        [
            f"http://h/a{char}b",
            f"http://h/p?a{char}b",
            f"http://h/p#a{char}b",
            f"http://u{char}v:p{char}w@h/p",
            f"http://a{char}b/p",
        ]
    )

data["httpx_url"] = [{"in": url, "out": request_view(url)} for url in urls]

# --- sanitize --------------------------------------------------------------------------------

HEX = "0123456789abcdefABCDEF"
# Neighbors that a regex word boundary treats differently: letters of any script, digits of
# any kind, the underscore, marks and symbols. All of them are assigned in old Unicode versions.
NEIGHBORS = [
    "",
    " ",
    "-",
    "_",
    ".",
    ":",
    "/",
    "=",
    '"',
    "g",
    "G",
    "z",
    "\u00e9",
    "\u4e2d",
    "\u0301",
    "\u00b2",
    "\u2167",
    "\u0663",
    "\uff11",
    "\u200b",
    "\u00a0",
    "\u3000",
    "\u2014",
    "[",
    "]",
    "\u00d7",
]
PREFIX = "https://api.push.apple.com/3/device/"


def hex_run(length: int) -> str:
    return "".join(rng.choice(HEX) for _ in range(length))


def alnum_run(length: int) -> str:
    alphabet = HEX + "ghijklmnopqrstuvwxyzGHIJKLMNOPQRSTUVWXYZ"
    return "".join(rng.choice(alphabet) for _ in range(length))


texts: list[str] = []
for length in [0, 1, 15, 16, 17, 31, 32, 33, 40, 64, 200]:
    for left in NEIGHBORS:
        for right in NEIGHBORS[: 12 if length not in (31, 32, 33) else len(NEIGHBORS)]:
            texts.append(f"{left}{hex_run(length)}{right}")
            if length in (15, 16, 17, 32):
                texts.append(f"[{left}{alnum_run(length)}{right}]")
for length in [0, 1, 15, 16, 17, 20, 40]:
    for suffix in ["", " x", "/", "g", "_", "\u00e9", '"}']:
        texts.append(f"{PREFIX}{hex_run(length)}{suffix}")
        texts.append(f"Post {PREFIX}{hex_run(length)}{suffix} failed")
texts.extend(
    [
        "",
        "plain error",
        "[" + "a" * 16 + "][" + "b" * 16 + "]",
        "[" + "a" * 16 + "]]",
        "[[" + "a" * 16 + "]",
        "[" + "a" * 15 + "x]",
        "[" + "a" * 16 + "-]",
        "[ " + "a" * 16 + "]",
        PREFIX + "a" * 40 + " " + "b" * 40,
        "b" * 32 + " " + "c" * 31 + " " + "d" * 33,
        "0x" + "a" * 32,
        "x" * 3 + "a" * 32,
        "a" * 32 + "x" * 3,
        "a" * 16 + "b" * 16,
        "a" * 32 + "\n" + "b" * 32,
        "{'code': 400, 'message': 'failed to get device token: " + "f" * 64 + "'}",
        "[" + "A1" * 8 + "] key and " + "e" * 32 + " token",
    ]
)
alphabet = list(HEX) + list("gGzZ_-[] ./:\u00e9\u4e2d\u00b2")
for _ in range(600):
    texts.append("".join(rng.choice(alphabet) for _ in range(rng.randint(0, 90))))
for _ in range(200):
    pieces = [
        rng.choice(
            [
                lambda: hex_run(rng.randint(10, 70)),
                lambda: "[" + alnum_run(rng.randint(10, 24)) + "]",
                lambda: PREFIX + hex_run(rng.randint(10, 24)),
                lambda: rng.choice(NEIGHBORS),
                lambda: "word ",
            ]
        )()
        for _ in range(rng.randint(2, 6))
    ]
    texts.append("".join(pieces))

data["sanitize"] = [
    {"in": text, "out": BarkNotificationProvider._sanitize_error_text(text)}
    for text in texts
]

write_vectors("notify_bark_pure", data)
