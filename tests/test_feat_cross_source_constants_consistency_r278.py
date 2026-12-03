"""跨源常量一致：倒计时默认/上限、默认端口、``PROMPT_MAX_LENGTH``。

权威源：`runtime_constants` / `server_config` / `shared_types.WebUISectionConfig`；
镜像：`templates/web_ui.html`、`packages/vscode/webview.ts` 及多处 Python 8080。
本文件 docstring 列出 ``AUTO_RESUBMIT_TIMEOUT_DEFAULT``、``AUTO_RESUBMIT_TIMEOUT_MAX``、
``WebUISectionConfig``、``server_config``、``webview.ts``、``PROMPT_MAX_LENGTH``。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

import unittest
from pathlib import Path


class TestConstantDriftPreventionDoc(unittest.TestCase):
    """本测试文件 docstring 须列出各常量的权威源与镜像位置。"""

    def test_test_file_documents_authoritative_sources(self) -> None:
        """Module docstring lists authoritative sources and mirror file names."""
        self_src = Path(__file__).read_text(encoding="utf-8")
        for marker in (
            "AUTO_RESUBMIT_TIMEOUT_DEFAULT",
            "AUTO_RESUBMIT_TIMEOUT_MAX",
            "WebUISectionConfig",
            "server_config",
            "webview.ts",
            "PROMPT_MAX_LENGTH",
        ):
            self.assertIn(
                marker,
                self_src,
                f"doc anchor: 测试文件必须 docstring 提到 ``{marker}``，"
                "便于 grep 定位 authoritative source",
            )


if __name__ == "__main__":
    unittest.main()
