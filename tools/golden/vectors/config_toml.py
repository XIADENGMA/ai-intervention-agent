"""Record vectors for the TOML engine of the config layer.

Covers `config_modules/toml_engine.py`: parsing to plain data, the fresh dump, the save that
keeps the comments of the file, the save of the `network_security` table, the check of a
written text and the four data comparators. The save is recorded on the real template, on a short template with the same
shape, and on hand-written files with odd layouts, so that the Rust port can be measured against
tomlkit byte by byte.
"""

from __future__ import annotations

import copy
import logging
import math
import random
import re
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import REPO, isolate_config, tricky_strings, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

import tomlkit  # noqa: E402

from ai_intervention_agent import config_manager as cm  # noqa: E402
from ai_intervention_agent.config_modules import toml_engine as te  # noqa: E402

SHORT_TEMPLATE = """\
# Config file / 配置文件
# Docs: docs/config.md

# ──────────────────────────────
# Notification / 通知
# ──────────────────────────────
[notification]
# Master switch / 总开关
enabled = true
debug = false # trailing note
# Volume - range [0, 100]
sound_volume = 80
sound_file = "default"
bark_url = ""
tags = ["a", "b"]

# ──────────────────────────────
# Web UI
# ──────────────────────────────
[web_ui]
# Port
port = 8080
host = "127.0.0.1"
ratio = 0.5
retries = [
    1,  # first
    2,
]

# Access control
[network_security]
bind_interface = "0.0.0.0"
allowed_networks = ["127.0.0.0/8", "::1/128"]

[feedback]
# Wait seconds
backend_max_wait = 600
prompt = "hello"
# end of file note
"""

R1113_BANNER = (
    "# ──────────────────────────────────────────────\n"
    "# Web UI settings\n"
    "# ──────────────────────────────────────────────\n"
)

R1113_OLDER_FILE = (
    "[notification]\n"
    "# Sound volume\n"
    "sound_volume = 80\n"
    "# Bark timeout\n"
    "bark_timeout = 10\n"
    "\n" + R1113_BANNER + "[web_ui]\n"
    "# Language\n"
    'language = "auto"\n'
    "\n"
    "# ──────────────────────────────────────────────\n"
    "# Feedback\n"
    "# ──────────────────────────────────────────────\n"
    "[feedback]\n"
    "frontend_countdown = 20\n"
)

SETTINGS_STAY_NETWORK_LIST = (
    "allowed_networks = [\n"
    '    "127.0.0.0/8",    # Loopback / 本地回环\n'
    '    "::1/128",        # IPv6 loopback / IPv6 本地回环\n'
    '    "192.168.0.0/16", # Private / 私有网络\n'
    '    "10.0.0.0/8",     # Private / 私有网络\n'
    '    "172.16.0.0/12",  # Private / 私有网络\n'
    "]\n"
)

SETTINGS_STAY_FILE = (
    "# my notes about this file\n"
    "[web_ui]\n"
    'host = "0.0.0.0"   # reachable from the phone\n'
    "port = 18793\n"
    "\n"
    "[network_security]\n"
    'bind_interface = "0.0.0.0"\n' + SETTINGS_STAY_NETWORK_LIST + "# IP blacklist\n"
    "blocked_ips = []\n"
    'api_token = ""\n'
    'api_token_rotated_at = ""\n'
    "\n"
    "[feedback]\n"
    "frontend_countdown = 230\n"
    "resubmit_prompt = 'keep going, it said \"fixed\" but it was not'\n"
    "skill_dirs = [\n"
    '    "auto",  # let the program choose\n'
    "]\n"
    "\n"
    "[notification]\n"
    "enabled = true\n"
    "retry_count = 3  # after a failed push\n"
)

