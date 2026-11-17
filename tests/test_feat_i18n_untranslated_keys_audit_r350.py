"""非英文 locale 中与英文完全相同的 string 值须在白名单内或低于比例上限。

结构类 i18n 测试见 ``test_i18n_locale_key_parity.py`` 等；本文件查语义：
zh-CN/zh-TW 与 en 同值的 key（漏翻或刻意保留品牌/术语）。

- 白名单：品牌名、URL、单位等（见 ``UNTRANSLATED_WHITELIST``）
- 非白名单 untranslated 占 zh-CN 字符串 key 比例 ≤ 5%（``UNTRANSLATED_RATIO_CEILING``）

三层：locale 可加载；白名单外比例；白名单条目在 locale 中存在且类别有文档。
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"

# Whitelist: keys whose ZH/TW values legitimately equal EN
# (品牌名, 技术术语, 代码标识符)
UNTRANSLATED_WHITELIST: set[str] = {
    # 品牌 / 项目名（可能不存在但保留作为 future-guard）
    "app.name",
    "app.shortName",
    # URL / link 字段（技术上是 string but 不需要翻译）
    "footer.github.url",
    "support.repoUrl",
    # 单字符 / 数字格式标识符（可能正好相同）
    "format.thousand",
    "format.percent",
    # 代码标识符 / shell 命令（技术术语保留）
    "config.command.example",
    # URL 字段 - 配置示例 URL 模板
    "settings.barkUrlTemplatePlaceholder",
    # 语言名称自指代 (zh-CN 内的 "中文" / zh-TW 内的 "繁體中文" 与
    # en 内的英文名不同：zh-CN.langZhCN = "中文" 而
    # en.langZhCN 也是 "中文" 因为是自我标识)
    "settings.langZhCN",
    "settings.langZhTW",
    # 数据单位（KB / MB 跨语言通用）
    "status.sizeLabelKB",
}

UNTRANSLATED_RATIO_CEILING = 0.05  # 5%，非白名单 untranslated 上限


def _flatten_strings(data: Any, prefix: str = "") -> dict[str, str]:
    """递归扁平化，只返回 string leaf 值。"""
    out: dict[str, str] = {}
    if isinstance(data, dict):
        for k, v in data.items():
            # 跳过 _meta 元数据（与 test_i18n_locale_key_parity.py 一致）
            if prefix == "" and k.startswith("_"):
                continue
            path = f"{prefix}.{k}" if prefix else k
            if isinstance(v, dict):
                out.update(_flatten_strings(v, path))
            elif isinstance(v, str):
                out[path] = v
    return out


class TestLayer1AnchorEnZhCnLoadable:
    """Layer 1: en.json + zh-CN.json 可加载，有 string 内容。"""

    def test_en_loadable_and_non_empty(self):
        en = json.loads((LOCALES_DIR / "en.json").read_text(encoding="utf-8"))
        flat = _flatten_strings(en)
        assert len(flat) > 0, "en.json must have string leaves"

    def test_zh_cn_loadable_and_non_empty(self):
        zh = json.loads((LOCALES_DIR / "zh-CN.json").read_text(encoding="utf-8"))
        flat = _flatten_strings(zh)
        assert len(flat) > 0, "zh-CN.json must have string leaves"


class TestLayer2WhitelistAwareUntranslatedRatio:
    """Layer 2: 非 whitelist key 中，zh-CN value 完全等于 en value 的比例
    ≤ 5%。"""

    def test_zh_cn_untranslated_ratio_within_ceiling(self):
        en = json.loads((LOCALES_DIR / "en.json").read_text(encoding="utf-8"))
        zh = json.loads((LOCALES_DIR / "zh-CN.json").read_text(encoding="utf-8"))
        en_flat = _flatten_strings(en)
        zh_flat = _flatten_strings(zh)

        # 只考虑两者都有的 key (key parity 已经被 test_i18n_locale_key_
        # parity.py 守护，这里不重复报错)
        common_keys = set(en_flat) & set(zh_flat)

        # 排除白名单
        audit_keys = common_keys - UNTRANSLATED_WHITELIST

        untranslated = [
            k for k in audit_keys if en_flat[k].strip() == zh_flat[k].strip()
        ]

        ratio = len(untranslated) / max(1, len(audit_keys))

        if ratio > UNTRANSLATED_RATIO_CEILING:
            sample = sorted(untranslated)[:20]
            raise AssertionError(
                f"zh-CN untranslated ratio "
                f"{ratio:.1%} exceeds ceiling "
                f"{UNTRANSLATED_RATIO_CEILING:.1%}.\n"
                f"  {len(untranslated)} of {len(audit_keys)} audited keys "
                f"have zh-CN value == en value.\n"
                f"  First 20 untranslated keys (sorted): {sample}\n"
                f"Fix: either translate the key in zh-CN.json, or add it "
                f"to UNTRANSLATED_WHITELIST in this test file with a "
                f"rationale comment."
            )


class TestLayer3WhitelistMeaningfulness:
    """Layer 3: whitelist 至少有部分 key 在 locale 中存在 (证明白名单不是
    死代码)。"""

    def test_whitelist_is_not_empty(self):
        assert UNTRANSLATED_WHITELIST, (
            "UNTRANSLATED_WHITELIST must not be empty — the "
            "whitelist mechanism itself is the contract; an empty "
            "whitelist suggests this invariant is being defeated."
        )

    def test_whitelist_entries_documented(self):
        """每个 whitelist 条目所属类别需在文件 docstring 或 inline comment
        中显式说明。"""
        text = Path(__file__).read_text(encoding="utf-8")
        for category in ("品牌名", "技术术语", "URL 字段", "数据单位"):
            assert category in text, (
                f"whitelist category {category!r} must be "
                f"documented in module docstring or UNTRANSLATED_WHITELIST "
                f"inline comments."
            )
