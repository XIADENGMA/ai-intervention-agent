"""R1018: the language box in the settings panel shows the language preference that is saved.

``updateUI()`` (it runs every time the panel is opened) set the box from ``window.AIIA_CONFIG_LANG``,
the value the template wrote into the page when it was *loaded*, and for ``auto`` it put the language
the page had resolved to instead.  Two things followed, both measured in a real browser:

* A page switched from 简体中文 to English (the server saved ``en``, the whole page was English) showed
  **简体中文** in the box after the panel was closed and opened again: ``AIIA_CONFIG_LANG`` still held the
  value of the page load.
* A saved ``auto`` was never shown: after a reload the box read the resolved language, so "自动检测"
  could not be seen as the setting in force, and picking the language the box showed (to pin it) fired
  no ``change`` event because the value did not change.

The box now shows the saved preference (``auto`` included).  A switch is remembered when the page
adopts it, which is the point where it is queued for saving (so a selection that a newer one has
overtaken never becomes the preference).  A saved value that is not one of the options (a hand-edited
config file) falls back to the language of the page, and to ``auto`` if that is not offered either.

The real ``settings-manager.js`` runs in Node's ``vm`` against a ``<select>`` that, like the real one,
shows nothing when it is given a value it does not offer.
"""

from __future__ import annotations

import json
import shutil
import subprocess
import textwrap
import unittest
from pathlib import Path
from typing import Any

import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
SETTINGS_MANAGER_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "settings-manager.js"
)

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


def _run_node(script: str) -> str:
    proc = subprocess.run(
        ["node", "-e", script],
        capture_output=True,
        check=False,
        text=True,
        timeout=30,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
        )
    return proc.stdout


def _harness(case_js: str) -> str:
    return textwrap.dedent(
        f"""
        const fs = require('fs');
        const vm = require('vm');
        const code = fs.readFileSync({str(SETTINGS_MANAGER_JS)!r}, 'utf8');

        const elementListeners = [];
        const fetchCalls = [];
        const elements = new Map();

        function flush(count) {{
          let promise = Promise.resolve();
          for (let i = 0; i < count; i += 1) {{
            promise = promise.then(() => {{}});
          }}
          return promise;
        }}

        function makeElement(id) {{
          return {{
            id, checked: false, classList: {{ add() {{}}, remove() {{}} }}, dataset: {{}},
            disabled: false, files: [], hidden: false, innerHTML: '', offsetParent: {{}},
            style: {{}}, textContent: '', title: '', value: '',
            addEventListener(type, handler) {{ elementListeners.push({{ id, type, handler }}); }},
            appendChild() {{}}, focus() {{}},
            querySelector() {{ return {{ textContent: '' }}; }},
            querySelectorAll() {{ return []; }},
            removeAttribute() {{}}, setAttribute() {{}},
          }};
        }}

        // A <select> shows nothing (value '') when it is given a value it has no option for.
        function makeSelect(id, values) {{
          const el = makeElement(id);
          el.options = values.map((value) => ({{ value }}));
          let current = values[0];
          Object.defineProperty(el, 'value', {{
            get() {{ return current; }},
            set(v) {{ current = values.includes(String(v)) ? String(v) : ''; }},
            enumerable: true,
            configurable: true,
          }});
          return el;
        }}

        function getElement(id) {{
          if (!elements.has(id)) {{
            elements.set(
              id,
              id === 'language-select'
                ? makeSelect(id, ['auto', 'en', 'zh-CN', 'zh-TW'])
                : makeElement(id),
            );
          }}
          return elements.get(id);
        }}

        const sandbox = {{
          Array, Error, JSON, Map, Math, Number, Object, Promise, RegExp, Set, String,
          console: {{ debug() {{}}, error() {{}}, info() {{}}, log() {{}}, warn() {{}} }},
          document: {{
            activeElement: null,
            addEventListener() {{}},
            body: {{ appendChild() {{}}, removeChild() {{}} }},
            contains() {{ return false; }},
            createElement() {{ return makeElement('created'); }},
            execCommand() {{ return true; }},
            getElementById(id) {{ return getElement(id); }},
            querySelector(selector) {{ return getElement(selector); }},
            querySelectorAll() {{ return []; }},
            removeEventListener() {{}},
          }},
          fetch(url, init) {{
            fetchCalls.push({{ url, body: init && init.body ? JSON.parse(init.body) : null }});
            return Promise.resolve({{ ok: true, status: 200, json: () => Promise.resolve({{ status: 'success' }}) }});
          }},
          localStorage: {{ getItem() {{ return null; }}, setItem() {{}} }},
          module: {{ exports: {{}} }},
          exports: {{}},
          notificationManager: {{
            clearCustomSound() {{ return Promise.resolve({{ success: true }}); }},
            getCustomSoundMeta() {{ return null; }},
            playSound() {{ return Promise.resolve(); }},
            saveCustomSoundFromFile() {{ return Promise.resolve({{ success: true }}); }},
            updateConfig() {{}},
          }},
          setTimeout(fn) {{ return {{ fn }}; }},
          clearTimeout() {{}},
          showStatus() {{}},
          t(key) {{ return key; }},
          window: null,
        }};
        sandbox.window = sandbox;
        sandbox.globalThis = sandbox;
        sandbox.addEventListener = () => {{}};
        sandbox.suppressLocalConfigChangedEcho = () => {{}};

        // The page language module: ``current`` is the language the page shows now.
        // ``available`` are the locales already loaded; ``loadLocale`` can be held back or made to fail.
        function installI18n(pageLang, options = {{}}) {{
          const state = {{ current: pageLang, available: new Set(['en', pageLang]), held: {{}}, setLang: [] }};
          sandbox.AIIA_I18N = {{
            detectLang() {{ return options.browserLang || 'zh-CN'; }},
            normalizeLang(lang) {{ return String(lang); }},
            getAvailableLangs() {{ return Array.from(state.available); }},
            getLang() {{ return state.current; }},
            loadLocale(lang) {{
              if (options.failLoad) return Promise.reject(new Error('offline'));
              if (!options.hold) {{ state.available.add(lang); return Promise.resolve(); }}
              return new Promise((resolve) => {{
                state.held[lang] = () => {{ state.available.add(lang); resolve(); }};
              }});
            }},
            setLang(lang) {{ state.current = lang; state.setLang.push(lang); }},
            translateDOM() {{}},
          }};
          return state;
        }}

        vm.createContext(sandbox);
        vm.runInContext(code, sandbox);
        const exported = sandbox.module.exports;

        // What the box shows after the panel is opened (``showSettings`` calls ``updateUI``).
        function reopen(manager) {{
          if (!manager.settings) manager.settings = Object.assign({{}}, manager.defaultSettings);
          manager.updateUI();
          return getElement('language-select').value;
        }}
        function choose(value) {{
          const select = getElement('language-select');
          select.value = value;
          const entry = elementListeners.find((e) => e.id === 'language-select' && e.type === 'change');
          return entry.handler();
        }}

        (async () => {{
        {textwrap.indent(case_js, "  ")}
        }})().catch((err) => {{
          console.error(err && err.stack ? err.stack : err);
          process.exit(1);
        }});
        """
    )


