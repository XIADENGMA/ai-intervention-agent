"""``check_i18n_duplicate_values.py`` 的测试：报告重复值、尊重白名单、``--strict`` 的退出码。

前几组用最小 locale 样本测逻辑。最后一组检查仓库自带的 locale 文件：
白名单正好等于仓库里重复的值，门禁日志里没有 WARN。
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

# pytest 发现时 ROOT 尚未入 sys.path，必须在 sys.path 调整后 import。
import scripts.check_i18n_duplicate_values as check
from scripts.check_i18n_duplicate_values import (
    MIN_LEN,
    detect_duplicates,
    main,
)


def _locale_dir(tmp_path: Path, files: dict[str, dict[str, object]]) -> Path:
    """在 ``tmp_path`` 下建一个 locale 目录，每个文件名对应一份 JSON。"""
    locale_dir = tmp_path / "locales"
    locale_dir.mkdir()
    for name, data in files.items():
        (locale_dir / name).write_text(json.dumps(data), encoding="utf-8")
    return locale_dir


class TestDetectCore:
    def test_detects_duplicate_above_threshold(self, tmp_path: Path) -> None:
        locale_dir = tmp_path / "locales"
        locale_dir.mkdir()
        en = {
            "ui": {"foo": "Hello duplicate", "bar": "Hello duplicate"},
            "x": {"short": "OK"},
        }
        (locale_dir / "en.json").write_text(json.dumps(en), encoding="utf-8")
        reports = detect_duplicates(locale_dir, "Test")
        assert len(reports) == 1, reports
        _tag, value, paths = reports[0]
        assert value == "Hello duplicate"
        assert {p for p, _ in paths} == {"ui.foo", "ui.bar"}

    def test_short_values_excluded(self, tmp_path: Path) -> None:
        locale_dir = tmp_path / "locales"
        locale_dir.mkdir()
        # 长度 < MIN_LEN 的值必须被忽略（避免 "OK" / "Close" 刷屏）
        short = "x" * (MIN_LEN - 1)
        (locale_dir / "en.json").write_text(
            json.dumps({"a": {"one": short, "two": short}}),
            encoding="utf-8",
        )
        reports = detect_duplicates(locale_dir, "T")
        assert reports == []

    def test_a_value_of_exactly_min_len_is_checked(self, tmp_path: Path) -> None:
        value = "x" * MIN_LEN
        locale_dir = _locale_dir(
            tmp_path, {"en.json": {"a": {"one": value, "two": value}}}
        )
        assert [v for _tag, v, _paths in detect_duplicates(locale_dir, "T")] == [value]

    def test_singleton_values_ignored(self, tmp_path: Path) -> None:
        locale_dir = tmp_path / "locales"
        locale_dir.mkdir()
        (locale_dir / "en.json").write_text(
            json.dumps({"a": {"one": "A unique string value"}}),
            encoding="utf-8",
        )
        reports = detect_duplicates(locale_dir, "T")
        assert reports == []

    def test_a_value_in_two_locale_files_is_not_a_duplicate(
        self, tmp_path: Path
    ) -> None:
        # 每个语言文件单独判定：en 和 zh-CN 各写一次同一个值不算重复。
        locale_dir = _locale_dir(
            tmp_path,
            {
                "en.json": {"a": {"one": "Shared label"}},
                "zh-CN.json": {"a": {"one": "Shared label"}},
            },
        )
        assert detect_duplicates(locale_dir, "T") == []

    def test_allowlist_suppresses_warning(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        locale_dir = tmp_path / "locales"
        locale_dir.mkdir()
        (locale_dir / "en.json").write_text(
            json.dumps({"a": {"one": "Allowed repeat", "two": "Allowed repeat"}}),
            encoding="utf-8",
        )
        # 注入白名单
        monkeypatch.setattr(check, "ALLOWLIST_VALUES", frozenset({"Allowed repeat"}))
        reports = check.detect_duplicates(locale_dir, "T")
        assert reports == []

    def test_missing_directory_returns_empty(self, tmp_path: Path) -> None:
        # 目录不存在时应静默返回 []（而不是抛异常）
        missing = tmp_path / "does-not-exist"
        reports = detect_duplicates(missing, "T")
        assert reports == []


class TestMainExitCode:
    @staticmethod
    def _duplicate_in(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
        locale_dir = _locale_dir(
            tmp_path, {"en.json": {"a": {"one": "Same label", "two": "Same label"}}}
        )
        monkeypatch.setattr(check, "LOCALE_DIRS", ((locale_dir, "T"),))

    def test_default_mode_reports_and_still_returns_0(
        self,
        tmp_path: Path,
        monkeypatch: pytest.MonkeyPatch,
        capsys: pytest.CaptureFixture[str],
    ) -> None:
        """默认模式：发现重复时打印 WARN，退出码仍是 0（warn 级）。"""
        self._duplicate_in(tmp_path, monkeypatch)
        assert main([]) == 0
        out = capsys.readouterr().out
        assert "WARN [T] en.json duplicate value:" in out
        assert "value = 'Same label'" in out
        assert "1 duplicate value group(s) found" in out
        assert "--strict" not in out

    def test_strict_mode_returns_1_on_a_duplicate(
        self,
        tmp_path: Path,
        monkeypatch: pytest.MonkeyPatch,
        capsys: pytest.CaptureFixture[str],
    ) -> None:
        """``--strict``：发现重复时退出码为 1，并说明原因。"""
        self._duplicate_in(tmp_path, monkeypatch)
        assert main(["--strict"]) == 1
        assert "(--strict set: exiting non-zero)" in capsys.readouterr().out

    def test_strict_mode_returns_0_when_nothing_repeats(
        self,
        tmp_path: Path,
        monkeypatch: pytest.MonkeyPatch,
        capsys: pytest.CaptureFixture[str],
    ) -> None:
        locale_dir = _locale_dir(
            tmp_path, {"en.json": {"a": {"one": "A unique label"}}}
        )
        monkeypatch.setattr(check, "LOCALE_DIRS", ((locale_dir, "T"),))
        assert main(["--strict"]) == 0
        assert capsys.readouterr().out == (
            "OK: no duplicate locale values above threshold\n"
        )


def _repeated_values() -> set[str]:
    """仓库 locale 文件里重复出现的值，不看白名单。"""
    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(check, "ALLOWLIST_VALUES", frozenset())
        return {
            value
            for directory, label in check.LOCALE_DIRS
            for _tag, value, _paths in detect_duplicates(directory, label)
        }


class TestTheShippedLocales:
    """白名单正好等于仓库 locale 里重复的值：新重复要登记，过期的登记要删。"""

    def test_every_repeated_value_is_listed(self) -> None:
        unlisted = sorted(_repeated_values() - check.ALLOWLIST_VALUES)
        assert not unlisted, (
            f"这些值在同一个 locale 文件里被多个 key 使用，白名单里没有：{unlisted}。"
            "两处标的是同一件事就合并 key；各自的按钮或标题要保持独立，"
            "就把值加进 scripts/check_i18n_duplicate_values.py 的 ALLOWLIST_VALUES。"
        )

    def test_every_listed_value_still_repeats(self) -> None:
        stale = sorted(check.ALLOWLIST_VALUES - _repeated_values())
        assert not stale, (
            f"这些白名单值已经没有重复：{stale}。"
            "从 scripts/check_i18n_duplicate_values.py 的 ALLOWLIST_VALUES 里删掉。"
        )

    def test_the_command_prints_no_warning(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        assert main(["--strict"]) == 0
        assert capsys.readouterr().out == (
            "OK: no duplicate locale values above threshold\n"
        )