HAND_WRITTEN = {
    "empty": "",
    "only_comment": "# nothing here\n",
    "blank_lines": "\n\n",
    "no_final_newline": "[a]\nx = 1\n[z]\ny = 1",
    "crlf": "# c\r\n[a]\r\nx = 1\r\ny = 2 # t\r\n\r\n[b]\r\nz = 3\r\n",
    "top_level": 'a = 1  # one\nb = "x"\n# note\n\n[t]\nk = 3 # three\n\n# banner\n[u]\nz = 1\n',
    "top_level_only": "a = 1\nb = 2\n",
    "super_table": "[a.b]\nx = 1\n",
    "super_then_table": "[a.b]\nx = 1\n\n[a.c]\ny = 2\n[d]\nz = 1\n",
    "dotted": "notification.enabled = true\nnotification.sound_volume = 80\n[web_ui]\nport = 1\n",
    "dotted_in_table": "[a]\nb.c = 1\nb.d = 2\ne = 3\n",
    "inline_section": 'notification = {enabled = true, sound = "x"}\n[web_ui]\nport = 1\n',
    "inline_value": '[a]\nb = {c = 1, d = "x"}\ne = 2\n',
    "out_of_order": "[a]\nx = 1\n[b]\ny = 1\n[a.sub]\nz = 1\n",
    "indented": "  [a]\n  x = 1\n  y = 2\n\n[b]\nq = 1\n",
    "tab_indented": "\t[a]\n\tx = 1\n\ty = 2\n\n[b]\nq = 1\n",
    "aot": "[[e]]\nn = 1\n[[e]]\nn = 2\n[a]\nx = 1\n",
    "aot_nested": "[[e]]\nn = 1\n[e.sub]\nq = 1\n[[e]]\nn = 2\n",
    "multi_line_array": "[a]\nk = [\n  1, # first\n  2,\n]\nm = 3\n",
    "literal_strings": "[a]\np = 'C:\\path'\nq = '''multi\nline'''\nr = \"\"\"basic\nmulti\"\"\"\n",
    "literal_values": (
        "top = 'single'\n"
        "[a]\n"
        "p = 'C:\\path'\n"
        "q = ''\n"
        "r = '''multi'''\n"
        't = "basic"\n'
        "u = ['x', 'y']\n"
        "v = 'it'\n"
    ),
    "blank_with_spaces": "[a]\nx = 1\n  \n\t\n[b]\ny = 2\n  \n# banner\n[c]\nz = 3\n",
    "blank_before_aot": "[a]\nx = 1\n\n[[e]]\nn = 1\n\n[[e]]\nn = 2\n",
    "quoted_keys": '[a]\n"x y" = 1\n\'z\' = 2\n"é" = 3\n',
    "quoted_table": '["a b"]\nx = 1\n[a."c d"]\ny = 2\n',
    "nested_tables": "[a]\nx = 1\n[a.b]\ny = 2\n[a.b.c]\nz = 3\n",
    "nested_no_blank": "[a]\nx = 1\n[a.b]\ny = 2\n",
    "floats": "[a]\nx = 1.5\ny = 1e3\nz = inf\nw = -0.0\nv = 0xff\nu = 1_000\n",
    "datetimes": "[a]\nd = 1979-05-27\nt = 07:32:00\n",
    "empty_tables": "[a]\n[b]\n[c]\nx = 1\n",
    "comments_between": "[a]\n# one\nx = 1\n# two\ny = 2\n\n# three\n[b]\nz = 3\n# tail\n",
    "trailing_blank": "[a]\nx = 1\n\n\n",
    "whitespace_around": "[ a ]\n x  =  1 \n",
    "header_comment": "[a] # header note\nx = 1\n[b]  # other\ny = 2\n",
    "bool_int": "[a]\nflag = true\nn = 1\n",
    "unicode": '[a]\nname = "héllo 世界 😀"\n',
    "network_security": '[network_security]\nbind_interface = "0.0.0.0"\n# keep\nallowed_networks = ["127.0.0.0/8"]\n\n[web_ui]\nport = 1\n',
    "network_security_first": '[network_security]\nbind_interface = "0.0.0.0"\n',
    "r917_dotted": (
        "web_ui.port = 18792\n"
        'web_ui.host = "127.0.0.1"\n'
        "notification.sound_volume = 33\n"
        "notification.bark_enabled = false\n"
    ),
    "r917_dotted_network": (
        'network_security.bind_interface = "127.0.0.1"\n'
        'network_security.blocked_ips = ["192.168.1.66"]\n'
        "\n"
        "[web_ui]\n"
        "port = 18792\n"
    ),
    "r917_split": (
        "[notification]\nsound_volume = 33\n\n[feedback]\nbackend_max_wait = 500\n\n"
        "[notification.extra]\nnote = 1\n"
    ),
    "r917_feedback_dotted": "[feedback]\nsub.a = 1\nsub.b = 2\nbackend_max_wait = 500\n",
    "r917_inline_then_dotted": (
        'web_ui = {port = 18792, host = "127.0.0.1"}\n'
        'network_security.bind_interface = "127.0.0.1"\n'
        'network_security.blocked_ips = ["192.168.1.66"]\n'
        "\n"
        "[notification]\n"
        "sound_volume = 33\n"
    ),
    "r917_inline_between_dotted": (
        "notification.retry_count = 4\n"
        'network_security.bind_interface = "127.0.0.1"\n'
        "notification.sound_volume = 33\n"
        'feedback = {resubmit_prompt = "go on", backend_max_wait = 500}\n'
        'network_security.blocked_ips = ["192.168.1.66"]\n'
        "notification.bark_enabled = false\n"
    ),
    "r1113_older_file": R1113_OLDER_FILE,
    "r1113_sub_table": "[a]\nk = 1\n[a.child]\nc = 2\n",
    "r1113_banner_after_last_key": "[a]\nk = 1\n# banner for b\n[b]\nz = 2\n",
    "r1113_commented_out_keys": "[a]\nk = 1\n# old_option = true\n\n[b]\nz = 2\n",
    "r1113_section_without_keys": "[a]\n# option = 1\n\n# banner\n[b]\nz = 2\n",
    "r1113_empty_section": "[a]\n[b]\nz = 2\n",
    "r1113_dotted_last_key": "[a]\nk = 1\nsub.x = 2\n\n# banner\n[b]\nz = 3\n",
    "r1113_dotted_section": "a.x = 1\na.y = 2\n\n[b]\nz = 3\n",
    "r1113_indented": "  [a]\n  k = 1\n\n# banner\n[b]\nz = 2\n",
    "settings_stay_as_written": SETTINGS_STAY_FILE,
    "invalid_syntax": "[a\nx = 1\n",
    "invalid_duplicate": "[a]\nx = 1\nx = 2\n",
    "invalid_redefine": "[a]\nx = 1\n[a]\ny = 2\n",
    "invalid_value": "[a]\nx = \n",
    "invalid_string": '[a]\nx = "abc\n',
    "invalid_escape": '[a]\nx = "\\q"\n',
    "aot_then_table": '[a]\nx = 1\n\n[[tools]]\nname = "x"\n\n[feedback]\nk = 1\n',
    "aot_pair_then_banner": (
        '[[tools]]\nname = "x"\n\n[[tools]]\nname = "y" # n\n\n# banner\n[feedback]\nk = 1\n'
    ),
    "aot_comment_after": (
        '[a]\nx = 1\n\n# the tools\n[[tools]]\nname = "x"\n# after\n\n[feedback]\nk = 1\n'
    ),
    "aot_at_end": '[feedback]\nk = 1\n\n[[tools]]\nname = "x"\n\n# end\n',
    "aot_with_sub": (
        '[[tools]]\nname = "x"\n[tools.sub]\na = 1\n\n[feedback]\nk = 1\n'
    ),
    "aot_in_table": '[a]\nx = 1\n\n[[a.tools]]\nname = "x"\n\n[b]\nk = 1\n',
    "aot_next_indented": '[[tools]]\nname = "x"\n\n  [feedback]\n  k = 1\n',
}


