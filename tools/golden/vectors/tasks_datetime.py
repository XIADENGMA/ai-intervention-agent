"""Record vectors for `tasks::pydatetime`: what Python's `datetime` answers for the task queue.

The queue reads `created_at` and `saved_at` of a snapshot file with `datetime.fromisoformat`,
writes them with `isoformat`, makes `now` with `fromtimestamp(t, UTC)` and subtracts them with
`total_seconds`. The recorder feeds each of them many inputs, the valid ones in every form that
3.13 accepts and mutations of those that it must refuse.
"""

from __future__ import annotations

import random
import sys
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import write_vectors

SEPARATORS = ["T", "T", "T", " ", " ", "t", "_", "é", "€", "😀", "-", "0", ":", "\x00"]
MUTATION_ALPHABET = list("0123456789-+:.,TZWz _é\x00")


def offset_micros(moment: datetime) -> int | None:
    offset = moment.utcoffset()
    if offset is None:
        return None
    return (offset.days * 86400 + offset.seconds) * 10**6 + offset.microseconds


def parse_case(text: str) -> dict[str, Any]:
    try:
        moment = datetime.fromisoformat(text)
    except ValueError:
        return {"ok": False}
    aware = moment.tzinfo is not None
    return {
        "ok": True,
        "fields": [
            moment.year,
            moment.month,
            moment.day,
            moment.hour,
            moment.minute,
            moment.second,
            moment.microsecond,
            offset_micros(moment),
        ],
        "iso": moment.isoformat(),
        "timestamp": moment.timestamp() if aware else None,
        "as_utc": moment.replace(tzinfo=moment.tzinfo or UTC).isoformat(),
    }


def week_date(rng: random.Random) -> tuple[int, int, int]:
    return (
        rng.choice([1, 2020, 2021, 2026, 9999, rng.randint(1, 9999)]),
        rng.randint(0, 54),
        rng.randint(0, 8),
    )


def date_text(rng: random.Random) -> str:
    year = rng.choice([1, 1970, 2000, 2024, 2025, 2026, 9999, 0, rng.randint(1, 9999)])
    month, day = rng.randint(0, 13), rng.randint(0, 32)
    if rng.random() < 0.7:
        month, day = rng.randint(1, 12), rng.randint(1, 28)
    iso_year, week, weekday = week_date(rng)
    forms = [
        f"{year:04d}-{month:02d}-{day:02d}",
        f"{year:04d}{month:02d}{day:02d}",
        f"{iso_year:04d}-W{week:02d}-{weekday}",
        f"{iso_year:04d}-W{week:02d}",
        f"{iso_year:04d}W{week:02d}{weekday}",
        f"{iso_year:04d}W{week:02d}",
        f"{year:04d}-{month:02d}{day:02d}",
        f"{year:04d}{month:02d}-{day:02d}",
        f"{iso_year:04d}-W{week:02d}{weekday}",
        f"{iso_year:04d}W{week:02d}-{weekday}",
    ]
    return rng.choice(forms)


def fraction_text(rng: random.Random) -> str:
    if rng.random() < 0.55:
        return ""
    digits = "".join(rng.choice("0123456789") for _ in range(rng.randint(0, 9)))
    return rng.choice([".", ".", ","]) + digits


def clock_text(rng: random.Random) -> str:
    hour, minute, second = rng.randint(0, 25), rng.randint(0, 61), rng.randint(0, 61)
    if rng.random() < 0.8:
        hour, minute, second = (
            rng.randint(0, 23),
            rng.randint(0, 59),
            rng.randint(0, 59),
        )
    forms = [
        f"{hour:02d}",
        f"{hour:02d}:{minute:02d}",
        f"{hour:02d}:{minute:02d}:{second:02d}",
        f"{hour:02d}{minute:02d}",
        f"{hour:02d}{minute:02d}{second:02d}",
        f"{hour:02d}:{minute:02d}:{second:02d}",
        f"{hour:02d}:{minute:02d}:{second:02d}",
        f"{hour:02d}:{minute:02d}{second:02d}",
        f"{hour:02d}{minute:02d}:{second:02d}",
    ]
    text = rng.choice(forms)
    if len(text) in (8, 6) or rng.random() < 0.2:
        text += fraction_text(rng)
    return text


