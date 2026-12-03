"""Record what `POST /api/update-notification-config` does with a body.

The real route of `WebFeedbackUI` runs under the Flask test client (see `_settings.py` for what
is replaced around it). A case holds:

- `body`: the JSON object that is posted, and `headers`, which only name `Accept-Language`.
- `section`: keys written over the stored `notification` section before the request. A value that
  the real manager would never hold, such as a text for the volume, is allowed: it reaches the
  fallback of the route. Such a case has `route: false`, because the Rust manager would read the
  value as its default.
- `manager`: keys written over the start config of the notification manager.
- `invalid_file`: the config file cannot be parsed.

A case records the status and the text of the answer, the arguments that the manager was given,
what the route passed to `update_section` (only the keys whose value differs from the stored
section), and what changed in the config and the providers of the manager.

A value that JSON cannot carry (NaN, infinity, an integer beyond 64 bits) is written as a text,
which `float()` also accepts. Decision D1 leaves the bodies that Rust refuses out on purpose.
"""

from __future__ import annotations

import random
from typing import Any

import _settings
from _util import case_mix, numeric_strings, padded, tricky_strings, write_vectors

from ai_intervention_agent import bark_options

PATH = "/api/update-notification-config"

FLAGS = [
    "enabled",
    "web_enabled",
    "auto_request_permission",
    "macos_native_enabled",
    "sound_enabled",
    "sound_mute",
    "mobile_optimized",
    "mobile_vibrate",
    "bark_enabled",
]
NUMBERS = ["web_timeout", "sound_volume"]
TEXTS = ["web_icon", "sound_file", "bark_action", "bark_url_template"]
PASTED = ["bark_url", "bark_device_key", "bark_icon"]
OPTIONS = list(bark_options.BARK_OPTION_NORMALIZERS)
FIELDS = [*FLAGS, *NUMBERS, *TEXTS, *PASTED, *OPTIONS]
IGNORED = [
    "debug",
    "system_enabled",
    "retry_count",
    "retry_delay",
    "bark_timeout",
    "trigger_delay",
    "unknown",
    "Enabled",
    "WEBENABLED",
    "web-enabled",
    "webenabled",
    "",
    " ",
    "enabled ",
]
BOOL_WORDS = ["0", "f", "n", "no", "off", "false", "1", "t", "y", "yes", "on", "true"]
# The section that a number which cannot be read falls back on.
KEPT = {"web_timeout": 7000, "sound_volume": 35}


def camel(key: str) -> str:
    first, *rest = key.split("_")
    return first + "".join(part.title() for part in rest)


def flag_values(rng: random.Random) -> list[Any]:
    values: list[Any] = [
        True,
        False,
        0,
        1,
        2,
        -1,
        100,
        2**63 - 1,
        0.0,
        -0.0,
        1.0,
        0.5,
        1.5,
        2.0,
        1e-9,
        None,
        [],
        [True],
        [0],
        {},
        {"a": 1},
        "",
        " ",
        "\t",
        "0",
        "1",
        "2",
        "-1",
        "10",
        "01",
        "0.0",
        "1.0",
        "1e0",
        "\u0660",
        "\u0661",
        "\uff10",
        "\uff11",
        "maybe",
        "none",
        "null",
        "None",
        "enabled",
        "disable",
        "tru",
        "truee",
        "yess",
        "nope",
        "of",
        "onn",
        "y e s",
        "\uff54\uff52\uff55\uff45",
        "TRUE\x00",
    ]
    for word in BOOL_WORDS:
        values += [word, word.upper(), padded(rng, word), case_mix(rng, word)]
    values += tricky_strings(rng.randint(0, 10**6), 6, 8)
    return values