def plain(value: Any) -> Any:
    """Parsed TOML data as JSON data. Dates and times do not occur in the corpus."""
    if isinstance(value, dict):
        return {k: plain(v) for k, v in value.items()}
    if isinstance(value, list):
        return [plain(v) for v in value]
    if isinstance(value, float) and not math.isfinite(value):
        raise TypeError("not a JSON number")
    if isinstance(value, bool | int | float | str):
        return value
    raise TypeError(f"not plain data: {type(value)}")


def manager(original: str | None) -> Any:
    m = cm.ConfigManager.__new__(cm.ConfigManager)
    m._original_content = original
    return m


def outcome(call: Any) -> dict[str, Any]:
    try:
        return {"ok": call()}
    except Exception:
        return {"error": True}


def parse_case(text: str) -> dict[str, Any] | None:
    try:
        data = cm.ConfigManager._parse_toml(text)
    except Exception:
        return {"in": text, "out": {"error": True}}
    try:
        return {"in": text, "out": {"ok": plain(data)}}
    except TypeError:
        return None


def parse_cases() -> list[dict[str, Any]]:
    texts = [SHORT_TEMPLATE, *HAND_WRITTEN.values()]
    texts += [
        "a = 1",
        "a = 1\n",
        'a = "x"\nb = 2',
        "[a]\n[a.b]\n[a.b.c]\n",
        "a.b.c = 1\na.b.d = 2\n",
        "[[a]]\nx = 1\n[[a]]\nx = 2\n[a.b]\nc = 1\n",
        "a = [1, 2.0, 'x', true]\n",
        "a = [[1, 2], [3]]\n",
        "a = [{x = 1}, {x = 2}]\n",
        "a = {b = {c = [1, {d = 2}]}}\n",
        "a = []\nb = {}\n",
        '"a.b" = 1\n',
        '"" = 1\n',
        "a = 0b101\nb = 0o17\nc = 0xDEAD_BEEF\n",
        "a = +1\nb = -2\nc = +1.5\nd = -inf\n",
        "a = 1e400\n",
        'a = "\\u00e9\\U0001F600"\n',
        'a = "\\t\\n\\r\\b\\f\\\\\\""\n',
        "a = 'it''s'\n",
        'a = """\nline\\\n   continued"""\n',
        "a = 9223372036854775807\n",
        "a = -9223372036854775808\n",
        "\ufeffa = 1\n",
        "a = 1\x00\n",
        "a = 1 b = 2\n",
        "[a]\nb = 1\n[a.b]\n",
        "a = \n",
        "a = 1\n[a]\n",
        "= 1\n",
        "a = [1,,2]\n",
        "a = [1, 2,]\n",
        "a = {x = 1,}\n",
        "a = 01\n",
        "a = 1_\n",
        "a = .5\n",
        "a = 5.\n",
        "a = tru\n",
        "a = 'x\ny'\n",
    ]
    return [case for case in map(parse_case, texts) if case is not None]


