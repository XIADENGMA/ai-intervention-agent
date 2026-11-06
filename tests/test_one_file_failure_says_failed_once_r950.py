"""R950 回归护栏：一张图片处理失败时，汇总提示只说一次「失败」。

背景：上传单个文件时，``handleFileUpload`` 最后用「处理 {文件名} 失败：{原因}」汇总（R736：保留刚才
显示过的原因）。原因取自 ``_lastImageFailureReason``，也就是刚才显示的整句；校验类失败显示的就是原因
本身（「不支持的格式」），压缩失败显示的是「图片处理失败: {原因}」，于是汇总成「处理 x.png 失败：
图片处理失败: 无法读取这张图片……」。R949 让解不开的图片走到这条路，这句话就更常见了。

现在 ``_reportImageFailure`` 可以另给汇总要用的原因，压缩失败给的是原因本身；校验类失败不变。
"""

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
