"""Record vectors for `tests/test_push_title_language_r830.py`: the exact inputs of its tables.

The tests of that file take their inputs from `parametrize` tables and from a few cases that
they write out. This recorder imports the file, reads the tables from the marks of the test
functions, runs the same inputs on the Python code and writes the inputs with the results. The
Rust replay is `crates/ai-intervention-agent/tests/vectors_gap_notify_title.rs`.

What the vector holds:

- `posix`: `detect_system_lang` on Linux for the two tables of environment variables.
- `macos`: `detect_system_lang` on macOS for every home directory of the tests: a property list
  (as hex), a missing file, a directory in its place, no home directory at all.
- `windows`: the language ids of the table, and the fall-backs to the variables.
- `resolve`: `resolve_lang` for every configured value against every system answer.
- `mcp`: the push that the MCP tool builds (title, message, channels, source) for a language
  setting and a system language.
- `launcher`: the rows of the deprecated launcher, which run the real function.
- `button`: the title and body that the Test Bark button sends for an `Accept-Language`.
- `messages`: the three texts of the table in each language, and the constants of the test.

Run from the repository root:

    PYTHONPATH=src:. python tools/golden/vectors/gap_notify_title.py
"""

from __future__ import annotations

import asyncio
import plistlib
import shutil
import sys
import tempfile
from pathlib import Path
from typing import Any
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).resolve().parents[3]))

from _util import isolate_config, write_vectors

isolate_config()

import pytest  # noqa: E402

import tests.test_push_title_language_r830 as t  # noqa: E402
from ai_intervention_agent import i18n  # noqa: E402
from ai_intervention_agent.server_config import WebUIConfig  # noqa: E402

PREFERENCES = ("Library", "Preferences", ".GlobalPreferences.plist")


def marks(function: Any) -> list[Any]:
    return [m for m in getattr(function, "pytestmark", []) if m.name == "parametrize"]


def rows(function: Any) -> list[dict[str, Any]]:
    """The rows of the `parametrize` marks of a test, one dictionary of arguments for each."""
    out: list[dict[str, Any]] = [{}]
    for mark in marks(function):
        raw = mark.args[0]
        names = (
            [n.strip() for n in raw.split(",")] if isinstance(raw, str) else list(raw)
        )
        grown = []
        for base in out:
            for value in mark.args[1]:
                values = (value,) if len(names) == 1 else tuple(value)
                grown.append({**base, **dict(zip(names, values, strict=True))})
        out = grown
    assert out != [{}], function
    return out


def test_function(cls: type, name: str) -> Any:
    return getattr(cls, name)


data: dict[str, Any] = {}

# --- Linux: the two tables of the variables.

posix = []
for name in (
    "test_the_first_language_the_page_can_speak_is_taken",
    "test_no_language_is_not_a_guess",
):
    function = test_function(t.TestSystemLanguageFromPosixVariables, name)
    for row in rows(function):
        out = t._detect(environ=row["environ"])
        assert out == row.get("expected"), row
        posix.append({"environ": row["environ"], "out": out})
data["posix"] = posix

# --- macOS: a home directory for each case.


def hex_of(path: Path) -> str:
    return path.read_bytes().hex()


def mac_case(
    home: str | dict[str, str],
    environ: dict[str, str],
    out: str | None,
    platform: str = "darwin",
) -> dict[str, Any]:
    return {"platform": platform, "home": home, "environ": environ, "out": out}


def with_home(
    build: Any, environ: dict[str, str], platform: str = "darwin"
) -> dict[str, Any]:
    """Make a temporary home, let `build` put the preferences in it, and run the detection."""
    home = Path(tempfile.mkdtemp(prefix="aiia-r830-home-"))
    try:
        state = build(home)
        out = t._detect(platform=platform, environ=environ, home=home)
        return mac_case(state, environ, out, platform)
    finally:
        shutil.rmtree(home, ignore_errors=True)


def plist_of(
    languages: Any, expected: str | None, environ: dict[str, str]
) -> dict[str, Any]:
    def build(home: Path) -> dict[str, str]:
        t._write_prefs(home, languages)
        return {"file": hex_of(home.joinpath(*PREFERENCES))}

    case = with_home(build, environ)
    assert case["out"] == expected, (languages, environ, case["out"], expected)
    return case


def raw_of(raw: bytes, expected: str | None, environ: dict[str, str]) -> dict[str, Any]:
    def build(home: Path) -> dict[str, str]:
        t._write_prefs(home, None, raw=raw)
        return {"file": hex_of(home.joinpath(*PREFERENCES))}

    case = with_home(build, environ)
    assert case["out"] == expected
    return case


