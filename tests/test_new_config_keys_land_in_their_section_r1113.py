"""A key that is new to a config file lands under the last key of its own section.

Upgrading adds keys to an existing ``config.toml``. tomlkit appends a new key at the very end of
the section body. That end holds the blank line and the banner comment of the *next* section, so
the key ended up between the banner and ``[next_section]`` and read like a setting of that
section.

These tests check the written text, not only the parsed values: the new key sits straight after
the last key, and every banner stays attached to its own header. The layouts left to tomlkit
(sub-tables, indented tables, tables of tables, sections without keys) must keep their meaning.
"""

from __future__ import annotations

import re
import tomllib
from pathlib import Path
from typing import Any

import pytest
from tomlkit.container import Container

from ai_intervention_agent.config_manager import ConfigManager
from ai_intervention_agent.config_modules.toml_engine import TomlEngineMixin

REPO_ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = REPO_ROOT / "config.toml.default"

BANNER = (
    "# ──────────────────────────────────────────────\n"
    "# Web UI settings\n"
    "# ──────────────────────────────────────────────\n"
)

#: A file written by an older version: no Bark options, banners between the sections.
OLDER_FILE = (
    "[notification]\n"
    "# Sound volume\n"
    "sound_volume = 80\n"
    "# Bark timeout\n"
    "bark_timeout = 10\n"
    "\n" + BANNER + "[web_ui]\n"
    "# Language\n"
    'language = "auto"\n'
    "\n"
    "# ──────────────────────────────────────────────\n"
    "# Feedback\n"
    "# ──────────────────────────────────────────────\n"
    "[feedback]\n"
    "frontend_countdown = 20\n"
)

HEADER = re.compile(r"^\s*\[\[?[A-Za-z_][A-Za-z0-9_.]*\]\]?\s*$")


class _Engine(TomlEngineMixin):
    _original_content = ""

    @staticmethod
    def _exclude_network_security(config: dict[str, Any]) -> dict[str, Any]:
        return {k: v for k, v in config.items() if k != "network_security"}


def save(original: str, config: dict[str, Any]) -> str:
    engine = _Engine()
    engine._original_content = original
    return engine._save_toml_with_comments(config)


def merged(original: str, **sections: dict[str, Any]) -> dict[str, Any]:
    """The parsed original with ``sections`` laid over it, as the writer receives it."""
    config = tomllib.loads(original)
    for name, values in sections.items():
        config.setdefault(name, {}).update(values)
    return config


def lines_of(text: str) -> list[str]:
    return text.splitlines()


def line_above_each_header(text: str) -> dict[str, str]:
    lines = lines_of(text)
    return {
        line.strip(): lines[index - 1] if index else ""
        for index, line in enumerate(lines)
        if HEADER.match(line)
    }


def is_subsequence(needle: list[str], haystack: list[str]) -> bool:
    remaining = iter(haystack)
    return all(any(item == other for other in remaining) for item in needle)


class TestANewKeyFollowsTheLastKey:
    def test_it_sits_directly_after_the_last_key_of_its_section(self) -> None:
        config = merged(OLDER_FILE, notification={"bark_level": "default"})

        lines = lines_of(save(OLDER_FILE, config))

        assert lines.index('bark_level = "default"') == (
            lines.index("bark_timeout = 10") + 1
        ), "the new key must follow the last key of [notification]"

    def test_several_new_keys_keep_the_order_they_were_given(self) -> None:
        config = merged(
            OLDER_FILE,
            notification={"bark_level": "default", "bark_volume": 5, "bark_ttl": 0},
        )

        lines = lines_of(save(OLDER_FILE, config))

        start = lines.index("bark_timeout = 10")
        assert lines[start + 1 : start + 4] == [
            'bark_level = "default"',
            "bark_volume = 5",
            "bark_ttl = 0",
        ]

    def test_the_banner_stays_directly_above_the_next_header(self) -> None:
        config = merged(OLDER_FILE, notification={"bark_level": "default"})

        text = save(OLDER_FILE, config)

        assert BANNER + "[web_ui]\n" in text, (
            "the three banner lines must still sit right above [web_ui]"
        )
        assert "\n\n" + BANNER in text, "the blank line before the banner must stay"

    def test_no_header_gets_a_key_line_where_a_comment_was(self) -> None:
        config = merged(
            OLDER_FILE,
            notification={"bark_level": "default"},
            web_ui={"theme": "dark"},
            feedback={"resubmit_mode": "escalate"},
        )

        text = save(OLDER_FILE, config)

        assert line_above_each_header(text) == line_above_each_header(OLDER_FILE)

    def test_every_line_of_the_file_survives_in_order(self) -> None:
        config = merged(
            OLDER_FILE,
            notification={"bark_level": "default"},
            web_ui={"theme": "dark"},
        )

        text = save(OLDER_FILE, config)

        assert is_subsequence(lines_of(OLDER_FILE), lines_of(text))

    def test_the_keys_belong_to_the_sections_they_were_written_in(self) -> None:
        config = merged(
            OLDER_FILE,
            notification={"bark_level": "default"},
            web_ui={"theme": "dark"},
        )

        parsed = tomllib.loads(save(OLDER_FILE, config))

        assert parsed["notification"]["bark_level"] == "default"
        assert parsed["web_ui"]["theme"] == "dark"
        assert "bark_level" not in parsed["web_ui"]
        assert "theme" not in parsed["notification"]

    def test_array_and_text_values_are_written_where_a_scalar_would_be(self) -> None:
        config = merged(
            OLDER_FILE,
            notification={"bark_tags": ["a", "b"], "bark_note": "line 1\nline 2"},
        )

        text = save(OLDER_FILE, config)

        lines = lines_of(text)
        start = lines.index("bark_timeout = 10")
        assert lines[start + 1].startswith("bark_tags = ")
        assert tomllib.loads(text)["notification"]["bark_tags"] == ["a", "b"]
        assert tomllib.loads(text)["notification"]["bark_note"] == "line 1\nline 2"


