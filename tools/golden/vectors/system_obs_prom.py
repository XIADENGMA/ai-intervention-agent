"""Record the pieces of the Prometheus text of `GET /api/system/metrics`.

Seven sets, one for each helper of `web_ui_routes/system.py` that writes text:

* `escape`: `_escape_prom_label_value` on tricky strings.
* `labels`: `_format_prom_labels` on label lists in an order that must be kept.
* `bucket_labels`: `_format_prom_histogram_bucket_labels`, with and without a label named `le`.
* `value`: `_format_prom_value` on integers and on floats, the special ones included.
* `metric`: `_format_prom_metric`, one sample with its HELP and TYPE lines.
* `family`: `_format_prom_metric_family`, many samples under one HELP and TYPE.
* `histogram`: `_format_prom_histogram_family`, with bucket lists that are empty, sorted, shuffled,
  closed by `+Inf` or not.

A number is written as `["int", "<digits>"]` or `["float", "<text>"]`. The text of a float is
its `repr`, or `nan`, `inf`, `-inf`, which `float()` reads and JSON cannot hold. A list of labels
is a list of `[key, value]` pairs, so that the order is part of the input. `null` is no labels.
"""

from __future__ import annotations

import random
import struct
from typing import Any

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent.web_ui_routes import system as S  # noqa: E402

INF = float("inf")

Labels = list[list[str]] | None

NAMES = ["aiia_x", "aiia_x_total", "a", "", "name with space", "n\u00e4me", "x\ny"]
HELPS = [
    "",
    "Plain help text.",
    "Help with a line\nbreak and a back\\slash.",
    'Help with "quotes" and a # hash.',
    "Help \u2013 with an en dash and \u4e2d\u6587.",
]
TYPES = ["counter", "gauge", "histogram", "untyped", ""]
KEYS = [
    "provider",
    "event_type",
    "tool",
    "status",
    "quantile",
    "a",
    "b",
    "z",
    "le",
    "k-1",
    "",
]

SPECIAL_FLOATS = [
    float("nan"),
    INF,
    -INF,
    0.0,
    -0.0,
    1.0,
    -1.0,
    0.5,
    0.1,
    0.1 + 0.2,
    1e-05,
    1e-07,
    0.0001,
    0.00001234,
    123456789.123456789,
    1e15,
    1e16,
    1e17,
    1e21,
    1e22,
    12345678901234567.0,
    1.7976931348623157e308,
    5e-324,
    2.2250738585072014e-308,
    100.0,
    2.5,
    42.0,
]
SPECIAL_INTS = [
    0,
    1,
    -1,
    7,
    255,
    2**31,
    2**53 + 1,
    2**63 - 1,
    2**64 - 1,
    -(2**63),
    10**30,
]


def enc_float(x: float) -> str:
    if x != x:
        return "nan"
    if x == INF:
        return "inf"
    if x == -INF:
        return "-inf"
    return repr(x)


def float_of(text: str) -> float:
    return float(text)


def enc_number(x: int | float) -> list[str]:
    if isinstance(x, float):
        return ["float", enc_float(x)]
    return ["int", str(x)]


def dec_number(pair: list[str]) -> int | float:
    kind, text = pair
    return float_of(text) if kind == "float" else int(text)


def without_halfway_digits(x: float) -> float:
    """Drop the fraction of a float that is big enough to have a digit tie.

    From 2**49 up to 2**53 a double has a fraction of one eighth, a quarter or a half. When
    its exact value lies halfway between two 17-digit texts that both read back as the same
    double, `repr` takes the even digit (`1119282487916495.25` is `1119282487916495.2`). The
    shortest-digits routine of the Rust standard library takes the other one. The routes never
    print such a number, so the vectors do not hold one. See the report of the slice.
    """
    if 2**49 <= abs(x) < 2**53:
        return float(round(x))
    return x


def random_float(rng: random.Random) -> float:
    roll = rng.random()
    if roll < 0.25:
        return rng.choice(SPECIAL_FLOATS)
    if roll < 0.6:
        return round(rng.uniform(-1000, 1000), rng.randint(0, 8))
    if roll < 0.8:
        return without_halfway_digits(rng.uniform(0, 1) * 10 ** rng.randint(-12, 22))
    bits = rng.getrandbits(64)
    value = struct.unpack("<d", struct.pack("<Q", bits))[0]
    return without_halfway_digits(value)


