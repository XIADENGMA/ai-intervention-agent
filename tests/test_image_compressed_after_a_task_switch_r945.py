"""切任务时正在压缩的图片也应提交压缩后的文件，不能留下原图。

``addImageToList`` 先登记条目再 ``await compressImage``。压缩结束时若 ``isImageItemActive`` 为假会
直接返回。换任务时 ``saveComposerState`` / ``restoreComposerInputs`` 按 id 拷贝条目，压缩结果可能写
在已脱离列表的对象上，``taskImages`` 里仍是原图且无预览；提交会带上几 MB 原图而非 2 MB 上限内的
压缩体。

压缩完成后，``selectedImages`` 与同 id 的 ``taskImages`` 拷贝应一起换成压缩文件与预览；失败则移除
拷贝并提示；用户已删的图片不保留也不提示。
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
