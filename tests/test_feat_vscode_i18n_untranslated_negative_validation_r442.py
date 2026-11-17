"""VS Code 未翻译比例 audit 的负面自验证。

用合成 locale 检查：高漂移应超过 8% 上限并失败，合理翻译与 7% 内应通过。
``_flatten_strings`` 跳过 ``_meta``；helper 与上限常量与 production audit 同源。
"""

from __future__ import annotations

import unittest

# helper 与常量与 production audit 同源
from tests.test_feat_vscode_i18n_untranslated_audit_r353 import (
    UNTRANSLATED_RATIO_CEILING,
    UNTRANSLATED_WHITELIST,
    _flatten_strings,
)


def _untranslated_ratio(
    en_flat: dict[str, str],
    zh_flat: dict[str, str],
    whitelist: set[str],
) -> float:
    """与 production audit 同算法的未翻译比例计算（本文件内联以免循环引用）。"""
    common_keys = [k for k in zh_flat if k in en_flat and k not in whitelist]
    if not common_keys:
        return 0.0
    untrans = sum(1 for k in common_keys if zh_flat[k] == en_flat[k])
    return untrans / len(common_keys)


# ───────────────────────── Synthetic inputs ─────────────────────────

# Case 1: 完全未翻译 (100% drift)，期望 ratio ≈ 1.0，须 > 8% ceiling
SYNTH_EN_FULLY_DRIFTED = {
    "extension.command.openSettings": "Open Settings",
    "extension.notification.title": "AI Intervention",
    "extension.action.submit": "Submit Feedback",
    "extension.webview.title": "Feedback Panel",
    "extension.status.connecting": "Connecting...",
}
SYNTH_ZH_FULLY_DRIFTED = dict(SYNTH_EN_FULLY_DRIFTED)  # 完全复制 en

# Case 2: 部分未翻译 (50% drift)，期望 ratio 0.5
SYNTH_EN_HALF_DRIFTED = {
    "vscode.menu.item1": "Settings",
    "vscode.menu.item2": "Help",
    "vscode.menu.item3": "About",
    "vscode.menu.item4": "Exit",
}
SYNTH_ZH_HALF_DRIFTED = {
    "vscode.menu.item1": "Settings",  # untranslated
    "vscode.menu.item2": "帮助",  # translated
    "vscode.menu.item3": "About",  # untranslated
    "vscode.menu.item4": "退出",  # translated
}

# Case 3: 合理翻译，期望 ratio = 0%
SYNTH_EN_BALANCED = {
    "ext.button.save": "Save",
    "ext.button.cancel": "Cancel",
    "ext.button.delete": "Delete",
}
SYNTH_ZH_BALANCED = {
    "ext.button.save": "保存",
    "ext.button.cancel": "取消",
    "ext.button.delete": "删除",
}

# Case 4: 7% drift 在 8% ceiling 内（VS Code 上限宽于 main app 5%）
# 应通过
SYNTH_EN_NEAR_CEILING = dict.fromkeys(
    (f"ext.key{i}" for i in range(100)),
    "value-A",
)
# 模拟 7 个 key 未翻译 (7% < 8% ceiling)
SYNTH_ZH_NEAR_CEILING = {
    f"ext.key{i}": "value-A" if i < 7 else f"翻译-{i}" for i in range(100)
}

# Case 5: 含 _meta 元数据的 VS Code locale
SYNTH_VSCODE_WITH_META = {
    "_meta": {"_version": "1.0", "_lang": "zh-CN", "_source": "vscode"},
    "extension": {
        "displayName": "AI 介入代理",
        "description": "智能反馈代理",
    },
    "commands": {
        "openSettings": "打开设置",
    },
}


# ───────────────────────── Test cases ─────────────────────────


