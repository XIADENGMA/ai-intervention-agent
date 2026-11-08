"""R1063: Delete, Cmd/Ctrl+U and Option/Alt+C of the page do nothing while a dialog is over the answer.

R1033 stopped Cmd/Ctrl+Enter from sending the answer that sits behind a dialog (the settings panel, the "Insert
code" box, the large view of a picture, the list of keyboard shortcuts: all ``aria-modal``).  Three more keys of the
``keydown`` handler of ``app.js`` acted on the answer behind a dialog in the same way:

* Delete cleared every picture of the answer, with no question and no way back, whenever the focus was not in a field:
  on the button that had just opened the settings, for instance;
* Cmd/Ctrl+U opened the file picker, and what was picked went into the answer behind the dialog;
* Option/Alt+C read the clipboard and put it into the answer box behind the dialog as a code block (or, when the browser
  could not read the clipboard, opened the "Insert code" box on top of the settings).

Now all three ask the question that R1033 already asks (``_isAriaModalOpen``).  Cmd/Ctrl+U and Option/Alt+C still take
their key (without that, the browser would show the source of the page, and on a Mac Option+C would type a ``ç``);
Delete is not taken at all, so it keeps deleting a character wherever the focus can.  Cmd/Ctrl+Shift+N (the test
notification) is unchanged: it touches nothing behind a dialog.

The tests run the shipped scripts in Node: the handler of ``app.js`` and of ``app.min.js`` on their own, and the whole
``app.js`` with the dialogs opened and closed the way the page does it (the page of R1033's tests).
"""

from __future__ import annotations

import json
import shutil
from pathlib import Path

import pytest

from tests.test_enter_shortcut_stays_out_of_dialogs_r1033 import (
    OPEN_DIALOG_SELECTOR,
    _run_page,
)
from tests.test_keyboard_shortcuts_tab_native_r733 import _run_node
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

REPO_ROOT = Path(__file__).resolve().parent.parent
JS_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"
SOURCES = {"app.js": JS_DIR / "app.js", "app.min.js": JS_DIR / "app.min.js"}

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

# the three keys, as each platform sends them (Option+C types "ç" on a Mac, so only its code says C)
KEYS: dict[str, dict[str, dict[str, object]]] = {
    "mac": {
        "alt_c": {"altKey": True, "key": "ç", "code": "KeyC"},
        "upload": {"metaKey": True, "key": "u"},
        "delete": {"key": "Delete"},
        "notification": {"metaKey": True, "shiftKey": True, "key": "N"},
    },
    "windows": {
        "alt_c": {"altKey": True, "key": "c", "code": "KeyC"},
        "upload": {"ctrlKey": True, "key": "u"},
        "delete": {"key": "Delete"},
        "notification": {"ctrlKey": True, "shiftKey": True, "key": "N"},
    },
    "linux": {
        "alt_c": {"altKey": True, "key": "c", "code": "KeyC"},
        "upload": {"ctrlKey": True, "key": "u"},
        "delete": {"key": "Delete"},
        "notification": {"ctrlKey": True, "shiftKey": True, "key": "N"},
    },
}


# ---------------------------------------------------------------------------------------------
# The handler on its own
# ---------------------------------------------------------------------------------------------


def _handler(source_file: Path, platform: str, case_js: str) -> str:
    source = source_file.read_text(encoding="utf-8")
    return (
        f"""
        console.debug = () => {{}};
        const counts = {{ insert: 0, upload: 0, clear: 0, notification: 0, submit: 0 }};
        let dialogOpen = false;
        const asked = new Set();
        const selectedImages = [{{}}];
        const uploadButton = {{ click() {{ counts.upload += 1; }} }};
        function detectPlatform() {{ return {platform!r}; }}
        function submitFeedback() {{ counts.submit += 1; }}
        function insertCodeFromClipboard() {{ counts.insert += 1; }}
        function clearAllImages() {{ counts.clear += 1; }}
        function testNotification() {{ counts.notification += 1; }}
        const document = {{
          getElementById(id) {{ return id === 'upload-image-btn' ? uploadButton : null; }},
          querySelector(selector) {{
            asked.add(selector);
            return dialogOpen ? {{ id: 'some-dialog' }} : null;
          }},
        }};
        """
        + _extract_function(source, "isEditableTarget")
        + _extract_function(source, "_isAriaModalOpen")
        + _extract_function(source, "handleGlobalKeydown")
        + """
        function press(init) {
          const event = Object.assign({
            key: '', code: '', ctrlKey: false, metaKey: false, altKey: false, shiftKey: false,
            repeat: false, target: { tagName: 'BODY' }, defaultPrevented: false,
            preventDefault() { this.defaultPrevented = true; },
          }, init);
          handleGlobalKeydown(event);
          return event;
        }
        """
        + case_js
    )


def _press_all(keys: dict[str, dict[str, object]]) -> str:
    return f"""
        const keys = {json.dumps(keys)};
        const pressAll = () => Object.fromEntries(
          Object.entries(keys).map(([name, init]) => [name, press(init).defaultPrevented]),
        );
    """


