"""R1036: the feedback box remembers a height only after the person has dragged it.

``feedback_textarea_height.js`` saved the height of the answer box whenever the box changed size,
for whatever reason: a ``ResizeObserver`` reports the first size of the box at load (so every
person who never touched the grip had the default height saved), and again every time the page
lays the box out anew (a narrower window, a turned phone, the ``max-height: 30vh`` rule of the
narrow-screen layout, a task tab that shows the box again).  The next visit applied that number as
an inline ``height``: a size the person never chose, now overriding the style sheet, and worse, a
height the person *had* chosen (600 px, say) was overwritten by the 250 px a small window allowed
the box for a moment.

Now a change counts only when it is a drag: the browser writes the dragged height into the style
attribute of the box (every engine does, it is the only place the native grip leaves its result),
and layout never does.  The module remembers the inline height it last accounted for (the one it
applied itself or the one it saved) and saves the height of the box only when the inline height
is something else.  (The user's decision 48A.)

Pattern: C (runtime) - the real ``feedback_textarea_height.js`` in a Node ``vm`` with a stand-in
for the browser: a box whose inline height and rendered height are separate things (a drag sets
both, a layout change sets only the second), a ``ResizeObserver`` the test fires by hand, a clock
it winds by hand and a store that records every write.
"""

from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path
from typing import Any

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
TEXTAREA_HEIGHT_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "feedback_textarea_height.js"
)

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

_HARNESS = r"""
const fs = require('fs');
const vm = require('vm');
const code = fs.readFileSync(__PATH__, 'utf8');
const CONFIG = __CONFIG__;
const KEY = 'aiia.feedbackTextareaHeight.v1';

// -- the page's store, clock and observer -----------------------------------------------------
const store = {};
const writes = [];
if (CONFIG.stored !== null) {
  store[KEY] = JSON.stringify({ schema_version: 1, height_px: CONFIG.stored, saved_at: 1 });
}
const timers = new Map();
let nextTimer = 1;
const observers = [];

class FakeResizeObserver {
  constructor(callback) { this.callback = callback; observers.push(this); }
  observe() {}
  disconnect() {}
}

function makeBox(name, inline, rendered) {
  const listeners = {};
  return {
    name,
    offsetHeight: rendered,
    style: { height: inline },
    addEventListener(type, fn) { (listeners[type] = listeners[type] || []).push(fn); },
    removeEventListener(type, fn) { listeners[type] = (listeners[type] || []).filter((f) => f !== fn); },
    fire(type) { (listeners[type] || []).slice().forEach((fn) => fn({ type })); },
  };
}
let box = makeBox('one', '', 180);  // 180 px: the min-height of the style sheet

const sandbox = {
  Date, JSON, Math, Number, Object, String,
  console: { debug() {}, warn() {}, error() {}, log() {} },
  document: {
    readyState: 'complete',
    addEventListener() {},
    getElementById(id) { return id === 'feedback-text' ? box : null; },
  },
  localStorage: {
    getItem(key) { return key in store ? store[key] : null; },
    setItem(key, value) { store[key] = String(value); writes.push({ key, value: String(value) }); },
  },
  setTimeout(fn, ms) { const id = nextTimer++; timers.set(id, { fn, ms }); return id; },
  clearTimeout(id) { timers.delete(id); },
};
if (CONFIG.observer) sandbox.ResizeObserver = FakeResizeObserver;
sandbox.window = sandbox;
vm.createContext(sandbox);
vm.runInContext(code, sandbox);  // the module starts itself, as on the page
const api = sandbox.window.AIIA_FEEDBACK_TEXTAREA_HEIGHT;

// The browser says the box has a size (it does so once at load, and at every change after that).
function resized() { observers.forEach((observer) => observer.callback([], observer)); }
// What the native grip does: the dragged height goes into the style attribute of the box.
function drag(px) { box.style.height = px + 'px'; box.offsetHeight = px; resized(); }
// What the page does by itself (a narrower window, a turned phone, the 30vh rule): the box changes
// size, its style attribute does not.
function relayout(px) { box.offsetHeight = px; resized(); }
// Let the debounce run out.
function settle() {
  for (const [id, timer] of Array.from(timers)) { timers.delete(id); timer.fn(); }
}
const saved = () => (KEY in store ? JSON.parse(store[KEY]).height_px : null);
const values = () => writes.map((entry) => JSON.parse(entry.value).height_px);
const out = (value) => process.stdout.write(JSON.stringify(value));
"""


