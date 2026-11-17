"""VS Code ``zh-TW.json`` 未翻译 key 审计。

三层：

1. ``packages/vscode/locales`` 的 ``en.json`` 与 ``zh-TW.json`` 可加载；
2. 除白名单外，zh-TW 仍等于 en 的 key 比例 ≤ 10%（高于主应用 zh-TW 的 8%）；
3. 白名单非空，且至少三分之一条目在 zh-TW 中存在。
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE_LOCALES = REPO_ROOT / "packages" / "vscode" / "locales"

UNTRANSLATED_WHITELIST: set[str] = {
    # Bark URL 示例占位，跨语言通用
    "settings.bark.iconPlaceholder",
    "settings.bark.urlPlaceholder",
    "settings.bark.urlTemplatePlaceholder",
    # 版本号链接（链接 URL 不翻译）
    "settings.footer.versionLink",
    # 语言名称自指代（zh-TW 内的 "繁體中文" 与 en 内的英文相关 key 一致）
    "settings.language.zhTW",
    "settings.language.zhCN",
    # 命令名 / 配置示例（技术 identifier 跨语言通用）
    "commands.openSettings",
    "commands.openConfigFile",
}

UNTRANSLATED_RATIO_CEILING = 0.10  # 10%; vscode zh-TW 容差最宽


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


class TestLayer1AnchorVscodeZhTwLoadable:
    """Layer 1: vscode en.json + zh-TW.json 可加载，有 string 内容。"""

    def test_vscode_zh_tw_loadable(self):
        zh_tw = json.loads((VSCODE_LOCALES / "zh-TW.json").read_text(encoding="utf-8"))
        flat = _flatten_strings(zh_tw)
        assert len(flat) > 0, "vscode zh-TW.json must have string leaves"

    def test_vscode_en_loadable(self):
        en = json.loads((VSCODE_LOCALES / "en.json").read_text(encoding="utf-8"))
        flat = _flatten_strings(en)
        assert len(flat) > 0, "vscode en.json must have string leaves"


class TestLayer2UntranslatedRatio:
    """Layer 2: 非 whitelist untranslated 比例 ≤ 10%。"""

    def test_vscode_zh_tw_under_ceiling(self):
        en = json.loads((VSCODE_LOCALES / "en.json").read_text(encoding="utf-8"))
        zh_tw = json.loads((VSCODE_LOCALES / "zh-TW.json").read_text(encoding="utf-8"))
        en_flat = _flatten_strings(en)
        zh_flat = _flatten_strings(zh_tw)
        shared_keys = set(en_flat.keys()) & set(zh_flat.keys())
        non_whitelist = [k for k in shared_keys if k not in UNTRANSLATED_WHITELIST]
        if not non_whitelist:
            return
        untranslated = [k for k in non_whitelist if en_flat[k] == zh_flat[k]]
        ratio = len(untranslated) / len(non_whitelist)
        if ratio > UNTRANSLATED_RATIO_CEILING:
            sample = sorted(untranslated)[:30]
            raise AssertionError(
                f"vscode zh-TW untranslated ratio = "
                f"{ratio:.1%} ({len(untranslated)} / "
                f"{len(non_whitelist)}), exceeds ceiling "
                f"{UNTRANSLATED_RATIO_CEILING:.0%}.\n"
                f"Sample (first 30):\n"
                + "\n".join(f"  {k}: {en_flat[k]!r}" for k in sample)
                + "\nFix: translate to 繁體中文 or add legitimate "
                "exception to UNTRANSLATED_WHITELIST."
            )


class TestLayer3WhitelistMeaningfulness:
    """Layer 3: whitelist 非空，至少 1/3 key 在 zh-TW 真实存在。"""

    def test_whitelist_not_empty(self):
        assert len(UNTRANSLATED_WHITELIST) > 0, "whitelist should not be empty"

    def test_whitelist_keys_exist_in_zh_tw(self):
        zh_tw = json.loads((VSCODE_LOCALES / "zh-TW.json").read_text(encoding="utf-8"))
        flat = _flatten_strings(zh_tw)
        existing = [k for k in UNTRANSLATED_WHITELIST if k in flat]
        assert len(existing) >= len(UNTRANSLATED_WHITELIST) // 3, (
            f"only {len(existing)}/"
            f"{len(UNTRANSLATED_WHITELIST)} whitelist keys exist in "
            f"vscode zh-TW.json. Whitelist may be mostly stale."
        )