def zone_text(rng: random.Random) -> str:
    hour, minute, second = rng.randint(0, 26), rng.randint(0, 61), rng.randint(0, 61)
    if rng.random() < 0.7:
        hour, minute, second = (
            rng.randint(0, 23),
            rng.randint(0, 59),
            rng.randint(0, 59),
        )
    sign = rng.choice(["+", "-"])
    fraction = "".join(rng.choice("0123456789") for _ in range(rng.randint(0, 8)))
    forms = [
        "",
        "",
        "Z",
        "z",
        "Z ",
        "ZZ",
        f"{sign}{hour:02d}",
        f"{sign}{hour:02d}{minute:02d}",
        f"{sign}{hour:02d}:{minute:02d}",
        f"{sign}{hour:02d}:{minute:02d}:{second:02d}",
        f"{sign}{hour:02d}:{minute:02d}:{second:02d}.{fraction}",
        f"{sign}{hour:02d}{minute:02d}{second:02d}",
        f"{sign}{hour:02d}{minute:02d}{second:02d}.{fraction}",
        f"{sign}{hour % 10}",
        f"{sign}{hour:02d}:{minute % 10}",
        "+00:00",
        "-00:00",
        "+24:00",
        "-24:00",
        "+23:59:59.999999",
        "-23:59:59.999999",
        "+05:99",
        "+99:99:99",
    ]
    return rng.choice(forms)


def mutate(rng: random.Random, text: str) -> str:
    chars = list(text)
    for _ in range(rng.randint(1, 3)):
        action = rng.choice(["drop", "insert", "replace"])
        if action == "drop" and chars:
            del chars[rng.randrange(len(chars))]
        elif action == "insert":
            chars.insert(rng.randint(0, len(chars)), rng.choice(MUTATION_ALPHABET))
        elif chars:
            chars[rng.randrange(len(chars))] = rng.choice(MUTATION_ALPHABET)
    return "".join(chars)


def isoformat_texts(seed: int, count: int) -> list[str]:
    rng = random.Random(seed)
    fixed = [
        "2025-01-01T00:00:00+00:00",
        "2025-01-01T00:00:00.5+00:00",
        "2025-01-01T00:00:00.123456+00:00",
        "2025-01-01T00:00:00.1234567+00:00",
        "2025-01-01T00:00:00.123456789+00:00",
        "2025-01-01T00:00:00",
        "2025-01-01",
        "2025-01-01T",
        "2025-01-01 ",
        "2025-01-01T24:00:00",
        "2025-01-01T23:59:60",
        "2025-02-29T00:00:00",
        "2024-02-29T00:00:00",
        "0001-01-01T00:00:00+00:00",
        "9999-12-31T23:59:59.999999+00:00",
        "0000-01-01T00:00:00",
        "2025-01-01T12:30:45:123456",
        "2025-01-01T12:30:45:",
        "2025-01-01T12:30:45.",
        "2025-01-01T12:30:45,5",
        "2025-01-01T12:30:45Z",
        "2025-01-01T12:30:45z",
        "2025-01-01T12:30:45ZZ",
        "2025-01-01T12:30:45+0530",
        "2025-01-01T12:30:45+05:30:15.5",
        "2025-01-01T12:30:45-05:30:15.000001",
        "2025-01-01T12:30:45+24:00",
        "2025-01-01T12:30:45-23:59:59.999999",
        "2025-01-01T12:30:45+05:99",
        "2025-01-01T12:30:45 +05:00",
        "2025-01-01T12:30:45+",
        "2025-01-01T12:30:45-",
        "2025-01-01T12:30:45+5",
        "2025-01-01T12:30:45+05:",
        "2025-01-01T12:30:45+05:3",
        "20250101T123045",
        "20250101T123045Z",
        "20250101",
        "2025W01",
        "2025W011",
        "2025W011T12",
        "2025-W01",
        "2025-W01-1",
        "2025-W01-1T12:30",
        "2025-W01T12:30",
        "2025W01T12:30",
        "2025-W53-1",
        "2020-W53-1",
        "2026-W53-7",
        "2025-W00-1",
        "2025-W01-0",
        "2025-W01-8",
        "2025-W01-",
        "2025-W011",
        "2025W01-1",
        "2025-W01-12:30",
        "2025-W01-1212:30",
        "2025-W01-101:30",
        "9999-W52-5",
        "0001-W01-1",
        "٢٠٢٥-٠١-٠١",
        "2025-01-01T١٢:٣٠:٤٥",
        "２０２５-０１-０１",
        "2025/01/01",
        "2025-1-1",
        "25-01-01",
        " 2025-01-01",
        "2025-01-01 ",
        "2025-01-01T12:30:45 ",
        "2025-01-01T12:30:45\n",
        "\ufeff2025-01-01",
        "",
        "short",
        "1234567",
        "2025-01-01é12:30:45",
        "2025-01-01😀12:30:45",
        "2025-01-01\x0012:30:45",
        "2025-01-01T12",
        "2025-01-01T1",
        "2025-01-01T12:",
        "2025-01-01T12:3",
        "2025-01-01T12:30:",
        "2025-01-01T1230:45",
        "2025-01-01T12:3045",
        "2025-01-01T12.5",
        "2025-01-01T12:30.5",
        "2025-01-01T123045.5",
        "2025-01-01T123045,5",
        "2025-01-01T12:30:45.12345678901234567890",
        "2025-01-01T12:30:45.1234567890+05:00",
        "2025-01-01T12:30:45+05:00:00.1234567890",
    ]
    out = list(fixed)
    while len(out) < count:
        text = date_text(rng)
        if rng.random() < 0.9:
            text += rng.choice(SEPARATORS) + clock_text(rng) + zone_text(rng)
        if rng.random() < 0.35:
            text = mutate(rng, text)
        out.append(text)
    return list(dict.fromkeys(out))


