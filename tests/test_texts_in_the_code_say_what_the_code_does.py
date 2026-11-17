"""Texts inside the code say what the code does.

A read of the Swagger blocks, docstrings and dialog texts against the code they describe found
statements that the code did not back: a 404 that a route never returns, the folders that the
skill picker scans, and a confirmation dialog that named fewer settings than the reset wrote.
Each test below reads the fact from the code and checks that the text agrees.
"""

from __future__ import annotations

import ast
import json
import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
ROUTES = PACKAGE / "web_ui_routes"
LOCALES = PACKAGE / "static" / "locales"

# Codes that only the route code itself produces. The others (400, 413, 429, 500) can also
# come from a shared helper, the request size limit or the rate limiter.
EXPLICIT_CODES = frozenset({403, 404, 422})

_CODE_LINE = re.compile(r"^\s{8,24}(\d{3}):\s*$", re.M)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _route_files() -> list[Path]:
    return [*sorted(ROUTES.glob("*.py")), PACKAGE / "web_ui.py"]


def _documented_but_never_written(source: str) -> list[tuple[str, int]]:
    """``(function, code)`` for each 403, 404 or 422 in a Swagger block that the body never writes."""
    found: list[tuple[str, int]] = []
    for node in ast.walk(ast.parse(source)):
        if not isinstance(node, ast.FunctionDef):
            continue
        doc = ast.get_docstring(node, clean=False)
        if not doc or "---" not in doc:
            continue
        documented = {int(code) for code in _CODE_LINE.findall(doc.split("---", 1)[1])}
        written = {
            sub.value
            for stmt in node.body[1:]
            for sub in ast.walk(stmt)
            if isinstance(sub, ast.Constant)
            and isinstance(sub.value, int)
            and not isinstance(sub.value, bool)
        }
        found.extend(
            (node.name, code)
            for code in sorted(documented & EXPLICIT_CODES)
            if code not in written
        )
    return found


class TestTheSwaggerBlocks:
    def test_a_documented_403_404_or_422_is_a_status_the_route_returns(self) -> None:
        problems = [
            f"{path.name}:{name} documents {code}"
            for path in _route_files()
            for name, code in _documented_but_never_written(_read(path))
        ]
        assert problems == []

    def test_the_check_sees_a_documented_status_that_the_code_never_writes(
        self,
    ) -> None:
        source = (
            "def route():\n"
            '    """Title\n'
            "    ---\n"
            "    responses:\n"
            "        200:\n"
            "            description: ok\n"
            "        404:\n"
            "            description: gone\n"
            '    """\n'
            "    return {}, 400\n"
            "\n"
            "def other():\n"
            '    """Title\n'
            "    ---\n"
            "    responses:\n"
            "        404:\n"
            "            description: gone\n"
            '    """\n'
            "    return {}, 404\n"
        )
        assert _documented_but_never_written(source) == [("route", 404)]

    def test_the_skills_route_names_every_folder_that_auto_scans(self) -> None:
        from ai_intervention_agent.skill_catalog import _AUTO_LOCATIONS

        text = _read(ROUTES / "skills.py")
        missing = sorted({rel for _scope, rel in _AUTO_LOCATIONS if rel not in text})
        assert missing == []


def _keys_written_by_the_reset() -> list[str]:
    tree = ast.parse(_read(ROUTES / "notification.py"))
    for node in ast.walk(tree):
        if isinstance(node, ast.FunctionDef) and node.name == "reset_feedback_config":
            for sub in ast.walk(node):
                if (
                    isinstance(sub, ast.Assign)
                    and any(
                        isinstance(t, ast.Name) and t.id == "defaults"
                        for t in sub.targets
                    )
                    and isinstance(sub.value, ast.Dict)
                ):
                    return [
                        k.value
                        for k in sub.value.keys
                        if isinstance(k, ast.Constant) and isinstance(k.value, str)
                    ]
    raise AssertionError("reset_feedback_config has no `defaults` dict")


# What each locale calls the settings that the page does not show.
HIDDEN_SETTING_WORDS = {
    "backend_max_wait": {
        "en": "backend max wait",
        "zh-CN": "后端等待上限",
        "zh-TW": "後端等待上限",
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


class TestTheResetConfirmation:
    def test_the_page_hides_exactly_the_settings_that_the_dialog_names(self) -> None:
        script = _read(PACKAGE / "static" / "js" / "settings-manager.js")
        hidden = sorted(k for k in _keys_written_by_the_reset() if k not in script)
        assert hidden == sorted(HIDDEN_SETTING_WORDS), (
            "The reset writes a key that the settings page does not use (or the page "
            "now shows one that the dialog names). Update the dialog texts in the "
            "three locale files and HIDDEN_SETTING_WORDS."
        )

    @pytest.mark.parametrize("locale", ["en", "zh-CN", "zh-TW"])
    def test_the_dialog_names_each_setting_that_the_page_hides(
        self, locale: str
    ) -> None:
        text = json.loads(_read(LOCALES / f"{locale}.json"))["settings"][
            "resetFeedbackConfirm"
        ]
        for key, words in HIDDEN_SETTING_WORDS.items():
            assert words[locale] in text, (locale, key)
