"""浏览器解不开的图片必须拒绝，不得当作有效图片提交。

``compressImage`` / ``decodeImageSource`` 解不开时应走失败路径（移除图片、提示错误），
与 VS Code 面板 ``compressImageToDataURL`` 行为一致。SVG 和 GIF 仍不解码、原样加入。
"""

from __future__ import annotations

import json
import unittest

from tests.test_image_upload_async_cancel_runtime_r452 import (
    _image_upload_harness,
    _node_available,
    _run_node,
)

UNDECODABLE = """
// an <img> that cannot decode what it is given
sandbox.Image = function Image() {
  const self = this;
  this.onload = null;
  this.onerror = null;
  Object.defineProperty(this, 'src', {
    set(value) { self._src = value; Promise.resolve().then(() => self.onerror && self.onerror()); },
    get() { return self._src; },
  });
};
"""


def _add(file_js: str) -> dict:
    script = _image_upload_harness(
        UNDECODABLE
        + f"""
        const added = await sandbox.__addImageToList({file_js});
        sandbox.__flushRafs();
        process.stdout.write(JSON.stringify({{
          added,
          listed: sandbox.__getSelectedImages().length,
          statuses: sandbox.__statusCalls,
        }}));
        """
    )
    return json.loads(_run_node(script))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAnImageTheBrowserCannotDecode(unittest.TestCase):
    def test_it_is_refused_and_the_reviewer_is_told(self) -> None:
        result = _add("makeFile('broken.png')")
        self.assertEqual(result["added"], False)
        self.assertEqual(result["listed"], 0)
        self.assertEqual(
            result["statuses"],
            [
                {
                    "message": 'status.imageError:{"reason":"status.imageUndecodable"}',
                    "type": "error",
                }
            ],
        )

    def test_control_a_gif_is_still_taken_as_it_is(self) -> None:
        result = _add(
            "{ name: 'moving.gif', size: 1024, type: 'image/gif', lastModified: 1 }"
        )
        self.assertEqual((result["added"], result["listed"]), (True, 1))


if __name__ == "__main__":
    unittest.main()
