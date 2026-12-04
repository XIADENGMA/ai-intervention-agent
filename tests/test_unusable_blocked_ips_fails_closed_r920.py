"""``blocked_ips`` 含无法解析条目时须 fail-closed，与整段 ``network_security`` 不可读同等保守。

不得静默丢掉坏条目（否则应拦 IP 会放行）。非法名单走 ``_network_security_when_unreadable``：
运行中沿用上一份；冷启动仅本机回环。ERROR 日志写路径与条目位置，不写条目内容。
``_judge_ip_entry`` 与 ``normalize_ip_entries`` 共用同一判断。

测试覆盖冷启动、reload、保存、随机序列、真实 Web UI 与配置文档说明。

The Rust cutover removed the Python code that this file tested. Only the checks that the guides state the rule stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parent.parent


# ---- H. 文档 -------------------------------------------------------------------------------------


class TestTheGuidesSayWhatAnUnusableBlockListDoes:
    @pytest.mark.parametrize(
        ("name", "now", "before"),
        [
            (
                "configuration.md",
                "A `blocked_ips` that is not a list, or that has an entry that is not an IP address or network, is treated the same way",
                "are read as written. `allowed_networks",
            ),
            (
                "configuration.zh-CN.md",
                "`blocked_ips` 不是列表、或有不是 IP 地址也不是网段的条目时同样处理",
                "照常读取。`allowed_networks",
            ),
        ],
    )
    def test_the_rule_is_stated(self, name: str, now: str, before: str) -> None:
        """旧代码：只说 ``allowed_networks`` 写坏了怎么办，没有例外。"""
        text = (REPO / "docs" / name).read_text(encoding="utf-8")

        assert now in text
        assert before not in text

    @pytest.mark.parametrize(
        ("name", "exception"),
        [
            ("configuration.md", "(`blocked_ips` is the exception, see below)"),
            ("configuration.zh-CN.md", "（`blocked_ips` 是例外，见下）"),
        ],
    )
    def test_the_per_key_rule_names_its_exception(
        self, name: str, exception: str
    ) -> None:
        """旧代码：“只有那一项退回安全的值”，没有说 ``blocked_ips`` 不是这样。"""
        text = (REPO / "docs" / name).read_text(encoding="utf-8")

        assert exception in text
