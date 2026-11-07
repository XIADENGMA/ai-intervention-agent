"""R987 回归护栏：服务端的说明文字用界面上的语言。

背景：服务端写回去的文字（答案被拒绝的原因、设置不合规的说明）按请求的 ``Accept-Language`` 选语言，
但页面和面板发请求时不说自己用的是什么语言，浏览器或 VS Code 用的语言就成了答案：英文浏览器里选了
中文界面，被拒绝的原因是英文。服务端又只看这个头的第一项：``fr-FR,zh-CN;q=0.9`` 得到英文。用户选定
（18A）：

- 服务端（``i18n._preferred_request_lang``）读整张列表，取页面能说、q 值最高的语言（q 相同取先出现的，
  ``q=0`` 表示不要）；一个也没有时和没给一样，交给配置的语言，再交给默认语言；
- 页面（``static/js/i18n.js``）给发往本服务 ``/api/`` 的请求带上当前界面语言，面板（``webview-ui.js``）
  给发往 ``SERVER_URL/api/`` 的请求带上面板的语言；请求里已经写了语言的保留原样，``Request`` 对象原有
  的头不丢。

这个模块检查服务端的解析和一个真实路由，并在 Node 里运行页面整个 ``i18n.js`` 和面板的
``installRequestLanguage``。
"""

from __future__ import annotations

import json
import textwrap
import unittest
from pathlib import Path

import pytest
from flask.testing import FlaskClient

from ai_intervention_agent import i18n
from ai_intervention_agent.web_ui import WebFeedbackUI
from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function
from tests.test_write_routes_unusable_values_r797 import _config_manager

PAGE_I18N_JS = (
    Path(__file__).resolve().parents[1]
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "i18n.js"
)


class TestTheServerReadsTheWholeList(unittest.TestCase):
    def test_the_supported_language_with_the_highest_q_wins(self) -> None:
        table = {
            "fr-FR,zh-CN;q=0.9": "zh-CN",
            "zh-Hant-TW;q=0.9,en;q=0.8": "zh-TW",
            "en;q=0.5,zh-CN;q=0.9": "zh-CN",
            "zh-TW, en": "zh-TW",
            " zh-cn ; q=0.7 , en ; q=0.7": "zh-CN",
            "en;q=abc,zh-CN": "zh-CN",
            "en-US,en;q=0.5": "en",
        }
        for header, expected in table.items():
            with self.subTest(header=header):
                self.assertEqual(i18n._preferred_request_lang(header), expected)

    def test_a_list_without_a_supported_language_gives_nothing(self) -> None:
        for header in ("fr", "zh-CN;q=0", "*", "ja-JP,de;q=0.8", ""):
            with self.subTest(header=header):
                self.assertIsNone(i18n._preferred_request_lang(header))


@pytest.fixture(scope="module")
def client() -> FlaskClient:
    ui = WebFeedbackUI(
        prompt="r987", task_id="r987-task", auto_resubmit_timeout=0, port=19987
    )
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    object.__setattr__(ui, "shutdown_server", lambda: None)
    return ui.app.test_client()


def test_a_route_answers_in_the_supported_language_later_in_the_list(
    client: FlaskClient,
) -> None:
    with _config_manager():
        resp = client.post(
            "/api/update-feedback-config",
            json={"prompt_suffix": 5},
            headers={"Accept-Language": "fr-FR,zh-CN;q=0.9"},
        )
    assert resp.status_code == 400
    assert "无效" in resp.get_json()["message"]


PAGE_HARNESS = """
const fs = require('fs');
const vm = require('vm');
const calls = [];
const window = {
  location: { href: 'http://127.0.0.1:8080/', origin: 'http://127.0.0.1:8080' },
  Headers,
  fetch: function (input, init) {
    calls.push({
      self: this === window,
      input: typeof input === 'string' ? input : String(input.url),
      lang: init && init.headers ? new Headers(init.headers).get('Accept-Language') : null,
      type: init && init.headers ? new Headers(init.headers).get('Content-Type') : null,
      test: init && init.headers ? new Headers(init.headers).get('X-Test') : null,
    });
    return Promise.resolve('ok');
  },
};
const sandbox = { window, URL, Headers, Request, Map, Object, String, Array, Promise, console };
vm.createContext(sandbox);
vm.runInContext(fs.readFileSync(__JS__, 'utf8'), sandbox);
const api = window.AIIA_I18N;
window.fetch('/api/tasks');
api.setLang('zh-TW');
window.fetch('/api/submit', { method: 'POST', headers: { 'Content-Type': 'application/json' } });
window.fetch('/api/x', { headers: { 'Accept-Language': 'en' } });
window.fetch('/static/js/app.js');
window.fetch('https://example.com/api/x');
window.fetch('http://127.0.0.1:8080/api/abs');
window.fetch(new Request('http://127.0.0.1:8080/api/req', { headers: { 'X-Test': '1' } }));
const wrapped = window.fetch;
process.stdout.write(JSON.stringify({ calls, flagged: !!wrapped.__aiiaRequestLanguage }));
"""


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePage(unittest.TestCase):
    def test_api_requests_carry_the_language_on_screen(self) -> None:
        out = json.loads(
            _run_node(PAGE_HARNESS.replace("__JS__", json.dumps(str(PAGE_I18N_JS))))
        )
        calls = {call["input"]: call for call in out["calls"]}
        self.assertTrue(out["flagged"])
        self.assertTrue(
            all(call["self"] for call in out["calls"]), "fetch keeps window as this"
        )
        self.assertEqual(calls["/api/tasks"]["lang"], "en")
        self.assertEqual(
            calls["/api/submit"]["lang"], "zh-TW", "it follows a language switch"
        )
        self.assertEqual(calls["/api/submit"]["type"], "application/json")
        self.assertEqual(
            calls["/api/x"]["lang"], "en", "a language the request names is kept"
        )
        self.assertIsNone(calls["/static/js/app.js"]["lang"])
        self.assertIsNone(calls["https://example.com/api/x"]["lang"])
        self.assertEqual(calls["http://127.0.0.1:8080/api/abs"]["lang"], "zh-TW")
        self.assertEqual(calls["http://127.0.0.1:8080/api/req"]["lang"], "zh-TW")
        self.assertEqual(calls["http://127.0.0.1:8080/api/req"]["test"], "1")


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
