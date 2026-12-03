"""network_security 写成非表类型时与不可读文件同样 fail-closed。

刚启动：只放行本机回环；运行中：沿用上一份有效配置；日志 ERROR 写明类型，不写该行内容；
其它 TOML 段照常读；保存网络设置可把该行改回合法表。含真实 Web UI 与随机状态机对照。

The Rust cutover removed the Python code that this file tested. Only the check that the guides state the rule stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parent.parent


# ---- F. 文档 ----------------------------------------------------------------------------------


class TestTheGuidesSayItIsTreatedLikeAFileThatCannotBeRead:
    @pytest.mark.parametrize(
        ("name", "now", "before"),
        [
            (
                "configuration.md",
                "A `network_security` that is not a table (a string, a number, an array, an array of tables) is treated like an unreadable section",
                "is ignored, as if the section were missing",
            ),
            (
                "configuration.zh-CN.md",
                "`network_security` 写成不是表的东西（字符串、数字、数组、表的数组）也一样处理",
                "整段不是表时整段被忽略",
            ),
        ],
    )
    def test_the_rule_is_stated(self, name: str, now: str, before: str) -> None:
        """旧代码：“整段被忽略，和没有这一段一样”。"""
        text = (REPO / "docs" / name).read_text(encoding="utf-8")

        assert now in text
        assert before not in text
