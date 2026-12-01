"""保存后的 TOML 读回须与改动意图一致。

点号键段、内联表与点号键混排等排版曾让 tomlkit 原地写出错误语义（如 notification 嵌套、
network_security 错位）。``OutOfOrderTableProxy`` 按表更新；``_toml_as_intended`` 写入前核对，
失败则整份重写或放弃写入。

覆盖点号键、network_security、分隔表、内联混排、随机排版与核对辅助函数。
"""

from __future__ import annotations

import copy
import logging
import math
import random
import tomllib
from collections import Counter
from collections.abc import Iterator
from pathlib import Path
from typing import Any
from unittest.mock import patch

import pytest
import tomlkit
from tomlkit.exceptions import TOMLKitError

from ai_intervention_agent.config_manager import ConfigManager
from ai_intervention_agent.config_modules import toml_engine
from ai_intervention_agent.config_modules.toml_engine import (
    TomlEngineMixin,
    _contains_toml_data,
    _merged_toml_data,
    _same_toml_data,
)
from ai_intervention_agent.enhanced_logging import EnhancedLogger

REPO_ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = REPO_ROOT / "config.toml.default"
TOKEN = "0123456789abcdef0123456789abcdef"

Line = tuple[int, str]


class Collect(logging.Handler):
    def __init__(self, seen: list[Line]) -> None:
        super().__init__()
        self.seen = seen

    def emit(self, record: logging.LogRecord) -> None:
        self.seen.append((record.levelno, record.getMessage()))


@pytest.fixture
def lines(monkeypatch: pytest.MonkeyPatch) -> Iterator[list[Line]]:
    """包里每一条日志的 ``(级别, 文本)``，在 ``EnhancedLogger`` 去重之前记下来。"""
    seen: list[Line] = []

    def record(
        self: EnhancedLogger, level: int, message: str, *args: Any, **_kwargs: Any
    ) -> None:
        seen.append((level, EnhancedLogger._render(message, args)))

    monkeypatch.setattr(EnhancedLogger, "log", record)
    package_logger = logging.getLogger("ai_intervention_agent")
    handler = Collect(seen)
    package_logger.addHandler(handler)
    try:
        yield seen
    finally:
        package_logger.removeHandler(handler)


def rebuilt(lines: list[Line]) -> list[str]:
    """改用整份重新生成时记的那条 WARNING。"""
    return [
        text
        for level, text in lines
        if level == logging.WARNING and "重新生成整个文件" in text
    ]


def put(tmp_path: Path, text: str, name: str = "config.toml") -> Path:
    path = tmp_path / name
    path.write_text(text, encoding="utf-8")
    return path


def read(path: Path) -> dict[str, Any]:
    return tomllib.loads(path.read_text(encoding="utf-8"))


def save_notification(manager: ConfigManager, **changes: Any) -> None:
    manager.update_section("notification", changes)
    manager.force_save()


# ---- A. 点号键写的段（通用保存）--------------------------------------------------------------------

DOTTED = (
    "web_ui.port = 18792\n"
    'web_ui.host = "127.0.0.1"\n'
    "notification.sound_volume = 33\n"
    "notification.bark_enabled = false\n"
)