KEYS = [
    "a",
    "b",
    "key",
    "my-key",
    "my_key",
    "A1",
    "0",
    "x y",
    "é",
    "",
    "a.b",
    'quote"d',
    "sp ace",
    "tab\tkey",
    "-",
    "_",
]
SAFE_KEYS = ["a", "b", "c", "key", "my-key", "my_key", "A1", "0", "z9"]
STRINGS = [
    "",
    "plain",
    "with space",
    'quote"inside',
    "back\\slash",
    "line\nbreak",
    "tab\there",
    "cr\rlf",
    "\x00\x01\x1b\x1f\x7f",
    "\b\f",
    "héllo 世界 😀",
    "\u2028\u2029\x85",
    "'single'",
    '"""',
    "'''",
    "C:\\path\\x",
    "url://a?b=c&d=e#f",
    "{base_url}/?task_id={task_id}",
    " leading",
    "trailing ",
]
FLOATS = [
    0.0,
    -0.0,
    1.0,
    -1.5,
    0.1,
    3.14159,
    1e22,
    1e-7,
    1.5e300,
    5e-324,
    123456789.123456789,
    1e16,
    2.0**53,
]
INTS = [0, 1, -1, 42, 65535, 2**31, 2**53, 2**62, -(2**62), 9223372036854775807]


def scalar(rng: random.Random) -> Any:
    kind = rng.random()
    if kind < 0.2:
        return rng.choice([True, False])
    if kind < 0.45:
        return rng.choice(INTS)
    if kind < 0.6:
        return rng.choice(FLOATS)
    return rng.choice(STRINGS)


def value(rng: random.Random, depth: int = 0) -> Any:
    kind = rng.random()
    if kind < 0.6 or depth >= 2:
        return scalar(rng)
    if kind < 0.8:
        return [value(rng, depth + 1) for _ in range(rng.randint(0, 4))]
    if kind < 0.9:
        return [
            {
                rng.choice(SAFE_KEYS): value(rng, depth + 2)
                for _ in range(rng.randint(0, 3))
            }
            for _ in range(rng.randint(1, 3))
        ]
    return {rng.choice(KEYS): value(rng, depth + 1) for _ in range(rng.randint(0, 3))}


def tree(rng: random.Random) -> dict[str, Any]:
    return {rng.choice(KEYS): value(rng) for _ in range(rng.randint(0, 6))}


def dump_cases() -> list[dict[str, Any]]:
    rng = random.Random(404)
    configs: list[dict[str, Any]] = [
        {},
        {"a": 1},
        {"a": {}},
        {"a": {"b": {}}},
        {"a": {"b": {"c": 1}}},
        {"a": {"b": {"c": 1}}, "d": 2},
        {"a": {"x": 1, "b": {"c": 1}}},
        {"z": {"y": 1}, "a": {"b": {"c": 1}}},
        {"a": [], "b": [1, 2, 3], "c": ["x", "y"], "d": [[1, 2], [3]]},
        {"a": [{"x": 1}, {"x": 2}]},
        {"a": [{"x": 1}, 2]},
        {"a": [{"x": {"y": 1}}]},
        {"a": {"b": [{"x": 1}]}},
        {"a": {"b": [{"x": 1}], "c": 2}},
        {"a": {"b": [{"x": [{"y": 1}]}]}},
        {"e": [{"t": {"a": 1}, "x": [{"b": 2}], "y": 1}]},
        {
            "e": [
                {"x": [{"b": 2}], "t": {"a": 1}},
                {"t": {"a": 2}, "x": [{"b": 3}], "y": [1, 2]},
            ]
        },
        {"e": [{"t": {"a": 1}, "y": 1, "x": [{"b": 2}], "z": [1, 2]}]},
        {"a": {"e": [{"t": {"a": 1}, "x": [{"b": 2}], "y": 1}], "k": 1}},
        {"s": "line\nbreak", "t": 'q"uote', "u": "\x00\x1f\x7f"},
        {"f": 1.0, "g": 1e22, "h": -0.0, "i": 5e-324},
        {"x y": 1, "é": 2, "": 3, "a.b": 4},
        {"t": {"x y": {"é": 1}}},
        {"a": True, "b": False, "c": 0},
        {"network_security": {"x": 1}, "a": {"b": 1}},
    ]
    configs += [{k: scalar(rng)} for k in KEYS]
    configs += [{"k": s} for s in STRINGS]
    configs += [{"k": s} for s in tricky_strings(7, 60, 12)]
    configs += [tree(rng) for _ in range(900)]

    def run(config: dict[str, Any]) -> Any:
        return manager(None)._save_toml_with_comments(copy.deepcopy(config))

    return [
        {"in": config, "out": outcome(lambda c=config: run(c))} for config in configs
    ]