def _run(
    case_js: str, *, stored: int | None = None, observer: bool = True
) -> dict[str, Any]:
    config = json.dumps({"stored": stored, "observer": observer})
    script = (
        _HARNESS.replace("__PATH__", json.dumps(str(TEXTAREA_HEIGHT_JS))).replace(
            "__CONFIG__", config
        )
        + "\n(() => {\n"
        + case_js
        + "\n})();\n"
    )
    proc = subprocess.run(
        ["node", "-e", script], capture_output=True, text=True, timeout=60
    )
    assert proc.returncode == 0, (
        f"node exited {proc.returncode}\nstdout={proc.stdout!r}\nstderr={proc.stderr!r}"
    )
    return json.loads(proc.stdout)


# ---------------------------------------------------------------------------------------------
# What the page does by itself is not a choice of the person
# ---------------------------------------------------------------------------------------------


@needs_node
def test_a_box_nobody_dragged_saves_no_height() -> None:
    result = _run(
        """
        resized();       // the browser reports the first size of the box
        settle();
        relayout(250);   // a narrower window, a turned phone
        settle();
        relayout(320);
        settle();
        out({ writes: writes.length, saved: saved(), inline: box.style.height });
        """
    )
    assert result == {"writes": 0, "saved": None, "inline": ""}


@needs_node
def test_a_height_the_person_chose_survives_a_small_window() -> None:
    result = _run(
        """
        const applied = box.style.height;
        box.offsetHeight = 600;
        resized();
        settle();
        relayout(250);   // the narrow-screen rules allow the box a share of the screen only
        settle();
        out({ applied, writes: writes.length, saved: saved() });
        """,
        stored=600,
    )
    assert result == {"applied": "600px", "writes": 0, "saved": 600}


@needs_node
def test_a_layout_change_after_a_drag_does_not_replace_the_dragged_height() -> None:
    result = _run(
        """
        resized();
        settle();
        drag(312);
        settle();
        relayout(400);
        settle();
        relayout(180);
        settle();
        out({ saved: saved(), values: values() });
        """
    )
    assert result == {"saved": 312, "values": [312]}


@needs_node
def test_applying_the_stored_height_again_is_not_a_drag() -> None:
    result = _run(
        """
        resized();
        settle();
        // Another tab saved 500 px; the page applies it to the box again.
        store[KEY] = JSON.stringify({ schema_version: 1, height_px: 500, saved_at: 2 });
        api.applyPersistedHeight(box);
        box.offsetHeight = 500;
        resized();
        settle();
        out({ inline: box.style.height, writes: writes.length, saved: saved() });
        """,
        stored=600,
    )
    assert result == {"inline": "500px", "writes": 0, "saved": 500}


@needs_node
def test_a_new_box_starts_from_the_height_it_already_has() -> None:
    result = _run(
        """
        box = makeBox('two', '400px', 400);   // the page replaced the box (R452)
        api.init();
        resized();
        settle();
        out({ writes: writes.length, saved: saved(), inline: box.style.height });
        """
    )
    assert result == {"writes": 0, "saved": None, "inline": "400px"}


@needs_node
def test_a_layout_change_after_an_unsaved_drag_is_not_saved_either() -> None:
    result = _run(
        """
        drag(900);       // beyond what the module keeps (800 px): not saved
        settle();
        relayout(500);
        settle();
        out({ writes: writes.length, saved: saved() });
        """
    )
    assert result == {"writes": 0, "saved": None}