class TestSectionsWrittenWithDottedKeys:
    def test_the_users_values_survive_and_the_new_one_is_written(
        self, tmp_path: Path
    ) -> None:
        path = put(tmp_path, DOTTED)
        manager = ConfigManager(str(path))

        save_notification(manager, retry_count=7)

        saved = read(path)
        assert saved["notification"]["sound_volume"] == 33
        assert saved["notification"]["bark_enabled"] is False
        assert saved["notification"]["retry_count"] == 7
        assert saved["web_ui"]["port"] == 18792
        assert saved["web_ui"]["host"] == "127.0.0.1"
        assert "notification" not in saved["notification"]
        assert "web_ui" not in saved["web_ui"]

    def test_reading_the_file_again_gives_the_same_settings(
        self, tmp_path: Path
    ) -> None:
        path = put(tmp_path, DOTTED)
        save_notification(ConfigManager(str(path)), retry_count=7)

        fresh = ConfigManager(str(path))

        assert fresh.get_section("notification")["sound_volume"] == 33
        assert fresh.get_section("notification")["retry_count"] == 7
        assert fresh.get_section("web_ui")["port"] == 18792

    def test_the_dotted_layout_is_kept_and_nothing_is_rebuilt(
        self, tmp_path: Path, lines: list[Line]
    ) -> None:
        path = put(tmp_path, DOTTED)

        save_notification(ConfigManager(str(path)), retry_count=7)

        text = path.read_text(encoding="utf-8")
        assert "notification.sound_volume = 33" in text
        assert "notification.retry_count = 7" in text
        assert "[notification]" not in text
        assert "[web_ui]" not in text
        assert rebuilt(lines) == []

    def test_one_key_per_section_was_already_fine(self, tmp_path: Path) -> None:
        path = put(tmp_path, "web_ui.port = 18792\nnotification.sound_volume = 33\n")

        save_notification(ConfigManager(str(path)), retry_count=7)

        saved = read(path)
        assert saved["notification"]["sound_volume"] == 33
        assert saved["notification"]["retry_count"] == 7
        assert saved["web_ui"]["port"] == 18792


# ---- B. 点号键写的 network_security -----------------------------------------------------------------

DOTTED_NETWORK = (
    'network_security.bind_interface = "127.0.0.1"\n'
    'network_security.blocked_ips = ["192.168.1.66"]\n'
    "\n"
    "[web_ui]\n"
    "port = 18792\n"
)


class TestNetworkSecurityWrittenWithDottedKeys:
    def test_a_token_update_keeps_the_listen_address_and_the_block_list(
        self, tmp_path: Path
    ) -> None:
        path = put(tmp_path, DOTTED_NETWORK)
        manager = ConfigManager(str(path))

        manager.update_network_security_config({"api_token": TOKEN})

        settings = ConfigManager(str(path)).get_network_security_config()
        assert settings["bind_interface"] == "127.0.0.1"
        assert settings["blocked_ips"] == ["192.168.1.66"]
        assert settings["api_token"] == TOKEN
        assert "network_security" not in read(path)["network_security"]

    def test_setting_the_whole_section_keeps_the_rest_of_the_file(
        self, tmp_path: Path
    ) -> None:
        path = put(tmp_path, DOTTED_NETWORK)
        manager = ConfigManager(str(path))
        wanted = manager.get_network_security_config()
        wanted["blocked_ips"] = ["192.168.1.66", "10.9.9.9"]

        manager.set_network_security_config(wanted)

        settings = ConfigManager(str(path)).get_network_security_config()
        assert settings["bind_interface"] == "127.0.0.1"
        assert settings["blocked_ips"] == ["192.168.1.66", "10.9.9.9"]
        assert read(path)["web_ui"]["port"] == 18792

    def test_the_dotted_layout_is_kept_and_nothing_is_rebuilt(
        self, tmp_path: Path, lines: list[Line]
    ) -> None:
        path = put(tmp_path, DOTTED_NETWORK)

        ConfigManager(str(path)).update_network_security_config({"api_token": TOKEN})

        text = path.read_text(encoding="utf-8")
        assert 'network_security.bind_interface = "127.0.0.1"' in text
        assert "[network_security]" not in text
        assert rebuilt(lines) == []


# ---- C. 被别的表隔开的表 -----------------------------------------------------------------------------

SPLIT = (
    "[notification]\n"
    "sound_volume = 33\n"
    "\n"
    "[feedback]\n"
    "backend_max_wait = 500\n"
    "\n"
    "[notification.extra]\n"
    "note = 1\n"
)


