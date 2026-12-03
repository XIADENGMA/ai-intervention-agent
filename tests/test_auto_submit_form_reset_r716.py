"""倒计时自动提交成功后必须像手动提交一样重置表单（文本框与图片）。

Web UI 手动提交（``app.js`` 的 ``submitFeedback``）与 VS Code ``submitWithData`` 成功后都会清空表单。
自动提交（``multi_task.js`` 的 ``submitTaskFeedback``）若只删内存草稿而不清屏，下一任务可能再次送出旧文字和图片。

契约：

- 自动提交成功且提交当前活动任务 → 清空文本框并释放图片列表。
- 提交的不是当前活动任务 → 不碰其他任务标签上的表单。
- 提交失败（``success: false`` 或网络异常）→ 保留文本和图片。
- VS Code webview 提交成功路径同样重置表单。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import unittest

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function


class TestSourceContract(unittest.TestCase):
    def test_vscode_submit_success_resets_text_images_and_options(self) -> None:
        source = _vscode_source()
        # The success branch lives in ``finishSuccessfulSubmit`` (taken out of the
        # 253-line ``submitWithData``); the submit path must still end in it.
        self.assertIn(
            "return finishSuccessfulSubmit(",
            _extract_function(source, "submitWithData"),
        )
        body = _extract_function(source, "finishSuccessfulSubmit")
        self.assertIn("textarea.value = ''", body)
        self.assertIn("uploadedImages = []", body)
        self.assertIn("checkbox.checked = false", body)


if __name__ == "__main__":
    unittest.main()