def mutate(rng: random.Random, config: dict[str, Any]) -> dict[str, Any]:
    out = copy.deepcopy(config)
    for _ in range(rng.randint(1, 4)):
        sections = [k for k, v in out.items() if isinstance(v, dict)]
        choice = rng.random()
        if choice < 0.35 and sections:
            table = out[rng.choice(sections)]
            if table:
                key = rng.choice(list(table))
                table[key] = scalar(rng) if rng.random() < 0.7 else value(rng, 1)
        elif choice < 0.5 and sections:
            table = out[rng.choice(sections)]
            table[rng.choice(SAFE_KEYS + KEYS)] = value(rng, 1)
        elif choice < 0.62:
            out[rng.choice(SAFE_KEYS)] = {
                rng.choice(SAFE_KEYS): value(rng, 1) for _ in range(rng.randint(0, 3))
            }
        elif choice < 0.68:
            out[rng.choice(SAFE_KEYS)] = scalar(rng)
        elif choice < 0.76 and sections:
            table = out[rng.choice(sections)]
            table[rng.choice(SAFE_KEYS)] = {
                rng.choice(SAFE_KEYS): scalar(rng) for _ in range(rng.randint(1, 3))
            }
        elif choice < 0.84 and sections:
            table = out[rng.choice(sections)]
            for key, current in list(table.items()):
                if isinstance(current, bool):
                    table[key] = rng.choice([1, 0, current])
                elif isinstance(current, int):
                    table[key] = rng.choice([float(current), current, bool(current)])
                elif isinstance(current, float):
                    table[key] = rng.choice(
                        [int(current) if abs(current) < 2**62 else current, current]
                    )
                elif isinstance(current, str):
                    table[key] = rng.choice([current, current + "x", ""])
                elif isinstance(current, list):
                    table[key] = rng.choice([current, [*current, "n"], current[:-1]])
        elif choice < 0.9:
            pass
        else:
            out["network_security"] = {"bind_interface": "127.0.0.1", "extra": 1}
    return out


def flawed(original: str | None, updates: dict[str, Any], out: dict[str, Any]) -> bool:
    """Did tomlkit write a file that means something else than the file with the updates in it?

    Python checks only that the updates are in the file and that the other top-level keys are as
    they were. A key inside a section that tomlkit moves below a table it adds slips through.
    """
    text = out.get("ok")
    if not original or not isinstance(text, str):
        return False
    try:
        before = cm.ConfigManager._parse_toml(original)
        after = cm.ConfigManager._parse_toml(text)
    except Exception:
        return True
    expected = te._merged_toml_data(before, updates)
    return not te._same_toml_data(after, expected)


def save_case(original: str | None, config: dict[str, Any]) -> dict[str, Any]:
    def run() -> Any:
        return manager(original)._save_toml_with_comments(copy.deepcopy(config))

    case: dict[str, Any] = {
        "in": {"original": original, "config": config},
        "out": outcome(run),
    }
    updates = {k: v for k, v in config.items() if k != "network_security"}
    if flawed(original, updates, case["out"]):
        case["flaw"] = True
    return case


def ns_case(original: str | None, ns: dict[str, Any]) -> dict[str, Any]:
    def run() -> Any:
        return manager(original)._save_network_security_toml(copy.deepcopy(ns))

    case: dict[str, Any] = {
        "in": {"original": original, "ns": ns},
        "out": outcome(run),
    }
    if flawed(original, {"network_security": ns}, case["out"]):
        case["flaw"] = True
    return case


def flow_config(original: str, **changes: dict[str, Any]) -> dict[str, Any]:
    """What the manager hands to the writer: the file laid over the defaults, then the changes."""
    m = manager(None)
    data = plain(cm.ConfigManager._parse_toml(original))
    config = m._merge_config(m._get_default_config(), data)
    for name, values in changes.items():
        section = config.setdefault(name, {})
        if isinstance(section, dict):
            section.update(values)
    return config


def laid_over(original: str, **sections: dict[str, Any]) -> dict[str, Any]:
    """The parsed file with some sections changed, as the key tests of the writer build it."""
    config = plain(cm.ConfigManager._parse_toml(original))
    for name, values in sections.items():
        config.setdefault(name, {}).update(values)
    return config


