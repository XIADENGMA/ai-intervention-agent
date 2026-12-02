"""Record vectors for the small pieces under the config layer.

Covers `config_utils.py`, the redaction rules of `server.py` and `config_manager.py`, the
environment helpers of `service_manager.py`, and the Python behaviours that the Rust port has to
copy: `str()` and `repr()` of JSON values, `int()` of a string, `str.casefold()`, and the UTC time
stamps.
"""

from __future__ import annotations

import contextlib
import copy
import io
import json
import logging
import os
import random
import sys
import time
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import (
    CASE_VARIANTS,
    TRICKY_CHARS,
    isolate_config,
    numeric_strings,
    tricky_strings,
    write_vectors,
)

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

from ai_intervention_agent import config_manager as cm  # noqa: E402
from ai_intervention_agent import config_utils as cu  # noqa: E402
from ai_intervention_agent import server  # noqa: E402
from ai_intervention_agent import service_manager as sm  # noqa: E402

FLOATS = [
    0.0,
    -0.0,
    1.0,
    -1.0,
    0.5,
    0.1,
    0.1 + 0.2,
    1 / 3,
    123456789.123456789,
    1e15,
    1e16,
    1e17,
    1.5e16,
    1e21,
    1e22,
    1e-4,
    1e-5,
    1.5e-7,
    5e-324,
    2.2250738585072014e-308,
    1.7976931348623157e308,
    -1.7976931348623157e308,
    100.0,
    2.5,
    1e100,
    12345.678,
    0.000123,
]
INTS = [0, 1, -1, 7, 255, 2**31, -(2**31), 2**53, 2**62, -(2**62), 2**63 - 1, -(2**63)]
KEYS = [
    "token",
    "api_key",
    "Bark_Device-Key",
    "device_key",
    "devicekey",
    "DeviceKey",
    "x-api-key",
    "apikey",
    "auth_token",
    "auth-token",
    "password",
    "PASSWD",
    "secret",
    "client-secret",
    "private_key",
    "private-key",
    "webhook_url",
    "webhook-url",
    "bot_token",
    "session_key",
    "session-key",
    "credential",
    "credentials",
    "tok_en",
    "t-o-k-e-n",
    "api key",
    "key",
    "name",
    "TOKENIZER",
    "İTOKEN",
    "ΤOKEN",
    "",
    "bark_url",
    "port",
    "host",
    "notification",
    "max_tokens",
    "sk",
    "a" * 300,
]


def json_values(rng: random.Random, depth: int = 0) -> Any:
    """A random JSON value. Containers get rarer as they nest."""
    roll = rng.random()
    if depth >= 3 or roll < 0.55:
        kind = rng.randrange(7)
        if kind == 0:
            return None
        if kind == 1:
            return rng.choice([True, False])
        if kind == 2:
            return rng.choice(INTS)
        if kind == 3:
            return rng.choice(FLOATS)
        if kind == 4:
            return rng.choice(tricky_strings(rng.randint(0, 10**6), 3, 10))
        if kind == 5:
            return rng.choice(
                ["", "a", "it's", 'say "hi"', "both ' and \"", "\\", "\n"]
            )
        return rng.randint(-1000, 1000)
    if roll < 0.78:
        return [json_values(rng, depth + 1) for _ in range(rng.randint(0, 4))]
    return {
        rng.choice([*KEYS, "a", "b", "é", "日本"]): json_values(rng, depth + 1)
        for _ in range(rng.randint(0, 4))
    }


def python_text_cases() -> dict[str, Any]:
    rng = random.Random(51)
    values: list[Any] = [
        None,
        True,
        False,
        [],
        {},
        [[]],
        {"a": {}},
        "",
        *INTS,
        *FLOATS,
        *tricky_strings(52, 200, 12),
        "it's",
        'say "hi"',
        "both ' and \"",
        "\\",
        "tab\there",
        "\x7f",
        "\x80\x9f",
        "\xa0",
        "\u00ad",
        "\u200b",
        "\u2028",
        "\ud7ff",
        "\ue000",
        "\U0001f600",
        "\U000e0001",
        "\U0010ffff",
        "\u0378",
        "a\x00b",
        *[json_values(rng) for _ in range(500)],
    ]
    return {
        "str": [{"in": x, "out": str(x)} for x in values],
        "repr": [{"in": x, "out": repr(x)} for x in values],
        "truthy": [{"in": x, "out": bool(x)} for x in values],
        "type_name": [{"in": x, "out": type(x).__name__} for x in values],
    }