class TestLayoutsWithNothingToMove:
    def test_a_section_that_ends_the_file_gets_the_key_at_the_end(self) -> None:
        config = merged(OLDER_FILE, feedback={"resubmit_mode": "escalate"})

        lines = lines_of(save(OLDER_FILE, config))

        assert lines[-2:] == [
            "frontend_countdown = 20",
            'resubmit_mode = "escalate"',
        ]

    def test_a_header_right_after_the_last_key_gets_the_key_before_it(self) -> None:
        original = "[a]\nk = 1\n[b]\nz = 2\n"

        lines = lines_of(save(original, merged(original, a={"new": 7})))

        assert lines == ["[a]", "k = 1", "new = 7", "[b]", "z = 2"]

    def test_a_banner_right_after_the_last_key_stays_with_the_next_header(
        self,
    ) -> None:
        original = "[a]\nk = 1\n# banner for b\n[b]\nz = 2\n"

        lines = lines_of(save(original, merged(original, a={"new": 7})))

        assert lines == ["[a]", "k = 1", "new = 7", "# banner for b", "[b]", "z = 2"]

    def test_a_file_without_a_final_newline_still_gets_a_valid_key(self) -> None:
        original = "[a]\nk = 1"

        text = save(original, merged(original, a={"new": 7}))

        assert tomllib.loads(text) == {"a": {"k": 1, "new": 7}}

    def test_the_commented_out_keys_below_the_last_key_stay_below_the_new_one(
        self,
    ) -> None:
        original = "[a]\nk = 1\n# old_option = true\n\n[b]\nz = 2\n"

        lines = lines_of(save(original, merged(original, a={"new": 7})))

        assert lines == [
            "[a]",
            "k = 1",
            "new = 7",
            "# old_option = true",
            "",
            "[b]",
            "z = 2",
        ]


class TestASectionWithoutKeys:
    def test_the_key_goes_right_under_the_header(self) -> None:
        original = "[a]\n# option = 1\n\n# banner\n[b]\nz = 2\n"

        lines = lines_of(save(original, merged(original, a={"new": 7})))

        assert lines == [
            "[a]",
            "new = 7",
            "# option = 1",
            "",
            "# banner",
            "[b]",
            "z = 2",
        ]

    def test_an_empty_section_followed_by_a_header_still_gets_the_key(self) -> None:
        original = "[a]\n[b]\nz = 2\n"

        parsed = tomllib.loads(save(original, merged(original, a={"new": 7})))

        assert parsed == {"a": {"new": 7}, "b": {"z": 2}}