class TestATableSplitByAnotherTable:
    def test_the_sub_table_survives_and_the_headers_keep_their_order(
        self, tmp_path: Path, lines: list[Line]
    ) -> None:
        path = put(tmp_path, SPLIT)

        save_notification(ConfigManager(str(path)), retry_count=7)

        text = path.read_text(encoding="utf-8")
        saved = read(path)
        assert saved["notification"]["extra"] == {"note": 1}
        assert saved["notification"]["sound_volume"] == 33
        assert saved["notification"]["retry_count"] == 7
        assert saved["feedback"]["backend_max_wait"] == 500
        assert (
            text.index("[notification]")
            < text.index("[feedback]")
            < text.index("[notification.extra]")
        )
        assert rebuilt(lines) == []

    def test_dotted_keys_inside_a_table_are_updated_in_place(
        self, tmp_path: Path, lines: list[Line]
    ) -> None:
        path = put(
            tmp_path, "[feedback]\nsub.a = 1\nsub.b = 2\nbackend_max_wait = 500\n"
        )
        manager = ConfigManager(str(path))

        manager.update_section("feedback", {"sub": {"a": 5, "b": 2, "c": 3}})
        manager.force_save()

        saved = read(path)
        assert saved["feedback"]["sub"] == {"a": 5, "b": 2, "c": 3}
        assert saved["feedback"]["backend_max_wait"] == 500
        assert "feedback" not in saved["feedback"]
        assert "[feedback.sub]" not in path.read_text(encoding="utf-8")
        assert rebuilt(lines) == []


# ---- D. 内联表和点号键混用 ---------------------------------------------------------------------------

INLINE_THEN_DOTTED = (
    'web_ui = {port = 18792, host = "127.0.0.1"}\n'
    'network_security.bind_interface = "127.0.0.1"\n'
    'network_security.blocked_ips = ["192.168.1.66"]\n'
    "\n"
    "[notification]\n"
    "sound_volume = 33\n"
)

INLINE_BETWEEN_DOTTED = (
    "notification.retry_count = 4\n"
    'network_security.bind_interface = "127.0.0.1"\n'
    "notification.sound_volume = 33\n"
    'feedback = {resubmit_prompt = "go on", backend_max_wait = 500}\n'
    'network_security.blocked_ips = ["192.168.1.66"]\n'
    "notification.bark_enabled = false\n"
)


def the_edit_in_place_goes_wrong(
    tmp_path: Path, layout: str, section: str, change: dict[str, Any]
) -> bool:
    """tomlkit 版本不同，原地改 ``section`` 是否改变语义须单独断言（不假定某版一定错）。"""
    asked: list[tuple[str, str, dict[str, Any]]] = []

    def record(
        self: TomlEngineMixin, text: str, original: str, updates: dict[str, Any]
    ) -> str:
        asked.append((text, original, updates))
        return text

    manager = ConfigManager(str(put(tmp_path, layout, "probe.toml")))
    manager.update_section(section, change)
    with patch.object(TomlEngineMixin, "_toml_as_intended", record):
        manager.force_save()
    ((text, original, updates),) = asked
    before = TomlEngineMixin._parse_toml(original)
    try:
        after = TomlEngineMixin._parse_toml(text)
    except (ValueError, TOMLKitError):
        return True
    untouched = [key for key in before if key not in updates]
    return not (
        _contains_toml_data(after, updates)
        and all(
            key in after and _same_toml_data(after[key], before[key])
            for key in untouched
        )
    )