def scenario_cases() -> list[dict[str, Any]]:
    """The saves that the Python tests of the writer make, with their exact inputs."""
    cases: list[dict[str, Any]] = []
    older = R1113_OLDER_FILE
    for sections in (
        {"notification": {"bark_level": "default"}},
        {"notification": {"bark_level": "default", "bark_volume": 5, "bark_ttl": 0}},
        {
            "notification": {"bark_level": "default"},
            "web_ui": {"theme": "dark"},
            "feedback": {"resubmit_mode": "escalate"},
        },
        {
            "notification": {
                "bark_tags": ["a", "b"],
                "bark_note": "line 1\nline 2",
            }
        },
        {"feedback": {"resubmit_mode": "escalate"}},
    ):
        cases.append(save_case(older, laid_over(older, **sections)))
    for original, sections in (
        ("[a]\nk = 1\n[b]\nz = 2\n", {"a": {"new": 7}}),
        ("[a]\nk = 1\n# banner for b\n[b]\nz = 2\n", {"a": {"new": 7}}),
        ("[a]\nk = 1", {"a": {"new": 7}}),
        ("[a]\nk = 1\n# old_option = true\n\n[b]\nz = 2\n", {"a": {"new": 7}}),
        ("[a]\n# option = 1\n\n# banner\n[b]\nz = 2\n", {"a": {"new": 7}}),
        ("[a]\n[b]\nz = 2\n", {"a": {"new": 7}}),
        ("[a]\nk = 1\n[a.child]\nc = 2\n", {"a": {"new": 7}}),
        (
            "[a]\nk = 1\n\n[a.child]\nc = 2\n\n# banner\n[b]\nz = 3\n",
            {"a": {"new": 7}},
        ),
        ("  [a]\n  k = 1\n\n# banner\n[b]\nz = 2\n", {"a": {"new": 7}}),
        (
            "[a]\nk = 1\n\n# banner\n[b]\nz = 2\n",
            {"a": {"rows": [{"phase": "review"}, {"phase": ""}]}},
        ),
        ("[a]\nk = 1\n\n# banner\n[b]\nz = 2\n", {"a": {"child": {"n": 1}}}),
        (
            "[a]\nk = 1\n\n# banner\n[b]\nz = 2\n",
            {"a": {"new": 7, "rows": [{"phase": "review"}]}},
        ),
        ("[a]\nk = 1\nsub.x = 2\n\n# banner\n[b]\nz = 3\n", {"a": {"new": 7}}),
        ("a.x = 1\na.y = 2\n\n[b]\nz = 3\n", {"a": {"new": 7}}),
    ):
        cases.append(save_case(original, laid_over(original, **sections)))
    for original, changes in (
        (HAND_WRITTEN["r917_dotted"], {"notification": {"retry_count": 7}}),
        (HAND_WRITTEN["r917_split"], {"notification": {"retry_count": 7}}),
        (
            HAND_WRITTEN["r917_feedback_dotted"],
            {"feedback": {"sub": {"a": 5, "b": 2, "c": 3}}},
        ),
        (HAND_WRITTEN["r917_inline_then_dotted"], {"web_ui": {"debug": True}}),
        (
            HAND_WRITTEN["r917_inline_between_dotted"],
            {"notification": {"sound_volume": 55}},
        ),
        (
            SETTINGS_STAY_FILE,
            {
                "feedback": {"frontend_countdown": 200},
                "notification": {"retry_count": 5},
            },
        ),
        (SETTINGS_STAY_FILE, {"notification": {"retry_count": 5}}),
    ):
        cases.append(save_case(original, flow_config(original, **changes)))
    newer = (
        "bark_level|bark_volume|bark_sound|bark_call|bark_group|bark_is_archive|"
        "bark_ttl|bark_subtitle|bark_image|bark_markdown|bark_retract|"
        "resubmit_followups|resubmit_mode|prompt_suffix_presets"
    )
    template = (REPO / "config.toml.default").read_text(encoding="utf-8")
    keep = [
        line for line in template.splitlines() if not re.match(rf"^({newer})\s*=", line)
    ]
    older_template = "\n".join(keep) + "\n"
    cases.append(save_case(older_template, flow_config(older_template)))
    for name in ("feedback", "web_ui", "mdns"):
        cases.append(
            save_case(older_template, flow_config(older_template, **{name: {}}))
        )
    literal = HAND_WRITTEN["literal_values"]
    for text in [
        *STRINGS,
        "\x7f",
        "a\x7fb",
        "\x1f",
        "\x85",
        *tricky_strings(11, 24, 10),
    ]:
        row = {"p": text, "q": text, "r": text, "t": text, "u": [text], "v": text}
        cases.append(save_case(literal, {"top": text, "a": row}))
    spaced = HAND_WRITTEN["blank_with_spaces"]
    for sections in (
        {"a": {"new": 7}},
        {"b": {"new": 7}},
        {"c": {"new": 7}},
        {"a": {"rows": [{"p": 1}]}},
        {"b": {"child": {"n": 1}}},
        {"c": {"child": {"n": 1}}, "d": {"n": 2}},
    ):
        cases.append(save_case(spaced, laid_over(spaced, **sections)))
    for original in (
        "  [a]\n  x = 1\n\n  [a.k]\n  y = 2\n",
        "  [a]\n  x = 1\n  [a.k]\n  y = 2\n[b]\nz = 1\n",
        "[a]\nx = 1\n[a.k]\ny = 2\n[b]\nz = 1\n",
        "[a]\nx = 1\n[a.k]\ny = 2\n[a.m]\ny = 3\n",
        "# top\n[k]\ny = 2\n\n# next\n[b]\nz = 1\n",
    ):
        for changes in ({"a": {"k": 5}}, {"k": 5, "b": {"z": 2}}, {"b": {"z": 1}}):
            config = laid_over(original)
            for name, new in changes.items():
                old = config.get(name)
                config[name] = (
                    {**old, **new}
                    if isinstance(old, dict) and isinstance(new, dict)
                    else new
                )
            cases.append(save_case(original, config))
    with_rows = [{"t": {"a": 1}, "x": [{"b": 2}], "y": 1}, {"x": [{"b": 3}]}]
    for original in ("[a]\nx = 1\n", HAND_WRITTEN["blank_before_aot"]):
        cases.append(save_case(original, {**laid_over(original), "e": with_rows}))
        cases.append(save_case(original, {**laid_over(original), "new": 1}))
        cases.append(save_case(original, laid_over(original, a={"e": with_rows})))
    return cases


