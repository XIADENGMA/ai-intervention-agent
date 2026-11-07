"""R969 回归护栏：故障排查第 6 节（“Open in IDE” 按钮）说的就是按钮和接口真正做的事。

背景：这一节写着“点了没有任何反应”，说三道 guard “见 ``.github/SECURITY.md``”，第一道是
“仅 loopback”，编辑器优先级是“环境变量 → 请求体的 ``editor`` → cursor / code / windsurf / subl /
webstorm / pycharm → 系统 opener”。可是：设置页打开时先问 ``/api/system/open-config-file/info``，
不能用时按钮变灰并在下方写明原因（其他机器上：“仅本机访问可使用”；没有编辑器也没有系统
opener：“未在 PATH 中找到受支持的 IDE”），并不是没反应；SECURITY 文档（中英文）里根本没有这三道
guard；接口认的是“本机**或**有效的 API 令牌”；代码先看请求里的 ``editor``（设置页不发），找不到
才调用 ``_detect_default_editor``（先环境变量、再自动探测）；自动探测的列表还有 code-insiders /
zed / mate / idea。

现在两种语言都照代码写。这个模块把这一节和界面文案、``_AUTO_DETECT_EDITORS`` 以及接口代码的
先后顺序绑在一起。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
SYSTEM_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "system.py"
SETTINGS_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "settings-manager.js"
)
LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
CASES = (("troubleshooting.md", "en"), ("troubleshooting.zh-CN.md", "zh-CN"))


def _section_6(name: str) -> str:
    text = (REPO_ROOT / "docs" / name).read_text("utf-8")
    start = text.index("\n## 6. ")
    return re.sub(r"\s+", " ", text[start : text.index("\n## 7. ", start)])


def _settings(locale: str) -> dict[str, str]:
    data = json.loads((LOCALES / f"{locale}.json").read_text("utf-8"))["settings"]
    return {k: v for k, v in data.items() if isinstance(v, str)}


def _auto_detect_editors() -> list[str]:
    source = SYSTEM_PY.read_text("utf-8")
    block = source[source.index("_AUTO_DETECT_EDITORS: tuple") :]
    block = block[: block.index("\n)\n")]
    return re.findall(r'\(\s*"([a-z-]+)",', block)


class TestTheSectionMatchesThePage(unittest.TestCase):
    def test_the_button_is_named_as_on_screen(self) -> None:
        for name, locale in CASES:
            with self.subTest(doc=name):
                self.assertIn(
                    f"**{_settings(locale)['openConfigInIde']}**", _section_6(name)
                )

    def test_the_greyed_out_reasons_are_quoted_as_on_screen(self) -> None:
        for name, locale in CASES:
            section = _section_6(name)
            settings = _settings(locale)
            for key in ("openConfigInIdeRemoteBlocked", "openConfigInIdeNoEditor"):
                with self.subTest(doc=name, key=key):
                    self.assertIn(f"`{settings[key]}`", section)

    def test_no_stale_security_reference(self) -> None:
        for name, _locale in CASES:
            with self.subTest(doc=name):
                self.assertNotIn("SECURITY", _section_6(name))


class TestTheSectionMatchesTheEndpoint(unittest.TestCase):
    def test_the_editor_list_is_the_auto_detect_list_in_order(self) -> None:
        editors = _auto_detect_editors()
        self.assertGreaterEqual(len(editors), 10)
        for name, _locale in CASES:
            section = _section_6(name)
            listed = re.findall(r"`([a-z-]+)`", section)
            listed = [e for e in listed if e in editors]
            with self.subTest(doc=name):
                self.assertEqual(listed, editors)

    def test_the_request_field_comes_before_the_env_var(self) -> None:
        for name, _locale in CASES:
            section = _section_6(name)
            with self.subTest(doc=name):
                self.assertLess(
                    section.index("`editor`"),
                    section.index("`AI_INTERVENTION_AGENT_OPEN_WITH`"),
                )
                self.assertLess(
                    section.index("`AI_INTERVENTION_AGENT_OPEN_WITH`"),
                    section.index("`cursor`"),
                )
                self.assertIn("api_token", section)

    def test_the_code_takes_that_order(self) -> None:
        source = SYSTEM_PY.read_text("utf-8")
        endpoint = source[source.index("editor_choice = str(payload.get") :]
        self.assertLess(
            endpoint.index("editor_path = shutil.which(editor_choice)"),
            endpoint.index("_detect_default_editor()"),
        )
        detect = source[source.index("def _detect_default_editor") :]
        self.assertLess(
            detect.index("AI_INTERVENTION_AGENT_OPEN_WITH"),
            detect.index("for name, extra in _AUTO_DETECT_EDITORS"),
        )
        page = SETTINGS_JS.read_text("utf-8")
        call = page[page.index('fetch("/api/system/open-config-file", {') :]
        self.assertIn("body: JSON.stringify({})", call[:400])


if __name__ == "__main__":
    unittest.main()