class TestAnInlineTableNextToDottedKeys:
    def test_network_security_is_not_pulled_into_the_section_that_was_edited(
        self, tmp_path: Path, lines: list[Line]
    ) -> None:
        change = {"debug": True}
        warnings = int(
            the_edit_in_place_goes_wrong(tmp_path, INLINE_THEN_DOTTED, "web_ui", change)
        )
        path = put(tmp_path, INLINE_THEN_DOTTED)
        manager = ConfigManager(str(path))

        manager.update_section("web_ui", change)
        manager.force_save()

        saved = read(path)
        assert saved["network_security"] == {
            "bind_interface": "127.0.0.1",
            "blocked_ips": ["192.168.1.66"],
        }
        assert "network_security" not in saved["web_ui"]
        assert saved["web_ui"]["debug"] is True
        assert saved["web_ui"]["port"] == 18792
        assert saved["notification"]["sound_volume"] == 33
        settings = ConfigManager(str(path)).get_network_security_config()
        assert settings["bind_interface"] == "127.0.0.1"
        assert settings["blocked_ips"] == ["192.168.1.66"]
        assert len(rebuilt(lines)) == warnings

    def test_every_section_keeps_its_values(
        self, tmp_path: Path, lines: list[Line]
    ) -> None:
        change = {"backend_max_wait": 700}
        warnings = int(
            the_edit_in_place_goes_wrong(
                tmp_path, INLINE_BETWEEN_DOTTED, "feedback", change
            )
        )
        path = put(tmp_path, INLINE_BETWEEN_DOTTED)
        manager = ConfigManager(str(path))

        manager.update_section("feedback", change)
        manager.force_save()

        saved = read(path)
        assert saved["notification"]["retry_count"] == 4
        assert saved["notification"]["sound_volume"] == 33
        assert saved["notification"]["bark_enabled"] is False
        assert saved["feedback"]["resubmit_prompt"] == "go on"
        assert saved["feedback"]["backend_max_wait"] == 700
        assert saved["network_security"] == {
            "bind_interface": "127.0.0.1",
            "blocked_ips": ["192.168.1.66"],
        }
        assert len(rebuilt(lines)) == warnings

    def test_the_next_save_does_not_warn_again(
        self, tmp_path: Path, lines: list[Line]
    ) -> None:
        warnings = int(
            the_edit_in_place_goes_wrong(
                tmp_path, INLINE_THEN_DOTTED, "web_ui", {"debug": True}
            )
        )
        path = put(tmp_path, INLINE_THEN_DOTTED)
        manager = ConfigManager(str(path))
        manager.update_section("web_ui", {"debug": True})
        manager.force_save()
        assert len(rebuilt(lines)) == warnings

        manager.update_section("web_ui", {"debug": False})
        manager.force_save()

        assert len(rebuilt(lines)) == warnings
        assert read(path)["web_ui"]["debug"] is False

    @pytest.mark.parametrize(
        ("layout", "section", "change"),
        [
            (INLINE_THEN_DOTTED, "web_ui", {"debug": True}),
            (INLINE_BETWEEN_DOTTED, "feedback", {"backend_max_wait": 700}),
        ],
        ids=["inline-then-dotted", "inline-between-dotted"],
    )
    def test_the_rebuilt_file_says_what_it_should_whichever_tomlkit_is_installed(
        self,
        tmp_path: Path,
        lines: list[Line],
        layout: str,
        section: str,
        change: dict[str, Any],
    ) -> None:
        """核对失败时重新生成的文件语义须正确（强制走重新生成路径）。"""
        before = tomllib.loads(layout)
        path = put(tmp_path, layout)
        manager = ConfigManager(str(path))
        manager.update_section(section, change)

        with patch.object(toml_engine, "_contains_toml_data", return_value=False):
            manager.force_save()

        (warning,) = rebuilt(lines)
        assert "设置不变" in warning
        assert "注释和排版不再保留" in warning
        saved = read(path)
        assert saved["network_security"] == before["network_security"]
        assert "network_security" not in saved[section]
        assert _contains_toml_data(saved[section], {**before[section], **change})
        for name in before:
            if name not in (section, "network_security"):
                assert _contains_toml_data(saved[name], before[name]), name
        settings = ConfigManager(str(path)).get_network_security_config()
        assert settings["bind_interface"] == "127.0.0.1"
        assert settings["blocked_ips"] == ["192.168.1.66"]


# ---- E. 对照：普通文件不受影响 -----------------------------------------------------------------------

COMMENTED = """\
# my settings
[notification]
# how loud
sound_volume = 33  # percent
bark_enabled = false

# the web page
[web_ui]
port = 18792
"""


def comment_lines(text: str) -> set[str]:
    """整行都是注释的那些行（数组里跟在元素后面的注释，数组被整个改写时本来就不保留）。"""
    return {line.strip() for line in text.splitlines() if line.strip().startswith("#")}


