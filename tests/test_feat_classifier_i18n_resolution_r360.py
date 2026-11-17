"""``_classifyFetchError`` / ``_classifyHttpResponse`` 返回的 ``status.*`` i18n key。

从 ``app.js`` 提取 ``return`` 字面量；每个 key 在 en/zh-CN/zh-TW 可解析；
``status.networkError`` 等 sentinel 必须在集合内。
"""

from __future__ import annotations

import json
import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
APP_JS = STATIC_DIR / "js" / "app.js"
LOCALES_DIR = STATIC_DIR / "locales"

# sentinel key 必须始终被 classifier 返回
SENTINEL_KEYS = frozenset(
    {
        "status.networkError",
        "status.requestTimeout",
        "status.unauthorized",
    }
)

# 应该被 audit 的 locale 文件（排除 _pseudo 内部 pseudo-localization）
AUDIT_LOCALES = ("en.json", "zh-CN.json", "zh-TW.json")


def _extract_classifier_returned_keys() -> set[str]:
    """从 app.js 解析两个 classifier 函数内 ``return "status.xxx"`` 字面值。"""
    text = APP_JS.read_text(encoding="utf-8")
    keys: set[str] = set()
    for fn_name in ("_classifyFetchError", "_classifyHttpResponse"):
        # 找到函数体 (function name(...) { ... })
        pattern = re.compile(
            rf"function {re.escape(fn_name)}\([^)]*\)\s*\{{(.*?)^\}}",
            re.DOTALL | re.MULTILINE,
        )
        match = pattern.search(text)
        assert match, f"cannot locate function {fn_name} in app.js"
        body = match.group(1)
        body_no_comments = re.sub(r"//[^\n]*", "", body)
        # 匹配 return "status.something" 或 return 'status.something'
        for m in re.finditer(
            r"""return\s+["'](status\.[a-zA-Z]+)["']""", body_no_comments
        ):
            keys.add(m.group(1))
    return keys


def _flatten_keys(prefix: str, obj: dict) -> set[str]:
    out: set[str] = set()
    for k, v in obj.items():
        full = f"{prefix}.{k}" if prefix else k
        if isinstance(v, dict):
            out |= _flatten_keys(full, v)
        else:
            out.add(full)
    return out


def _load_locale_keys(locale_name: str) -> set[str]:
    p = LOCALES_DIR / locale_name
    data = json.loads(p.read_text(encoding="utf-8"))
    return _flatten_keys("", data)


class TestLayer1ClassifierKeysExtractable:
    """至少能从 classifier 提取 5 个 ``status.*`` key。"""

    def test_at_least_5_keys_extracted(self):
        keys = _extract_classifier_returned_keys()
        assert len(keys) >= 5, (
            f"only {len(keys)} classifier-returned status.* "
            f"keys extracted from app.js — expected >= 5. Regex parser "
            f"likely broken or classifier functions removed."
        )


class TestLayer2ForwardI18nResolution:
    """classifier 返回的每个 key 须在 en/zh-CN/zh-TW 可解析。"""

    def test_every_classifier_key_resolves_in_all_locales(self, subtests):
        keys = _extract_classifier_returned_keys()
        missing: list[str] = []
        for locale in AUDIT_LOCALES:
            locale_keys = _load_locale_keys(locale)
            for key in sorted(keys):
                with subtests.test(locale=locale, key=key):
                    if key not in locale_keys:
                        missing.append(f"  {locale}: {key}")
        if missing:
            raise AssertionError(
                f"{len(missing)} classifier-returned i18n "
                f"key(s) cannot be resolved in locale JSON:\n"
                + "\n".join(missing)
                + "\nFix: add the missing keys to the locale file or "
                "remove them from the classifier (orphan reference)."
            )


class TestLayer3SentinelKeysMustExist:
    """sentinel key 须在 classifier 输出集内。"""

    def test_all_sentinel_keys_returned(self):
        keys = _extract_classifier_returned_keys()
        missing_sentinel = SENTINEL_KEYS - keys
        assert not missing_sentinel, (
            f"sentinel keys missing from classifier output: "
            f"{sorted(missing_sentinel)}. These keys define core error "
            f"UX contracts and must not be removed during refactor."
        )
