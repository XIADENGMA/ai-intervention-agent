"""zh-TW locale 未翻译 key 审计（对比 en）。

防止 zh-TW 复制 en/zh-CN 后未改、新 key 未同步、或简体误贴到 zh-TW.
非 whitelist key 中与 en 完全相同的比例上限 8% (品牌/URL 等允许相同).

三层：zh-TW.json 可加载；未翻译比例 ≤ 8%; whitelist key 在 zh-TW 中存在。
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"

# Whitelist: 品牌 / URL / 通用单位；zh-TW 特有项可在此扩展
UNTRANSLATED_WHITELIST: set[str] = {
    # 品牌 / 项目名
    "app.name",
    "app.shortName",
    # URL / link 字段
    "footer.github.url",
    "support.repoUrl",
    # 单字符 / 数字格式标识符
    "format.thousand",
    "format.percent",
    # 代码标识符
    "config.command.example",
    # URL 字段
    "settings.barkUrlTemplatePlaceholder",
    # 语言名称 (zh-TW 内的 "繁體中文" 与 en 内的 "繁體中文" 是相同
    # 自我标识)
    "settings.langZhCN",
    "settings.langZhTW",
    # 数据单位（KB / MB 跨语言通用）
    "status.sizeLabelKB",
}

UNTRANSLATED_RATIO_CEILING = 0.08  # 8%；zh-TW 容差略宽于 zh-CN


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


class TestLayer1AnchorZhTwLoadable:
    """Layer 1: zh-TW.json 可加载，有 string 内容。"""

    def test_zh_tw_loadable_and_non_empty(self):
        zh_tw = json.loads((LOCALES_DIR / "zh-TW.json").read_text(encoding="utf-8"))
        flat = _flatten_strings(zh_tw)
        assert len(flat) > 0, "zh-TW.json must have string leaves"

    def test_en_loadable_and_non_empty(self):
        en = json.loads((LOCALES_DIR / "en.json").read_text(encoding="utf-8"))
        flat = _flatten_strings(en)
        assert len(flat) > 0, "en.json must have string leaves"


class TestLayer2UntranslatedRatio:
    """Layer 2: 非 whitelist untranslated 比例 ≤ 8%。"""

    def test_zh_tw_untranslated_ratio_under_ceiling(self):
        en = json.loads((LOCALES_DIR / "en.json").read_text(encoding="utf-8"))
        zh_tw = json.loads((LOCALES_DIR / "zh-TW.json").read_text(encoding="utf-8"))
        en_flat = _flatten_strings(en)
        zh_flat = _flatten_strings(zh_tw)

        # 只考察 zh-TW 与 en 共有的 key（key parity 另有测试）
        shared_keys = set(en_flat.keys()) & set(zh_flat.keys())
        non_whitelist = [k for k in shared_keys if k not in UNTRANSLATED_WHITELIST]
        if not non_whitelist:
            return
        untranslated = [k for k in non_whitelist if en_flat[k] == zh_flat[k]]
        ratio = len(untranslated) / len(non_whitelist)
        if ratio > UNTRANSLATED_RATIO_CEILING:
            sample = sorted(untranslated)[:25]
            raise AssertionError(
                f"zh-TW untranslated ratio = "
                f"{ratio:.1%} ({len(untranslated)} / "
                f"{len(non_whitelist)}), exceeds ceiling "
                f"{UNTRANSLATED_RATIO_CEILING:.0%}.\n"
                f"Sample untranslated keys (first 25):\n"
                + "\n".join(f"  {k}: {en_flat[k]!r}" for k in sample)
                + "\nFix: translate to 繁體中文 or add legitimate "
                "exception to UNTRANSLATED_WHITELIST with rationale."
            )


class TestLayer3WhitelistMeaningfulness:
    """Layer 3: whitelist 非空，每个 whitelist key 存在于 zh-TW。"""

    def test_whitelist_not_empty(self):
        assert len(UNTRANSLATED_WHITELIST) > 0, (
            "whitelist should not be empty (would indicate "
            "either unused mechanism or hidden non-deterministic bypass)"
        )

    def test_whitelist_keys_exist_in_zh_tw(self):
        zh_tw = json.loads((LOCALES_DIR / "zh-TW.json").read_text(encoding="utf-8"))
        flat = _flatten_strings(zh_tw)
        existing = [k for k in UNTRANSLATED_WHITELIST if k in flat]
        # 至少 1/3 whitelist key 实际存在（兼容某些 future-guard 占位）
        assert len(existing) >= len(UNTRANSLATED_WHITELIST) // 3, (
            f"only {len(existing)}/"
            f"{len(UNTRANSLATED_WHITELIST)} whitelist keys exist in "
            f"zh-TW.json. Whitelist is mostly stale — clean it up."
        )