def int_text_cases() -> list[dict[str, Any]]:
    rng = random.Random(53)
    texts = [
        "",
        " ",
        "0",
        "-0",
        "+0",
        "7",
        " 7 ",
        "\t7\n",
        "١٢٣",
        "１２３",
        "1_000",
        "1__0",
        "_1",
        "1_",
        "+1_0",
        "- 1",
        "--1",
        "1.0",
        "1e3",
        "0x10",
        "0b1",
        "0o7",
        "٠",
        "\u2003 12 \u3000",
        "\x1c12",
        "12\x85",
        "1" * 30,
        "-" + "9" * 30,
        "0" * 40 + "5",
        "９" * 25,
        "1 2",
        "٣٤_٥",
    ]
    texts += numeric_strings(rng, 400)
    texts += [
        "".join(rng.choice("0123456789_+- \t") for _ in range(rng.randint(0, 12)))
        for _ in range(400)
    ]
    out = []
    for text in texts:
        try:
            result: str | None = str(int(text))
        except ValueError:
            result = None
        out.append({"in": text, "out": result})
    return out


def casefold_cases() -> list[dict[str, Any]]:
    rng = random.Random(54)
    letters = [
        *"abcXYZ019 ",
        "ß",
        "ẞ",
        "ǅ",
        "ǈ",
        "ﬃ",
        "ŉ",
        "İ",
        "ı",
        "ς",
        "Σ",
        "σ",
        "K",
        "ſ",
    ]
    texts = [
        *tricky_strings(55, 400),
        *[
            "".join(
                rng.choice([*letters, *TRICKY_CHARS]) for _ in range(rng.randint(0, 12))
            )
            for _ in range(600)
        ],
        *[v for variants in CASE_VARIANTS.values() for v in variants],
    ]
    # Every character with a case-fold other than itself, eight to a string.
    folded = [chr(cp) for cp in range(0x110000) if chr(cp).casefold() != chr(cp)]
    texts += ["".join(folded[i : i + 8]) for i in range(0, len(folded), 8)]
    # A sample of the rest of the code points, which fold to themselves.
    texts += [
        "".join(
            chr(cp)
            for cp in range(start, min(start + 6, 0x110000))
            if not 0xD800 <= cp <= 0xDFFF
        )
        for start in range(0, 0x110000, 4099)
    ]
    return [{"in": text, "out": text.casefold()} for text in texts]


def utc_cases() -> dict[str, Any]:
    rng = random.Random(56)
    stamps = [
        0.0,
        1.0,
        59.9,
        86399.5,
        86400.0,
        951782400.0,
        951868800.0,
        1709164800.0,
        1735689599.999,
        1735689600.0,
        4102444800.0,
        253402300799.0,
        -1.0,
        -86400.0,
        1700000000.123456,
        1e9,
        1.2e10,
    ]
    stamps += [round(rng.uniform(0, 4.1e9), 3) for _ in range(300)]
    stamps += [float(rng.randint(0, 4_100_000_000)) for _ in range(100)]
    return {
        "compact": [
            {"in": t, "out": time.strftime("%Y%m%dT%H%M%S", time.gmtime(t))}
            for t in stamps
        ],
        "export": [
            {"in": t, "out": time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime(t))}
            for t in stamps
        ],
    }