def random_int(rng: random.Random) -> int:
    roll = rng.random()
    if roll < 0.3:
        return rng.choice(SPECIAL_INTS)
    if roll < 0.7:
        return rng.randint(0, 1000)
    return rng.randint(-(2**70), 2**70)


def random_number(rng: random.Random) -> int | float:
    return random_float(rng) if rng.random() < 0.5 else random_int(rng)


def label_values(rng: random.Random, pool: list[str]) -> str:
    return rng.choice(pool)


def random_labels(
    rng: random.Random, pool: list[str], allow_none: bool = True
) -> Labels:
    if allow_none and rng.random() < 0.2:
        return None
    count = rng.choice([0, 1, 1, 2, 2, 3, 4])
    keys = rng.sample(KEYS, count)
    return [[key, label_values(rng, pool)] for key in keys]


def as_dict(labels: Labels) -> dict[str, str] | None:
    if labels is None:
        return None
    return {pair[0]: pair[1] for pair in labels}


def escape_cases(pool: list[str]) -> list[dict[str, Any]]:
    inputs = [
        "",
        "plain",
        "\\",
        '"',
        "\n",
        "\\n",
        '\\"',
        'a"b\\c\nd',
        "\r\n",
        "\\\\",
        '""',
        "\n\n",
        "tab\there",
        "\u2028",
        "\x00",
        "\u4e2d\u6587 \U0001f600",
    ]
    return [
        {"in": text, "out": S._escape_prom_label_value(text)}
        for text in [*inputs, *pool]
    ]


def labels_cases(rng: random.Random, pool: list[str]) -> list[dict[str, Any]]:
    cases = []
    fixed: list[list[list[str]] | None] = [
        None,
        [],
        [["provider", "bark"]],
        [["a", "1"], ["b", "2"]],
        [["b", "2"], ["a", "1"]],
        [["event_type", 'x"y\\z\nw']],
        [["k", ""]],
    ]
    for labels in fixed:
        cases.append({"in": labels, "out": S._format_prom_labels(as_dict(labels))})
    for _ in range(400):
        labels = random_labels(rng, pool)
        cases.append({"in": labels, "out": S._format_prom_labels(as_dict(labels))})
    return cases


LE_TEXTS = ["0.1", "0.5", "1.0", "+Inf", "-inf", "1e-05", "600.0", "", 'q"x', "a\nb"]


def bucket_label_cases(rng: random.Random, pool: list[str]) -> list[dict[str, Any]]:
    cases = []
    for _ in range(500):
        le = rng.choice(LE_TEXTS)
        base = random_labels(rng, pool)
        if base is not None and rng.random() < 0.3:
            # A label that is called `le` as well, in any place of the list.
            base = [pair for pair in base if pair[0] != "le"]
            base.insert(rng.randint(0, len(base)), ["le", label_values(rng, pool)])
        out = S._format_prom_histogram_bucket_labels(le, as_dict(base))
        cases.append({"le": le, "base": base, "out": out})
    return cases


def value_cases(rng: random.Random) -> list[dict[str, Any]]:
    numbers: list[int | float] = [*SPECIAL_FLOATS, *SPECIAL_INTS]
    numbers += [random_number(rng) for _ in range(600)]
    return [{"in": enc_number(n), "out": S._format_prom_value(n)} for n in numbers]


def metric_cases(rng: random.Random, pool: list[str]) -> list[dict[str, Any]]:
    cases = []
    for _ in range(300):
        name = rng.choice(NAMES)
        value = random_number(rng)
        help_text = rng.choice(HELPS)
        metric_type = rng.choice(TYPES)
        labels = random_labels(rng, pool)
        out = S._format_prom_metric(
            name,
            value,
            help_text=help_text,
            metric_type=metric_type,
            labels=as_dict(labels),
        )
        cases.append(
            {
                "name": name,
                "value": enc_number(value),
                "help": help_text,
                "type": metric_type,
                "labels": labels,
                "out": out,
            }
        )
    return cases


