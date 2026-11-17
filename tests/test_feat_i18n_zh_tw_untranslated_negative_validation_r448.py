"""``test_feat_i18n_zh_tw_untranslated_audit_r366`` 的负面自验证。

用合成 zh-TW locale 检查未翻译比例：高漂移应超过 8% 上限并失败，合理翻译与 7% 内应通过，
``_flatten_strings`` 跳过 ``_meta``。复用 audit 测试里的 helper 与上限常量。
"""

from __future__ import annotations

import unittest

# 复用 audit 测试里的 helper 与常量，与 production audit 同源
from tests.test_feat_i18n_zh_tw_untranslated_audit_r366 import (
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


# Case 1: 完全未翻译 (zh-TW = en, 100% drift)
SYNTH_EN_FULLY_DRIFTED = {
    "settings.title": "Settings",
    "feedback.submit": "Submit",
    "task.create": "Create Task",
    "notification.test": "Test Notification",
    "header.menu": "Menu",
}
SYNTH_ZH_TW_FULLY_DRIFTED = dict(SYNTH_EN_FULLY_DRIFTED)  # 复制 en 给 zh-TW

# Case 2: 部分未翻译 (50% drift)
SYNTH_EN_HALF_DRIFTED = {
    "a.b1": "Hello",
    "a.b2": "World",
    "a.b3": "Foo",
    "a.b4": "Bar",
}
SYNTH_ZH_TW_HALF_DRIFTED = {
    "a.b1": "Hello",  # untranslated
    "a.b2": "世界",  # translated（繁体）
    "a.b3": "Foo",  # untranslated
    "a.b4": "酒吧",  # translated
}

# Case 3: 平衡（合理繁体翻译）
SYNTH_EN_BALANCED = {
    "a.greeting": "Hello",
    "a.farewell": "Goodbye",
    "a.thanks": "Thanks",
}
SYNTH_ZH_TW_BALANCED = {
    "a.greeting": "您好",  # 繁体常用 "您好" 而非 "你好"
    "a.farewell": "再見",
    "a.thanks": "謝謝",
}

# Case 4: 接近 ceiling（7%，在 8% 内），验证 ceiling 容差
SYNTH_EN_NEAR_CEILING = dict.fromkeys(
    (f"key{i}" for i in range(100)),
    "value-X",
)
SYNTH_ZH_TW_NEAR_CEILING = {
    f"key{i}": "value-X" if i < 7 else f"翻譯-{i}" for i in range(100)
}

# Case 5: 含 _meta 元数据的 zh-TW locale
SYNTH_ZH_TW_WITH_META = {
    "_meta": {"_version": "1.0", "_lang": "zh-TW", "_region": "TW"},
    "settings": {
        "title": "設定",
        "language": "繁體中文",
    },
    "buttons": {
        "save": "儲存",
        "cancel": "取消",
    },
}


# ───────────────────────── Test cases ─────────────────────────


class TestR448SyntheticFullyDrifted(unittest.TestCase):
    """100% 未翻译合成数据须超过 8% 上限并失败。"""

    def test_synthetic_fully_drifted_detected(self) -> None:
        ratio = _untranslated_ratio(
            SYNTH_EN_FULLY_DRIFTED,
            SYNTH_ZH_TW_FULLY_DRIFTED,
            UNTRANSLATED_WHITELIST,
        )
        self.assertGreater(
            ratio,
            UNTRANSLATED_RATIO_CEILING,
            f"算法应把完全未翻译 (ratio = {ratio:.0%}) 判为 violation，"
            f"但未识别。期望 ratio > {UNTRANSLATED_RATIO_CEILING:.0%}。",
        )
        self.assertAlmostEqual(
            ratio,
            1.0,
            delta=0.01,
            msg=f"sanity: 完全 drift 的 ratio 应接近 1.0, 实际 {ratio:.2%}",
        )


class TestR448SyntheticHalfDrifted(unittest.TestCase):
    """50% 未翻译合成数据须超过 8% 上限并失败。"""

    def test_synthetic_half_drifted_above_ceiling(self) -> None:
        ratio = _untranslated_ratio(
            SYNTH_EN_HALF_DRIFTED,
            SYNTH_ZH_TW_HALF_DRIFTED,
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
            f"50% drift (ratio = {ratio:.0%}) 超过 {UNTRANSLATED_RATIO_CEILING:.0%} "
            f"上限时应判为 violation，但未识别。",
        )


class TestR448SyntheticBalanced(unittest.TestCase):
    """合理繁体翻译不应触发失败。"""

    def test_synthetic_balanced_below_ceiling(self) -> None:
        ratio = _untranslated_ratio(
            SYNTH_EN_BALANCED,
            SYNTH_ZH_TW_BALANCED,
            UNTRANSLATED_WHITELIST,
        )
        self.assertLessEqual(
            ratio,
            UNTRANSLATED_RATIO_CEILING,
            f"sanity: 平衡合成繁体翻译 ratio = {ratio:.2%} 应 ≤ "
            f"{UNTRANSLATED_RATIO_CEILING:.0%} (smoke check; 防止 helpers "
            f"对合理翻译误报)。",
        )


class TestR448SyntheticNearCeiling(unittest.TestCase):
    """7% drift 在 8% ceiling 内 → 不应 fire（zh-TW 容差与 VS Code 对称）。"""

    def test_synthetic_7_percent_within_8_percent_ceiling(self) -> None:
        ratio = _untranslated_ratio(
            SYNTH_EN_NEAR_CEILING,
            SYNTH_ZH_TW_NEAR_CEILING,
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
            f"sanity: zh-TW 8% ceiling 应容忍 7% drift, 实际 {ratio:.2%}",
        )


class TestR448MetaFieldFiltering(unittest.TestCase):
    """``_flatten_strings`` 应跳过 zh-TW locale 的 ``_meta``。"""

    def test_zh_tw_meta_field_filtered_out(self) -> None:
        flat = _flatten_strings(SYNTH_ZH_TW_WITH_META)
        for excluded in ("_meta._version", "_meta._lang", "_meta._region"):
            self.assertNotIn(
                excluded,
                flat,
                f"`_flatten_strings` 必须跳过 _meta 元数据，但实际包含 {excluded}。",
            )
        # 真实业务字段应被保留
        self.assertIn("settings.title", flat)
        self.assertIn("settings.language", flat)
        self.assertIn("buttons.save", flat)


if __name__ == "__main__":
    unittest.main()