def _run(case_js: str) -> Any:
    return json.loads(_run_node(_harness(case_js)))


def _box(saved: object, page_lang: str, **options: object) -> Any:
    """What the box shows when the panel is opened on a page loaded with ``saved``."""
    saved_js = "undefined" if saved is None else json.dumps(saved)
    opts_js = json.dumps(options)
    return _run(
        f"""
        const manager = new exported.SettingsManager();
        installI18n({json.dumps(page_lang)}, {opts_js});
        sandbox.AIIA_CONFIG_LANG = {saved_js};
        process.stdout.write(JSON.stringify(reopen(manager)));
        """
    )


class TestTheBoxShowsWhatIsSaved:
    def test_a_saved_auto_shows_auto_not_the_language_it_resolved_to(self) -> None:
        # Old code: the page had resolved to 简体中文 and the box said so.
        assert _box("auto", "zh-CN") == "auto"
        assert _box("auto", "en") == "auto"
        assert _box("auto", "zh-TW") == "auto"

    def test_no_saved_value_means_auto(self) -> None:
        assert _box(None, "zh-CN") == "auto"
        assert _box("", "en") == "auto"

    @pytest.mark.parametrize("saved", ["en", "zh-CN", "zh-TW"])
    def test_a_saved_language_shows_that_language(self, saved: str) -> None:
        assert _box(saved, saved) == saved

    def test_a_saved_language_shows_even_when_the_page_shows_another(self) -> None:
        # e.g. the locale of the saved language did not load and the page fell back to English
        assert _box("zh-TW", "en") == "zh-TW"

    def test_a_saved_value_that_is_not_offered_falls_back_to_the_page_language(
        self,
    ) -> None:
        # a hand-edited config file; the real <select> would show nothing at all for it
        assert _box("fr", "en") == "en"
        assert _box("zh_CN", "zh-CN") == "zh-CN"

    def test_and_to_auto_when_the_page_language_is_not_offered_either(self) -> None:
        assert _box("fr", "pseudo") == "auto"

    def test_a_select_that_reports_no_options_still_gets_the_saved_value(self) -> None:
        script = """
        const manager = new exported.SettingsManager();
        installI18n('en');
        elements.set('language-select', makeElement('language-select'));
        sandbox.AIIA_CONFIG_LANG = 'zh-TW';
        process.stdout.write(JSON.stringify(reopen(manager)));
        """
        assert _run(script) == "zh-TW"