class TestR442SyntheticFullyDrifted(unittest.TestCase):
    """100% 未翻译合成数据须超过 8% 上限并失败。"""

    def test_synthetic_fully_drifted_detected(self) -> None:
        ratio = _untranslated_ratio(
            SYNTH_EN_FULLY_DRIFTED,
            SYNTH_ZH_FULLY_DRIFTED,
            UNTRANSLATED_WHITELIST,
        )
        self.assertGreater(
            ratio,
            UNTRANSLATED_RATIO_CEILING,
            f"算法应把完全未翻译 (ratio = {ratio:.0%}) 判为 violation，但未识别；"
            f"期望 ratio > {UNTRANSLATED_RATIO_CEILING:.0%}。",
        )
        self.assertAlmostEqual(
            ratio,
            1.0,
            delta=0.01,
            msg=f"sanity: 完全 drift 的 ratio 应接近 1.0, 实际 {ratio:.2%}",
        )


class TestR442SyntheticHalfDrifted(unittest.TestCase):
    """50% 未翻译合成数据须超过 8% 上限并失败。"""

    def test_synthetic_half_drifted_above_ceiling(self) -> None:
        ratio = _untranslated_ratio(
            SYNTH_EN_HALF_DRIFTED,
            SYNTH_ZH_HALF_DRIFTED,
            UNTRANSLATED_WHITELIST,
        )
        self.assertAlmostEqual(
            ratio,
            0.5,
            delta=0.01,
            msg=f"合成 50% drift 应该 ratio = 0.5, 实际 {ratio:.2%}",
        )
        self.assertGreater(
            ratio,
            UNTRANSLATED_RATIO_CEILING,
            f"算法应把 50% drift (ratio = {ratio:.0%}) 判为超过 "
            f"{UNTRANSLATED_RATIO_CEILING:.0%} 上限，但未识别。",
        )


class TestR442SyntheticBalanced(unittest.TestCase):
    """合理翻译不应触发失败。"""

    def test_synthetic_balanced_below_ceiling(self) -> None:
        ratio = _untranslated_ratio(
            SYNTH_EN_BALANCED,
            SYNTH_ZH_BALANCED,
            UNTRANSLATED_WHITELIST,
        )
        self.assertLessEqual(
            ratio,
            UNTRANSLATED_RATIO_CEILING,
            f"sanity: 平衡合成翻译 ratio = {ratio:.2%} 应 ≤ "
            f"{UNTRANSLATED_RATIO_CEILING:.0%} (smoke check; 防止 helpers "
            f"对合理翻译误报)。",
        )


class TestR442SyntheticNearCeiling(unittest.TestCase):
    """VS Code 特有：7% drift 在 8% ceiling 内 → 不应 fire (vs main app 5%)。"""

    def test_synthetic_7_percent_within_8_percent_ceiling(self) -> None:
        ratio = _untranslated_ratio(
            SYNTH_EN_NEAR_CEILING,
            SYNTH_ZH_NEAR_CEILING,
            UNTRANSLATED_WHITELIST,
        )
        self.assertAlmostEqual(
            ratio,
            0.07,
            delta=0.005,
            msg=f"合成 7% drift 应该 ratio ≈ 0.07, 实际 {ratio:.2%}",
        )
        self.assertLessEqual(
            ratio,
            UNTRANSLATED_RATIO_CEILING,
            f"sanity: VS Code 8% ceiling 应该容忍 7% drift "
            f"(vs main app 5% 不容忍), 实际 {ratio:.2%} > "
            f"{UNTRANSLATED_RATIO_CEILING:.0%}",
        )


class TestR442MetaFieldFiltering(unittest.TestCase):
    """``_flatten_strings`` 应跳过 VS Code locale 的 ``_meta``。"""

    def test_vscode_meta_field_filtered_out(self) -> None:
        flat = _flatten_strings(SYNTH_VSCODE_WITH_META)
        for excluded in ("_meta._version", "_meta._lang", "_meta._source"):
            self.assertNotIn(
                excluded,
                flat,
                f"`_flatten_strings` 必须跳过 _meta 元数据，但实际包含 {excluded}；"
                f"_meta 若计入 untranslated ratio 会污染结果。",
            )
        # 真实业务字段应被保留
        self.assertIn("extension.displayName", flat)
        self.assertIn("extension.description", flat)
        self.assertIn("commands.openSettings", flat)


if __name__ == "__main__":
    unittest.main()