def utils_cases() -> dict[str, Any]:
    rng = random.Random(57)
    ints = [-(2**62), -100, -1, 0, 1, 5, 9, 10, 11, 100, 3600, 3601, 2**62]
    int_bounds = [(0, 10), (10, 3600), (-5, 5), (1, 1), (5, 4), (0, 2**62)]
    floats = [-1e300, -1.5, -0.0, 0.0, 0.25, 0.5, 1.0, 59.99, 60.0, 60.01, 1e300]
    float_bounds = [(0.0, 60.0), (0.5, 2.5), (-1.0, 1.0), (1.0, 1.0)]
    clamp_ints = [
        {"in": [x, lo, hi], "out": cu.clamp_value(x, lo, hi, "f")}
        for x in ints + [rng.randint(-50, 5000) for _ in range(100)]
        for lo, hi in int_bounds
    ]
    clamp_floats = [
        {"in": [x, lo, hi], "out": cu.clamp_value(x, lo, hi, "f")}
        for x in floats + [round(rng.uniform(-5, 70), 3) for _ in range(100)]
        for lo, hi in float_bounds
    ]
    configs: list[Any] = [
        {},
        {"a": 1},
        {"a": 1, "b": 2},
        {"b": 2},
        {"a": None},
        {"a": 0, "old": 5},
        {"old": 5},
        {"old": None},
        {"a": 1, "": 3},
    ]
    compat = []
    for config in configs:
        for new_key, old_key in [
            ("a", None),
            ("a", "old"),
            ("b", "old"),
            ("c", ""),
            ("", "a"),
        ]:
            for default in (None, 0, "d", [1]):
                compat.append(
                    {
                        "in": [config, new_key, old_key, default],
                        "out": cu.get_compat_config(config, new_key, old_key, default),
                    }
                )
    aliases_in: list[Any] = [
        {},
        {"feedback": {}},
        {"feedback": {"timeout": 300}},
        {"feedback": {"timeout": 300, "backend_max_wait": 400}},
        {"feedback": {"auto_resubmit_timeout": 0}},
        {"feedback": {"auto_resubmit_timeout": 5, "frontend_countdown": 0}},
        {"web_ui": {"max_retries": 7, "retry_delay": 2.5, "timeout": 11}},
        {"web_ui": {"max_retries": 7, "http_max_retries": 3}},
        {"web_ui": {"timeout": None}},
        {"web_ui": "text", "feedback": [1]},
        {"web_ui": None, "feedback": {"timeout": 1}},
        {
            "web_ui": {"timeout": 1},
            "feedback": {"timeout": 2, "auto_resubmit_timeout": 3},
        },
        {"notification": {"timeout": 1}},
        {"feedback": {"timeout": 1, "other": 2}, "extra": {"x": 1}},
    ]
    aliases = []
    for raw in aliases_in:
        config = copy.deepcopy(raw)
        applied = cu.apply_legacy_key_aliases(config)
        aliases.append(
            {"in": raw, "applied": [list(item) for item in applied], "out": config}
        )
    enums = []
    for value in ["none", "url", "copy", "", "NONE", " none", "x"]:
        for default in ("none", "url"):
            enums.append(
                {
                    "in": [value, default],
                    "out": cu.validate_enum_value(
                        value, ("none", "url", "copy"), "f", default
                    ),
                }
            )
    truncs = []
    values: list[str | None] = [
        None,
        "",
        " ",
        "\t\n",
        "abc",
        " abc ",
        "abcdef",
        "日本語テキスト",
        "😀😀😀😀",
        "a" * 30,
    ]
    for value in values:
        for max_length in (0, 1, 3, 6, 20):
            for default in (None, "dflt"):
                for warn in (True, False):
                    truncs.append(
                        {
                            "in": [value, max_length, default, warn],
                            "out": cu.truncate_string(
                                value,
                                max_length,
                                "f",
                                default=default,
                                log_warning=warn,
                            ),
                        }
                    )
    return {
        "clamp_int": clamp_ints,
        "clamp_float": clamp_floats,
        "get_compat_config": compat,
        "apply_legacy_key_aliases": aliases,
        "validate_enum_value": enums,
        "truncate_string": truncs,
        "LEGACY_KEY_ALIASES": [list(item) for item in cu.LEGACY_KEY_ALIASES],
    }


