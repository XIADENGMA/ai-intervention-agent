"""R996 回归护栏：离线页用主界面最后显示的语言，而不只是浏览器语言。

背景：离线页（Service Worker 在服务停掉时给的 ``offline.html``）跟着主界面的主题走（读
``localStorage['theme-preference']``），语言却只看 ``navigator.language``。主界面的语言来自配置
（``[web_ui] language``，模板注入 ``AIIA_CONFIG_LANG``），配置成中文而浏览器是英文时，主界面是中文，
服务一停，离线页就变成英文。离线页通常是从缓存里取出来的，问不了服务端。

修正：页面 ``i18n.js`` 的 ``setLang`` 每次都把实际语言写进 ``localStorage['aiia-page-language']``
（初始化和设置里切换语言都经过它），离线页先读这个值（只认它有文案的三种语言），没有或不认识时
再按浏览器语言。离线页改了，``OFFLINE_CACHE_NAME`` 随之换成 ``aiia-offline-v5``（R995 的护栏）。

测试在 Node 的 vm 里实际运行页面的 ``i18n.js`` 和离线页的内联脚本。
"""

from __future__ import annotations

import json
import textwrap
import unittest
from pathlib import Path

from tests.test_offline_reconnect_lifecycle_r452 import (
    _node_available,
    _offline_script,
    _run_node,
)

PAGE_I18N_JS = (
    Path(__file__).resolve().parents[1]
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "i18n.js"
)

PAGE_HARNESS = """
const fs = require('fs');
const vm = require('vm');
const writes = [];
const failing = __FAILING__;
const window = {
  localStorage: {
    setItem(key, value) {
      if (failing) throw new Error('storage is off');
      writes.push([key, value]);
    },
    getItem() { return null; },
  },
};
const document = { documentElement: {} };
const sandbox = { window, document, Map, Object, String, Array, Promise, console };
vm.createContext(sandbox);
vm.runInContext(fs.readFileSync(__JS__, 'utf8'), sandbox);
const api = window.AIIA_I18N;
const langs = [];
for (const lang of ['zh-tw', 'en-US', 'zh-Hans-CN']) {
  api.setLang(lang);
  langs.push([api.getLang(), document.documentElement.lang]);
}
process.stdout.write(JSON.stringify({ writes, langs }));
"""


def _page(failing: bool) -> dict:
    script = PAGE_HARNESS.replace("__JS__", json.dumps(str(PAGE_I18N_JS))).replace(
        "__FAILING__", "true" if failing else "false"
    )
    return json.loads(_run_node(script))


def _offline(stored: str | None, browser: str, throws: bool = False) -> dict:
    harness = textwrap.dedent(
        """
        const vm = require('vm');
        const code = __CODE__;
        const reads = [];
        const element = (text) => ({
          textContent: text,
          addEventListener() {},
          classList: { toggle() {} },
        });
        const title = element("Hang on, the service isn't back yet");
        const button = element('Try again');
        const status = element('');
        const documentElement = { lang: 'en', setAttribute() {} };
        const document = {
          title: 'Offline — AI Intervention Agent',
          documentElement,
          hidden: false,
          visibilityState: 'visible',
          addEventListener() {},
          getElementById(id) {
            return { 'offline-title': title, 'retry-btn': button, status }[id] || null;
          },
        };
        const localStorage = {
          getItem(key) {
            reads.push(key);
            if (__THROWS__) throw new Error('storage is off');
            return key === 'aiia-page-language' ? __STORED__ : null;
          },
        };
        const window = {
          addEventListener() {},
          location: { reload() {} },
          matchMedia() { return { matches: false }; },
        };
        const sandbox = {
          window, document, localStorage,
          navigator: { language: __BROWSER__, onLine: true },
          AbortController, Error, Map, Promise, Set, Object, String, Math, Date,
          console: { debug() {}, error() {}, info() {}, log() {}, warn() {} },
          setTimeout() { return 1; }, clearTimeout() {},
          fetch() { return Promise.reject(new Error('offline')); },
        };
        vm.createContext(sandbox);
        vm.runInContext(code, sandbox);
        process.stdout.write(JSON.stringify({
          lang: documentElement.lang,
          title: title.textContent,
          button: button.textContent,
          docTitle: document.title,
          reads,
        }));
        """
    )
    script = (
        harness.replace("__CODE__", json.dumps(_offline_script()))
        .replace("__STORED__", json.dumps(stored))
        .replace("__BROWSER__", json.dumps(browser))
        .replace("__THROWS__", "true" if throws else "false")
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePageRemembersItsLanguage(unittest.TestCase):
    def test_set_lang_stores_the_language_it_settled_on(self) -> None:
        out = _page(failing=False)
        self.assertEqual(
            out["writes"],
            [
                ["aiia-page-language", "zh-TW"],
                ["aiia-page-language", "en"],
                ["aiia-page-language", "zh-CN"],
            ],
        )

    def test_without_storage_the_language_still_changes(self) -> None:
        out = _page(failing=True)
        self.assertEqual(out["writes"], [])
        self.assertEqual(
            out["langs"], [["zh-TW", "zh-TW"], ["en", "en"], ["zh-CN", "zh-CN"]]
        )


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheOfflinePageSpeaksIt(unittest.TestCase):
    def test_the_page_language_wins_over_the_browser(self) -> None:
        out = _offline("zh-CN", "en-US")
        self.assertEqual(
            (out["lang"], out["title"], out["button"]),
            ("zh-CN", "稍等，服务还没回来", "再试试"),
        )
        self.assertEqual(out["docTitle"], "离线 — AI Intervention Agent")

    def test_traditional_chinese_is_kept(self) -> None:
        out = _offline("zh-TW", "zh-CN")
        self.assertEqual((out["lang"], out["button"]), ("zh-TW", "再試試"))

    def test_english_stays_english_in_a_chinese_browser(self) -> None:
        out = _offline("en", "zh-CN")
        self.assertEqual((out["lang"], out["button"]), ("en", "Try again"))

    def test_an_unknown_or_missing_value_falls_back_to_the_browser(self) -> None:
        for stored, browser, expected in (
            ("fr", "zh-CN", "zh-CN"),
            ("", "zh-HK", "zh-TW"),
            (None, "en-GB", "en"),
            (None, "zh-SG", "zh-CN"),
        ):
            with self.subTest(stored=stored, browser=browser):
                self.assertEqual(_offline(stored, browser)["lang"], expected)

    def test_unreadable_storage_falls_back_to_the_browser(self) -> None:
        self.assertEqual(_offline("zh-CN", "zh-TW", throws=True)["lang"], "zh-TW")

    def test_both_sides_use_the_same_key(self) -> None:
        written = {key for key, _ in _page(failing=False)["writes"]}
        read = set(_offline(None, "en")["reads"])
        self.assertEqual(written, {"aiia-page-language"})
        self.assertIn("aiia-page-language", read)


if __name__ == "__main__":
    unittest.main()
