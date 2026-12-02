"""Record the hiding of secrets in `--print-config`.

`_is_sensitive_key` normalises a key name (lower case, no `_` or `-`) and looks for one of
twenty-two words. `_redact_sensitive` walks a tree of sections and replaces the value of each
secret key. The cases mix secret words in many spellings with names that only look alike, and
nest them in dictionaries and lists.
"""

from __future__ import annotations

import random
from typing import Any

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import server  # noqa: E402

WORDS = [
    "device_key",
    "device-key",
    "api_key",
    "api-key",
    "apikey",
    "auth_token",
    "auth-token",
    "token",
    "password",
    "passwd",
    "secret",
    "private_key",
    "private-key",
    "client_secret",
    "client-secret",
    "webhook_url",
    "webhook-url",
    "bot_token",
    "bot-token",
    "session_key",
    "session-key",
    "credential",
]
PLAIN = [
    "host",
    "port",
    "web_ui",
    "language",
    "tok",
    "to ken",
    "to-ken",
    "pass_-word",
    "sec-ret",
    "a-p-i-k-e-y",
    "device--key",
    "api key",
    "pass",
    "key",
    "devicekey",
    "bark_url",
    "bark_device_key",
    "api_token",
    "api_token_rotated_at",
    "tokens",
    "secrets",
    "Credentials",
    "",
    "_",
    "-",
    "__token__",
    "a.token",
    "ｔｏｋｅｎ",
    "to\u212aen",
    "TO\u212aEN",
    "\u0130token",
    "TOKEN",
    "PassWord",
    "Api-Key",
    "DEVICE_KEY",
    "deviceKey",
    "device\u2010key",
    "pass\u00a0word",
    "pass\u200bword",
    "cr\u00e9dential",
    "credentia\u0131",
]
SCALARS: list[Any] = [
    None,
    True,
    False,
    0,
    1,
    -7,
    1.5,
    "",
    "text",
    "secret value",
    "中文",
]


def make_key(rng: random.Random) -> str:
    pick = rng.random()
    if pick < 0.35:
        word = rng.choice(WORDS)
        prefix = rng.choice(["", "", "x_", "my-", "A", "\u00e9"])
        suffix = rng.choice(["", "", "_s", "-id", "2", "\u3000"])
        text = prefix + word + suffix
        return rng.choice([text, text.upper(), text.title(), text.replace("_", "-")])
    if pick < 0.8:
        return rng.choice(PLAIN)
    return rng.choice(tricky_strings(rng.randint(0, 10**6), 3, 6))


def tree(rng: random.Random, depth: int) -> Any:
    kind = rng.random()
    if depth <= 0 or kind < 0.4:
        return rng.choice(SCALARS)
    if kind < 0.7:
        return {make_key(rng): tree(rng, depth - 1) for _ in range(rng.randint(0, 4))}
    return [tree(rng, depth - 1) for _ in range(rng.randint(0, 4))]


def main() -> None:
    rng = random.Random(53)
    keys = [*WORDS, *PLAIN, *(make_key(rng) for _ in range(400))]
    key_cases = [{"key": key, "out": server._is_sensitive_key(key)} for key in keys]
    trees = [tree(rng, 3) for _ in range(300)]
    tree_cases = [
        {"in": value, "out": server._redact_sensitive(value)} for value in trees
    ]
    write_vectors("mcp_redact", {"keys": key_cases, "trees": tree_cases})


if __name__ == "__main__":
    main()