class TestLayoutsLeftToTomlkit:
    def test_a_sub_table_without_a_blank_line_gets_one_after_the_new_key(self) -> None:
        original = "[a]\nk = 1\n[a.child]\nc = 2\n"

        lines = lines_of(save(original, merged(original, a={"new": 7})))

        assert lines == ["[a]", "k = 1", "new = 7", "", "[a.child]", "c = 2"]

    def test_a_section_with_a_sub_table_keeps_the_key_in_the_section(self) -> None:
        original = "[a]\nk = 1\n\n[a.child]\nc = 2\n\n# banner\n[b]\nz = 3\n"

        parsed = tomllib.loads(save(original, merged(original, a={"new": 7})))

        assert parsed["a"]["new"] == 7
        assert "new" not in parsed["a"]["child"]
        assert parsed["a"]["child"] == {"c": 2}

    def test_an_indented_section_keeps_its_indent_for_the_new_key(self) -> None:
        original = "  [a]\n  k = 1\n\n# banner\n[b]\nz = 2\n"

        text = save(original, merged(original, a={"new": 7}))

        assert "  new = 7" in lines_of(text)
        assert tomllib.loads(text)["a"] == {"k": 1, "new": 7}

    @pytest.mark.parametrize(
        ("name", "value", "header"),
        [
            ("rows", [{"phase": "review"}, {"phase": ""}], "[[a.rows]]"),
            ("child", {"n": 1}, "[a.child]"),
        ],
    )
    def test_a_table_value_keeps_its_header_and_a_blank_line_above_it(
        self, name: str, value: Any, header: str
    ) -> None:
        original = "[a]\nk = 1\n\n# banner\n[b]\nz = 2\n"

        text = save(original, merged(original, a={name: value}))

        lines = lines_of(text)
        assert lines[lines.index(header) - 1] == "", (
            "the header of a table value must follow a blank line"
        )
        parsed = tomllib.loads(text)
        assert parsed["a"][name] == value
        assert parsed["b"] == {"z": 2}

    def test_a_list_of_tables_and_scalars_in_one_save_all_stay_in_their_section(
        self,
    ) -> None:
        original = "[a]\nk = 1\n\n# banner\n[b]\nz = 2\n"
        rows = [{"phase": "review"}]

        text = save(original, merged(original, a={"new": 7, "rows": rows}))

        parsed = tomllib.loads(text)
        assert parsed["a"] == {"k": 1, "new": 7, "rows": rows}
        assert parsed["b"] == {"z": 2}
        assert lines_of(text)[lines_of(text).index("k = 1") + 1] == "new = 7"

    def test_a_dotted_key_counts_as_the_last_key(self) -> None:
        original = "[a]\nk = 1\nsub.x = 2\n\n# banner\n[b]\nz = 3\n"

        lines = lines_of(save(original, merged(original, a={"new": 7})))

        assert lines[lines.index("sub.x = 2") + 1] == "new = 7"
        assert lines[-3:] == ["# banner", "[b]", "z = 3"]

    def test_without_tomlkits_insert_method_the_key_is_still_written(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.delattr(Container, "_insert_at")
        original = "[a]\nk = 1\n\n# banner\n[b]\nz = 2\n"

        parsed = tomllib.loads(save(original, merged(original, a={"new": 7})))

        assert parsed["a"] == {"k": 1, "new": 7}
        assert parsed["b"] == {"z": 2}

    def test_a_section_made_of_dotted_keys_keeps_its_meaning(self) -> None:
        original = "a.x = 1\na.y = 2\n\n[b]\nz = 3\n"

        parsed = tomllib.loads(save(original, merged(original, a={"new": 7})))

        assert parsed["a"] == {"x": 1, "y": 2, "new": 7}
        assert parsed["b"] == {"z": 3}


class TestARealFileFromAnOlderVersion:
    @staticmethod
    def _older_template(tmp_path: Path) -> Path:
        """The shipped template without the keys added since the last release."""
        newer = (
            "bark_level|bark_volume|bark_sound|bark_call|bark_group|bark_is_archive|"
            "bark_ttl|bark_subtitle|bark_image|bark_markdown|bark_retract|"
            "resubmit_followups|resubmit_mode|prompt_suffix_presets"
        )
        keep = [
            line
            for line in TEMPLATE.read_text(encoding="utf-8").splitlines()
            if not re.match(rf"^({newer})\s*=", line)
        ]
        path = tmp_path / "config.toml"
        path.write_text("\n".join(keep) + "\n", encoding="utf-8")
        return path

    def test_saving_adds_the_missing_keys_without_touching_any_banner(
        self, tmp_path: Path
    ) -> None:
        path = self._older_template(tmp_path)
        before = path.read_text(encoding="utf-8")
        manager = ConfigManager(str(path))

        manager.force_save()

        after = path.read_text(encoding="utf-8")
        assert after != before, "the missing keys should have been written"
        assert line_above_each_header(after) == line_above_each_header(before)
        assert is_subsequence(
            [line for line in lines_of(before) if line.strip()],
            [line for line in lines_of(after) if line.strip()],
        )

    def test_the_bark_keys_end_up_in_the_notification_section(
        self, tmp_path: Path
    ) -> None:
        path = self._older_template(tmp_path)
        manager = ConfigManager(str(path))

        manager.force_save()

        text = path.read_text(encoding="utf-8")
        parsed = tomllib.loads(text)
        assert parsed["notification"]["bark_level"] == "default"
        assert parsed["notification"]["bark_retract"] is False
        assert "bark_level" not in parsed["web_ui"]
        lines = lines_of(text)
        assert lines.index('bark_level = "default"') < lines.index("[web_ui]")
        assert lines.index("[notification]") < lines.index('bark_level = "default"')

    @pytest.mark.parametrize("name", ["feedback", "web_ui", "mdns"])
    def test_a_second_save_changes_nothing(self, tmp_path: Path, name: str) -> None:
        path = self._older_template(tmp_path)
        manager = ConfigManager(str(path))
        manager.force_save()
        first = path.read_text(encoding="utf-8")

        manager.update_section(name, {})
        manager.force_save()

        assert path.read_text(encoding="utf-8") == first