def number_values(rng: random.Random) -> list[Any]:
    values: list[Any] = [
        -1,
        0,
        1,
        2,
        9,
        10,
        11,
        49,
        50,
        99,
        100,
        101,
        150,
        1000,
        5000,
        59999,
        60000,
        599999,
        600000,
        600001,
        999999999,
        2**31,
        2**53,
        2**63 - 1,
        2**64 - 1,
        -(2**63),
        0.0,
        -0.0,
        0.4,
        0.5,
        0.999,
        1.0,
        1.5,
        49.9999,
        99.5,
        99.999999,
        100.0,
        100.0000001,
        100.5,
        1e-9,
        1e9,
        1e15,
        1e22,
        1e100,
        1e300,
        -1e300,
        5e-324,
        1.7976931348623157e308,
        123456.789,
        True,
        False,
        None,
        [],
        [1],
        {},
        {"a": 1},
        "",
        " ",
        "0",
        "1",
        "50",
        " 50 ",
        "50.9",
        "-50",
        "+50",
        "5_0",
        "5__0",
        "_50",
        "50_",
        "1e1",
        "1E2",
        "1e+2",
        ".5",
        "5.",
        "0x10",
        "0b1",
        "\u0665\u0660",
        "\uff15\uff10",
        "50\n",
        "\t50",
        "inf",
        "-inf",
        "+inf",
        "Infinity",
        "-Infinity",
        "nan",
        "NaN",
        "-nan",
        "1e999",
        "-1e999",
        "1e-999",
        "9" * 400,
        "9" * 4300,
        "9" * 4301,
        "0" * 4301 + "5",
        "five",
        "50px",
        "50,5",
        "5 0",
    ]
    values += numeric_strings(rng, 36)
    return values


def text_values(rng: random.Random) -> list[Any]:
    return [
        "",
        " ",
        "default",
        "deng",
        "  padded  ",
        "\n",
        "\t x \t",
        "\u3000x\u3000",
        "\xa0x\xa0",
        "\u2028x",
        "\x85x\x85",
        "x" * 5000,
        "\u4e2d\u6587",
        "\U0001f600",
        "a\r\nb",
        "<b>",
        "None",
        "null",
        "True",
        *tricky_strings(rng.randint(0, 10**6), 12),
        None,
        True,
        False,
        0,
        1,
        -1,
        2,
        1.5,
        0.1,
        100.0,
        1e22,
        1e-7,
        1e16,
        12345678901234567890,
        2**63 - 1,
        -(2**63),
        5e-324,
        1.7976931348623157e308,
        -0.0,
        [],
        [1],
        ["a"],
        {},
        {"a": 1},
        [[]],
        [{"a": 1}],
    ]


OPTION_VALUES: dict[str, list[Any]] = {
    "bark_level": [
        "default",
        "active",
        "timeSensitive",
        "passive",
        "critical",
        "Critical",
        " ACTIVE ",
        "timesensitive",
        "time-sensitive",
        "",
        "  ",
        "bogus",
        1,
        True,
        None,
        [],
        {},
    ],
    "bark_volume": [
        0,
        5,
        10,
        11,
        -1,
        3.7,
        "7",
        " 7 ",
        "x",
        "",
        None,
        True,
        False,
        [],
        {},
        "1e1",
        "nan",
        1e308,
        "inf",
        2**63 - 1,
    ],
    "bark_sound": [
        "",
        "minuet",
        "a.b_c-d",
        "-bad",
        ".bad",
        "x" * 64,
        "x" * 65,
        "\u4e2d",
        " x ",
        None,
        5,
        True,
        [],
        {},
    ],
    "bark_call": [
        True,
        False,
        1,
        0,
        "1",
        "0",
        "true",
        "yes",
        "no",
        "off",
        "x",
        None,
        [],
        {},
        2,
        0.5,
        "maybe",
    ],
    "bark_group": [
        "",
        "team",
        "multi\nline",
        "  spaced   out  ",
        "x" * 100,
        "x" * 101,
        "\u3000\u4e2d\u3000",
        None,
        5,
        [],
        {},
    ],
    "bark_is_archive": [
        "default",
        "always",
        "never",
        True,
        False,
        1,
        0,
        "1",
        "0",
        "Always",
        " never ",
        "x",
        None,
        2,
        [],
        {},
    ],
    "bark_ttl": [
        0,
        1,
        86400,
        31536000,
        31536001,
        -1,
        "100",
        "x",
        1.5,
        None,
        True,
        [],
        {},
        "1e3",
        "1e99",
    ],
    "bark_subtitle": ["", "sub", "a\nb", "x" * 100, "x" * 101, None, 5, [], {}],
    "bark_image": [
        "",
        "http://x/y.png",
        "https://x/y.png",
        "ftp://x",
        "http://x y",
        "http://" + "x" * 2048,
        None,
        5,
        [],
        {},
    ],
    "bark_markdown": [True, False, 1, 0, "true", "no", "x", None, [], 2],
    "bark_retract": [True, False, 1, 0, "true", "no", "x", None, [], 2],
}


