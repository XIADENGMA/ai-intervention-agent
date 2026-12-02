"""Record vectors for `bark_options.py`: every normalizer, the payload builders and the size fit."""

from __future__ import annotations

import sys
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).parent))

import random

from _util import (
    case_mix,
    isolate_config,
    numeric_strings,
    padded,
    tricky_strings,
    write_vectors,
)

isolate_config()

from ai_intervention_agent import bark_options as b  # noqa: E402

SCALARS = [
    None,
    True,
    False,
    0,
    1,
    -1,
    2,
    5,
    7,
    10,
    11,
    100,
    3.7,
    -3.7,
    0.0,
    -0.0,
    0.5,
    1e10,
    1e300,
    31536000,
    31536001,
    99999999999,
    2**40,
    "",
    " ",
    "0",
    "1",
    "5",
    "7.9",
    " 7 ",
    "+3",
    "-2",
    "1e1",
    "1_0",
    "1__0",
    "_1",
    "1_",
    "١٢",
    "１２",
    "nan",
    "NaN",
    "inf",
    "-inf",
    "Infinity",
    "1e999",
    "0x10",
    ".5",
    "5.",
    "abc",
    "true",
    "True",
    "TRUE",
    " yes ",
    "no",
    "on",
    "off",
    "y",
    "n",
    "maybe",
    "default",
    "Default",
    "always",
    "never",
    "Always",
    "active",
    "passive",
    "critical",
    "CRITICAL",
    "timeSensitive",
    "timesensitive",
    "TIMESENSITIVE",
    "time_sensitive",
    "time sensitive",
    "bell",
    "my-sound_1.caf",
    "a.caf",
    "-bad",
    ".bad",
    "a" * 64,
    "a" * 65,
    "snd with space",
    "snd/1",
    "https://x.test/a.png",
    "HTTP://X.TEST/A",
    "http://x y",
    "ftp://x",
    "https://",
    "https://a",
    "https://" + "a" * 2040,
    "https://" + "a" * 2041,
    [],
    [1],
    {},
    {"a": 1},
    "\u3000 x \u3000",
    "a\tb",
    "a\x1cb",
    "a\x85b",
    "a\u00a0b",
    "line1\nline2",
    "<>&",
    "😀" * 200,
    "x" * 99,
    "x" * 100,
    "x" * 101,
    ("x" * 99) + " ",
    ("x" * 98) + "  y",
]
SCALARS += tricky_strings(1, 600)

# Structured inputs: the cases where a naive port goes wrong in one specific place.
rng = random.Random(11)
WORDS = [
    *b.BARK_LEVELS,
    *b.BARK_ARCHIVE_MODES,
    "1",
    "true",
    "yes",
    "y",
    "on",
    "0",
    "false",
    "no",
    "n",
    "off",
    "timesensitive",
    "time-sensitive",
    "critical ",
    "ON ",
    "Yes",
]
SCALARS += [padded(rng, case_mix(rng, rng.choice(WORDS))) for _ in range(500)]
SCALARS += numeric_strings(rng, 700)
SOUND_CHARS = "abcXYZ019._-"
for _ in range(250):
    n = rng.choice([1, 2, 10, 62, 63, 64, 65, 66])
    name = "".join(rng.choice(SOUND_CHARS) for _ in range(n))
    if rng.random() < 0.3:
        i = rng.randrange(n)
        name = (
            name[:i]
            + rng.choice([" ", "/", "é", "\u017f", "\x00", "+"])
            + name[i + 1 :]
        )
    SCALARS.append(padded(rng, name))
for _ in range(300):
    scheme = "".join(
        rng.choice({"s": ["s", "S", "\u017f"]}.get(ch, [ch, ch.upper()]))
        for ch in "https"
    )
    if rng.random() < 0.3:
        scheme = scheme[:-1]
    sep = rng.choice(["://", "://", "://", ":/", "//", ":// ", "://\t"])
    tail = rng.choice(
        ["x", "x.test/a.png", "a b", "é", "a\u3000b", "a\x1cb", "\u017f", "?q=1#f", ""]
    )
    SCALARS.append(padded(rng, scheme + sep + tail))
for _ in range(120):
    SCALARS.append(rng.uniform(-30, 30000))
    SCALARS.append(rng.randint(-50, 40_000_000))
    SCALARS.append(
        rng.choice(
            [
                0.1,
                1e15,
                1e16,
                1e-4,
                1e-5,
                123456789.125,
                5e-324,
                1.7976931348623157e308,
                0.30000000000000004,
            ]
        )
    )

KEYS = list(b.BARK_OPTION_DEFAULTS)


def call(fn, *args):
    return fn(*args)


data: dict = {}

for name in (
    "as_flag",
    "normalize_bark_level",
    "normalize_bark_is_archive",
    "normalize_bark_volume",
    "normalize_bark_ttl",
    "normalize_bark_sound",
    "normalize_bark_image",
    "normalize_bark_line",
):
    fn = getattr(b, name)
    data[name] = [{"in": v, "out": fn(v)} for v in SCALARS]

data["normalize_bark_line_limits"] = [
    {"in": v, "limit": limit, "out": b.normalize_bark_line(v, limit)}
    for v in SCALARS[:200]
    for limit in (0, 1, 5, 100)
]

