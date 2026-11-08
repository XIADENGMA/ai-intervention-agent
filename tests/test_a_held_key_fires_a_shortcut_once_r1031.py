"""R1031: a held key fires a keyboard shortcut once.

A key that is held down repeats (``event.repeat``, about 30 times a second after half a second).
R943 made the four submit keys ignore the repeats, because a repeat sent the draft of the next task.
The other shortcuts of the page did not, and each of them does something that is wrong when it runs
thirty times a second:

* ``t`` toggles the theme: held, the page flickers between the two themes (every toggle starts a
  1.5 s transition) and ends in whichever one the parity of the repeats leaves;
* ``Ctrl/Cmd+,`` clicks the settings button, which opens and closes the panel: held, it flickers;
* ``Alt/Option+C`` reads the clipboard and inserts it into the answer as a code block: held, the
  block is inserted again for every repeat (and the browser's permission prompt is asked for again);
* ``Ctrl/Cmd+U`` opens the file chooser, ``Ctrl/Cmd+Shift+N`` sends a test notification each time.

Now ``keyboard-shortcuts.js`` skips a repeat for every shortcut unless the registration says
``allowRepeat: true``, and ``handleGlobalKeydown`` of ``app.js`` does the same for the three keys it
handles itself. The default is still prevented on a repeat (a held ``Ctrl+U`` must not open the page
source of the browser, a held key must not type).

``[`` and ``]`` were left out at first and kept running through the tabs while held (as the tab keys
of other programs do): each step asks the server to activate the task and the limit of that route is
60 a minute, so whether the page should do that was for the user to say. R1032 (the user's decision
50A): they switch once per press as well. No default shortcut asks for repeats any more;
``allowRepeat`` stays as an option of the registry.

These tests run the shipped scripts in Node.
"""

from __future__ import annotations

import json
import shutil
from pathlib import Path

import pytest

from tests.test_keyboard_shortcuts_tab_native_r733 import _harness as _shortcuts_harness
from tests.test_keyboard_shortcuts_tab_native_r733 import _run_node as _run_shortcuts
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

REPO_ROOT = Path(__file__).resolve().parent.parent
JS_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
APP_JS = JS_DIR / "app.js"
KEYBOARD_SHORTCUTS_JS = JS_DIR / "keyboard-shortcuts.js"

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

HELD = 4  # repeats after the first press


def _shortcuts(case_js: str) -> dict:
    return json.loads(_run_shortcuts(_shortcuts_harness(case_js)))


@needs_node
def test_a_held_theme_key_toggles_the_theme_once() -> None:
    result = _shortcuts(
        f"""
        let toggles = 0;
        sandbox.ThemeManager = {{ toggle() {{ toggles += 1; }} }};
        const first = sandbox.__press({{ key: 't' }});
        const held = Array.from({{ length: {HELD} }}, () => sandbox.__press({{ key: 't', repeat: true }}));
        const afterHeld = toggles;
        const again = sandbox.__press({{ key: 't' }});
        process.stdout.write(JSON.stringify({{
          afterHeld, toggles,
          prevented: [first, ...held, again].map((event) => event.defaultPrevented),
        }}));
        """
    )
    assert result == {"afterHeld": 1, "toggles": 2, "prevented": [True] * (HELD + 2)}


@needs_node
def test_a_held_settings_key_opens_the_panel_once() -> None:
    result = _shortcuts(
        f"""
        let clicks = 0;
        const button = {{ click() {{ clicks += 1; }} }};
        sandbox.document.getElementById = (id) => (id === 'settings-btn' ? button : null);
        sandbox.__press({{ key: ',', metaKey: true }});
        for (let i = 0; i < {HELD}; i += 1) sandbox.__press({{ key: ',', metaKey: true, repeat: true }});
        const afterHeld = clicks;
        sandbox.__press({{ key: ',', metaKey: true }});
        process.stdout.write(JSON.stringify({{ afterHeld, clicks }}));
        """
    )
    assert result == {"afterHeld": 1, "clicks": 2}


@needs_node
def test_a_text_field_is_still_left_alone_by_the_theme_key() -> None:
    result = _shortcuts(
        """
        let toggles = 0;
        sandbox.ThemeManager = { toggle() { toggles += 1; } };
        const inField = [false, true].map((repeat) =>
          sandbox.__press({ key: 't', repeat, target: el('TEXTAREA') }).defaultPrevented);
        process.stdout.write(JSON.stringify({ toggles, inField }));
        """
    )
    assert result == {"toggles": 0, "inField": [False, False]}


@needs_node
def test_a_registration_decides_whether_its_key_may_repeat() -> None:
    result = _shortcuts(
        f"""
        const calls = [];
        KeyboardShortcuts.register('x', () => calls.push('once'));
        KeyboardShortcuts.register('y', () => calls.push('every'), {{ allowRepeat: true }});
        for (const key of ['x', 'y']) {{
          sandbox.__press({{ key }});
          for (let i = 0; i < {HELD}; i += 1) sandbox.__press({{ key, repeat: true }});
        }}
        process.stdout.write(JSON.stringify({{ calls }}));
        """
    )
    assert result == {"calls": ["once", *["every"] * (HELD + 1)]}