def case(
    body: dict[str, Any],
    *,
    headers: dict[str, str] | None = None,
    section: dict[str, Any] | None = None,
    manager: dict[str, Any] | None = None,
    invalid_file: bool = False,
    route: bool = True,
) -> dict[str, Any]:
    spec: dict[str, Any] = {"body": body}
    if headers:
        spec["headers"] = headers
    if section:
        spec["section"] = section
    if manager:
        spec["manager"] = manager
    if invalid_file:
        spec["invalid_file"] = True
    if not route:
        spec["route"] = False
    return spec


def pools(rng: random.Random) -> dict[str, list[Any]]:
    pool: dict[str, list[Any]] = {}
    flags = flag_values(rng)
    numbers = number_values(rng)
    texts = text_values(rng)
    for key in FLAGS:
        pool[key] = flags
    for key in NUMBERS:
        pool[key] = numbers
    for key in [*TEXTS, *PASTED]:
        pool[key] = texts
    for key in OPTIONS:
        pool[key] = OPTION_VALUES[key]
    pool["bark_action"] = [
        *texts,
        "none",
        "url",
        "copy",
        "NONE",
        "Url",
        " copy ",
        "http://example.com",
        "HTTPS://EXAMPLE.COM/a",
        "https://",
        "http://",
        "ftp://x",
        "javascript:alert(1)",
        "bogus",
    ]
    return pool


def one_field_cases(
    rng: random.Random, pool: dict[str, list[Any]]
) -> list[dict[str, Any]]:
    cases = []
    for key in FIELDS:
        for index, value in enumerate(pool[key]):
            name = camel(key) if index % 2 == 0 else key
            cases.append(case({name: value}, section=KEPT if key in NUMBERS else None))
    return cases


def mixed_cases(
    rng: random.Random, pool: dict[str, list[Any]], count: int
) -> list[dict[str, Any]]:
    cases = []
    for _ in range(count):
        body: dict[str, Any] = {}
        for key in rng.sample(FIELDS, rng.randint(1, 6)):
            name = camel(key) if rng.random() < 0.5 else key
            body[name] = rng.choice(pool[key])
        if rng.random() < 0.3:
            body[rng.choice(IGNORED)] = rng.choice([True, 1, "x", None, [], {}])
        cases.append(case(body, section=KEPT))
    return cases


def both_spellings(
    rng: random.Random, pool: dict[str, list[Any]]
) -> list[dict[str, Any]]:
    cases = []
    for key in FIELDS:
        for _ in range(3):
            first, second = rng.choice(pool[key]), rng.choice(pool[key])
            cases.append(case({camel(key): first, key: second}, section=KEPT))
            cases.append(case({key: second, camel(key): first}, section=KEPT))
    for key in ("enabled", "bark_enabled", "web_timeout"):
        cases.append(case({camel(key): None, key: 5}, section=KEPT))
    return cases


def body_cases() -> list[dict[str, Any]]:
    cases = [case({})]
    cases += [case({name: value}) for name in IGNORED for value in (True, "x", None)]
    cases += [
        case(
            {"debug": True, "system_enabled": True, "retry_count": 9, "retry_delay": 9}
        ),
        case({"enabled": True, "debug": True}),
        case({"enabled": False, "webEnabled": False, "soundEnabled": False}),
        case({"enabled": True, "web_enabled": True, "sound_enabled": True}),
    ]
    return cases


def language_cases() -> list[dict[str, Any]]:
    bodies: list[dict[str, Any]] = [
        {},
        {"webTimeout": 5},
        {"webIcon": []},
        {"enabled": None},
        {"unknown": 1},
        {"barkLevel": "bogus", "barkVolume": []},
    ]
    languages = [
        None,
        "zh-CN",
        "zh-TW",
        "zh-Hant",
        "en",
        "fr",
        "zh-CN,en;q=0.5",
        "en;q=0.1, zh-TW;q=0.9",
        "zh;q=0",
        "*",
    ]
    cases = []
    for language in languages:
        for body in bodies:
            headers = {"Accept-Language": language} if language else None
            cases.append(case(body, headers=headers))
    return cases


