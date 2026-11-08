"""R1050 — "Insert code" in the VS Code panel tells the listeners of the feedback box, as the page does.

Why this exists
---------------
The page's ``insertCodeBlockIntoFeedbackTextarea`` raises one bubbling ``input`` event after it
writes the box (R734), so that everything that mirrors the box learns about the edit, among it the
typing marker of the auto-submit countdown: while somebody typed within the last 10 s, a task that
is about to close is extended by a minute instead of sending the draft.

The panel's function of the same name wrote ``textarea.value`` and then copied two of the effects
of its ``input`` listener by hand (the in-memory draft, the height and the saved state) and none of
the others.  The typing marker was missing: a draft that "Insert code" had just changed was sent
at zero as it stood, while the same code pasted with the keyboard (which raises ``input``) held
the countdown.  The slash-command popup listens to ``input`` too and was not told either.

The fix is the one the page got and ``restoreUnsentText`` of the panel already uses: after value,
selection and focus are final, raise one bubbling ``input`` event and let the listener do its
work.  Nothing is copied by hand any more.

What these tests pin
--------------------
* the box gets the fence at the caret exactly as before, one ``input`` event follows it, and the
  event comes after value, selection and focus are final;
* the real ``input`` listener of ``setupEventListeners`` (cut out of the source and run) marks the
  box as typed into, stores the draft and asks for the height and the saved state, so after
  "Insert code" the countdown hold applies (``isUserActivelyTyping()``);
* nothing is written, and no event is raised, when there is nothing to insert or no box.

Pattern: C (runtime) — the real functions run in Node over a stub of the box.
"""

from __future__ import annotations

import json
import unittest

from tests.test_auto_submit_recommended_options_r715 import _vscode_source
from tests.test_multi_task_poll_controller_lifecycle_r452 import (
    _node_available,
    _run_node,
)
from tests.test_vscode_task_local_cache_prune_r452 import _extract_function

LISTENER_HEAD = "textarea.addEventListener('input', () => {"

PRELUDE = """
const log = [];
const events = [];
const listeners = [];
const TYPING_HOLD_IDLE_MS = 10 * 1000;
class Event {
  constructor(type, init) {
    this.type = type;
    this.bubbles = Boolean(init && init.bubbles);
  }
}
const textarea = {
  value: '',
  selectionStart: 0,
  selectionEnd: 0,
  addEventListener(type, handler) { listeners.push([type, handler]); },
  setSelectionRange(start, end) {
    textarea.selectionStart = start;
    textarea.selectionEnd = end;
    log.push('select');
  },
  focus() { log.push('focus'); },
  dispatchEvent(event) {
    log.push('dispatch:' + event.type);
    events.push({
      type: event.type,
      bubbles: event.bubbles,
      value: textarea.value,
      selectionStart: textarea.selectionStart,
      selectionEnd: textarea.selectionEnd,
    });
    for (const [type, handler] of listeners) {
      if (type === event.type) handler(event);
    }
    return true;
  },
};
let present = true;
const document = { getElementById: (id) => (id === 'feedbackText' && present ? textarea : null) };
let activeTaskId = 'task-a';
const taskTextareaContents = {};
let lastFeedbackTypingAtMs = 0;
let resized = 0;
let persisted = 0;
function autoResizeFeedbackTextarea() { resized += 1; }
function schedulePersistUiState() { persisted += 1; }
"""


def _listener_source(source: str) -> str:
    """The statement ``textarea.addEventListener('input', () => {...})`` of setupEventListeners."""
    start = source.index(LISTENER_HEAD)
    depth = 0
    for index in range(start + len(LISTENER_HEAD) - 1, len(source)):
        char = source[index]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                end = source.index(")", index) + 1
                return source[start:end]
    raise AssertionError("the input listener has no end")