@needs_node
def test_a_held_bracket_switches_the_task_once() -> None:
    # R1032 (decision 50A): [ and ] used to keep running through the tabs while held (R1031 left
    # them out); every step asks the server to activate the task, 60 a minute at most.
    result = _shortcuts(
        f"""
        const out = {{}};
        for (const [name, modifiers] of [
          ['plain', {{}}],
          ['alt', {{ altKey: true }}],
          ['ctrl+alt', {{ ctrlKey: true, altKey: true }}],
        ]) {{
          const clicks = [];
          sandbox.__setTabs(3, 0, clicks);
          for (const key of [']', '[']) {{
            sandbox.__press({{ key, ...modifiers }});
            for (let i = 0; i < {HELD}; i += 1) {{
              sandbox.__press({{ key, ...modifiers, repeat: true }});
            }}
          }}
          out[name] = clicks;
        }}
        process.stdout.write(JSON.stringify(out));
        """
    )
    assert result == {"plain": [1, 2], "alt": [1, 2], "ctrl+alt": [1, 2]}


@needs_node
def test_no_default_shortcut_asks_to_repeat() -> None:
    result = _shortcuts(
        """
        const flagged = [];
        const ids = [];
        for (const [id, data] of KeyboardShortcuts.getAll()) {
          ids.push(id);
          if (data.options.allowRepeat) flagged.push(id);
        }
        process.stdout.write(JSON.stringify({ flagged, ids: ids.sort() }));
        """
    )
    assert result["flagged"] == []
    brackets = [
        f"{prefix}{key}" for prefix in ("", "alt+", "ctrl+alt+") for key in ("[", "]")
    ]
    for shortcut in ["meta+,", "t", "meta+enter", "escape", *brackets]:
        assert shortcut in result["ids"], shortcut


def _page_handler(case_js: str, platform: str) -> str:
    source = APP_JS.read_text(encoding="utf-8")
    return (
        f"""
        console.debug = () => {{}};  // the handler logs each shortcut; the result goes to stdout
        const calls = [];
        const selectedImages = [{{}}];
        function detectPlatform() {{ return {platform!r}; }}
        function submitFeedback() {{ calls.push('submit'); }}
        function insertCodeFromClipboard() {{ calls.push('code'); }}
        function clearAllImages() {{ calls.push('clear'); }}
        function testNotification() {{ calls.push('notify'); }}
        function isEditableTarget() {{ return false; }}
        function _isAriaModalOpen() {{ return false; }}  // R1063: no dialog is over the page here
        const uploadButton = {{ click() {{ calls.push('upload'); }} }};
        const document = {{
          getElementById(id) {{ return id === 'upload-image-btn' ? uploadButton : null; }},
        }};
        """
        + _extract_function(source, "handleGlobalKeydown")
        + f"""
        function press(init) {{
          const event = Object.assign({{
            key: '', code: '', ctrlKey: false, metaKey: false, altKey: false, shiftKey: false,
            repeat: false, target: {{ tagName: 'BODY' }}, defaultPrevented: false,
            preventDefault() {{ this.defaultPrevented = true; }},
          }}, init);
          handleGlobalKeydown(event);
          return event;
        }}
        function heldKey(init) {{
          const first = press(init);
          const held = Array.from({{ length: {HELD} }}, () => press({{ ...init, repeat: true }}));
          const afterHeld = calls.slice();
          const again = press(init);
          return {{
            afterHeld, calls: calls.slice(),
            prevented: [first, ...held, again].map((event) => event.defaultPrevented),
          }};
        }}
        """
        + case_js
    )


# What a person presses on each platform for the three keys the page handles itself.
PAGE_KEYS = {
    "mac": {
        "code": {
            "key": "ç",
            "code": "KeyC",
            "altKey": True,
        },  # Option+C types "ç" (R957)
        "upload": {"key": "u", "metaKey": True},
        "notify": {"key": "N", "metaKey": True, "shiftKey": True},
    },
    "windows": {
        "code": {"key": "c", "altKey": True},
        "upload": {"key": "u", "ctrlKey": True},
        "notify": {"key": "N", "ctrlKey": True, "shiftKey": True},
    },
}


@needs_node
@pytest.mark.parametrize("platform", sorted(PAGE_KEYS))
@pytest.mark.parametrize("action", ["code", "upload", "notify"])
def test_a_held_page_key_acts_once_and_is_always_prevented(
    platform: str, action: str
) -> None:
    script = _page_handler(
        f"""
        const result = heldKey({json.dumps(PAGE_KEYS[platform][action])});
        process.stdout.write(JSON.stringify(result));
        """,
        platform,
    )
    result = json.loads(_run_shortcuts(script))
    assert result == {
        "afterHeld": [action],
        "calls": [action, action],
        "prevented": [True] * (HELD + 2),
    }


def test_the_page_handler_asks_about_a_repeat_after_every_prevented_default() -> None:
    body = _extract_function(APP_JS.read_text(encoding="utf-8"), "handleGlobalKeydown")
    assert body.count("if (event.repeat) return;") == 4, body
    for call in (
        "insertCodeFromClipboard()",
        "uploadBtn.click()",
        "testNotification()",
    ):
        at = body.index(call)
        branch = body[body.rindex("event.preventDefault();", 0, at) : at]
        assert "if (event.repeat) return;" in branch, call


def test_the_registry_skips_a_repeat_after_it_prevents_the_default() -> None:
    source = KEYBOARD_SHORTCUTS_JS.read_text(encoding="utf-8")
    start = source.index("function handleKeydown(")
    body = source[start : source.index("\n  }\n", start)]
    assert "allowRepeat" in body, body
    assert body.index("event.preventDefault()") < body.index("event.repeat"), body
    assert "allowRepeat: false" in source