def timestamp_values(seed: int, count: int) -> list[float | str]:
    rng = random.Random(seed)
    lo, hi = -62135596800.0, 253402300800.0
    fixed: list[float | str] = [
        0.0,
        -0.0,
        0.5,
        1.0,
        -1.0,
        1e-7,
        4.9e-7,
        5e-7,
        5.1e-7,
        1.5e-6,
        2.5e-6,
        0.0000015,
        0.0000025,
        1700000000.0,
        1700000000.5,
        1700000000.123456,
        1700000000.1234565,
        1700000000.1234575,
        1700000000.9999995,
        1700000000.9999999,
        -0.5,
        -1.5,
        -0.0000005,
        -0.0000015,
        -1e-7,
        lo,
        lo - 1.0,
        lo + 0.4999995,
        hi - 1.0,
        hi - 0.0000005,
        hi - 0.000001,
        hi,
        hi + 1.0,
        253402300799.9999995,
        253402300799.999999,
        1e300,
        -1e300,
        9.3e18,
        -9.3e18,
        2.0**63,
        -(2.0**63),
        "nan",
        "inf",
        "-inf",
    ]
    out = list(fixed)
    while len(out) < count:
        base = (
            rng.uniform(lo - 5.0, hi + 5.0)
            if rng.random() < 0.5
            else rng.uniform(1.5e9, 1.9e9)
        )
        shape = rng.random()
        if shape < 0.3:
            # Build a microsecond tie: the whole part plus k + 0.5 microseconds.
            value = float(int(base)) + (rng.randint(0, 999999) + 0.5) / 1e6
        elif shape < 0.5:
            value = float(int(base)) + rng.randint(0, 999999) / 1e6
        else:
            value = base
        out.append(value)
    return out


def timestamp_case(value: float | str) -> Any:
    number = float(value)
    try:
        return datetime.fromtimestamp(number, UTC).isoformat()
    except (ValueError, OverflowError, OSError):
        return None


def delta_pairs(seed: int, count: int) -> list[list[str]]:
    rng = random.Random(seed)
    zones = ["+00:00", "+05:30", "-08:00", "+23:59:59.999999", "-12:34:56.000001", "Z"]
    texts = [
        "0001-01-01T00:00:00+00:00",
        "0001-01-01T00:00:00.000001+00:00",
        "9999-12-31T23:59:59.999999+00:00",
        "9999-12-31T23:59:59+00:00",
        "2255-06-01T00:00:00.000001+00:00",
        "2026-12-02T10:00:00.123456+00:00",
        "1970-01-01T00:00:00+00:00",
        "1969-12-31T23:59:59.999999+00:00",
        "2025-01-01T00:00:00",
        "2025-06-01T12:00:00.5",
    ]
    pairs = [[a, b] for a in texts for b in texts]
    while len(pairs) < count:
        pair = []
        for _ in range(2):
            year = rng.choice([1, 2, 1969, 1970, 2026, 2255, 2256, 9998, 9999])
            text = (
                f"{year:04d}-{rng.randint(1, 12):02d}-{rng.randint(1, 28):02d}"
                f"T{rng.randint(0, 23):02d}:{rng.randint(0, 59):02d}:{rng.randint(0, 59):02d}"
            )
            if rng.random() < 0.8:
                text += f".{rng.randint(0, 999999):06d}"
            if rng.random() < 0.9:
                text += rng.choice(zones)
            pair.append(text)
        pairs.append(pair)
    return pairs


def delta_case(pair: list[str]) -> Any:
    try:
        seconds = (
            datetime.fromisoformat(pair[0]) - datetime.fromisoformat(pair[1])
        ).total_seconds()
    except (TypeError, ValueError, OverflowError):
        return None
    return seconds


def main() -> None:
    data: dict[str, Any] = {"python": sys.version.split()[0]}
    data["fromisoformat"] = [
        {"in": text, "out": parse_case(text)} for text in isoformat_texts(31, 6000)
    ]
    data["fromtimestamp"] = [
        {"in": value, "out": timestamp_case(value)}
        for value in timestamp_values(32, 3000)
    ]
    data["total_seconds"] = [
        {"in": pair, "out": delta_case(pair)} for pair in delta_pairs(33, 700)
    ]
    write_vectors("tasks_datetime", data)


if __name__ == "__main__":
    main()
