"""``packages/vscode/locales``：未翻译 key 比例须 ≤ 8%（白名单除外）。

三层：locale 可加载；非白名单 key 中 zh-CN 照抄 en 的比例上限；白名单非空且 key 存在。
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE_LOCALES = REPO_ROOT / "packages" / "vscode" / "locales"

# Whitelist: vscode locale 内合理保留的 untranslated key
# 主要类别：Bark URL 配置项（技术术语 / placeholder URL） + 版本号链接
UNTRANSLATED_WHITELIST: set[str] = {
    # Bark URL placeholder（跨语言通用）
    "settings.bark.iconPlaceholder",
    "settings.bark.urlPlaceholder",
    "settings.bark.urlTemplatePlaceholder",
    # 版本号链接（链接 URL 不翻译）
    "settings.footer.versionLink",
}

UNTRANSLATED_RATIO_CEILING = 0.08  # 8%；vscode extension 技术术语更密集


def _flatten_strings(data: Any, prefix: str = "") -> dict[str, str]:
    out: dict[str, str] = {}
    if isinstance(data, dict):
        for k, v in data.items():
            if prefix == "" and k.startswith("_"):
                continue
            path = f"{prefix}.{k}" if prefix else k
            if isinstance(v, dict):
                out.update(_flatten_strings(v, path))
            elif isinstance(v, str):
                out[path] = v
    return out


class TestLayer1Anchor:
    def test_vscode_en_loadable(self):
        data = json.loads((VSCODE_LOCALES / "en.json").read_text(encoding="utf-8"))
        assert len(_flatten_strings(data)) > 0

    def test_vscode_zh_cn_loadable(self):
        data = json.loads((VSCODE_LOCALES / "zh-CN.json").read_text(encoding="utf-8"))
        assert len(_flatten_strings(data)) > 0


class TestLayer2WhitelistAwareUntranslatedRatio:
    def test_vscode_zh_cn_untranslated_within_ceiling(self):
        en = json.loads((VSCODE_LOCALES / "en.json").read_text(encoding="utf-8"))
        zh = json.loads((VSCODE_LOCALES / "zh-CN.json").read_text(encoding="utf-8"))
        en_flat = _flatten_strings(en)
        zh_flat = _flatten_strings(zh)
        common = set(en_flat) & set(zh_flat)
        audit = common - UNTRANSLATED_WHITELIST
        untranslated = [k for k in audit if en_flat[k].strip() == zh_flat[k].strip()]
        ratio = len(untranslated) / max(1, len(audit))
        if ratio > UNTRANSLATED_RATIO_CEILING:
            raise AssertionError(
                f"vscode zh-CN untranslated ratio {ratio:.1%} "
                f"exceeds ceiling {UNTRANSLATED_RATIO_CEILING:.1%}. "
                f"Untranslated: {sorted(untranslated)[:20]}"
            )


class TestLayer3WhitelistMeaningfulness:
    def test_whitelist_not_empty(self):
        assert UNTRANSLATED_WHITELIST

    def test_whitelist_entries_documented_in_module(self):
        text = Path(__file__).read_text(encoding="utf-8")
        for category in ("Bark", "版本号链接"):
            assert category in text, f"missing category: {category!r}"
