"""R1042: the settings panel and the "Insert code" box leave the keys of an input method alone.

Chinese, Japanese and Korean are typed through an input method (IME). While it composes a word,
Escape cancels the composition, Tab moves among the candidates, and the keys that confirm a word are
the IME's. The browser still sends those ``keydown`` events to the page, marked ``isComposing`` (the
UI Events rule) or, in Safari, as the key code 229 right after ``compositionend``.

The page already knew this in two places (the Enter that submits, and the slash menu), and the VS
Code panel knew it in all of its handlers. Two page handlers did not:

* the settings panel closed itself on Escape and trapped Tab, whatever the IME was doing. Its two
  text boxes (the resubmit prompt and the suffix of every answer) are exactly where a Chinese
  user types, so cancelling a half-typed word closed the whole panel;
* the "Insert code" box did the same, and took Cmd/Ctrl+Enter for "insert" while a word was
  still being composed.

Now both return at once for such an event, as the panel does; the next Escape (no composition
left) closes the dialog as before.

These tests run the shipped handlers in Node, the settings one together with the real shared focus
trap.
"""

from __future__ import annotations

import json
import shutil
import textwrap

import pytest

from tests.test_enter_shortcut_stays_out_of_dialogs_r1033 import KEYS, _box_handler
from tests.test_enter_shortcut_stays_out_of_dialogs_r1033 import (
    _run_shortcuts as _run_node_for_box,
)
from tests.test_settings_focus_trap_loop_r587 import (
    DOM_SECURITY_JS,
    SETTINGS_JS,
    _extract_method,
    _run_node,
)

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

# The two ways a browser marks a key that belongs to an IME.
IME_MARKS = {
    "inside the composition": {"isComposing": True, "keyCode": 229},
    "composition flag only": {"isComposing": True},
    "Safari: key code 229 after compositionend": {"isComposing": False, "keyCode": 229},
}


# ---------------------------------------------------------------------------------------------
# The settings panel
# ---------------------------------------------------------------------------------------------


def _settings_script(case_js: str) -> str:
    method_source = _extract_method(
        SETTINGS_JS.read_text(encoding="utf-8"),
        "\n  _attachSettingsKeydownHandler(panel) {",
    )
    return textwrap.dedent(
        f"""
        const fs = require('fs');
        const vm = require('vm');
        const listeners = [];
        const sandbox = {{
          Number,
          window: {{}},
          document: {{
            activeElement: null,
            addEventListener(type, handler) {{ listeners.push({{ type, handler }}); }},
          }},
        }};
        vm.createContext(sandbox);
        vm.runInContext(fs.readFileSync({json.dumps(str(DOM_SECURITY_JS))}, 'utf8'), sandbox);
        vm.runInContext(
          'class Harness {{ ' + {json.dumps(method_source)} + ' }}; this.Harness = Harness;',
          sandbox
        );

        const log = [];
        function makeEl(id) {{
          return {{
            id,
            offsetParent: {{}},
            hasAttribute() {{ return false; }},
            focus() {{ log.push('focus:' + id); sandbox.document.activeElement = this; }},
          }};
        }}
        const first = makeEl('first');
        const last = makeEl('last');
        const list = {{ 0: first, 1: last, length: 2 }};
        const panel = {{ querySelectorAll() {{ return list; }} }};

        const instance = new sandbox.Harness();
        instance.hideSettings = () => log.push('hide');
        instance._attachSettingsKeydownHandler(panel);
        const handler = listeners[0].handler;

        function press(key, init) {{
          const event = Object.assign({{
            key, shiftKey: false,
            preventDefault() {{ log.push('prevent:' + key); }},
          }}, init);
          handler(event);
        }}
        sandbox.document.activeElement = last;
        """
        + case_js
    )


@needs_node
@pytest.mark.parametrize("mark", sorted(IME_MARKS))
def test_settings_panel_stays_open_while_an_ime_composes(mark: str) -> None:
    init = json.dumps(IME_MARKS[mark])
    script = _settings_script(
        f"""
        const init = {init};
        press('Escape', init);   // cancels the composition, not the panel
        press('Tab', init);      // moves among the candidates, not the focus: even on the last control
        process.stdout.write(JSON.stringify(log));
        """
    )
    assert json.loads(_run_node(script)) == []


@needs_node
def test_settings_panel_closes_and_traps_for_ordinary_keys() -> None:
    script = _settings_script(
        """
        press('Escape', { isComposing: false, keyCode: 27 });
        press('a', { isComposing: false, keyCode: 65 });
        press('Tab', { isComposing: false, keyCode: 9 });  // on the last control: wraps
        process.stdout.write(JSON.stringify(log));
        """
    )
    assert json.loads(_run_node(script)) == ["hide", "prevent:Tab", "focus:first"]


@needs_node
def test_settings_panel_closes_on_the_next_escape_once_the_composition_is_over() -> (
    None
):
    script = _settings_script(
        """
        press('Escape', { isComposing: true, keyCode: 229 });  // cancels the half-typed word
        press('Escape', { isComposing: false, keyCode: 27 });  // nothing composing now
        press('Tab', { isComposing: true, keyCode: 229 });
        press('Tab', { isComposing: false, keyCode: 9 });
        process.stdout.write(JSON.stringify(log));
        """
    )
    assert json.loads(_run_node(script)) == ["hide", "prevent:Tab", "focus:first"]


# ---------------------------------------------------------------------------------------------
# The "Insert code" box
# ---------------------------------------------------------------------------------------------


@needs_node
@pytest.mark.parametrize("platform", sorted(KEYS))
@pytest.mark.parametrize("mark", sorted(IME_MARKS))
def test_code_box_keeps_its_hands_off_the_keys_of_an_ime(
    platform: str, mark: str
) -> None:
    modifier = json.dumps(KEYS[platform])
    init = json.dumps(IME_MARKS[mark])
    script = _box_handler(
        f"""
        const init = {init};
        const events = [
          press(Object.assign({{ key: 'Escape' }}, init)),
          press(Object.assign({{ key: 'Tab' }}, init)),
          press(Object.assign({{ key: 'Enter' }}, {modifier}, init)),
        ];
        process.stdout.write(JSON.stringify({{
          calls, prevented: events.map((event) => event.defaultPrevented),
        }}));
        """,
        platform,
    )
    assert json.loads(_run_node_for_box(script)) == {
        "calls": [],
        "prevented": [False, False, False],
    }


@needs_node
@pytest.mark.parametrize("platform", sorted(KEYS))
def test_code_box_still_closes_traps_and_inserts_outside_a_composition(
    platform: str,
) -> None:
    modifier = json.dumps(KEYS[platform])
    script = _box_handler(
        f"""
        press({{ key: 'Escape', isComposing: false, keyCode: 27 }});
        press({{ key: 'Tab', isComposing: false, keyCode: 9 }});
        press(Object.assign({{ key: 'Enter', isComposing: false, keyCode: 13 }}, {modifier}));
        process.stdout.write(JSON.stringify(calls));
        """,
        platform,
    )
    assert json.loads(_run_node_for_box(script)) == ["close", "trap:Tab", "insert"]
