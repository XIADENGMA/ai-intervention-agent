"""``_classifyHttpResponse`` 按 HTTP status 选 i18n key；401/403 与 5xx 须有专用文案。

``fetch`` 对 4xx/5xx 不抛错，原先 ``submitFeedback`` 一律显示 backend message。
401/403 → ``status.unauthorized``；5xx → ``status.serviceUnavailable``；
其余 → null，走 ``result.message`` fallback。

须同步 locale 与豁免清单；``_classifyFetchError`` helper 仍须存在。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
APP_JS = STATIC_JS / "app.js"
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _load_json(p: Path) -> dict:
    return json.loads(p.read_text(encoding="utf-8"))


class TestClassifyHttpResponseHelperDefined(unittest.TestCase):
    """``_classifyHttpResponse`` 必须在 app.js 定义。"""

    def test_helper_function_defined(self) -> None:
        src = _read(APP_JS)
        self.assertRegex(
            src,
            r"function\s+_classifyHttpResponse\s*\(\s*response\s*\)",
            "app.js 必须定义 function _classifyHttpResponse(response)",
        )

    def test_helper_handles_401_403_unauthorized(self) -> None:
        src = _read(APP_JS)
        # 401 || 403 → unauthorized
        self.assertRegex(
            src,
            r"status\s*===\s*401\s*\|\|\s*status\s*===\s*403",
            "_classifyHttpResponse 必须 check status === 401 || status === 403",
        )
        self.assertIn(
            '"status.unauthorized"',
            src,
            "_classifyHttpResponse 必须 return 'status.unauthorized'",
        )

    def test_helper_handles_5xx_service_unavailable(self) -> None:
        src = _read(APP_JS)
        # 5xx range check: status >= 500 && status < 600
        self.assertRegex(
            src,
            r"status\s*>=\s*500\s*&&\s*status\s*<\s*600",
            "_classifyHttpResponse 必须 check status >= 500 && status < 600",
        )
        self.assertIn(
            '"status.serviceUnavailable"',
            src,
            "_classifyHttpResponse 必须 return 'status.serviceUnavailable'",
        )

    def test_helper_returns_null_for_unhandled(self) -> None:
        """非 401/403/5xx 必须 return null，让调用方走 fallback。"""
        src = _read(APP_JS)
        # 函数体内必须有 return null（非 401/403/5xx 兜底）
        # 限定在 _classifyHttpResponse 函数内寻找
        func_match = re.search(
            r"function\s+_classifyHttpResponse[^}]*\}",
            src,
            re.DOTALL,
        )
        self.assertIsNotNone(func_match)
        assert func_match is not None
        self.assertIn(
            "return null",
            func_match.group(0),
            "_classifyHttpResponse 必须 return null 让调用方按 backend message fallback",
        )

    def test_helper_guards_against_null_response(self) -> None:
        """``_classifyHttpResponse(null)`` / ``response.status`` 不是 number 时必须 return null。"""
        src = _read(APP_JS)
        # 寻找 ``if (!response || typeof response.status !== "number")``
        self.assertRegex(
            src,
            r'if\s*\(\s*!response\s*\|\|\s*typeof\s+response\.status\s*!==\s*"number"\s*\)',
            "_classifyHttpResponse 必须 guard null response + non-number status",
        )


class TestSubmitFeedbackUsesHttpHelper(unittest.TestCase):
    """``submitFeedback`` 的 ``else`` 分支必须优先调用 helper。"""

    def test_submit_else_calls_classify_http_response(self) -> None:
        src = _read(APP_JS)
        # 寻找 ``const httpKey = _classifyHttpResponse(response);``
        self.assertRegex(
            src,
            r"const\s+httpKey\s*=\s*_classifyHttpResponse\(response\)",
            "submitFeedback else 分支必须先调用 _classifyHttpResponse",
        )

    def test_submit_else_fallback_preserved(self) -> None:
        """``result.message || t('status.submitFailed')`` fallback 必须保留。"""
        src = _read(APP_JS)
        self.assertRegex(
            src,
            r'result\.message\s*\|\|\s*t\(\s*"status\.submitFailed"\s*\)',
            "submitFeedback else fallback 必须保留 result.message || t('status.submitFailed')",
        )


class TestNew2I18nKeysPresent(unittest.TestCase):
    """2 个新 i18n keys 必须在 4 个 locale 文件都存在且非空。"""

    NEW_KEYS = ("unauthorized", "serviceUnavailable")
    LOCALE_FILES = (
        "en.json",
        "zh-CN.json",
        "zh-TW.json",
        "_pseudo/pseudo.json",
    )

    def test_all_2_keys_present_in_all_locales(self) -> None:
        for fname in self.LOCALE_FILES:
            data = _load_json(LOCALES_DIR / fname)
            status = data.get("status", {})
            for key in self.NEW_KEYS:
                self.assertIn(key, status, f"{fname} status.{key} missing")
                self.assertTrue(
                    status[key],
                    f"{fname} status.{key} must be non-empty string",
                )

    def test_zh_cn_keys_actually_chinese(self) -> None:
        """zh-CN 翻译必须含至少 3 个 CJK 字符（防英文 placeholder 漏译）。"""
        data = _load_json(LOCALES_DIR / "zh-CN.json")
        status = data.get("status", {})
        cjk_re = re.compile(r"[\u4e00-\u9fff]")
        for key in self.NEW_KEYS:
            value = status.get(key, "")
            cjk_count = len(cjk_re.findall(value))
            self.assertGreaterEqual(
                cjk_count,
                3,
                f"zh-CN status.{key} = {value!r} 必须含 ≥3 CJK 字符 "
                "(防英文 placeholder 漏译)",
            )

    def test_en_keys_not_identical_to_zh(self) -> None:
        """en 和 zh-CN 翻译不能完全相同（防漏译 placeholder）。"""
        en = _load_json(LOCALES_DIR / "en.json").get("status", {})
        zh = _load_json(LOCALES_DIR / "zh-CN.json").get("status", {})
        for key in self.NEW_KEYS:
            self.assertNotEqual(
                en.get(key),
                zh.get(key),
                f"en 与 zh-CN status.{key} 不应完全相同（漏译）",
            )

    def test_pseudo_keys_have_bang_markers(self) -> None:
        """pseudo locale 必须含 ``[!! ... !!]`` 标记（i18n bootstrap 测试）。"""
        data = _load_json(LOCALES_DIR / "_pseudo/pseudo.json")
        status = data.get("status", {})
        for key in self.NEW_KEYS:
            value = status.get(key, "")
            self.assertIn(
                "[!!",
                value,
                f"pseudo locale status.{key} = {value!r} 必须含 [!! ... !!] 标记",
            )
            self.assertIn("!!]", value, "pseudo 必须含闭合 !!]")


class TestExemptionListsUpdatedWithNew2Keys(unittest.TestCase):
    """两个新 dynamic key 须同时列入测试与脚本的豁免清单。"""

    NEW_KEYS = ("status.unauthorized", "status.serviceUnavailable")

    def test_test_reserved_contains_new_keys(self) -> None:
        src = _read(REPO_ROOT / "tests" / "test_runtime_behavior.py")
        for key in self.NEW_KEYS:
            self.assertIn(
                f'"{key}": frozenset',
                src,
                f"test_runtime_behavior._PRE_RESERVED_KEYS 必须有 '{key}': frozenset",
            )

    def test_script_reserved_contains_new_keys(self) -> None:
        src = _read(REPO_ROOT / "scripts" / "check_i18n_orphan_keys.py")
        for key in self.NEW_KEYS:
            self.assertIn(
                f'"{key}"',
                src,
                f"check_i18n_orphan_keys._WEB_RESERVED_DYNAMIC 必须有 '{key}'",
            )


class TestFetchErrorHelperStillDefined(unittest.TestCase):
    """``_classifyFetchError`` helper 须仍在 ``app.js`` 中定义。"""

    def test_classify_fetch_error_helper_still_defined(self) -> None:
        src = _read(APP_JS)
        self.assertIn(
            "function _classifyFetchError(error)",
            src,
            "不能砍掉 _classifyFetchError helper（与 HTTP 分类互补，不替代）",
        )


if __name__ == "__main__":
    unittest.main()
