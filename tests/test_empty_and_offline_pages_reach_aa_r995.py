"""R995 回归护栏：无任务页的说明、离线页的按钮和状态行达到 WCAG AA；离线页一改就换缓存名。

背景：R992 之后在浏览器里接着逐个状态量（无任务页、提示、页内通知、快捷键帮助、轮次徽章、
插入代码弹窗、未发送文字条、离线页）。没过的有两处：深色主题无任务页那行“AI 有新问题时……”是
写死的 iOS 灰 #8e8e93，卡片上只有 4.16:1（浅色主题被 ``[data-theme="light"] p`` 盖成主文字色）；
离线页的“再试试”是 80% 不透明的品牌橙配白字，浅色 2.48:1、深色 4.19:1。它的注释写着“对齐
main.css .btn”，可 R979 之后 ``.btn-primary`` 早已是实色 #b35730 配白字。

修正：说明文字用 ``--text-secondary``（深色 #b8b4ab，6.6:1）；离线页按钮用 ``--primary-700``，悬停和
按下用 ``--primary-800``，与 ``.btn-primary`` 相同。离线页由 Service Worker 缓存，脚本里写着
“offline.html 一改就升 OFFLINE_CACHE_NAME”，否则装过的浏览器一直显示旧页；以前靠记性（R895、R926
各升过一次），这里把 offline.html 的摘要和缓存名绑在一起，页面变了而缓存名没变就失败。
"""

from __future__ import annotations

import hashlib
import re
import unittest
from pathlib import Path

from tests.test_effective_colours_reach_aa_r992 import (
    AA,
    THEMES,
    El,
    _backdrop,
    _colour,
    _contrast,
    _el,
    _env,
    _sheets,
    _strip,
    _top_rules,
)
from tests.test_white_on_orange_contrast_r979 import _over, _ratio, _theme

PACKAGE = Path(__file__).resolve().parents[1] / "src" / "ai_intervention_agent"
OFFLINE_HTML = PACKAGE / "templates" / "offline.html"
SERVICE_WORKER = PACKAGE / "static" / "js" / "notification-service-worker.js"

# The digest of templates/offline.html that each OFFLINE_CACHE_NAME was cut for.
OFFLINE_PAGE_FOR_CACHE = {
    "aiia-offline-v4": "3ad7f69d8eef8fea2e1f14725d3ccec857f97363afc8466fc21cf12276cbdde4",
    "aiia-offline-v5": "9557fcf0517e558334f4047b0b9794423aba5907da4595bd64ae3e44a4be3596",
}


def _description(theme: str) -> list[El]:
    return [
        _el("p.no-content-description"),
        _el("div#no-content-container.no-content-container"),
        _el("div.container"),
        _el("body.no-content-mode"),
        _el("html", attrs={"data-theme": theme}),
    ]


def _offline(spec: str, theme: str, states: tuple[str, ...] = ()) -> list[El]:
    parents = [_el("div.actions")] if spec.startswith("button") else []
    return [
        _el(spec, states),
        *parents,
        _el("main.card"),
        _el("body"),
        _el("html", attrs={"data-theme": theme}),
    ]


def _offline_contrast(chain: list[El], theme: str) -> float:
    page = OFFLINE_HTML.read_text(encoding="utf-8")
    styles = re.findall(r"<style[^>]*>(.*?)</style>", page, flags=re.S)
    assert styles, "offline.html has no <style>"
    css = _strip("\n".join(styles))
    rules = tuple(_top_rules(css))
    env = _theme(css, theme)
    backdrop = _backdrop(rules, chain, env)
    return _ratio(_over(_colour(rules, chain, env), backdrop), backdrop)


class TestTheEmptyPage(unittest.TestCase):
    def test_the_description_reaches_aa_in_both_themes(self) -> None:
        rules = _sheets()
        for theme in THEMES:
            with self.subTest(theme=theme):
                self.assertGreaterEqual(
                    _contrast(rules, _description(theme), theme), AA
                )

    def test_the_resolved_colour_is_what_the_browser_showed(self) -> None:
        rules = _sheets()
        for theme, expected in (("dark", "#b8b4ab"), ("light", "#141413")):
            with self.subTest(theme=theme):
                self.assertEqual(
                    _colour(rules, _description(theme), _env(theme)), expected
                )


class TestTheOfflinePage(unittest.TestCase):
    def test_the_retry_button_reaches_aa_in_every_state_and_theme(self) -> None:
        for theme in THEMES:
            for states in ((), ("hover",), ("active",)):
                chain = _offline("button#retry-btn", theme, states)
                with self.subTest(theme=theme, states=states):
                    self.assertGreaterEqual(_offline_contrast(chain, theme), AA)

    def test_the_status_line_and_the_name_reach_aa_in_both_themes(self) -> None:
        for theme in THEMES:
            for spec in ("p#status.status", "p#status.status.is-online", "p.brand"):
                with self.subTest(theme=theme, element=spec):
                    chain = _offline(spec, theme)
                    self.assertGreaterEqual(_offline_contrast(chain, theme), AA)


class TestTheOfflineCacheName(unittest.TestCase):
    def test_a_changed_offline_page_comes_with_a_new_cache_name(self) -> None:
        name = re.search(
            r"const OFFLINE_CACHE_NAME = '([^']+)'",
            SERVICE_WORKER.read_text(encoding="utf-8"),
        )
        assert name
        digest = hashlib.sha256(OFFLINE_HTML.read_bytes()).hexdigest()
        self.assertEqual(
            OFFLINE_PAGE_FOR_CACHE.get(name.group(1)),
            digest,
            "templates/offline.html changed: bump OFFLINE_CACHE_NAME in "
            "notification-service-worker.js and record the new digest under it here",
        )


if __name__ == "__main__":
    unittest.main()
