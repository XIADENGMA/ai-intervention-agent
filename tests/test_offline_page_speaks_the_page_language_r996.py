"""离线页应使用主界面最后显示的语言，而不只读 ``navigator.language``。

``i18n.setLang`` 把当前语言写入 ``localStorage['aiia-page-language']``；
``offline.html`` 优先读该值，无效时再按浏览器语言。在 Node ``vm`` 里运行 ``i18n.js`` 与离线页脚本。

The Rust cutover removed the Python code that this file tested. The tests that ran the removed page script in Node are gone. The tests of the offline page stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import textwrap
import unittest

from tests.test_offline_reconnect_lifecycle_r452 import (
    _node_available,
    _offline_script,
    _run_node,
)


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
          title: 'Offline · AI Intervention Agent',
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
class TestTheOfflinePageSpeaksIt(unittest.TestCase):
    def test_the_page_language_wins_over_the_browser(self) -> None:
        out = _offline("zh-CN", "en-US")
        self.assertEqual(
            (out["lang"], out["title"], out["button"]),
            ("zh-CN", "稍等，服务还没回来", "再试试"),
        )
        self.assertEqual(out["docTitle"], "离线 · AI Intervention Agent")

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


if __name__ == "__main__":
    unittest.main()
