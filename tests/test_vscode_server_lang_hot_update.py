"""VS Code webview 跟随服务端 ``web_ui.language`` 热更新。

``applyServerLanguage`` 用 ``lang === _serverLangLastApplied`` 幂等，不用一次性布尔。
``auto`` 解析为宿主显示语言；空值跳过；``pseudo`` 不被服务端覆盖。切换后
``retranslateAllI18nElements`` 与 ``rerenderSettingsDynamicText``。
"""

from __future__ import annotations

import json
import shutil
import subprocess
import textwrap
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


def _source() -> str:
    return WEBVIEW_UI_JS.read_text(encoding="utf-8")


def _extract_function(source: str, marker: str) -> str:
    start = source.find(marker)
    assert start != -1, f"Cannot find function marker: {marker}"
    open_brace = source.find("{", start + len(marker) - 1)
    assert open_brace != -1
    depth = 1
    i = open_brace + 1
    while i < len(source):
        char = source[i]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return source[start : i + 1]
        i += 1
    raise AssertionError(f"Unbalanced function body for: {marker}")


class TestStaticContract:
    def test_value_comparison_replaces_boolean_latch(self) -> None:
        src = _source()
        assert "_serverLangLastApplied" in src, (
            "应使用 _serverLangLastApplied 记录上次应用的语言值"
        )
        assert "_serverLangApplied = true" not in src, (
            "一次性布尔标志应已移除——它会挡住运行时配置热更新"
        )
        body = _extract_function(src, "function applyServerLanguage(lang)")
        assert "lang === _serverLangLastApplied" in body, (
            "applyServerLanguage 必须做值比较幂等"
        )

    def test_fetch_config_call_site_has_no_boolean_gate(self) -> None:
        src = _source()
        assert "!_serverLangApplied" not in src, (
            "fetchConfig 调用点不应再有布尔前置拦截（幂等在 applyServerLanguage 内）"
        )
        assert "applyServerLanguage(config.language)" in src, (
            "fetchConfig 必须继续把服务器 language 交给 applyServerLanguage"
        )


@pytest.mark.skipif(shutil.which("node") is None, reason="node runtime unavailable")
class TestRuntimeBehaviour:
    def _run_case(self, *, start_lang: str = "en") -> dict:
        src = _source()
        fn = _extract_function(src, "function applyServerLanguage(lang)")
        script = (
            textwrap.dedent(
                """
            const calls = {
              setLang: [], retranslate: 0, status: 0, rerender: 0, postMessage: [],
            };
            let currentLang = '__START__';

            const vscode = {
              postMessage(msg) { calls.postMessage.push(msg); },
            };
            function getI18n() {
              return {
                setLang(l) { calls.setLang.push(l); currentLang = l; },
                getLang() { return currentLang; },
                normalizeLang(l) { return l; },
              };
            }
            function getAutoLanguage() { return 'zh-TW'; }
            function ensureLocaleRegistered() { return true; }
            function retranslateAllI18nElements() { calls.retranslate += 1; }
            function rerenderServerStatus() { calls.status += 1; }
            function rerenderSettingsDynamicText() { calls.rerender += 1; }

            let _serverLangLastApplied = '';
            __FN__

            applyServerLanguage('zh-CN');   // 首次：切换
            applyServerLanguage('zh-CN');   // 重复：幂等跳过
            applyServerLanguage('en');      // 热更新：再次切换
            applyServerLanguage('auto');    // auto：解析为 VS Code 语言后切换
            applyServerLanguage('auto');    // auto 重复：幂等跳过
            applyServerLanguage('');        // 空值：跳过

            process.stdout.write(JSON.stringify(calls));
            """
            )
            .replace("__FN__", fn)
            .replace("__START__", start_lang)
        )
        proc = subprocess.run(
            ["node", "-e", script],
            check=False,
            capture_output=True,
            text=True,
            timeout=15,
        )
        assert proc.returncode == 0, (
            f"node exited {proc.returncode}\nstderr={proc.stderr!r}"
        )
        return json.loads(proc.stdout)

    def test_first_apply_repeat_skip_hot_update_reapplies(self) -> None:
        calls = self._run_case()
        # zh-CN → en → auto(=zh-TW) 各切换一次；重复值与空值都不切
        assert calls["setLang"] == ["zh-CN", "en", "zh-TW"]
        assert calls["retranslate"] == 3
        # Every switch paints the connection state again after the retranslation.
        assert calls["status"] == 3
        assert calls["rerender"] == 3
        # langDetected 只在值变化时回传，auto 以原值回传给宿主
        langs = [m.get("language") for m in calls["postMessage"]]
        assert langs == ["zh-CN", "en", "auto"]

    def test_pseudo_locale_wins_but_host_is_still_informed(self) -> None:
        calls = self._run_case(start_lang="pseudo")
        assert calls["setLang"] == [], "伪语言不得被服务端语言（含 auto）覆盖"
        assert calls["retranslate"] == 0
        assert calls["status"] == 0
        assert calls["rerender"] == 0
        langs = [m.get("language") for m in calls["postMessage"]]
        assert langs == ["zh-CN", "en", "auto"], "宿主侧文案仍需跟随服务端语言"