macos: list[dict[str, Any]] = []
macos.append(plist_of(["zh-Hans-CN", "en-US"], "zh-CN", {"LANG": "en_US.UTF-8"}))
macos.append(plist_of(["zh-Hans-CN"], "zh-CN", {"LANG": "C.UTF-8"}))
for row in rows(
    test_function(
        t.TestSystemLanguageOnMacOS,
        "test_the_list_is_read_like_an_application_reads_it",
    )
):
    macos.append(plist_of(row["languages"], row["expected"], {}))
for row in rows(
    test_function(
        t.TestSystemLanguageOnMacOS, "test_an_unusable_list_falls_back_to_the_variables"
    )
):
    macos.append(plist_of(row["languages"], "zh-TW", {"LANG": "zh_TW.UTF-8"}))
for row in rows(
    test_function(
        t.TestSystemLanguageOnMacOS,
        "test_a_file_that_is_not_a_plist_falls_back_and_does_not_raise",
    )
):
    macos.append(raw_of(row["raw"], "zh-CN", {"LANG": "zh_CN.UTF-8"}))


def a_list_that_is_no_dictionary(home: Path) -> dict[str, str]:
    folder = home / "Library" / "Preferences"
    folder.mkdir(parents=True)
    target = folder / ".GlobalPreferences.plist"
    target.write_bytes(plistlib.dumps(["zh-Hans-CN"], fmt=plistlib.FMT_XML))
    return {"file": hex_of(target)}


case = with_home(a_list_that_is_no_dictionary, {"LANG": "zh_TW.UTF-8"})
assert case["out"] == "zh-TW"
macos.append(case)

case = with_home(lambda home: "missing", {"LANG": "zh_CN"})
assert case["out"] == "zh-CN"
macos.append(case)


def a_directory_in_its_place(home: Path) -> str:
    home.joinpath(*PREFERENCES).mkdir(parents=True)
    return "directory"


case = with_home(a_directory_in_its_place, {"LANG": "zh_TW"})
assert case["out"] == "zh-TW"
macos.append(case)


def no_home() -> Path:
    raise RuntimeError("Could not determine home directory.")


with patch.object(Path, "home", no_home):
    with_variables = i18n.detect_system_lang(
        platform="darwin", environ={"LANG": "zh_TW"}
    )
    without = i18n.detect_system_lang(platform="darwin", environ={})
assert (with_variables, without) == ("zh-TW", None)
macos.append(mac_case("none", {"LANG": "zh_TW"}, with_variables))
macos.append(mac_case("none", {}, without))


def prefs_of_a_chinese_mac(home: Path) -> dict[str, str]:
    t._write_prefs(home, ["zh-Hans-CN"])
    return {"file": hex_of(home.joinpath(*PREFERENCES))}


for environ, expected in (({"LANG": "en_US"}, "en"), ({}, None)):
    case = with_home(prefs_of_a_chinese_mac, environ, platform="linux")
    assert case["out"] == expected
    macos.append(case)
case = with_home(lambda home: "missing", {}, platform="darwin")
assert case["out"] is None
macos.append(case)
data["macos"] = macos

# --- Windows.

windows = []
for row in rows(
    test_function(t.TestSystemLanguageOnWindows, "test_the_language_id_is_mapped")
):
    with patch.object(i18n, "_windows_ui_langid", lambda langid=row["langid"]: langid):
        out = t._detect(platform="win32")
    assert out == row["expected"], row
    windows.append({"langid": row["langid"], "environ": {}, "out": out})
# A language the page cannot speak, then one that cannot be read: the variables decide.
for langid, environ, expected in (
    (0x0411, {"LANG": "zh_CN"}, "zh-CN"),
    (None, {"LANG": "zh_TW"}, "zh-TW"),
    (None, {}, None),
):
    with patch.object(i18n, "_windows_ui_langid", lambda langid=langid: langid):
        out = t._detect(platform="win32", environ=environ)
    assert out == expected
    windows.append({"langid": langid, "environ": environ, "out": out})
data["windows"] = windows

# --- resolve_lang.

resolve = []
for name in (
    "test_an_explicit_language_is_used_and_the_system_is_not_asked",
    "test_auto_follows_the_system",
    "test_auto_without_a_system_language_is_english",
):
    function = test_function(t.TestResolveLang, name)
    for row in rows(function):
        system = row.get("system")
        asked = []

        def fake(
            _asked: list[bool] = asked, _system: Any = system, **_kwargs: Any
        ) -> str | None:
            _asked.append(True)
            return _system

        with patch.object(i18n, "detect_system_lang", fake):
            out = i18n.resolve_lang(row["configured"])
        resolve.append(
            {
                "configured": row["configured"],
                "system": system,
                "asked": bool(asked),
                "out": out,
            }
        )