# ---------------------------------------------------------------------------------------------
# A drag of the grip is saved, as before
# ---------------------------------------------------------------------------------------------


@needs_node
def test_dragging_the_grip_saves_the_height_after_the_hand_stops() -> None:
    result = _run(
        """
        for (const px of [260, 280, 300, 312]) drag(px);   // the browser reports every step
        const during = writes.length;
        const waiting = Array.from(timers.values()).map((timer) => timer.ms);
        settle();
        out({ during, waiting, writes: writes.length, saved: saved(), values: values() });
        """
    )
    assert result == {
        "during": 0,
        "waiting": [150],  # one timer, restarted at every step of the drag
        "writes": 1,
        "saved": 312,
        "values": [312],
    }


@needs_node
def test_every_new_drag_is_saved() -> None:
    result = _run(
        """
        drag(312);
        settle();
        drag(350);
        settle();
        drag(280);
        settle();
        out({ saved: saved(), values: values() });
        """
    )
    assert result == {"saved": 280, "values": [312, 350, 280]}


@needs_node
def test_a_drag_after_the_stored_height_was_applied_is_saved() -> None:
    result = _run(
        """
        box.offsetHeight = 600;
        resized();
        settle();
        drag(420);
        settle();
        out({ saved: saved(), values: values() });
        """,
        stored=600,
    )
    assert result == {"saved": 420, "values": [420]}


@needs_node
def test_a_drag_beyond_the_allowed_range_is_not_saved() -> None:
    result = _run(
        """
        drag(900);
        settle();
        drag(60);
        settle();
        const kept = writes.length;
        drag(350);
        settle();
        out({ kept, saved: saved(), values: values() });
        """
    )
    assert result == {"kept": 0, "saved": 350, "values": [350]}


@needs_node
def test_the_height_the_box_has_is_saved_not_the_one_written_in_its_style() -> None:
    # Dragged below the min-height of the style sheet the box stays at 180 px.
    result = _run(
        """
        drag(300);
        settle();
        box.style.height = '120px';
        box.offsetHeight = 180;
        resized();
        settle();
        out({ saved: saved(), values: values() });
        """
    )
    assert result == {"saved": 180, "values": [300, 180]}


# ---------------------------------------------------------------------------------------------
# Without a ResizeObserver the mouse release stands in for it
# ---------------------------------------------------------------------------------------------


@needs_node
def test_without_resize_observer_a_click_in_the_box_saves_nothing() -> None:
    result = _run(
        """
        const mode = api.setupResizeObserver(box).mode;
        box.fire('mouseup');     // a click to place the cursor, or a drag to select text
        settle();
        box.fire('touchend');
        settle();
        out({ mode, writes: writes.length });
        """,
        observer=False,
    )
    assert result == {"mode": "mouseup_fallback", "writes": 0}


@needs_node
def test_without_resize_observer_a_drag_is_saved_when_the_button_is_released() -> None:
    result = _run(
        """
        box.style.height = '320px';
        box.offsetHeight = 320;
        box.fire('mouseup');
        settle();
        const first = saved();
        box.style.height = '340px';
        box.offsetHeight = 340;
        box.fire('touchend');
        settle();
        out({ first, second: saved(), writes: writes.length });
        """,
        observer=False,
    )
    assert result == {"first": 320, "second": 340, "writes": 2}


@needs_node
def test_without_resize_observer_a_click_after_a_drag_saves_nothing_more() -> None:
    result = _run(
        """
        box.style.height = '320px';
        box.offsetHeight = 320;
        box.fire('mouseup');
        settle();
        const afterDrag = writes.length;
        box.fire('mouseup');   // the next click in the box
        settle();
        box.fire('touchend');
        settle();
        out({ afterDrag, writes: writes.length, saved: saved() });
        """,
        observer=False,
    )
    assert result == {"afterDrag": 1, "writes": 1, "saved": 320}
