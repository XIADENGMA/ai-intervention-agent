"""自定义提示音上传：MIME 白名单须接受各浏览器对 m4a/wav/flac 等扩展名报出的 ``file.type``。

Chromium/Safari 常报 ``audio/x-m4a``；Firefox 可能报 ``video/mp4``。白名单须覆盖这些类型，
扩展名仍在支持列表里时也应通过；解码失败仍报 ``decode_failed``。在 Node 里运行
``notification-manager.js``，替换 FileReader、localStorage 和解码；字节从 data URI 读取
（页面 CSP 不允许 ``fetch`` data URL）。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"


class TestTheTextsNameTheSameFormats(unittest.TestCase):
    def test_upload_hint_and_error_name_m4a_in_every_language(self) -> None:
        for locale in ("en", "zh-CN", "zh-TW"):
            with self.subTest(locale=locale):
                data = json.loads(
                    (STATIC / "locales" / f"{locale}.json").read_text("utf-8")
                )
                sound = data["settings"]["customSound"]
                for text in (sound["uploadTitle"], sound["errors"]["invalidMime"]):
                    for fmt in ("mp3", "wav", "ogg", "m4a", "flac"):
                        self.assertIn(fmt, text)


if __name__ == "__main__":
    unittest.main()