data["camel_case_name"] = [
    {"in": k, "out": b.camel_case_name(k)}
    for k in [
        *KEYS,
        "bark_device_key",
        "a",
        "a_b_c",
        "",
        "_",
        "a__b",
        "ABC_def",
        "bark_é_x",
    ]
]

# unusable_option_fields: one dict per (option key, value), plus mixed dicts.
unusable = []
for key in [*KEYS, "bark_url", "not_an_option"]:
    for v in SCALARS[:140]:
        unusable.append({"in": {key: v}, "out": b.unusable_option_fields({key: v})})
unusable.append(
    {
        "in": {
            "bark_level": "critial",
            "bark_volume": "x",
            "bark_call": [],
            "bark_group": 5,
        },
        "out": b.unusable_option_fields(
            {
                "bark_level": "critial",
                "bark_volume": "x",
                "bark_call": [],
                "bark_group": 5,
            }
        ),
    }
)
data["unusable_option_fields"] = unusable


def config_from(values: dict) -> SimpleNamespace:
    return SimpleNamespace(**values)


payload = []
config_cases = [
    {},
    {"bark_level": "critical", "bark_volume": 9},
    {
        "bark_level": "timesensitive",
        "bark_sound": "bell",
        "bark_call": True,
        "bark_group": "g",
    },
    {
        "bark_is_archive": "always",
        "bark_ttl": 3600,
        "bark_subtitle": "sub",
        "bark_image": "https://i/x.png",
    },
    {"bark_is_archive": "never"},
    {
        "bark_level": "bogus",
        "bark_volume": "x",
        "bark_ttl": -5,
        "bark_sound": "-x",
        "bark_image": "ftp://x",
    },
    {"bark_call": "yes", "bark_markdown": 1, "bark_retract": "on"},
]
for k in KEYS:
    for v in SCALARS[:60]:
        config_cases.append({k: v})
for values in config_cases:
    payload.append({"config": values, "out": b.payload_options(config_from(values))})
data["payload_options"] = payload

encoded = []
for v in [
    *SCALARS[:300],
    {"a": [1, "x<y"], "b": None},
    ["<>&\u2028\u2029", 1, 2.5, True, None],
    7,
    True,
    None,
]:
    if isinstance(v, float) and v != v:
        continue
    encoded.append({"in": v, "out": b._encoded_size(v)})
data["encoded_size"] = encoded

fit = []
texts = [t for t in SCALARS if isinstance(t, str)][:260]
texts += [
    "word " * 800,
    "<" * 700,
    "&amp; " * 400,
    "中文" * 900,
    "😀" * 600,
    "line\n" * 500,
    '"quote" ' * 300,
]
for text in texts:
    for limit in (0, 1, 2, 3, 10, 40, 200, 1000, 3000):
        fit.append({"text": text, "limit": limit, "out": b.fit_to_bytes(text, limit)})
data["fit_to_bytes"] = fit[:1500]

finish = []
bodies = [
    {"title": "t", "body": "short body"},
    {"title": "t", "body": ""},
    {"title": "t", "body": "x" * 3600, "level": "critical"},
    {"title": "t", "body": "b", "group": "g" * 90, "level": "critical"},
    {"title": "t", "body": "<>&" * 400},
    {"title": "t", "body": "中文" * 100, "id": "aiia-abc"},
]
metadatas = [
    None,
    {},
    {b.BARK_FULL_MESSAGE_KEY: "# Heading\n\nfull *markdown* text"},
    {b.BARK_FULL_MESSAGE_KEY: "   "},
    {b.BARK_FULL_MESSAGE_KEY: 5},
    {b.BARK_FULL_MESSAGE_KEY: "<>&" * 1500},
    {b.BARK_FULL_MESSAGE_KEY: "word " * 900},
    {b.BARK_FULL_MESSAGE_KEY: "中" * 1500},
]
configs = [
    {},
    {"bark_markdown": True},
    {"bark_markdown": True, "bark_volume": 8},
    {"bark_volume": 3},
    {"bark_markdown": "yes", "bark_volume": "x"},
]
import copy  # noqa: E402

for body in bodies:
    for meta in metadatas:
        for cfg in configs:
            data_in = copy.deepcopy(body)
            b.finish_payload(data_in, config_from(cfg), copy.deepcopy(meta))
            finish.append(
                {"bark_data": body, "config": cfg, "metadata": meta, "out": data_in}
            )
data["finish_payload"] = finish

data["constants"] = {
    "BARK_LEVELS": list(b.BARK_LEVELS),
    "BARK_ARCHIVE_MODES": list(b.BARK_ARCHIVE_MODES),
    "BARK_OPTION_DEFAULTS": dict(b.BARK_OPTION_DEFAULTS),
    "BARK_VOLUME_MIN": b.BARK_VOLUME_MIN,
    "BARK_VOLUME_MAX": b.BARK_VOLUME_MAX,
    "BARK_TTL_MAX": b.BARK_TTL_MAX,
    "BARK_LINE_MAX": b.BARK_LINE_MAX,
    "BARK_IMAGE_MAX": b.BARK_IMAGE_MAX,
    "BARK_PAYLOAD_BUDGET": b.BARK_PAYLOAD_BUDGET,
    "BARK_FULL_MESSAGE_MAX": b.BARK_FULL_MESSAGE_MAX,
    "BARK_FULL_MESSAGE_KEY": b.BARK_FULL_MESSAGE_KEY,
}

write_vectors("bark_options", data)