def family_cases(rng: random.Random, pool: list[str]) -> list[dict[str, Any]]:
    cases = []
    for _ in range(250):
        name = rng.choice(NAMES)
        help_text = rng.choice(HELPS)
        metric_type = rng.choice(TYPES)
        samples: list[tuple[Labels, int | float]] = []
        for _ in range(rng.choice([0, 1, 2, 3, 3, 5])):
            samples.append((random_labels(rng, pool), random_number(rng)))
        out = S._format_prom_metric_family(
            name,
            help_text=help_text,
            metric_type=metric_type,
            samples=iter([(as_dict(labels), value) for labels, value in samples]),
        )
        cases.append(
            {
                "name": name,
                "help": help_text,
                "type": metric_type,
                "samples": [[labels, enc_number(value)] for labels, value in samples],
                "out": out,
            }
        )
    return cases


BOUND_POOL = [
    0.005,
    0.05,
    0.1,
    0.25,
    0.5,
    1.0,
    2.5,
    5.0,
    10.0,
    30.0,
    60.0,
    120.0,
    300.0,
    600.0,
    1e-05,
    1e-07,
    1e16,
    1e22,
    -1.0,
    -INF,
    0.30000000000000004,
    123456.789,
]


def random_buckets(rng: random.Random) -> list[tuple[str, int]]:
    """Bounds with counts in an order that is sometimes sorted and sometimes not, with `+Inf` in
    any place or missing."""
    size = rng.choice([0, 1, 2, 2, 3, 4, 6, 8])
    bounds = rng.sample(BOUND_POOL, min(size, len(BOUND_POOL)))
    if rng.random() < 0.6 and INF not in bounds:
        bounds.append(INF)
    if rng.random() < 0.5:
        bounds.sort()
        if rng.random() < 0.2 and len(bounds) > 1:
            bounds.reverse()
    else:
        rng.shuffle(bounds)
    return [(enc_float(b), rng.randint(0, 5000)) for b in bounds]


def histogram_cases(rng: random.Random, pool: list[str]) -> list[dict[str, Any]]:
    cases = []
    for _ in range(400):
        name = rng.choice(NAMES)
        help_text = rng.choice(HELPS)
        observations: list[tuple[Labels, list[tuple[str, int]], int, float]] = []
        for _ in range(rng.choice([0, 1, 1, 2, 3])):
            labels = random_labels(rng, pool)
            if labels is not None and rng.random() < 0.15:
                labels = [pair for pair in labels if pair[0] != "le"]
                labels.insert(
                    rng.randint(0, len(labels)), ["le", label_values(rng, pool)]
                )
            buckets = random_buckets(rng)
            count = rng.choice([0, 1, 7, 100, rng.randint(0, 2**40)])
            total = round(random_float(rng), rng.randint(0, 6))
            observations.append((labels, buckets, count, total))
        python_observations = [
            (
                as_dict(labels),
                {float_of(bound): value for bound, value in buckets},
                count,
                total,
            )
            for labels, buckets, count, total in observations
        ]
        out = S._format_prom_histogram_family(
            name, help_text=help_text, observations=iter(python_observations)
        )
        cases.append(
            {
                "name": name,
                "help": help_text,
                "observations": [
                    [labels, buckets, count, enc_float(total)]
                    for labels, buckets, count, total in observations
                ],
                "out": out,
            }
        )
    return cases


def main() -> None:
    rng = random.Random(14001)
    pool = [
        "bark",
        "web",
        "",
        "a b",
        'q"uote',
        "back\\slash",
        "new\nline",
        "\u4e2d\u6587",
        "\U0001f600",
        "\u2028",
        "x=y,z",
        "{}",
        *tricky_strings(14002, 120, 10),
    ]
    data = {
        "escape": escape_cases(pool),
        "labels": labels_cases(rng, pool),
        "bucket_labels": bucket_label_cases(rng, pool),
        "value": value_cases(rng),
        "metric": metric_cases(rng, pool),
        "family": family_cases(rng, pool),
        "histogram": histogram_cases(rng, pool),
    }
    write_vectors("system_obs_prom", data)


if __name__ == "__main__":
    main()
