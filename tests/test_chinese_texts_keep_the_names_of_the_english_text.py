"""A Chinese UI text keeps the platform and product names that the English text has.

The English text says where something happens ("allowed for Bark in iOS"). A Chinese
text that drops the name sends the user to the wrong place ("allowed in Bark"). A Chinese
text that adds a platform narrows the text ("iPhone" on a hint that iPad shows too).
"""

from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent
LOCALES = {
    "web": ROOT / "src" / "ai_intervention_agent" / "static" / "locales",
    "vscode": ROOT / "packages" / "vscode" / "locales",
}
NAMES = re.compile(
    r"\b(iOS|iPhone|iPad|macOS|Windows|Linux|Android|Chrome|Safari|Firefox|Edge|"
    r"VS Code|Cursor|Bark|Tailscale|SSH|HTTPS?|MCP|SSE|Markdown|JSON|TOML|API|CSP)\b"
)

PLATFORMS = re.compile(r"\b(iOS|iPhone|iPad|macOS|Windows|Linux|Android)\b")


def flat(data: dict, prefix: str = "") -> dict[str, str]:
    """The strings of a locale file, keyed by their dotted path."""
    out: dict[str, str] = {}
    for key, value in data.items():
        if isinstance(value, dict):
            out.update(flat(value, f"{prefix}{key}."))
        elif isinstance(value, str):
            out[f"{prefix}{key}"] = value
    return out


def load(family: str, locale: str) -> dict[str, str]:
    path = LOCALES[family] / f"{locale}.json"
    return flat(json.loads(path.read_text(encoding="utf-8")))


def names_lost(english: str, chinese: str) -> list[str]:
    """The names in the English text that the Chinese text does not have."""
    names = {match.group(1) for match in NAMES.finditer(english)}
    return sorted(name for name in names if name.lower() not in chinese.lower())


def platforms_added(english: str, chinese: str) -> list[str]:
    """The platforms that the Chinese text names and the English text does not."""
    named = {match.group(1) for match in PLATFORMS.finditer(english)}
    return sorted({match.group(1) for match in PLATFORMS.finditer(chinese)} - named)


@pytest.mark.parametrize("family", sorted(LOCALES))
@pytest.mark.parametrize("locale", ["zh-CN", "zh-TW"])
def test_the_chinese_text_names_no_platform_that_the_english_text_does_not(
    family: str, locale: str
) -> None:
    english = load(family, "en")
    chinese = load(family, locale)
    added = {
        key: extra
        for key, text in chinese.items()
        if not key.startswith("_meta")
        for extra in [platforms_added(english[key], text)]
        if extra
    }
    assert added == {}, (
        f"{family}/{locale} names a platform that the English text does not: {added}"
    )


@pytest.mark.parametrize("family", sorted(LOCALES))
@pytest.mark.parametrize("locale", ["zh-CN", "zh-TW"])
def test_every_name_of_the_english_text_is_in_the_chinese_text(
    family: str, locale: str
) -> None:
    english = load(family, "en")
    chinese = load(family, locale)
    lost = {
        key: gone
        for key, text in english.items()
        if not key.startswith("_meta")
        for gone in [names_lost(text, chinese[key])]
        if gone
    }
    assert lost == {}, (
        f"{family}/{locale} drops a name that the English text has: {lost}"
    )


@pytest.mark.parametrize(
    ("english", "chinese", "expected"),
    [
        (
            "Critical rings even in silent mode, and needs Critical Alerts allowed for Bark in iOS.",
            "重要警告：静音时也响铃，需要先在 Bark 里允许「重要警告」。",
            ["iOS"],
        ),
        (
            "Critical rings even in silent mode, and needs Critical Alerts allowed for Bark in iOS.",
            "重要警告：静音时也响铃，需要先在 iOS 里为 Bark 允许「重要警告」。",
            [],
        ),
        ("Open VS Code settings", "打开 vs code 设置", []),
        ("Open VS Code settings", "打开编辑器设置", ["VS Code"]),
        ("Notification check", "通知检测", []),
    ],
)
def test_the_check_sees_a_dropped_name(
    english: str, chinese: str, expected: list[str]
) -> None:
    assert names_lost(english, chinese) == expected


@pytest.mark.parametrize(
    ("english", "chinese", "expected"),
    [
        ("Add to your Home Screen", "添加到 iPhone 主屏幕", ["iPhone"]),
        ("Add to your Home Screen", "添加到主屏幕", []),
        ("Needs iOS 16", "需要 iOS 16", []),
        ("Open the page", "在 macOS 上打开页面", ["macOS"]),
    ],
)
def test_the_check_sees_an_added_platform(
    english: str, chinese: str, expected: list[str]
) -> None:
    assert platforms_added(english, chinese) == expected
