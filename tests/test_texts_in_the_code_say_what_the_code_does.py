"""Texts inside the code say what the code does.

A read of the Swagger blocks, docstrings and dialog texts against the code they describe found
statements that the code did not back: a 404 that a route never returns, the folders that the
skill picker scans, and a confirmation dialog that named fewer settings than the reset wrote.
Each test below reads the fact from the code and checks that the text agrees.

The Rust cutover removed the Python code that this file tested. Only the checks of locale texts and docs stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
LOCALES = PACKAGE / "static" / "locales"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


# What each locale calls the settings that the page does not show.
HIDDEN_SETTING_WORDS = {
    "backend_max_wait": {
        "en": "maximum wait",
        "zh-CN": "等待上限",
        "zh-TW": "等待上限",
    },
    "skill_dirs": {
        "en": "skill folders",
        "zh-CN": "技能目录",
        "zh-TW": "技能目錄",
    },
    "local_image_dirs": {
        "en": "local image folders",
        "zh-CN": "本地图片目录",
        "zh-TW": "本機圖片目錄",
    },
}

# What each locale calls the settings that the page shows.
SHOWN_SETTING_WORDS = {
    "frontend_countdown": {
        "en": "auto-reply countdown",
        "zh-CN": "自动回复的倒计时",
        "zh-TW": "自動回覆的倒數計時",
    },
    "resubmit_prompt": {
        "en": "countdown and text",
        "zh-CN": "倒计时和内容",
        "zh-TW": "倒數計時和內容",
    },
    "resubmit_followups": {
        "en": "2nd auto-reply",
        "zh-CN": "第 2 次起换的说法",
        "zh-TW": "第 2 次起換的說法",
    },
    "resubmit_mode": {
        "en": "after the last sentence",
        "zh-CN": "用完最后一句之后",
        "zh-TW": "用完最後一句之後",
    },
    "prompt_suffix": {
        "en": "text added to every reply",
        "zh-CN": "回复附加语",
        "zh-TW": "回覆附加語",
    },
    "prompt_suffix_presets": {
        "en": "different text for some questions",
        "zh-CN": "特定提问换的附加语",
        "zh-TW": "特定提問換的附加語",
    },
}


class TestTheResetConfirmation:
    @pytest.mark.parametrize("locale", ["en", "zh-CN", "zh-TW"])
    def test_the_dialog_names_each_setting_that_the_page_shows(
        self, locale: str
    ) -> None:
        text = json.loads(_read(LOCALES / f"{locale}.json"))["settings"][
            "resetFeedbackConfirm"
        ]
        for key, words in SHOWN_SETTING_WORDS.items():
            assert words[locale].lower() in text.lower(), (locale, key)

    @pytest.mark.parametrize("locale", ["en", "zh-CN", "zh-TW"])
    def test_the_dialog_names_each_setting_that_the_page_hides(
        self, locale: str
    ) -> None:
        text = json.loads(_read(LOCALES / f"{locale}.json"))["settings"][
            "resetFeedbackConfirm"
        ]
        for key, words in HIDDEN_SETTING_WORDS.items():
            assert words[locale] in text, (locale, key)


def _locale(language: str) -> dict:
    return json.loads(_read(LOCALES / f"{language}.json"))


class TestTheNotificationHints:
    """A hint that names a setting uses the label that the page shows for it."""

    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_test_hint_names_both_switches_by_their_labels(
        self, language: str
    ) -> None:
        data = _locale(language)
        text = data["status"]["testNotifyNotShown"]
        for key in ("enableNotify", "desktopNotify"):
            assert data["settings"][key] in text

    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_permission_hint_names_the_setting_that_is_off(
        self, language: str
    ) -> None:
        data = _locale(language)
        text = data["status"]["notifFallbackPermDisabled"]
        assert data["settings"]["autoPermission"] in text


class TestTheDocsNameTheKeyWithItsSection:
    @pytest.mark.parametrize("name", ["README.md", "README.zh-CN.md"])
    def test_the_readme_writes_the_bind_key_with_its_section(self, name: str) -> None:
        text = _read(REPO_ROOT / name)
        assert "`network_security.bind_interface`" in text
        assert "`bind_interface`" not in text


class TestTheLanguageRowOfTheConfigurationGuide:
    @pytest.mark.parametrize(
        ("name", "words"),
        [
            ("configuration.md", ("already open", "refresh", "VS Code panel")),
            ("configuration.zh-CN.md", ("已经打开", "刷新", "VS Code 面板")),
        ],
    )
    def test_the_row_says_so(self, name: str, words: tuple[str, ...]) -> None:
        text = _read(REPO_ROOT / "docs" / name)
        row = next(line for line in text.splitlines() if "`web_ui.language`" in line)
        assert all(word in row for word in words)
