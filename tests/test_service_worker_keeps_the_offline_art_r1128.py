"""Service Worker：离线页用的动画文件在安装时存进离线缓存，服务不在时也取得到。

离线页（``templates/offline.html``）用 ``/static/lottie/overview.json`` 画插画。页面是在服务不在的
时候打开的，文件不能指望网络。所以 worker 在安装时把页面和 ``OFFLINE_ASSET_URLS`` 里的文件一起
存进 ``OFFLINE_CACHE_NAME``，对这些文件的请求先从这份缓存应答：

* 安装：页面和每个文件各取一次（绕过 HTTP 缓存），只存 2xx 的应答；取不到的文件被略过，
  安装照常完成（页面退回静态兜底图）；
* 取文件：缓存里有就直接给，不碰网络，``?v=`` 之类的查询串不影响；缓存里没有就走网络，
  200 的应答存下来备下次用；网络也不通就给空的 503（带 ``X-AIIA-SW-Offline: 1``）；
* 这份文件只在离线缓存里，不占静态缓存的位置；
* 页面请求的文件、worker 列的文件、包里带的文件（以及它的 ``.br`` / ``.gz``）是同一个。

缓存名与页面、文件摘要的绑定在 ``test_empty_and_offline_pages_reach_aa_r995``；激活时清理旧缓存在
``test_service_worker_activate_cleanup_one_pass_r558``；静态文件的取法在
``test_service_worker_runtime_r452``。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

from tests.test_service_worker_runtime_r452 import (
    SW_JS,
    _node_available,
    _offline_cache_name,
    _run_node,
    _service_worker_harness,
)

PACKAGE = Path(__file__).resolve().parents[1] / "src" / "ai_intervention_agent"
OFFLINE_HTML = PACKAGE / "templates" / "offline.html"
ART = "/static/lottie/overview.json"


def _run(case_js: str) -> dict:
    script = _service_worker_harness(
        """
        const OFFLINE = '__OFFLINE_CACHE__';
        const ART = '__ART__';
        async function install() {
          const handlers = sandbox.__listeners.install || [];
          if (handlers.length !== 1) throw new Error('expected one install handler');
          const waits = [];
          handlers[0]({ waitUntil(p) { waits.push(Promise.resolve(p)); } });
          await Promise.all(waits);
        }
        """.replace("__OFFLINE_CACHE__", _offline_cache_name()).replace("__ART__", ART)
        + case_js
    )
    return json.loads(_run_node(script))


def _worker_list(name: str) -> list[str]:
    match = re.search(
        rf"const {name} = \[([^\]]*)\]", SW_JS.read_text(encoding="utf-8")
    )
    assert match, f"{name} not found in the worker"
    return re.findall(r"'([^']+)'", match.group(1))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheInstallKeepsThePageAndItsFile(unittest.TestCase):
    def test_the_page_and_the_file_are_fetched_afresh_and_kept_in_the_offline_cache(
        self,
    ) -> None:
        out = _run(
            """
            const requests = [];
            let skipped = 0;
            sandbox.skipWaiting = async () => { skipped += 1; };
            sandbox.fetch = async (url, init) => {
              requests.push({ url, cache: init && init.cache });
              return new MiniResponse('body of ' + url, { status: 200, type: 'basic' });
            };
            await install();
            process.stdout.write(JSON.stringify({
              requests,
              skipped,
              opened: sandbox.__openedCaches,
              kept: Array.from(sandbox.__stores[OFFLINE].keys()),
              bodies: Array.from(sandbox.__stores[OFFLINE].values()).map((r) => r.body),
              otherCaches: Object.keys(sandbox.__stores).filter((name) => name !== OFFLINE),
            }));
            """
        )
        self.assertEqual(
            out["requests"],
            [
                {"url": "/offline.html", "cache": "reload"},
                {"url": ART, "cache": "reload"},
            ],
        )
        self.assertEqual(out["skipped"], 1)
        self.assertEqual(out["kept"], ["/offline.html", ART])
        self.assertEqual(out["bodies"], ["body of /offline.html", "body of " + ART])
        self.assertEqual(out["otherCaches"], [])

    def test_a_file_that_cannot_be_fetched_is_left_out_and_the_install_still_ends(
        self,
    ) -> None:
        out = _run(
            """
            let skipped = 0;
            sandbox.skipWaiting = async () => { skipped += 1; };
            sandbox.fetch = async (url) => {
              if (url === ART) throw new Error('offline');
              return new MiniResponse('page', { status: 200, type: 'basic' });
            };
            await install();
            process.stdout.write(JSON.stringify({
              skipped, kept: Array.from(sandbox.__stores[OFFLINE].keys()),
            }));
            """
        )
        self.assertEqual(out, {"skipped": 1, "kept": ["/offline.html"]})

    def test_an_answer_that_is_not_ok_is_not_kept(self) -> None:
        out = _run(
            """
            sandbox.fetch = async (url) => new MiniResponse(
              url === ART ? 'not found' : 'page',
              { status: url === ART ? 404 : 200, type: 'basic' },
            );
            await install();
            process.stdout.write(JSON.stringify({
              kept: Array.from(sandbox.__stores[OFFLINE].keys()),
            }));
            """
        )
        self.assertEqual(out, {"kept": ["/offline.html"]})

    def test_a_cache_that_cannot_be_opened_does_not_stop_the_install(self) -> None:
        out = _run(
            """
            let skipped = 0;
            sandbox.skipWaiting = async () => { skipped += 1; };
            sandbox.caches.open = async () => { throw new Error('storage is full'); };
            sandbox.fetch = async () => new MiniResponse('x', { status: 200, type: 'basic' });
            await install();
            process.stdout.write(JSON.stringify({ skipped }));
            """
        )
        self.assertEqual(out, {"skipped": 1})


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheFileComesFromTheOfflineCache(unittest.TestCase):
    def test_a_kept_file_answers_without_the_network_whatever_the_query(self) -> None:
        out = _run(
            """
            sandbox.__stores[OFFLINE] = new Map([[ART, new MiniResponse('kept', { status: 200 })]]);
            let networkCalls = 0;
            sandbox.fetch = async () => { networkCalls += 1; throw new Error('offline'); };
            const bodies = [];
            for (const path of [ART, ART + '?v=abc123']) {
              const response = await dispatchFetch(makeRequest(path, { mode: 'cors' }));
              bodies.push(response && response.body);
            }
            process.stdout.write(JSON.stringify({
              bodies, networkCalls, opened: Array.from(new Set(sandbox.__openedCaches)),
            }));
            """
        )
        self.assertEqual(out["bodies"], ["kept", "kept"])
        self.assertEqual(out["networkCalls"], 0)
        self.assertEqual(
            out["opened"], [_offline_cache_name()], "the static cache is not touched"
        )

    def test_a_file_that_was_not_kept_comes_from_the_network_and_is_kept(self) -> None:
        out = _run(
            """
            let networkCalls = 0;
            sandbox.fetch = async () => {
              networkCalls += 1;
              return new MiniResponse('fresh', { status: 200, type: 'basic' });
            };
            const first = await dispatchFetch(makeRequest(ART, { mode: 'cors' }));
            // Now the network is gone: the second request is answered from the cache.
            sandbox.fetch = async () => { throw new Error('offline'); };
            const second = await dispatchFetch(makeRequest(ART, { mode: 'cors' }));
            process.stdout.write(JSON.stringify({
              first: first.body, second: second.body, networkCalls,
              puts: sandbox.__putCalls,
            }));
            """
        )
        self.assertEqual((out["first"], out["second"]), ("fresh", "fresh"))
        self.assertEqual(out["networkCalls"], 1)
        self.assertEqual(
            out["puts"],
            [{"cache": _offline_cache_name(), "key": ART, "status": 200}],
        )

    def test_without_a_kept_file_and_without_a_network_the_answer_is_an_empty_503(
        self,
    ) -> None:
        out = _run(
            """
            sandbox.fetch = async () => { throw new Error('offline'); };
            const response = await dispatchFetch(makeRequest(ART, { mode: 'cors' }));
            process.stdout.write(JSON.stringify({
              status: response.status,
              body: response.body,
              mark: response.headers.get('x-aiia-sw-offline'),
            }));
            """
        )
        self.assertEqual(out, {"status": 503, "body": "", "mark": "1"})

    def test_a_refusal_of_the_server_goes_through_and_is_not_kept(self) -> None:
        out = _run(
            """
            sandbox.fetch = async () => new MiniResponse('gone', { status: 404, type: 'basic' });
            const response = await dispatchFetch(makeRequest(ART, { mode: 'cors' }));
            process.stdout.write(JSON.stringify({
              status: response.status, puts: sandbox.__putCalls.length,
            }));
            """
        )
        self.assertEqual(out, {"status": 404, "puts": 0})

    def test_the_other_lottie_files_still_use_the_static_cache(self) -> None:
        out = _run(
            """
            sandbox.fetch = async () => new MiniResponse('x', { status: 200, type: 'basic' });
            await dispatchFetch(makeRequest('/static/lottie/sparkles.json', { mode: 'cors' }));
            await Promise.all(sandbox.__waitUntilPromises);
            process.stdout.write(JSON.stringify({
              opened: Array.from(new Set(sandbox.__openedCaches)),
            }));
            """
        )
        self.assertEqual(out["opened"], ["aiia-static-v2"])

    def test_a_visit_to_the_file_itself_still_falls_back_to_the_offline_page(
        self,
    ) -> None:
        out = _run(
            """
            sandbox.__stores[OFFLINE] = new Map([
              ['/offline.html', new MiniResponse('offline page', { status: 200 })],
              [ART, new MiniResponse('kept', { status: 200 })],
            ]);
            sandbox.fetch = async () => { throw new Error('offline'); };
            const response = await dispatchFetch(makeRequest(ART, { mode: 'navigate' }));
            process.stdout.write(JSON.stringify({ body: response.body }));
            """
        )
        self.assertEqual(out, {"body": "offline page"})


class TestThePageTheWorkerAndThePackageNameTheSameFile(unittest.TestCase):
    def test_the_worker_keeps_the_file_the_page_draws(self) -> None:
        page = OFFLINE_HTML.read_text(encoding="utf-8")
        named = re.search(r'var ART_URL = "([^"]+)";', page)
        assert named, "the page does not name its animation"
        self.assertEqual(_worker_list("OFFLINE_ASSET_URLS"), [named.group(1)])

    def test_the_file_is_in_the_package_with_both_compressed_copies(self) -> None:
        for url in _worker_list("OFFLINE_ASSET_URLS"):
            self.assertTrue(url.startswith("/static/"), url)
            path = PACKAGE / url.removeprefix("/")
            with self.subTest(file=url):
                self.assertTrue(path.is_file())
                self.assertGreater(path.stat().st_size, 0)
                for suffix in (".br", ".gz"):
                    self.assertTrue(path.with_name(path.name + suffix).is_file())


if __name__ == "__main__":
    unittest.main()