class TestASwitchIsRememberedWhenThePanelIsOpenedAgain:
    def test_reopening_after_a_switch_shows_the_new_language(self) -> None:
        # The measured case: loaded as 简体中文, switched to English, panel closed and opened again.
        script = """
        const manager = new exported.SettingsManager();
        manager.initEventListeners();
        installI18n('zh-CN');
        sandbox.AIIA_CONFIG_LANG = 'zh-CN';
        const opened = reopen(manager);
        await choose('en');
        await flush(8);
        process.stdout.write(JSON.stringify({
          opened,
          reopened: reopen(manager),
          preference: sandbox.AIIA_CONFIG_LANG,
          pageLang: sandbox.AIIA_I18N.getLang(),
        }));
        """
        got = _run(script)
        assert got["opened"] == "zh-CN"
        assert got["reopened"] == "en"
        assert got["preference"] == "en"
        assert got["pageLang"] == "en"

    def test_a_switch_to_auto_is_remembered_as_auto(self) -> None:
        script = """
        const manager = new exported.SettingsManager();
        manager.initEventListeners();
        installI18n('en', { browserLang: 'zh-CN' });
        sandbox.AIIA_CONFIG_LANG = 'en';
        await choose('auto');
        await flush(8);
        process.stdout.write(JSON.stringify({
          reopened: reopen(manager),
          preference: sandbox.AIIA_CONFIG_LANG,
          pageLang: sandbox.AIIA_I18N.getLang(),
        }));
        """
        got = _run(script)
        # the preference is ``auto``; the page language is what auto resolves to
        assert got == {"reopened": "auto", "preference": "auto", "pageLang": "zh-CN"}

    def test_two_switches_in_a_row_leave_the_last_one(self) -> None:
        script = """
        const manager = new exported.SettingsManager();
        manager.initEventListeners();
        installI18n('zh-CN');
        sandbox.AIIA_CONFIG_LANG = 'zh-CN';
        await choose('en');
        await flush(8);
        const afterFirst = reopen(manager);
        await choose('zh-TW');
        await flush(8);
        process.stdout.write(JSON.stringify({ afterFirst, afterSecond: reopen(manager) }));
        """
        assert _run(script) == {"afterFirst": "en", "afterSecond": "zh-TW"}

    def test_a_selection_that_a_newer_one_overtook_never_becomes_the_preference(
        self,
    ) -> None:
        # zh-TW is picked, its locale is still loading; English (already loaded) is picked and
        # completes; then zh-TW's load finishes and must not take the preference back.
        script = """
        const manager = new exported.SettingsManager();
        manager.initEventListeners();
        const i18n = installI18n('zh-CN', { hold: true });
        i18n.available.delete('zh-CN');
        i18n.available.add('en');
        sandbox.AIIA_CONFIG_LANG = 'zh-CN';
        const first = choose('zh-TW');
        await flush(2);
        await choose('en');
        i18n.held['zh-TW']();
        await first;
        await flush(8);
        process.stdout.write(JSON.stringify({
          reopened: reopen(manager),
          preference: sandbox.AIIA_CONFIG_LANG,
          pageLang: sandbox.AIIA_I18N.getLang(),
          setLang: i18n.setLang,
        }));
        """
        assert _run(script) == {
            "reopened": "en",
            "preference": "en",
            "pageLang": "en",
            "setLang": ["en"],
        }

    def test_a_switch_that_could_not_be_applied_keeps_the_previous_preference(
        self,
    ) -> None:
        # the locale fails to load: the page stays as it was, so does what the box shows
        script = """
        const manager = new exported.SettingsManager();
        manager.initEventListeners();
        const i18n = installI18n('zh-CN', { failLoad: true });
        i18n.available.delete('en');
        sandbox.AIIA_CONFIG_LANG = 'zh-CN';
        await choose('zh-TW');
        await flush(8);
        process.stdout.write(JSON.stringify({
          reopened: reopen(manager),
          preference: sandbox.AIIA_CONFIG_LANG,
          pageLang: sandbox.AIIA_I18N.getLang(),
        }));
        """
        assert _run(script) == {
            "reopened": "zh-CN",
            "preference": "zh-CN",
            "pageLang": "zh-CN",
        }

    def test_the_choice_is_still_sent_to_the_server(self) -> None:
        script = """
        const manager = new exported.SettingsManager();
        manager.initEventListeners();
        installI18n('zh-CN');
        sandbox.AIIA_CONFIG_LANG = 'zh-CN';
        await choose('en');
        await flush(10);
        await choose('auto');
        await flush(10);
        process.stdout.write(JSON.stringify(fetchCalls.map((c) => [c.url, c.body])));
        """
        assert _run(script) == [
            ["/api/update-language", {"language": "en"}],
            ["/api/update-language", {"language": "auto"}],
        ]


class TestTheSourceKeepsTheContract(unittest.TestCase):
    def test_the_old_expression_that_put_the_resolved_language_in_the_box_is_gone(
        self,
    ) -> None:
        source = SETTINGS_MANAGER_JS.read_text(encoding="utf-8")
        self.assertNotIn('cfgLang !== "auto" ? cfgLang : currentLang', source)
        self.assertIn("window.AIIA_CONFIG_LANG", source)