def redact_cases() -> dict[str, Any]:
    rng = random.Random(58)
    trees = [json_values(rng) for _ in range(200)]
    trees += [
        {"notification": {"bark_device_key": "abc", "bark_url": "https://x"}},
        {"network_security": {"api_token": "t", "allowed_networks": ["10.0.0.0/8"]}},
        {
            "a": [{"token": 1}, [{"password": [1, 2]}]],
            "b": {"c": {"client_secret": None}},
        },
        {"token": {"nested": {"secret": 1}}},
        [{"api_key": 1}, 5, "x", None],
    ]
    mixed: list[Any] = [
        {key: rng.choice([1, "v", None, [1], {"k": 1}]) for key in rng.sample(KEYS, 6)}
        for _ in range(100)
    ]
    sample_texts = [
        "x" * 199,
        "x" * 200,
        "x" * 201,
        "😀" * 201,
        "short",
        "",
    ]
    return {
        "is_sensitive_key": [
            {"in": k, "out": server._is_sensitive_key(k)} for k in KEYS
        ],
        "redact_sensitive": [
            {"in": t, "out": server._redact_sensitive(t)} for t in [*trees, *mixed]
        ],
        "is_sensitive_config_key": [
            {"in": k, "out": cm._is_sensitive_config_key(k)} for k in KEYS
        ],
        "sanitize_for_log": [
            {"in": [k, v], "out": cm._sanitize_config_value_for_log(k, v)}
            for k in ["token", "port", "bark_device_key", "x", "Password", ""]
            for v in [*sample_texts, None, 1, 1.5, [1, 2], {"a": 1}, True]
        ],
        "SENSITIVE_KEY_SUBSTRINGS": list(server._SENSITIVE_KEY_SUBSTRINGS),
        "REDACTED_VALUE": server._REDACTED_VALUE,
    }


def set_env(name: str, value: str | None) -> None:
    if value is None:
        os.environ.pop(name, None)
    else:
        os.environ[name] = value


def env_cases() -> dict[str, Any]:
    rng = random.Random(59)
    names = [sm._ENV_WEB_UI_HOST, sm._ENV_WEB_UI_PORT, sm._ENV_WEB_UI_LANGUAGE]
    probe = names[1]
    texts: list[str | None] = [
        None,
        "",
        " ",
        "8080",
        " 8080 ",
        "+8080",
        "-1",
        "0",
        "1",
        "65535",
        "65536",
        "1_000",
        "٨٠٨٠",
        "0x50",
        "1e3",
        "80.0",
        "abc",
        "\u3000 80 \u3000",
        "9" * 30,
        "-" + "9" * 30,
        "9" * 60,
        "5",
        "-5",
        "10",
        "11",
        *[t for t in tricky_strings(60, 60, 8) if "\x00" not in t],
        *numeric_strings(rng, 150),
    ]
    strings = []
    ints = []
    for text in texts:
        set_env(probe, text)
        strings.append({"in": text, "out": sm._coerce_env_str(probe)})
        for lo, hi in ((1, 65535), (0, 10), (-5, 5), (0, 2**62)):
            ints.append(
                {"in": [text, lo, hi], "out": sm._coerce_env_int(probe, lo, hi)}
            )
    set_env(probe, None)
    words = [
        None,
        "",
        "  ",
        "0.0.0.0",
        " 127.0.0.1 ",
        "8181",
        "x",
        "en",
        "zh-CN",
        "\u3000a\u3000",
    ]
    overrides = []
    for _ in range(150):
        values = [rng.choice(words) for _ in names]
        for name, value in zip(names, values, strict=True):
            set_env(name, value)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            server._print_effective_config()
        overrides.append(
            {
                "in": dict(zip(names, values, strict=True)),
                "out": json.loads(out.getvalue())["env_overrides"],
            }
        )
    for name in names:
        set_env(name, None)
    return {
        "coerce_env_str": strings,
        "coerce_env_int": ints,
        "active_overrides": overrides,
        "names": names,
        "ENV_CONFIG_FILE": "AI_INTERVENTION_AGENT_CONFIG_FILE",
    }


def main() -> None:
    data = {
        "env": env_cases(),
        "python_text": python_text_cases(),
        "int_text": int_text_cases(),
        "casefold": casefold_cases(),
        "utc": utc_cases(),
        "utils": utils_cases(),
        "redact": redact_cases(),
    }
    write_vectors("config_misc", data)


main()
