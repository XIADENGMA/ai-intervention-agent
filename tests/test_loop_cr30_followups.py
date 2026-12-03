"""UI 下线后仍保留的后端路由，必须在注释里写明保留的理由；排障文档 §13 只讲后端。

五个路由的装饰器正上方有一段注释，说明它为什么还在；
中英文排障文档 §13 说明应用内面板已移除，也不再把 UI 当作复现路径。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TROUBLE_EN = REPO_ROOT / "docs" / "troubleshooting.md"
TROUBLE_ZH = REPO_ROOT / "docs" / "troubleshooting.zh-CN.md"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


class TestTroubleshootingDocsMigrated(unittest.TestCase):
    """``docs/troubleshooting.*`` § 13 只讲后端接口。"""

    def test_en_doc_has_status_note(self) -> None:
        content = _read(TROUBLE_EN)
        self.assertIn(
            "in-app dashboards that consumed these endpoints were removed",
            content,
            "docs/troubleshooting.md § 13 必须说明应用内面板已移除",
        )
        # 不应再引用已删除的系统端点载荷契约测试路径
        self.assertNotIn(
            "tests/test_system_endpoint_payload_contract_r154.py",
            content,
            "§ 13 不应再引导读者跑已删除的测试文件",
        )

    def test_zh_doc_has_status_note(self) -> None:
        content = _read(TROUBLE_ZH)
        self.assertIn(
            "消费这些端点的应用内面板已移除",
            content,
            "docs/troubleshooting.zh-CN.md § 13 必须说明应用内面板已移除",
        )
        self.assertNotIn(
            "tests/test_system_endpoint_payload_contract_r154.py",
            content,
            "§ 13 不应再引导读者跑已删除的测试文件",
        )

    def test_en_doc_no_longer_promises_ui_repro(self) -> None:
        """§ 13 不应再用"Activity Dashboard's Recent logs row stays '—'"
        这种 UI 复现路径作为主症状（UI 已不存在）。"""
        content = _read(TROUBLE_EN)
        # 整段连续 UI 文案不应再作为"症状"列表项出现
        self.assertNotRegex(
            content,
            r"-\s+The\s+Activity\s+Dashboard's\s+`Recent\s+logs`\s+row\s+stays",
            "§ 13 不应再以 Activity Dashboard UI 行作为复现症状",
        )

    def test_zh_doc_no_longer_promises_ui_repro(self) -> None:
        content = _read(TROUBLE_ZH)
        self.assertNotRegex(
            content,
            r"-\s+Activity\s+Dashboard\s+的「近期日志」行一直显示",
            "§ 13 不应再以 Activity Dashboard UI 行作为复现症状",
        )


if __name__ == "__main__":
    unittest.main()