def _run(case_js: str) -> dict:
    source = _vscode_source()
    parts = "\n\n".join(
        [
            _extract_function(source, "buildMarkdownCodeFence"),
            _extract_function(source, "insertCodeBlockIntoFeedbackTextarea"),
            _extract_function(source, "isUserActivelyTyping"),
            _listener_source(source),
        ]
    )
    return json.loads(_run_node(PRELUDE + parts + "\n" + case_js))


def _state_js() -> str:
    return """
    const state = () => ({
      value: textarea.value,
      selection: [textarea.selectionStart, textarea.selectionEnd],
      log: log.slice(),
      events: events.slice(),
      stamped: lastFeedbackTypingAtMs > 0,
      typing: isUserActivelyTyping(),
      saved: { ...taskTextareaContents },
      resized,
      persisted,
    });
    """


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestInsertCodeRaisesInput(unittest.TestCase):
    def _insert(self, value: str, caret: int, code: str) -> dict:
        return _run(
            _state_js()
            + f"""
            textarea.value = {json.dumps(value)};
            textarea.selectionStart = textarea.selectionEnd = {caret};
            const returned = insertCodeBlockIntoFeedbackTextarea({json.dumps(code)}, '');
            process.stdout.write(JSON.stringify({{ returned, ...state() }}));
            """
        )

    def test_the_fence_lands_at_the_caret_as_before(self) -> None:
        result = self._insert("before after", 7, "x = 1")
        self.assertTrue(result["returned"])
        self.assertEqual(result["value"], "before \n```\nx = 1\n```\n\nafter")
        end = len("before \n```\nx = 1\n```\n\n")
        self.assertEqual(result["selection"], [end, end])

    def test_one_bubbling_input_event_follows_the_final_box(self) -> None:
        result = self._insert("", 0, "x = 1")
        self.assertEqual(result["value"], "```\nx = 1\n```\n")
        self.assertEqual(len(result["events"]), 1)
        event = result["events"][0]
        self.assertEqual(event["type"], "input")
        self.assertTrue(event["bubbles"])
        self.assertEqual(
            event["value"], result["value"], "the event sees the finished text"
        )
        self.assertEqual(
            [event["selectionStart"], event["selectionEnd"]],
            result["selection"],
            "and the caret after the fence",
        )
        self.assertEqual(
            result["log"][-1], "dispatch:input", "nothing happens after the event"
        )
        self.assertLess(
            result["log"].index("focus"), result["log"].index("dispatch:input")
        )
        self.assertLess(
            result["log"].index("select"), result["log"].index("dispatch:input")
        )

    def test_the_real_listener_marks_the_box_as_typed_into(self) -> None:
        result = self._insert("draft ", 6, "code")
        self.assertTrue(result["stamped"], "the typing marker is set")
        self.assertTrue(
            result["typing"], "so a closing task is held for the typing extension"
        )

    def test_the_real_listener_stores_the_draft_and_asks_for_the_saved_state(
        self,
    ) -> None:
        result = self._insert("draft ", 6, "code")
        self.assertEqual(result["saved"], {"task-a": result["value"]})
        self.assertGreaterEqual(result["resized"], 1)
        self.assertGreaterEqual(result["persisted"], 1)

    def test_nothing_is_raised_when_there_is_nothing_to_insert(self) -> None:
        result = self._insert("keep", 4, "   \n ")
        self.assertFalse(result["returned"])
        self.assertEqual(result["value"], "keep")
        self.assertEqual(result["events"], [])
        self.assertFalse(result["stamped"])

    def test_nothing_is_raised_without_a_box(self) -> None:
        result = _run(
            _state_js()
            + """
            present = false;
            const returned = insertCodeBlockIntoFeedbackTextarea('x', '');
            process.stdout.write(JSON.stringify({ returned, ...state() }));
            """
        )
        self.assertFalse(result["returned"])
        self.assertEqual(result["events"], [])
        self.assertFalse(result["stamped"])


if __name__ == "__main__":
    unittest.main()