class TestOrdinaryFilesKeepTheirComments:
    def test_a_table_file_with_comments(
        self, tmp_path: Path, lines: list[Line]
    ) -> None:
        path = put(tmp_path, COMMENTED)

        save_notification(ConfigManager(str(path)), retry_count=7)

        text = path.read_text(encoding="utf-8")
        for comment in ("# my settings", "# how loud", "# percent", "# the web page"):
            assert comment in text
        assert read(path)["notification"]["retry_count"] == 7
        assert rebuilt(lines) == []

    def test_the_shipped_template(self, tmp_path: Path, lines: list[Line]) -> None:
        path = put(tmp_path, TEMPLATE.read_text(encoding="utf-8"))
        before = comment_lines(path.read_text(encoding="utf-8"))

        save_notification(ConfigManager(str(path)), sound_volume=41)

        text = path.read_text(encoding="utf-8")
        assert read(path)["notification"]["sound_volume"] == 41
        assert before <= comment_lines(text)
        assert rebuilt(lines) == []

    def test_a_token_update_on_the_shipped_template(
        self, tmp_path: Path, lines: list[Line]
    ) -> None:
        path = put(tmp_path, TEMPLATE.read_text(encoding="utf-8"))
        before = comment_lines(path.read_text(encoding="utf-8"))

        ConfigManager(str(path)).update_network_security_config({"api_token": TOKEN})

        assert read(path)["network_security"]["api_token"] == TOKEN
        assert before <= comment_lines(path.read_text(encoding="utf-8"))
        assert rebuilt(lines) == []


# ---- F. 重新生成的也读不回来 -------------------------------------------------------------------------


class _Engine(TomlEngineMixin):
    _original_content: str | None = ""

    @staticmethod
    def _exclude_network_security(config: dict[str, Any]) -> dict[str, Any]:
        return {k: v for k, v in config.items() if k != "network_security"}


class TestWhenTheRebuiltFileCannotBeReadBackEither:
    def test_nothing_is_written(self, tmp_path: Path) -> None:
        path = put(tmp_path, INLINE_THEN_DOTTED)
        manager = ConfigManager(str(path))
        before = path.read_bytes()
        manager.update_section("web_ui", {"debug": True})

        with (
            patch.object(toml_engine, "_same_toml_data", return_value=False),
            pytest.raises(ValueError, match="放弃写入"),
        ):
            manager.force_save()

        assert path.read_bytes() == before

    def test_the_engine_raises_instead_of_returning_a_wrong_file(self) -> None:
        engine = _Engine()
        engine._original_content = INLINE_THEN_DOTTED

        with (
            patch.object(toml_engine, "_same_toml_data", return_value=False),
            pytest.raises(ValueError, match="放弃写入"),
        ):
            engine._save_toml_with_comments({"web_ui": {"port": 18792, "debug": True}})


class TestWhenWhatWasWrittenDoesNotParse:
    def test_the_file_is_rebuilt_and_the_warning_says_why(
        self, lines: list[Line]
    ) -> None:
        """写出文本无法解析时须直接重新生成。"""
        engine = _Engine()
        engine._original_content = INLINE_THEN_DOTTED

        text = engine._toml_as_intended(
            "web_ui = = nope", INLINE_THEN_DOTTED, {"web_ui": {"debug": True}}
        )

        saved = tomllib.loads(text)
        assert saved["web_ui"] == {"port": 18792, "host": "127.0.0.1", "debug": True}
        assert saved["network_security"] == {
            "bind_interface": "127.0.0.1",
            "blocked_ips": ["192.168.1.66"],
        }
        assert saved["notification"] == {"sound_volume": 33}
        (warning,) = rebuilt(lines)
        assert "解析失败" in warning


# ---- G. 核对用的小函数 -------------------------------------------------------------------------------


