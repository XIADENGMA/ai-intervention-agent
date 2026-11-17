"""A compressed file response closes its file.

``send_from_directory`` puts an open file in the body of the response.  flask-compress swaps the
body when it compresses the response, and the swap dropped the only call that closes the file.
The file then waited for garbage collection, and Python warned about it (``ResourceWarning``) in
development mode when a browser asked for the service worker or an SVG icon.

``StaticRoutesMixin`` now hangs the close call on the response before flask-compress runs.
"""

from __future__ import annotations

import gc
import unittest
import warnings
from pathlib import Path
from typing import Any
from urllib.parse import quote

import pytest

import ai_intervention_agent

PACKAGE_ROOT = Path(ai_intervention_agent.__file__).resolve().parent
ACCEPT_ENCODING = "zstd, br, gzip, deflate"

# URL prefix, directory below the package, file extensions that the route serves.
STATIC_DIRECTORIES = (
    ("/static/js/", "static/js", (".js",)),
    ("/static/css/", "static/css", (".css",)),
    ("/static/locales/", "static/locales", (".json",)),
    ("/static/lottie/", "static/lottie", (".json",)),
    ("/icons/", "icons", (".svg", ".png", ".ico")),
    ("/sounds/", "sounds", (".wav", ".mp3")),
)


def _static_urls() -> list[str]:
    urls = [
        "/notification-service-worker.js",
        "/manifest.webmanifest",
        "/offline.html",
        "/favicon.ico",
    ]
    for prefix, directory, extensions in STATIC_DIRECTORIES:
        folder = PACKAGE_ROOT / directory
        for path in sorted(folder.iterdir()):
            if path.suffix in extensions:
                urls.append(prefix + quote(path.name))
    return urls


class TestStaticFilesCloseAfterCompress(unittest.TestCase):
    _client: Any = None

    @classmethod
    def setUpClass(cls) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        ui = WebFeedbackUI(
            prompt="static files", task_id="static-files-close", port=19603
        )
        ui.app.config["TESTING"] = True
        ui.limiter.enabled = False
        cls._client = ui.app.test_client()

    def _fetch(self, url: str, accept_encoding: str) -> tuple[int, str | None, bytes]:
        """Ask for a URL, close the response, and return status, encoding and body."""
        response = self._client.get(url, headers={"Accept-Encoding": accept_encoding})
        try:
            return (
                response.status_code,
                response.headers.get("Content-Encoding"),
                response.get_data(),
            )
        finally:
            response.close()

    def _resource_warnings_for(self, url: str, accept_encoding: str) -> list[str]:
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            status, _encoding, _body = self._fetch(url, accept_encoding)
            gc.collect()
        self.assertEqual(status, 200, url)
        return [
            str(item.message)
            for item in caught
            if issubclass(item.category, ResourceWarning)
        ]

    def test_the_urls_that_leaked_a_file_before(self) -> None:
        for url in (
            "/notification-service-worker.js",
            "/icons/icon.svg",
            "/icons/icon-maskable.svg",
            "/icons/icon-apple-touch.svg",
        ):
            with self.subTest(url=url):
                self.assertEqual(self._resource_warnings_for(url, ACCEPT_ENCODING), [])

    def test_no_static_url_leaves_a_file_open(self) -> None:
        urls = _static_urls()
        self.assertGreater(len(urls), 50, "the probe must find the static files")

        leaks = {
            url: warnings_for_url
            for url in urls
            if (warnings_for_url := self._resource_warnings_for(url, ACCEPT_ENCODING))
        }

        self.assertEqual(leaks, {})

    def test_the_body_still_comes_through_compressed(self) -> None:
        brotli = pytest.importorskip("brotli")
        source = (
            PACKAGE_ROOT / "static" / "js" / "notification-service-worker.js"
        ).read_bytes()

        status, encoding, body = self._fetch("/notification-service-worker.js", "br")

        self.assertEqual(status, 200)
        self.assertEqual(encoding, "br")
        self.assertEqual(brotli.decompress(body), source)

    def test_the_body_still_comes_through_plain(self) -> None:
        source = (PACKAGE_ROOT / "icons" / "icon.svg").read_bytes()

        status, encoding, body = self._fetch("/icons/icon.svg", "identity")

        self.assertEqual(status, 200)
        self.assertIsNone(encoding)
        self.assertEqual(body, source)

    def test_the_service_worker_keeps_its_headers(self) -> None:
        response = self._client.get(
            "/notification-service-worker.js",
            headers={"Accept-Encoding": ACCEPT_ENCODING},
        )
        try:
            headers = response.headers
            self.assertEqual(headers.get("Service-Worker-Allowed"), "/")
            self.assertIn("no-store", headers.get("Cache-Control", ""))
            self.assertIn("javascript", headers.get("Content-Type", ""))
        finally:
            response.close()


if __name__ == "__main__":
    unittest.main()
