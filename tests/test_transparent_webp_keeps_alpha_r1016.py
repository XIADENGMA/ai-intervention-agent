"""透明 WebP 压缩后仍保留 alpha（Web 与 VS Code 面板一致）。

压缩前画到 canvas 时，WebP 与 PNG 一样需要 ``alpha: true``；``alpha: false`` 会把透明像素
涂成黑底。JPEG/BMP 仍用不透明画布。本文件只断言创建 canvas 时的 ``alpha`` 选项。

The Rust cutover removed the Python code that this file tested. The tests of the page script are gone. The tests of the VS Code panel stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import textwrap
import unittest
from pathlib import Path

from tests.test_image_upload_async_cancel_runtime_r452 import (
    _node_available,
    _run_node,
)

REPO_ROOT = Path(__file__).resolve().parent.parent
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


def _panel_script(file_js: str) -> str:
    source = WEBVIEW_UI_JS.read_text(encoding="utf-8")
    start = source.index("const SUPPORTED_IMAGE_TYPES = [")
    end = source.index("function handleImageSelect(")
    block = source[start:end]
    return textwrap.dedent(
        f"""
        const vm = require('vm');
        const canvases = [];
        const sandbox = {{
          Date, Error, JSON, Math, Number, Object, Promise, RegExp, String,
          t: (key) => key,
          FileReader: function FileReader() {{
            this.readAsDataURL = (blob) => {{
              this.result = 'data:' + blob.type + ';base64,AAAA';
              Promise.resolve().then(() => this.onload());
            }};
          }},
          document: {{
            createElement(tag) {{
              if (tag !== 'canvas') throw new Error('unexpected element ' + tag);
              return {{
                getContext(kind, options) {{
                  canvases.push({{ kind, alpha: options && options.alpha }});
                  return {{ drawImage() {{}} }};
                }},
                toBlob(done, type) {{ done({{ size: 10, type }}); }},
              }};
            }},
          }},
          createImageBitmap: async () => ({{ width: 64, height: 64, close() {{}} }}),
        }};
        vm.createContext(sandbox);
        vm.runInContext({json.dumps(block + chr(10) + "globalThis.__compress = compressImageToDataURL;")}, sandbox);
        (async () => {{
          await sandbox.__compress({file_js});
          process.stdout.write(JSON.stringify(canvases));
        }})().catch((error) => {{
          console.error(error && error.stack ? error.stack : error);
          process.exit(1);
        }});
        """
    )


def _panel_canvases(mime: str) -> list[dict]:
    script = _panel_script(
        f"{{ name: 'sticker', size: 5000, type: {mime!r}, lastModified: 1 }}"
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePanelKeepsTheAlphaChannelOfWhatCanHaveOne(unittest.TestCase):
    def test_a_webp_is_drawn_on_a_canvas_with_alpha(self) -> None:
        self.assertEqual(_panel_canvases("image/webp"), [{"kind": "2d", "alpha": True}])

    def test_control_a_png_still_is(self) -> None:
        self.assertEqual(_panel_canvases("image/png"), [{"kind": "2d", "alpha": True}])

    def test_control_a_jpeg_has_no_alpha_to_keep(self) -> None:
        self.assertEqual(
            _panel_canvases("image/jpeg"), [{"kind": "2d", "alpha": False}]
        )

    def test_control_a_bmp_has_no_alpha_to_keep(self) -> None:
        self.assertEqual(_panel_canvases("image/bmp"), [{"kind": "2d", "alpha": False}])


if __name__ == "__main__":
    unittest.main()