data["resolve"] = resolve

# --- The push of the MCP tool.


def mcp_push(language: str, system: str | None) -> dict[str, Any]:
    with pytest.MonkeyPatch.context() as patcher:
        patcher.setattr(i18n, "detect_system_lang", lambda **_kw: system)
        harness = t._Harness(
            patcher, WebUIConfig(host="127.0.0.1", port=18998, language=language)
        )

        async def go() -> None:
            await harness.call()

        asyncio.run(go())
        harness.notifier.send_notification.assert_called_once()
        kwargs = harness.notifier.send_notification.call_args.kwargs
        return {
            "language": language,
            "system": system,
            "title": kwargs["title"],
            "message": kwargs["message"],
            "types": [kind.name for kind in kwargs["types"]],
            "skip_unavailable": kwargs["skip_unavailable"],
            "source": kwargs["metadata"]["source"],
        }


mcp = []
for row in rows(
    test_function(
        t.TestTheTitleOfThePushForTheMcpTool,
        "test_a_chosen_language_is_the_language_of_the_title",
    )
):
    language = row["language"]
    other = "zh-CN" if language != "zh-CN" else "en"
    case = mcp_push(language, other)
    assert case["title"] == t.TITLES[language]
    mcp.append(case)
for row in rows(
    test_function(t.TestTheTitleOfThePushForTheMcpTool, "test_auto_follows_the_system")
):
    case = mcp_push("auto", row["system"])
    assert case["title"] == t.TITLES[row["system"]]
    mcp.append(case)
case = mcp_push("auto", None)
assert case["title"] == t.TITLES["en"]
mcp.append(case)
case = mcp_push("en", "zh-TW")
assert (case["message"], case["types"], case["skip_unavailable"], case["source"]) == (
    "hello",
    ["SYSTEM", "SOUND", "BARK"],
    True,
    "interactive_feedback",
)
mcp.append(case)
data["mcp"] = mcp

# --- The deprecated launcher: run the real test body for each row.

launcher = []
function = test_function(
    t.TestTheTitleOfThePushForTheDeprecatedLauncher, "test_it_uses_the_same_title"
)
for row in rows(function):
    with pytest.MonkeyPatch.context() as patcher:
        t.TestTheTitleOfThePushForTheDeprecatedLauncher().test_it_uses_the_same_title(
            patcher, row["language"], row["system"], row["expected"]
        )
    launcher.append(
        {
            "language": row["language"],
            "system": row["system"],
            "title": t.TITLES[row["expected"]],
        }
    )
data["launcher"] = launcher

# --- The Test Bark button.

from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402

ui = WebFeedbackUI(prompt="push title", task_id="rt-r830", port=19130)
ui.app.config["TESTING"] = True
ui.limiter.enabled = False
client = ui.app.test_client()
button = []
function = test_function(
    t.TestTheTestBarkButton, "test_the_test_push_is_in_the_language_of_the_page"
)
for row in rows(function):
    stand_in = t.FakeBark()
    try:
        sent = t.TestTheTestBarkButton()._push(client, stand_in, row["accept_language"])
    finally:
        stand_in.close()
    assert sent["title"] == t.TEST_TITLES[row["language"]]
    assert sent["body"] == t.TEST_BODIES[row["language"]]
    button.append(
        {
            "accept_language": row["accept_language"],
            "title": sent["title"],
            "body": sent["body"],
            "device_key": sent["device_key"],
        }
    )
data["button"] = button

# --- The table of messages.

keys = list(t.TestTheMessageTable.KEYS)
messages = []
for language in i18n.SUPPORTED_LANGS:
    for key in keys:
        text = i18n._MESSAGES[language].get(key)
        assert text, (language, key)
        messages.append(
            {
                "language": language,
                "key": key,
                "text": text,
                "out": i18n.get_locale_message(key, language),
            }
        )
data["messages"] = messages
data["constants"] = {
    "supported": list(i18n.SUPPORTED_LANGS),
    "default": i18n.DEFAULT_LANG,
    "titles": t.TITLES,
    "test_titles": t.TEST_TITLES,
    "test_bodies": t.TEST_BODIES,
    "keys": keys,
}

write_vectors("gap_notify_title", data)
