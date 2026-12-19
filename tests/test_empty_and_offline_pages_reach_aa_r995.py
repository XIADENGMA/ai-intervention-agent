"""无任务页说明、离线页按钮和状态行达到 WCAG AA；离线页变更须同步 Service Worker 缓存名。

深色主题无任务页说明曾用 #8e8e93（4.16:1）。离线页「再试试」曾用半透明品牌橙配白字（浅色
2.48:1）。说明改用 ``--text-secondary``；离线按钮用 ``--primary-700`` / ``--primary-800``，与
``.btn-primary`` 一致。本文件把 ``offline.html`` 和离线页用的文件（``OFFLINE_ASSET_URLS``）的摘要
比对与 ``OFFLINE_CACHE_NAME`` 绑定。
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

# The digest of templates/offline.html that each OFFLINE_CACHE_NAME was cut for. There is no row for
# v8: that name went to a draft of the page that was never committed, and the worker does not use
# it again.
OFFLINE_PAGE_FOR_CACHE = {
    "aiia-offline-v4": "3ad7f69d8eef8fea2e1f14725d3ccec857f97363afc8466fc21cf12276cbdde4",
    "aiia-offline-v5": "9557fcf0517e558334f4047b0b9794423aba5907da4595bd64ae3e44a4be3596",
    "aiia-offline-v6": "915e28458f3cff19ff67ea36d07d24a125626218c5b5a285ebd17c1eef1ce000",
    "aiia-offline-v7": "2ba6b8e3fca70230d9646b046138b22945103050cde58d2c99a88425cb72e156",
    "aiia-offline-v9": "4fefae984a2e7d794fd2d173bed76929a7d6eac4e397139e73b1c21b3b5016b2",
    "aiia-offline-v10": "7d34b0798ca14ed181c113470b5a9446386572da5209c15c2d3abb6a5650e5cf",
    "aiia-offline-v11": "91c67aecf5c8fd276a27a73495ee4933bb25e284168f8044a923bb75a5a74895",
}

# The digest of each file of OFFLINE_ASSET_URLS that each OFFLINE_CACHE_NAME was cut for. The worker
# keeps these files next to the page, so a changed file needs a new name as much as a changed page
# does. A name that is not here kept no file besides the page.
OFFLINE_ASSETS_FOR_CACHE = {
    "aiia-offline-v9": {
        "/static/lottie/overview.json": "4175ec79c402fa3777848dddf02ab59229b0ecb210a833cda217295490d7f4d5",
    },
    "aiia-offline-v10": {
        "/static/lottie/overview.json": "4175ec79c402fa3777848dddf02ab59229b0ecb210a833cda217295490d7f4d5",
    },
    "aiia-offline-v11": {
        "/static/lottie/overview.json": "4175ec79c402fa3777848dddf02ab59229b0ecb210a833cda217295490d7f4d5",
    },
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
    # No card: the button and the status sit in ``main.stage``, which has no background of its
    # own, and the name sits in the footer of the page.
    parents = [] if spec.startswith("footer") else [_el("main.stage")]
    return [
        _el(spec, states),
        *parents,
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
            for spec in (
                "p#status.status",
                "p#status.status.is-online",
                "footer.brand",
            ):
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

    def test_a_changed_file_of_the_offline_page_comes_with_a_new_cache_name(
        self,
    ) -> None:
        worker = SERVICE_WORKER.read_text(encoding="utf-8")
        name = re.search(r"const OFFLINE_CACHE_NAME = '([^']+)'", worker)
        urls = re.search(r"const OFFLINE_ASSET_URLS = \[([^\]]*)\]", worker)
        assert name and urls
        digests = {
            url: hashlib.sha256(
                (PACKAGE / url.removeprefix("/")).read_bytes()
            ).hexdigest()
            for url in re.findall(r"'([^']+)'", urls.group(1))
        }
        self.assertEqual(
            OFFLINE_ASSETS_FOR_CACHE.get(name.group(1), {}),
            digests,
            "a file of OFFLINE_ASSET_URLS changed (or the list did): bump OFFLINE_CACHE_NAME in "
            "notification-service-worker.js and record the new digests under it here",
        )


if __name__ == "__main__":
    unittest.main()
