"""R945 回归护栏：压缩图片时换了任务，那张图也用压缩后的文件，不把原图发出去。

背景：

- 网页的 ``addImageToList`` 先把图片条目放进 ``selectedImages``，再 ``await compressImage(file)``；
  压缩完时条目已经不在列表里（``isImageItemActive`` 为假）就直接返回。可换任务时
  ``saveComposerState`` 把输入框里的图片拷贝一份存进 ``taskImages``，切回来时
  ``restoreComposerInputs`` 又拷贝一份放回 ``selectedImages``：压缩中的条目已经不是列表里的那个，
  压缩结果被丢掉，拷贝留着原图、没有预览地址。真实浏览器里：给 A 贴一张 6.4 MB 的图，压缩完之前
  切到 B 再切回 A，A 的图还是 6595 KB、没有预览地址，提交后服务端收到的也是 6595 KB；压缩本来把图
  控制在 2 MB 以内（模型接口对单张图片有大小上限）。

现在压缩完时，同一 id 的拷贝（``selectedImages`` 和每个任务的 ``taskImages``）都换成压缩后的文件和
预览地址，屏幕上的那份重新渲染；压缩失败时把这些拷贝去掉并提示；用户已经删掉的图片什么都不留、
也不提示。新页面上同样的操作：637 KB、有预览。
"""

from __future__ import annotations

import json
import unittest

from tests.test_image_upload_async_cancel_runtime_r452 import (
    _image_upload_harness,
    _node_available,
    _run_node,
)

PARK = """
let resolveCompress;
let rejectCompress;
sandbox.__setCompressImage(() => new Promise((resolve, reject) => {
  resolveCompress = resolve;
  rejectCompress = reject;
}));
const pending = sandbox.__addImageToList(makeFile('big.png'));
sandbox.__flushRafs();
const imageId = vm.runInContext('selectedImages[0].id', sandbox);
// a switch to B: the composer of A is parked as copies, the empty one of B is shown
sandbox.taskImages = {
  A: vm.runInContext('selectedImages.map((image) => Object.assign({}, image))', sandbox),
};
vm.runInContext('selectedImages = []', sandbox);
function describe(list) {
  return list.map((image) => ({ size: image.size, file: image.file.name, preview: !!image.previewUrl }));
}
const compressed = { name: 'big-compressed.png', size: 300, type: 'image/png' };
"""


def _run(case_js: str) -> dict:
    return json.loads(_run_node(_image_upload_harness(PARK + case_js)))


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestAnImageCompressedAfterATaskSwitch(unittest.TestCase):
    def test_the_parked_copy_gets_the_compressed_file(self) -> None:
        result = _run(
            """
            resolveCompress(compressed);
            const added = await pending;
            sandbox.__flushRafs();
            process.stdout.write(JSON.stringify({
              added,
              parked: describe(sandbox.taskImages.A),
              composer: describe(vm.runInContext('selectedImages', sandbox)),
            }));
            """
        )
        self.assertEqual(
            result["parked"],
            [{"size": 300, "file": "big-compressed.png", "preview": True}],
        )
        self.assertEqual(result["composer"], [])

    def test_a_copy_already_back_on_screen_is_updated_and_shown_again(self) -> None:
        result = _run(
            """
            // back on A before the compression is over: a copy of the parked copy is on screen
            vm.runInContext('selectedImages = taskImages.A.map((image) => Object.assign({}, image))', sandbox);
            const rendersBefore = sandbox.__replacedContents.length;
            resolveCompress(compressed);
            await pending;
            sandbox.__flushRafs();
            process.stdout.write(JSON.stringify({
              composer: describe(vm.runInContext('selectedImages', sandbox)),
              rendered: sandbox.__replacedContents.slice(rendersBefore).map((entry) => entry.id),
            }));
            """
        )
        self.assertEqual(
            result["composer"],
            [{"size": 300, "file": "big-compressed.png", "preview": True}],
        )
        self.assertTrue(result["rendered"])

    def test_a_failed_compression_takes_the_parked_copy_away_and_says_so(self) -> None:
        result = _run(
            """
            rejectCompress(new Error('decode failed'));
            await pending;
            sandbox.__flushRafs();
            process.stdout.write(JSON.stringify({
              parked: sandbox.taskImages.A.length,
              statuses: sandbox.__statusCalls.map((call) => call.type),
            }));
            """
        )
        self.assertEqual(result, {"parked": 0, "statuses": ["error"]})

    def test_control_an_image_removed_meanwhile_leaves_nothing(self) -> None:
        result = _run(
            """
            sandbox.taskImages = { A: [] };  // the reviewer removed it before the switch
            const urlsBefore = sandbox.__createdUrls.length;
            resolveCompress(compressed);
            const added = await pending;
            process.stdout.write(JSON.stringify({
              added,
              parked: sandbox.taskImages.A.length,
              urls: sandbox.__createdUrls.length - urlsBefore,
              statuses: sandbox.__statusCalls.length,
            }));
            """
        )
        self.assertEqual(
            result, {"added": False, "parked": 0, "urls": 0, "statuses": 0}
        )


if __name__ == "__main__":
    unittest.main()