def save_cases() -> list[dict[str, Any]]:
    rng = random.Random(505)
    template = (REPO / "config.toml.default").read_text(encoding="utf-8")
    bases: list[tuple[str, int]] = [(template, 140), (SHORT_TEMPLATE, 360)]
    cases: list[dict[str, Any]] = []
    for text, count in bases:
        parsed = cm.ConfigManager._parse_toml(text)
        config = plain(parsed)
        cases.append(save_case(text, copy.deepcopy(config)))
        for _ in range(count):
            cases.append(save_case(text, mutate(rng, config)))
    for text in HAND_WRITTEN.values():
        try:
            config = plain(cm.ConfigManager._parse_toml(text))
        except TypeError:
            continue
        except Exception:
            config = {"a": {"x": 1}}
        cases.append(save_case(text, copy.deepcopy(config)))
        for _ in range(14):
            cases.append(save_case(text, mutate(rng, config)))
    cases.append(save_case(None, {"a": {"b": 1}, "network_security": {"x": 1}}))
    cases.append(save_case("", {"a": {"b": 1}}))
    cases.extend(scenario_cases())
    return cases


def scenario_ns_cases() -> list[dict[str, Any]]:
    """The network_security saves that the Python tests make, on the files they write."""
    token = "0123456789abcdef0123456789abcdef"
    rotated = "2026-11-23T10:20:42.270933Z"
    defaults = cm.SECTION_MODELS["network_security"]().model_dump()
    cases = []
    for original, updates in (
        (SETTINGS_STAY_FILE, {"api_token": token, "api_token_rotated_at": rotated}),
        (SETTINGS_STAY_FILE, {"allowed_networks": ["127.0.0.0/8", "192.168.10.0/24"]}),
        (
            SETTINGS_STAY_FILE,
            {
                "allowed_networks": [
                    "127.0.0.0/8",
                    "::1/128",
                    "192.168.0.0/16",
                    "10.0.0.0/8",
                    "172.16.0.0/12",
                    "100.64.0.0/10",
                ]
            },
        ),
        (HAND_WRITTEN["r917_dotted_network"], {"api_token": token}),
        (HAND_WRITTEN["r917_inline_then_dotted"], {"api_token": token}),
        (HAND_WRITTEN["r917_inline_between_dotted"], {"api_token": token}),
        (HAND_WRITTEN["r917_split"], {"api_token": token}),
    ):
        file_ns = plain(cm.ConfigManager._parse_toml(original)).get(
            "network_security", {}
        )
        cases.append(ns_case(original, {**defaults, **file_ns, **updates}))
    return cases


def save_ns_cases() -> list[dict[str, Any]]:
    rng = random.Random(606)
    cases = []
    texts = [SHORT_TEMPLATE, *HAND_WRITTEN.values(), None, ""]
    for text in texts:
        for _ in range(6):
            ns = {
                rng.choice(
                    ["bind_interface", "enable_access_control", "x", "y z"]
                ): value(rng, 1)
                for _ in range(rng.randint(0, 3))
            }

            cases.append(ns_case(text, ns))
    cases.extend(scenario_ns_cases())
    return cases


