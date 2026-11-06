"""R949 回归护栏：浏览器解不开的图片被拒绝，不当作图片发给 AI。

背景：

- 网页 ``compressImage`` 在 ``decodeImageSource`` 解不开文件时返回原文件：图片照常加进输入框，
  提示「已处理」，预览是坏的，提交时原样发出去。真实浏览器里一个 3 MB、带 PNG 文件头的坏文件
  就这样发了 3072 KB；模型接口收到解不开的图片会报错。走到这一步的格式（JPEG、PNG、WebP、BMP）
  都是浏览器能解的，解不开就是文件坏了。VS Code 面板的 ``compressImageToDataURL`` 解不开时抛错、
  不加这张图。

现在网页也一样：解不开就抛出「无法读取这张图片，文件可能已损坏」，走原有的失败路径（去掉这张图、
提示）。SVG 和 GIF 照旧不解码、原样加入。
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
