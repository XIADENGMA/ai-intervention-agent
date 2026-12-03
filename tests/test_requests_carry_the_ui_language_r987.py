"""服务端错误与说明文字应跟 Web UI / 面板当前语言一致。

``Accept-Language`` 须由页面或面板在请求里带上；``_preferred_request_lang`` 按完整列表与 q 值选语言。

测试覆盖服务端解析、真实路由，以及 ``i18n.js`` / ``installRequestLanguage`` 是否在 ``/api/`` 请求上附带语言。

The Rust cutover removed the Python code that this file tested. Only the VS Code panel checks stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import textwrap
import unittest

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanel(unittest.TestCase):
    def _run(self, server_url: str, case_js: str) -> list[dict]:
        install = _extract_function(_vscode_source(), "installRequestLanguage")
        script = textwrap.dedent(
            """
            const calls = [];
            let lang = 'zh-CN';
            const window = {
              Headers,
              AIIA_I18N: { getLang: () => lang },
              fetch: function (input, init) {
                calls.push({
                  input: typeof input === 'string' ? input : String(input.url),
                  lang: init && init.headers ? new Headers(init.headers).get('Accept-Language') : null,
                  test: init && init.headers ? new Headers(init.headers).get('X-Test') : null,
                });
                return Promise.resolve('ok');
              },
            };
            """
        )
        script += (
            install + f"\ninstallRequestLanguage({json.dumps(server_url)});\n" + case_js
        )
        script += "\nprocess.stdout.write(JSON.stringify(calls));"
        return json.loads(_run_node(script))

    def test_requests_to_the_server_api_carry_the_panel_language(self) -> None:
        calls = self._run(
            "http://127.0.0.1:8080",
            """
            window.fetch('http://127.0.0.1:8080/api/tasks');
            lang = 'zh-TW';
            window.fetch('http://127.0.0.1:8080/api/submit');
            window.fetch('http://127.0.0.1:8080/api/x', { headers: { 'Accept-Language': 'en' } });
            window.fetch('http://127.0.0.1:8080/static/x.js');
            window.fetch('http://127.0.0.1:9090/api/tasks');
            window.fetch(new Request('http://127.0.0.1:8080/api/req', { headers: { 'X-Test': '1' } }));
            lang = '';
            window.fetch('http://127.0.0.1:8080/api/nolang');
            """,
        )
        by_url = {call["input"]: call for call in calls}
        self.assertEqual(by_url["http://127.0.0.1:8080/api/tasks"]["lang"], "zh-CN")
        self.assertEqual(by_url["http://127.0.0.1:8080/api/submit"]["lang"], "zh-TW")
        self.assertEqual(by_url["http://127.0.0.1:8080/api/x"]["lang"], "en")
        self.assertIsNone(by_url["http://127.0.0.1:8080/static/x.js"]["lang"])
        self.assertIsNone(by_url["http://127.0.0.1:9090/api/tasks"]["lang"])
        self.assertEqual(by_url["http://127.0.0.1:8080/api/req"]["lang"], "zh-TW")
        self.assertEqual(by_url["http://127.0.0.1:8080/api/req"]["test"], "1")
        self.assertIsNone(by_url["http://127.0.0.1:8080/api/nolang"]["lang"])

    def test_a_server_url_with_a_trailing_slash_still_matches(self) -> None:
        calls = self._run(
            "http://127.0.0.1:8080/", "window.fetch('http://127.0.0.1:8080/api/tasks');"
        )
        self.assertEqual(calls[0]["lang"], "zh-CN")


if __name__ == "__main__":
    unittest.main()