class TestTheComparisonHelpers:
    def test_same_ignores_the_order_of_keys(self) -> None:
        assert _same_toml_data({"a": 1, "b": 2}, {"b": 2, "a": 1})

    def test_same_sees_a_missing_or_extra_key(self) -> None:
        assert not _same_toml_data({"a": 1}, {"a": 1, "b": 2})
        assert not _same_toml_data({"a": 1, "b": 2}, {"a": 1})

    def test_same_treats_a_tuple_as_a_list_but_keeps_the_order(self) -> None:
        assert _same_toml_data(("a", "b"), ["a", "b"])
        assert not _same_toml_data(["a", "b"], ["b", "a"])
        assert not _same_toml_data(["a"], ["a", "b"])

    def test_same_does_not_mix_a_bool_with_an_integer(self) -> None:
        assert not _same_toml_data(True, 1)
        assert not _same_toml_data(0, False)
        assert _same_toml_data(True, True)

    def test_same_treats_nan_as_nan(self) -> None:
        assert _same_toml_data({"x": math.nan}, {"x": math.nan})
        assert not _same_toml_data(math.nan, 1.0)

    def test_same_looks_inside_nested_values(self) -> None:
        assert _same_toml_data({"a": [{"b": (1, 2)}]}, {"a": [{"b": [1, 2]}]})
        assert not _same_toml_data({"a": [{"b": 1}]}, {"a": [{"b": 2}]})

    def test_contains_ignores_extra_keys_in_the_whole(self) -> None:
        assert _contains_toml_data({"a": 1, "b": {"c": 2, "d": 3}}, {"b": {"c": 2}})

    def test_contains_needs_every_key_of_the_part(self) -> None:
        assert not _contains_toml_data({"a": 1}, {"a": 1, "b": 2})
        assert not _contains_toml_data({"a": {"c": 1}}, {"a": {"c": 1, "d": 2}})

    def test_contains_compares_values_that_are_not_tables_exactly(self) -> None:
        assert not _contains_toml_data({"a": [1, 2, 3]}, {"a": [1, 2]})
        assert not _contains_toml_data({"a": 1}, {"a": {"b": 1}})
        assert not _contains_toml_data({"a": {"b": 1}}, {"a": 1})

    def test_merged_merges_tables_and_replaces_everything_else(self) -> None:
        original = {"a": {"x": 1, "y": 2}, "b": [1, 2], "c": "text", "keep": 9}
        update = {"a": {"y": 5, "z": 6}, "b": [3], "c": {"now": "a table"}}

        assert _merged_toml_data(original, update) == {
            "a": {"x": 1, "y": 5, "z": 6},
            "b": [3],
            "c": {"now": "a table"},
            "keep": 9,
        }

    def test_merged_does_not_change_its_arguments(self) -> None:
        original = {"a": {"x": 1}}
        update = {"a": {"y": 2}}

        _merged_toml_data(original, update)

        assert original == {"a": {"x": 1}}
        assert update == {"a": {"y": 2}}


# ---- H. 随机排版 -------------------------------------------------------------------------------------

SECTIONS: dict[str, dict[str, Any]] = {
    "web_ui": {"port": 18792, "host": "127.0.0.1", "debug": True},
    "notification": {
        "sound_volume": 33,
        "retry_count": 4,
        "bark_enabled": False,
        "bark_url": "https://bark.example",
    },
    "feedback": {
        "backend_max_wait": 500,
        "resubmit_prompt": "go on",
        "skill_dirs": ["auto", "/tmp/skills"],
    },
    "mdns": {"enabled": False, "hostname": "box.local"},
}
NETWORK = {
    "bind_interface": "127.0.0.1",
    "allowed_networks": ["127.0.0.0/8", "192.168.1.0/24"],
    "blocked_ips": ["192.168.1.66"],
}
NEW_VALUES: dict[str, Any] = {
    "port": 18793,
    "host": "0.0.0.0",
    "debug": False,
    "sound_volume": 55,
    "retry_count": 9,
    "bark_enabled": True,
    "bark_url": "https://other.example",
    "backend_max_wait": 700,
    "resubmit_prompt": "again",
    "skill_dirs": ["auto"],
    "enabled": True,
    "hostname": "other.local",
}
STYLES = ["table", "table", "dotted", "inline", "split"]
LAYOUTS = 200


def value_text(value: Any) -> str:
    return tomlkit.item(value).as_string()


