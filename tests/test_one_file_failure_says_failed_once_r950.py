"""图片上传失败时，汇总提示不得重复嵌套「失败」字样。

压缩失败时 ``_reportImageFailure`` 应用裸原因作汇总，而不是带前缀的整句显示文案。"""

from __future__ import annotations

import unittest

from tests.test_image_upload_async_cancel_runtime_r452 import _node_available
from tests.test_image_upload_live_filelist_r736 import _run, _status_summary


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheOneFileSummary(unittest.TestCase):
    def test_a_failed_compression_is_summed_up_with_its_reason_alone(self) -> None:
        outcome = _run(
            """
            sandbox.__setCompressImage(async () => { throw new Error('status.imageUndecodable'); });
            const live = makeLiveFileList(['broken.png'], 'image/png');
            await drive(sandbox.__handleFileUpload(live));
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = outcome["statusCalls"]
        self.assertEqual([call["kind"] for call in calls], ["error", "error"])
        self.assertEqual(
            _status_summary(calls[0]),
            {
                "key": "status.imageError",
                "params": {"reason": "status.imageUndecodable"},
            },
        )
        self.assertEqual(
            _status_summary(calls[1]),
            {
                "key": "status.fileProcessFailed",
                "params": {
                    "filename": "broken.png",
                    "reason": "status.imageUndecodable",
                },
            },
        )

    def test_control_a_refused_format_still_repeats_the_reason_shown(self) -> None:
        outcome = _run(
            """
            const live = makeLiveFileList(['notes.txt'], 'text/plain');
            await drive(sandbox.__handleFileUpload(live));
            process.stdout.write(JSON.stringify({ statusCalls: sandbox.__statusCalls }));
            """
        )
        calls = outcome["statusCalls"]
        self.assertEqual(
            _status_summary(calls[1])["params"]["reason"], calls[0]["message"]
        )


if __name__ == "__main__":
    unittest.main()
