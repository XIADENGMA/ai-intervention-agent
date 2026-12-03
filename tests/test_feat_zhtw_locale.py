"""zh-TW locale：``gen_zhtw_from_zhcn.py``、schema 与前后端 ``normalizeLang`` 对齐。

zh-TW.json 与 zh-CN 同 key 树；繁体抽检、语言白名单、``langZhTW`` 与 SSRF 加固见 A–J 段测试。

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the VS Code panel, the stylesheets, the locales and the guides.
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
SCRIPT_PATH = REPO_ROOT / "scripts" / "gen_zhtw_from_zhcn.py"
ZH_CN_PATH = LOCALES_DIR / "zh-CN.json"
ZH_TW_PATH = LOCALES_DIR / "zh-TW.json"
EN_PATH = LOCALES_DIR / "en.json"
WEB_UI_HTML_PATH = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
)


def _flatten_keys(obj: dict, prefix: str = "") -> set[str]:
    keys: set[str] = set()
    for k, v in obj.items():
        full = f"{prefix}.{k}" if prefix else k
        if isinstance(v, dict):
            keys |= _flatten_keys(v, full)
        else:
            keys.add(full)
    return keys


# ============================================================
# A. 脚本 + 输出文件 + meta
# ============================================================
class TestArtifactsExist(unittest.TestCase):
    def test_script_exists(self) -> None:
        self.assertTrue(SCRIPT_PATH.exists(), "需要 scripts/gen_zhtw_from_zhcn.py")
        src = SCRIPT_PATH.read_text(encoding="utf-8")
        self.assertIn("PHRASE_MAP", src)
        self.assertIn("CHAR_MAP_v2", src)
        self.assertIn("_default_meta", src)

    def test_zh_tw_json_exists(self) -> None:
        self.assertTrue(ZH_TW_PATH.exists(), "需要 static/locales/zh-TW.json")

    def test_zh_tw_has_meta_translation_note(self) -> None:
        data = json.loads(ZH_TW_PATH.read_text(encoding="utf-8"))
        self.assertIn("_meta", data, "zh-TW.json 顶层需有 _meta")
        meta = data["_meta"]
        self.assertIn("translationNote", meta)
        self.assertIn("derivedFrom", meta)
        self.assertEqual(meta.get("derivedFrom"), "zh-CN")
        # 邀请 PR review 的语义
        note = str(meta.get("translationNote", "")).lower()
        self.assertIn("native", note, "translationNote 应说明非原生翻译")


# ============================================================
# B. schema 同构
# ============================================================
class TestSchemaParity(unittest.TestCase):
    """zh-TW.json（除 _meta）必须和 zh-CN.json key tree 完全一致。

    这保证用户切到 zh-TW 时，所有 data-i18n key 都能 hit，而不会
    fallback 到英文（更不会塌陷成 raw key）。
    """

    def setUp(self) -> None:
        self.cn = json.loads(ZH_CN_PATH.read_text(encoding="utf-8"))
        self.tw = json.loads(ZH_TW_PATH.read_text(encoding="utf-8"))

    def test_no_extra_keys_in_tw(self) -> None:
        """zh-TW.json 除 _meta 外不应有 zh-CN 没有的 key。"""
        tw_no_meta = {k: v for k, v in self.tw.items() if not k.startswith("_")}
        cn_keys = _flatten_keys(self.cn)
        tw_keys = _flatten_keys(tw_no_meta)
        extra = tw_keys - cn_keys
        self.assertFalse(
            extra,
            f"zh-TW.json 有多余 key 未在 zh-CN 中存在：{sorted(extra)}",
        )

    def test_no_missing_keys_in_tw(self) -> None:
        cn_keys = _flatten_keys(self.cn)
        tw_no_meta = {k: v for k, v in self.tw.items() if not k.startswith("_")}
        tw_keys = _flatten_keys(tw_no_meta)
        missing = cn_keys - tw_keys
        self.assertFalse(
            missing,
            (
                f"zh-TW.json 缺 {len(missing)} 个 key（需重跑 "
                f"`uv run python scripts/gen_zhtw_from_zhcn.py`）。前 5 个："
                f"{sorted(missing)[:5]}"
            ),
        )


# ============================================================
# C. 翻译质量抽检
# ============================================================
class TestTranslationQuality(unittest.TestCase):
    """对几个高频 GUI 文案做 traditional-only 字符断言。

    不要求字符串完全 match（防止术语二次校订时把测试改崩），只断言
    含常见繁体字形，避免脚本误放行纯简体字符串。
    """

    def setUp(self) -> None:
        self.tw = json.loads(ZH_TW_PATH.read_text(encoding="utf-8"))

    def test_settings_main_contains_traditional(self) -> None:
        v = self.tw["settings"]["main"]
        self.assertIn("設", v, f"settings.main 应含「設」（实际：{v!r}）")

    def test_language_label_uses_jiemian(self) -> None:
        v = self.tw["settings"]["language"]
        self.assertIn("介面", v, f"settings.language 应含「介面」（实际：{v!r}）")

    def test_lang_zh_tw_self_name(self) -> None:
        v = self.tw["settings"]["langZhTW"]
        self.assertEqual(v, "繁體中文")

    def test_reply_uses_huifu(self) -> None:
        v = self.tw["page"]["submitFeedbackBtn"]
        self.assertIn("回覆", v, f"submitFeedbackBtn 应含「回覆」（实际：{v!r}）")
        self.assertNotIn(
            "回复", v, f"submitFeedbackBtn 不应含简体「回复」（实际：{v!r}）"
        )


# ============================================================
# H. HTML option
# ============================================================
class TestHtmlLanguageOption(unittest.TestCase):
    def test_zh_tw_option_present(self) -> None:
        html = WEB_UI_HTML_PATH.read_text(encoding="utf-8")
        self.assertIn(
            'value="zh-TW"',
            html,
            'language-select 必须有 value="zh-TW" option',
        )
        self.assertIn(
            'data-i18n="settings.langZhTW"',
            html,
            "zh-TW option 必须有 data-i18n=settings.langZhTW",
        )


# ============================================================
# I. en/zh-CN 新增 settings.langZhTW
# ============================================================
class TestLangZhTwI18nKey(unittest.TestCase):
    def test_en_has_lang_zh_tw(self) -> None:
        data = json.loads(EN_PATH.read_text(encoding="utf-8"))
        self.assertIn("langZhTW", data["settings"])

    def test_zh_cn_has_lang_zh_tw(self) -> None:
        data = json.loads(ZH_CN_PATH.read_text(encoding="utf-8"))
        self.assertIn("langZhTW", data["settings"])

    def test_zh_tw_has_lang_zh_tw(self) -> None:
        data = json.loads(ZH_TW_PATH.read_text(encoding="utf-8"))
        self.assertIn("langZhTW", data["settings"])

    def test_zh_tw_endonym_in_traditional(self) -> None:
        """zh-TW 端的 langZhTW 字段应使用「繁體中文」自称（endonym）。"""
        data = json.loads(ZH_TW_PATH.read_text(encoding="utf-8"))
        self.assertEqual(data["settings"]["langZhTW"], "繁體中文")


if __name__ == "__main__":
    unittest.main()