def render(rng: random.Random) -> tuple[str, dict[str, str]]:
    """一份随机排版的配置文件：每一段随机选一种写法，根部的行和表块的先后也随机。"""
    styles: dict[str, str] = {}
    root: list[str] = []
    blocks: list[str] = []
    sub_tables: list[str] = []
    for name, values in {**SECTIONS, "network_security": NETWORK}.items():
        style = rng.choice(STYLES)
        styles[name] = style
        items = list(values.items())
        rng.shuffle(items)
        if style == "dotted":
            root += [f"{name}.{k} = {value_text(v)}" for k, v in items]
        elif style == "inline":
            body = ", ".join(f"{k} = {value_text(v)}" for k, v in items)
            root.append(f"{name} = {{{body}}}")
        else:
            body_lines = [f"[{name}]"]
            for k, v in items:
                if rng.random() < 0.3:
                    body_lines.append(f"# about {k}")
                body_lines.append(f"{k} = {value_text(v)}")
            blocks.append("\n".join(body_lines))
            if style == "split":
                sub_tables.append(f"[{name}.extra]\nnote = 1")
    rng.shuffle(root)
    rng.shuffle(blocks)
    parts = ["\n".join(root)] if root else []
    return "\n\n".join(parts + blocks + sub_tables) + "\n", styles


class TestRandomLayouts:
    def test_both_writers_keep_the_meaning_of_every_layout(
        self, tmp_path: Path, lines: list[Line]
    ) -> None:
        tallies: Counter[str] = Counter()
        problems: list[str] = []

        for seed in range(LAYOUTS):
            rng = random.Random(seed)
            text, styles = render(rng)
            try:
                truth = tomllib.loads(text)
                if truth != tomlkit.parse(text).unwrap():
                    raise ValueError("the two parsers disagree")
            except ValueError as error:  # 排版生成器本身出了问题，不是被测代码的事
                problems.append(
                    f"seed {seed}: the generated file is not valid: {error}"
                )
                continue
            path = put(tmp_path, text, f"layout{seed}.toml")
            manager = ConfigManager(str(path))

            want = copy.deepcopy(SECTIONS)
            for name, style in styles.items():
                if style == "split":
                    want.setdefault(name, {})["extra"] = {"note": 1}
            for name in SECTIONS:
                key = rng.choice(list(SECTIONS[name]))
                manager.update_section(name, {key: NEW_VALUES[key]})
                want[name][key] = NEW_VALUES[key]

            warned = len(rebuilt(lines))
            manager.force_save()
            tallies["rebuilt" if len(rebuilt(lines)) > warned else "in place"] += 1
            saved = read(path)
            for name, values in want.items():
                if name == "network_security":
                    continue
                section = saved.get(name, {})
                if name in section:
                    problems.append(f"seed {seed}: {name} is nested inside itself")
                for key, value in values.items():
                    if section.get(key) != value:
                        problems.append(
                            f"seed {seed}: {name}.{key} is {section.get(key)!r}, "
                            f"want {value!r} ({styles})"
                        )
            expected_network = (
                {**NETWORK, "extra": {"note": 1}}
                if (styles["network_security"] == "split")
                else NETWORK
            )
            if saved.get("network_security") != expected_network:
                problems.append(
                    f"seed {seed}: network_security became {saved.get('network_security')!r}"
                )

            manager.update_network_security_config(
                {"api_token": TOKEN, "blocked_ips": ["192.168.1.66", "10.9.9.9"]}
            )
            after_network = read(path)
            for name in want:
                if name != "network_security" and after_network.get(name) != saved.get(
                    name
                ):
                    problems.append(
                        f"seed {seed}: the network_security save changed {name}"
                    )
            settings = ConfigManager(str(path)).get_network_security_config()
            if (
                settings["bind_interface"] != "127.0.0.1"
                or settings["blocked_ips"] != ["192.168.1.66", "10.9.9.9"]
                or settings["api_token"] != TOKEN
            ):
                problems.append(
                    f"seed {seed}: reloaded network settings are {settings!r}"
                )

        assert problems[:5] == []
        # 须覆盖原地改与重新生成两条路径（取决于 tomlkit 对混排的处理）
        # 0.15 可能从不走重新生成，不能因此算失败
        assert tallies["in place"] >= 100, tallies
        if the_edit_in_place_goes_wrong(
            tmp_path, INLINE_THEN_DOTTED, "web_ui", {"debug": True}
        ):
            assert tallies["rebuilt"] >= 30, tallies