def state_cases() -> list[dict[str, Any]]:
    extra = {
        "extra_key": {"a": [1, {"b": None}]},
        "web_timeout": 7000,
        "sound_volume": 35,
    }
    cases = [
        case({"webTimeout": 100}, section=extra),
        case({"enabled": False}, section=extra),
        case({"soundVolume": "x", "webTimeout": "y"}, section=KEPT),
        case({"soundVolume": "x"}, section={"sound_volume": "quiet"}, route=False),
        case({"soundVolume": 20}, section={"sound_volume": "quiet"}, route=False),
        case({"webTimeout": None}, section={"web_timeout": 3.9}, route=False),
        case({"webTimeout": None}, section={"web_timeout": "9000"}, route=False),
        case({"webTimeout": None}, section={"web_timeout": [1]}, route=False),
        case(
            {"enabled": None, "soundVolume": "x"},
            section={"sound_volume": "quiet"},
            route=False,
        ),
        case({"soundVolume": "x"}, section={"sound_volume": True}, route=False),
        case({"soundVolume": "x"}, section={"sound_volume": 2**62}, route=False),
        case({"enabled": False, "barkEnabled": True}, manager={"bark_enabled": False}),
        case(
            {"barkEnabled": False},
            manager={"bark_enabled": True, "bark_device_key": "k"},
        ),
        case(
            {"barkEnabled": True},
            manager={"bark_enabled": True, "bark_device_key": "k"},
        ),
        case(
            {"barkEnabled": "yes", "barkDeviceKey": " key "}, manager={"enabled": False}
        ),
        case(
            {"enabled": True, "soundVolume": 10},
            manager={"enabled": False, "sound_volume": 33},
        ),
        case({"webEnabled": "off"}, manager={"web_enabled": False}),
    ]
    for body in (
        {"webTimeout": 1234},
        {"enabled": False},
        {"barkEnabled": True, "barkDeviceKey": "k"},
        {"soundVolume": "x", "enabled": 1},
    ):
        cases.append(case(body, invalid_file=True, section=KEPT))
    cases.append(case({"enabled": None}, invalid_file=True))
    cases.append(case({}, invalid_file=True))
    return cases


def build_cases() -> list[dict[str, Any]]:
    rng = random.Random(20261203)
    pool = pools(rng)
    cases = one_field_cases(rng, pool)
    cases += mixed_cases(rng, pool, 500)
    cases += both_spellings(rng, pool)
    cases += body_cases()
    cases += language_cases()
    cases += state_cases()
    return cases


def run(spec: dict[str, Any]) -> dict[str, Any]:
    stored = _settings.starting_section(
        _settings.BASE_NOTIFICATION, spec.get("section")
    )
    sections = {"notification": stored}
    with _settings.Rig(
        sections, spec.get("invalid_file", False), spec.get("manager")
    ) as rig:
        response = _settings.post(PATH, spec["body"], spec.get("headers"))
        saved = rig.config.saved.get("notification")
        assert len(rig.manager_calls) <= 1, spec
        return {
            "status": response.status_code,
            "body": response.get_data(as_text=True),
            "manager_arguments": rig.manager_calls[0] if rig.manager_calls else None,
            "saved": None if saved is None else _settings.changed(stored, saved),
            "manager": rig.manager_after(),
            "providers": rig.providers(),
        }


def main() -> None:
    cases = []
    for spec in build_cases():
        cases.append({"in": spec, "out": run(spec)})
    counts: dict[int, int] = {}
    for item in cases:
        status = item["out"]["status"]
        counts[status] = counts.get(status, 0) + 1
    print(f"{len(cases)} cases, statuses {counts}")
    data = {
        "path": PATH,
        "base_section": _settings.BASE_NOTIFICATION,
        "cases": cases,
    }
    write_vectors("notify_settings_update", data)


if __name__ == "__main__":
    main()