@needs_node
@pytest.mark.parametrize("platform", sorted(KEYS))
@pytest.mark.parametrize("source", sorted(SOURCES))
def test_the_keys_do_nothing_behind_a_dialog_and_work_again_after_it(
    source: str, platform: str
) -> None:
    script = _handler(
        SOURCES[source],
        platform,
        _press_all(KEYS[platform])
        + """
        const closed = pressAll();
        const afterClosed = Object.assign({}, counts);
        dialogOpen = true;
        const open = pressAll();
        const afterOpen = Object.assign({}, counts);
        dialogOpen = false;
        pressAll();
        process.stdout.write(JSON.stringify({
          closed, afterClosed, open, afterOpen, counts, asked: Array.from(asked),
        }));
        """,
    )
    result = json.loads(_run_node(script))
    once = {"insert": 1, "upload": 1, "clear": 1, "notification": 1, "submit": 0}
    assert result == {
        # an ordinary page: each key does its thing once
        "closed": {"alt_c": True, "upload": True, "delete": True, "notification": True},
        "afterClosed": once,
        # a dialog over it: the three keys are inert; the two that the browser also uses stay taken, Delete is
        # left to whatever the focus can do with it, and the test notification (nothing behind the dialog) works
        "open": {"alt_c": True, "upload": True, "delete": False, "notification": True},
        "afterOpen": {**once, "notification": 2},
        # the dialog is gone: they work again
        "counts": {
            "insert": 2,
            "upload": 2,
            "clear": 2,
            "notification": 3,
            "submit": 0,
        },
        "asked": [OPEN_DIALOG_SELECTOR],
    }


@needs_node
@pytest.mark.parametrize("source", sorted(SOURCES))
def test_delete_still_leaves_a_field_and_an_empty_strip_alone(source: str) -> None:
    script = _handler(
        SOURCES[source],
        "linux",
        """
        press({ key: 'Delete', target: { tagName: 'TEXTAREA' } });
        press({ key: 'Delete', target: { tagName: 'INPUT' } });
        press({ key: 'Delete', target: { tagName: 'SELECT' } });
        press({ key: 'Delete', target: { isContentEditable: true } });
        const inFields = counts.clear;
        selectedImages.length = 0;
        press({ key: 'Delete' });
        process.stdout.write(JSON.stringify({ inFields, noImages: counts.clear }));
        """,
    )
    assert json.loads(_run_node(script)) == {"inFields": 0, "noImages": 0}


# ---------------------------------------------------------------------------------------------
# The whole page script: the dialogs as the page opens and closes them
# ---------------------------------------------------------------------------------------------

_DIALOGS = {
    "settings": ("settings.classList.remove('hidden');", "settings.classList.add('hidden');"),
    "image": ("imageModal.removeAttribute('hidden');", "imageModal.setAttribute('hidden', '');"),
    "help": ("helpOverlay = { id: 'aiia-kshelp-overlay' };", "helpOverlay = null;"),
}  # fmt: skip


def _keys_js(windows: bool) -> str:
    keys = KEYS["windows" if windows else "mac"]
    return f"""
        const keys = {json.dumps(keys)};
        const counts = {{ clear: 0, upload: 0 }};
        sandbox.selectedImages.push({{ id: 1 }});
        sandbox.clearAllImages = () => {{ counts.clear += 1; }};
        element('upload-image-btn').click = () => {{ counts.upload += 1; }};
        const codeBoxOpen = () => panel.classList.contains('show');
    """


@needs_node
@pytest.mark.parametrize("windows", [False, True], ids=["mac", "windows"])
def test_with_no_dialog_open_the_keys_work(windows: bool) -> None:
    # Control: nothing changes for the ordinary page.
    result = _run_page(
        _keys_js(windows)
        + """
        press(keys.delete);
        press(keys.upload);
        press(keys.alt_c);
        process.stdout.write(JSON.stringify({ counts, codeBox: codeBoxOpen() }));
        """,
        windows=windows,
    )
    # no clipboard in the harness: the page falls back to the "Insert code" box, which is what a reader sees
    assert result == {"counts": {"clear": 1, "upload": 1}, "codeBox": True}


@needs_node
@pytest.mark.parametrize("windows", [False, True], ids=["mac", "windows"])
@pytest.mark.parametrize("dialog", sorted(_DIALOGS))
def test_an_open_dialog_keeps_the_keys_from_acting_on_the_answer(
    dialog: str, windows: bool
) -> None:
    opens, closes = _DIALOGS[dialog]
    result = _run_page(
        _keys_js(windows)
        + f"""
        {opens}
        const taken = [keys.delete, keys.upload, keys.alt_c].map((init) => press(init).defaultPrevented);
        const whileOpen = {{ counts: Object.assign({{}}, counts), codeBox: codeBoxOpen() }};
        {closes}
        press(keys.delete);
        press(keys.upload);
        press(keys.alt_c);
        process.stdout.write(JSON.stringify({{
          taken, whileOpen, counts, codeBox: codeBoxOpen(),
        }}));
        """,
        windows=windows,
    )
    assert result == {
        "taken": [False, True, True],
        "whileOpen": {"counts": {"clear": 0, "upload": 0}, "codeBox": False},
        "counts": {"clear": 1, "upload": 1},
        "codeBox": True,
    }


@needs_node
def test_option_c_in_the_code_box_does_not_insert_the_clipboard_behind_it() -> None:
    # The "Insert code" box is one of the dialogs: its own text field takes what is typed, the key must not
    # run the clipboard shortcut (which put the clipboard into the answer behind the box).
    result = _run_page(
        _keys_js(False)
        + """
        let inserted = 0;
        sandbox.insertCodeFromClipboard = () => { inserted += 1; };
        sandbox.openCodePasteModal();
        const open = codeBoxOpen();
        const event = press(keys.alt_c);
        process.stdout.write(JSON.stringify({
          open, inserted, stillOpen: codeBoxOpen(), prevented: event.defaultPrevented,
        }));
        """,
    )
    assert result == {"open": True, "inserted": 0, "stillOpen": True, "prevented": True}