def damaged(rng: random.Random, text: str) -> list[str]:
    """The text that a save wrote, and texts that went wrong on the way to the file."""
    lines = text.splitlines(keepends=True)
    out = [text, "", text + "[zz_added]\nq = 1\n", text + "= nope\n"]
    if lines:
        at = rng.randrange(len(lines))
        out.append("".join(lines[:at] + lines[at + 1 :]))
        out.append("".join(lines[: at + 1] + lines[at:]))
        out.append("".join([*lines[:at], "= nope\n", *lines[at:]]))
        out.append(text.replace("true", "false", 1).replace("1", "2", 1))
    return out


def intended_cases() -> list[dict[str, Any]]:
    """The check after a save: the text that was written against what was asked for."""
    rng = random.Random(808)
    cases: list[dict[str, Any]] = []

    def add(text: str, original: str, updates: dict[str, Any]) -> None:
        cases.append(
            {
                "in": {"text": text, "original": original, "updates": updates},
                "out": outcome(
                    lambda: manager(original)._toml_as_intended(
                        text, original, copy.deepcopy(updates)
                    )
                ),
            }
        )

    documents = [(SHORT_TEMPLATE, 6)] + [(text, 1) for text in HAND_WRITTEN.values()]
    for original, count in documents:
        try:
            config = plain(cm.ConfigManager._parse_toml(original))
        except Exception:
            continue
        for _ in range(count):
            wanted = mutate(rng, config)
            updates = {k: v for k, v in wanted.items() if k != "network_security"}
            saved = outcome(
                lambda original=original, wanted=wanted: manager(
                    original
                )._save_toml_with_comments(copy.deepcopy(wanted))
            ).get("ok")
            for text in damaged(rng, saved if isinstance(saved, str) else original):
                add(text, original, updates)
    add(
        "web_ui = = nope",
        HAND_WRITTEN["r917_inline_then_dotted"],
        {"web_ui": {"debug": True}},
    )
    return cases


def data_value(rng: random.Random, depth: int = 0) -> Any:
    kind = rng.random()
    if kind < 0.5 or depth >= 2:
        return rng.choice(
            [
                True,
                False,
                0,
                1,
                2,
                -1,
                1.0,
                2.0,
                0.5,
                2**53,
                2**53 + 1,
                float(2**53),
                "",
                "a",
                "1",
                -0.0,
                0.0,
            ]
        )
    if kind < 0.75:
        return [data_value(rng, depth + 1) for _ in range(rng.randint(0, 3))]
    return {
        rng.choice(["a", "b", "c", "d"]): data_value(rng, depth + 1)
        for _ in range(rng.randint(0, 3))
    }


def perturb(rng: random.Random, item: Any) -> Any:
    if isinstance(item, dict):
        keys = list(item)
        rng.shuffle(keys)
        out = {k: perturb(rng, item[k]) for k in keys}
        roll = rng.random()
        if roll < 0.15 and out:
            del out[rng.choice(list(out))]
        elif roll < 0.3:
            out[rng.choice(["a", "b", "c", "d", "e"])] = data_value(rng, 2)
        return out
    if isinstance(item, list):
        out_list = [perturb(rng, v) for v in item]
        roll = rng.random()
        if roll < 0.15 and out_list:
            out_list.pop()
        elif roll < 0.3:
            out_list.append(data_value(rng, 2))
        return out_list
    roll = rng.random()
    if roll < 0.25:
        return item
    if isinstance(item, bool):
        return rng.choice([int(item), item, not item])
    if isinstance(item, int):
        return rng.choice(
            [float(item) if abs(item) < 2**62 else item, bool(item), item + 1]
        )
    if isinstance(item, float):
        whole = item == int(item) and abs(item) < 2**62
        return rng.choice([int(item) if whole else item, item, -item])
    return rng.choice([item, str(item) + "x", 0])


def compare_cases() -> list[dict[str, Any]]:
    rng = random.Random(707)
    functions = {
        "same": te._same_toml_data,
        "identical": te._identical_toml_data,
        "contains": te._contains_toml_data,
        "merged": te._merged_toml_data,
    }
    cases = []
    for _ in range(1500):
        left = data_value(rng)
        right = perturb(rng, left) if rng.random() < 0.8 else data_value(rng)
        for name, function in functions.items():
            cases.append(
                {
                    "in": {"fn": name, "left": left, "right": right},
                    "out": function(copy.deepcopy(left), copy.deepcopy(right)),
                }
            )
    return cases


def main() -> None:
    data = {
        "parse": parse_cases(),
        "dump": dump_cases(),
        "save": save_cases(),
        "save_ns": save_ns_cases(),
        "intended": intended_cases(),
        "compare": compare_cases(),
        "tomlkit_version": tomlkit.__version__,
    }
    write_vectors("config_toml", data)


main()
