"""合成输入反向验证 i18n 未翻译比例审计的 helpers。

正例测试只检查当前 locale 是否 ≤5%。本文件用 drift 场景检查
``_flatten_strings``、``UNTRANSLATED_WHITELIST``、``UNTRANSLATED_RATIO_CEILING``
在 helper 被破坏时仍会失败：全未译、半未译、正常翻译、``_meta`` 过滤。
不重复生产层测试，不修改 ``test_feat_i18n_untranslated_keys_audit_r350.py``。
"""

from __future__ import annotations

import unittest

# 与生产审计测试共用 helpers
from tests.test_feat_i18n_untranslated_keys_audit_r350 import (
    UNTRANSLATED_RATIO_CEILING,
    UNTRANSLATED_WHITELIST,
    _flatten_strings,
)


def _untranslated_ratio(
    en_flat: dict[str, str],
    zh_flat: dict[str, str],
    whitelist: set[str],
) -> float:
    """非白名单 key 中 zh 与 en 同值的占比。"""
    common_keys = [k for k in zh_flat if k in en_flat and k not in whitelist]
    if not common_keys:
        return 0.0
    untrans = sum(1 for k in common_keys if zh_flat[k] == en_flat[k])
    return untrans / len(common_keys)


# Synthetic inputs


# Case 1: 完全未翻译 (100% drift)，期望 ratio 接近 1.0
SYNTH_EN_FULLY_DRIFTED = {
    "settings.title": "Settings",
    "settings.save": "Save",
    "settings.cancel": "Cancel",
    "header.title": "AI Agent",
    "footer.copyright": "Copyright 2026",
}
SYNTH_ZH_FULLY_DRIFTED = dict(SYNTH_EN_FULLY_DRIFTED)  # 完全复制 en

# Case 2: 部分未翻译 (50% drift)，期望 ratio 0.5
SYNTH_EN_HALF_DRIFTED = {
    "a.key1": "Hello",
    "a.key2": "World",
    "a.key3": "Foo",
    "a.key4": "Bar",
}
SYNTH_ZH_HALF_DRIFTED = {
    "a.key1": "Hello",  # untranslated
    "a.key2": "世界",  # translated
    "a.key3": "Foo",  # untranslated
    "a.key4": "酒吧",  # translated
}

# Case 3: 平衡（合理翻译），期望 ratio 0.0（或几乎 0）
SYNTH_EN_BALANCED = {
    "a.greeting": "Hello",
    "a.farewell": "Goodbye",
    "a.thanks": "Thanks",
}
SYNTH_ZH_BALANCED = {
    "a.greeting": "你好",
    "a.farewell": "再见",
    "a.thanks": "谢谢",
}

# Case 4: 含 _meta 元数据的 nested JSON
SYNTH_NESTED_WITH_META = {
    "_meta": {"_version": "1.0", "_lang": "zh-CN"},
    "settings": {
        "title": "设置",
        "save": "保存",
    },
    "header": {
        "title": "AI 代理",
    },
}


# Test cases


class TestR438SyntheticFullyDrifted(unittest.TestCase):
    """完全复制 en 的 zh 必须被判为超比例。"""

    def test_synthetic_fully_drifted_detected(self) -> None:
        ratio = _untranslated_ratio(
            SYNTH_EN_FULLY_DRIFTED,
            SYNTH_ZH_FULLY_DRIFTED,
            UNTRANSLATED_WHITELIST,
        )
        self.assertGreater(
            ratio,
            UNTRANSLATED_RATIO_CEILING,
            f"未翻译检测应把完全未翻译 (ratio = {ratio:.0%}) 标为 violation，"
            f"但未识别。期望 ratio > {UNTRANSLATED_RATIO_CEILING:.0%}。",
        )
        # 同时 sanity: ratio 应接近 1.0
        self.assertAlmostEqual(
            ratio,
            1.0,
            delta=0.01,
            msg=f"sanity: 完全 drift 的 ratio 应接近 1.0, 实际 {ratio:.2%}",
        )


class TestR438SyntheticHalfDrifted(unittest.TestCase):
    """50% 未翻译必须超过 5% 上限。"""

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
            f"未翻译检测应把 50% drift (ratio = {ratio:.0%}) 标为超过 "
            f"{UNTRANSLATED_RATIO_CEILING:.0%} 上限，但未识别。",
        )


class TestR438SyntheticBalanced(unittest.TestCase):
    """正常翻译的合成数据应落在 5% 以内。"""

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


class TestR438MetaFieldFiltering(unittest.TestCase):
    """``_flatten_strings`` 必须跳过 ``_meta`` 字段。"""

    def test_meta_field_filtered_out(self) -> None:
        flat = _flatten_strings(SYNTH_NESTED_WITH_META)
        self.assertNotIn(
            "_meta._version",
            flat,
            "`_flatten_strings` 必须跳过 _meta 元数据，但实际包含 _meta._version。"
            "若元数据计入 untranslated ratio 会污染结果。",
        )
        self.assertNotIn(
            "_meta._lang",
            flat,
            "`_flatten_strings` 必须跳过 _meta._lang",
        )
        # 真实业务字段应被保留
        self.assertIn("settings.title", flat)
        self.assertIn("settings.save", flat)
        self.assertIn("header.title", flat)


if __name__ == "__main__":
    unittest.main()
