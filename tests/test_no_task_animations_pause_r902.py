"""No-task UI pauses ambient animation when hidden or not in front.

``aiia-ambient-paused`` freezes CSS loops; Lottie ``pause`` / ``play`` resumes at
the same frame. The Web page uses window events, not ``document.hasFocus``. The
VS Code panel listens for ``window-focus`` from the host.

Source-text tests cover ``app.js``, ``webview-ui.js``, CSS, and ``webview.ts``.
Known gap: a Web page loaded while already behind may animate until the first
focus event; the panel gets state on ``ready``.

The Rust cutover removed the Python code that this file tested. The tests that ran the removed page script are gone. The tests of the panel and the style sheets stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import json
import re
import textwrap
from pathlib import Path
from typing import Any

import pytest

from tests.test_app_toast_runtime_r452 import _node_available, _run_node
from tests.test_options_unpin_r901 import PANEL_RULES, WEB_RULES, _merged, _specificity

REPO_ROOT = Path(__file__).resolve().parent.parent
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
WEB_MIN_CSS = PACKAGE / "static" / "css" / "main.min.css"
VSCODE = REPO_ROOT / "packages" / "vscode"
PANEL_JS = VSCODE / "webview-ui.js"
PANEL_TS = VSCODE / "webview.ts"

CLASS_NAME = "aiia-ambient-paused"
PAUSE_ONLY = {"animation-play-state": "paused"}

needs_node = pytest.mark.skipif(
    not _node_available(), reason="node runtime unavailable"
)


# ================================================================================================ the VS Code panel
def _panel_block() -> str:
    """Everything between the constant and the next unrelated declaration: the panel's whole pause logic."""
    source = PANEL_JS.read_text(encoding="utf-8")
    start = source.index("const AMBIENT_PAUSED_CLASS")
    return source[start : source.index("let lottieLoadPromise", start)]


PANEL_HARNESS = r"""
const documentListeners = {};
const windowListeners = {};
const registered = [];
const classes = new Set();
let classListBroken = false;
const document = {
  hidden: false,
  documentElement: {
    classList: {
      add(name) { if (classListBroken) throw new Error('classList.add'); classes.add(name); },
      remove(name) { if (classListBroken) throw new Error('classList.remove'); classes.delete(name); },
      contains(name) { return classes.has(name); },
    },
  },
  addEventListener(type, handler) { (documentListeners[type] = documentListeners[type] || []).push(handler); },
};
const window = {
  addEventListener(type, handler, options) {
    registered.push({ type, options: options === undefined ? null : options });
    (windowListeners[type] = windowListeners[type] || []).push(handler);
  },
};
const fire = (bucket, type) => (bucket[type] || []).forEach((handler) => handler({ type }));
const stopped = () => classes.has('aiia-ambient-paused');
function makeAnimation(isLoaded = true) {
  return {
    isLoaded,
    calls: { play: 0, pause: 0 },
    play() { this.calls.play += 1; },
    pause() { this.calls.pause += 1; },
  };
}
let noContentHourglassAnimation = null;
"""

PANEL_SCRIPT = r"""
__HARNESS__
__BLOCK__
const out = {};
__CASE__
process.stdout.write(JSON.stringify(out));
"""


def _panel(case_js: str) -> dict[str, Any]:
    script = (
        PANEL_SCRIPT.replace("__HARNESS__", PANEL_HARNESS)
        .replace("__BLOCK__", _panel_block())
        .replace("__CASE__", textwrap.dedent(case_js))
    )
    result: dict[str, Any] = json.loads(_run_node(script))
    return result


@needs_node
class TestPanelPage:
    def test_the_extracted_block_is_the_whole_logic(self) -> None:
        block = _panel_block()
        for name in (
            "ambientAnimationsPaused",
            "syncNoContentHourglassPlayback",
            "syncAmbientAnimations",
            "setAmbientWindowFocused",
            "initAmbientAnimations",
        ):
            assert f"function {name}(" in block, name
        assert "let ambientWindowFocused = true" in block, (
            "a panel that was never told anything keeps animating"
        )

    def test_a_panel_that_loads_hidden_is_frozen_from_the_start(self) -> None:
        out = _panel(
            """
            document.hidden = true;
            initAmbientAnimations();
            out.whileHidden = stopped();
            document.hidden = false; fire(documentListeners, 'visibilitychange');
            out.shown = stopped();
            """
        )
        assert out == {"whileHidden": True, "shown": False}

    def test_a_panel_nobody_told_anything_keeps_animating(self) -> None:
        out = _panel(
            """
            noContentHourglassAnimation = makeAnimation();
            initAmbientAnimations();
            out.stopped = stopped();
            out.calls = noContentHourglassAnimation.calls;
            """
        )
        assert out["stopped"] is False
        assert out["calls"]["pause"] == 0

    def test_the_host_saying_the_window_is_not_in_front_freezes_everything(
        self,
    ) -> None:
        out = _panel(
            """
            const a = noContentHourglassAnimation = makeAnimation();
            initAmbientAnimations();
            const before = { ...a.calls };
            setAmbientWindowFocused(false);
            out.stopped = stopped();
            out.frozen = { ...a.calls };
            setAmbientWindowFocused(true);
            out.resumedStopped = stopped();
            out.resumed = { ...a.calls };
            out.before = before;
            """
        )
        assert out["stopped"] is True
        assert out["frozen"]["pause"] == out["before"]["pause"] + 1
        assert out["resumedStopped"] is False
        assert out["resumed"]["play"] == out["frozen"]["play"] + 1

    def test_repeated_messages_do_nothing_more(self) -> None:
        out = _panel(
            """
            const a = noContentHourglassAnimation = makeAnimation();
            initAmbientAnimations();
            const before = { ...a.calls };
            setAmbientWindowFocused(false); setAmbientWindowFocused(false);
            out.frozen = { ...a.calls };
            setAmbientWindowFocused(true); setAmbientWindowFocused(true);
            out.resumed = { ...a.calls };
            out.before = before;
            """
        )
        assert out["frozen"]["pause"] == out["before"]["pause"] + 1
        assert out["resumed"]["play"] == out["frozen"]["play"] + 1

    def test_a_hidden_panel_is_frozen_whatever_the_window_says(self) -> None:
        out = _panel(
            """
            const a = noContentHourglassAnimation = makeAnimation();
            initAmbientAnimations();
            setAmbientWindowFocused(false);
            document.hidden = true; fire(documentListeners, 'visibilitychange');
            out.hidden = { stopped: stopped(), calls: { ...a.calls } };
            setAmbientWindowFocused(true);
            fire(windowListeners, 'pointerdown');
            fire(windowListeners, 'keydown');
            out.stillHidden = { stopped: stopped(), calls: { ...a.calls } };
            document.hidden = false; fire(documentListeners, 'visibilitychange');
            out.shown = { stopped: stopped(), calls: { ...a.calls } };
            """
        )
        assert out["hidden"]["stopped"] is True
        assert out["stillHidden"]["stopped"] is True
        assert out["stillHidden"]["calls"]["play"] == out["hidden"]["calls"]["play"], (
            "a message or a click must not start a loop in a panel nobody can see"
        )
        assert out["shown"]["stopped"] is False
        assert out["shown"]["calls"]["play"] == out["hidden"]["calls"]["play"] + 1

    @pytest.mark.parametrize("kind", ["pointerdown", "keydown"])
    def test_using_the_panel_proves_the_window_is_in_front(self, kind: str) -> None:
        out = _panel(
            f"""
            const a = noContentHourglassAnimation = makeAnimation();
            initAmbientAnimations();
            const before = {{ ...a.calls }};
            setAmbientWindowFocused(false);
            out.frozen = stopped();
            fire(windowListeners, {kind!r});
            out.used = stopped();
            out.played = a.calls.play - before.play;
            out.registered = registered;
            """
        )
        assert out["frozen"] is True and out["used"] is False
        assert out["played"] == 1
        options = {entry["type"]: entry["options"] for entry in out["registered"]}
        assert options[kind] == {"capture": True, "passive": True}

    def test_a_sprout_created_while_the_window_is_not_in_front_is_paused_when_loaded(
        self,
    ) -> None:
        # What the DOMLoaded handler of the real animation runs: lottie plays first (autoplay), then reports.
        out = _panel(
            """
            initAmbientAnimations();
            setAmbientWindowFocused(false);
            const a = noContentHourglassAnimation = makeAnimation();
            syncNoContentHourglassPlayback();
            out.calls = a.calls;
            """
        )
        assert out["calls"] == {"play": 0, "pause": 1}

    def test_a_sprout_that_is_not_loaded_yet_or_missing_is_left_alone(self) -> None:
        out = _panel(
            """
            initAmbientAnimations();
            const loading = noContentHourglassAnimation = makeAnimation(false);
            setAmbientWindowFocused(false);
            setAmbientWindowFocused(true);
            out.loading = loading.calls;
            noContentHourglassAnimation = null;
            setAmbientWindowFocused(false);
            out.stopped = stopped();
            """
        )
        assert out["loading"] == {"play": 0, "pause": 0}
        assert out["stopped"] is True

    def test_a_class_list_that_throws_does_not_keep_the_sprout_running(self) -> None:
        out = _panel(
            """
            const a = noContentHourglassAnimation = makeAnimation();
            initAmbientAnimations();
            const before = { ...a.calls };
            classListBroken = true;
            setAmbientWindowFocused(false);
            out.frozen = { ...a.calls };
            setAmbientWindowFocused(true);
            out.resumed = { ...a.calls };
            out.before = before;
            """
        )
        assert out["frozen"]["pause"] == out["before"]["pause"] + 1
        assert out["resumed"]["play"] == out["frozen"]["play"] + 1

    def test_the_panel_never_listens_to_its_own_blur_or_focus(self) -> None:
        # A webview's blur and focus follow the element that has the focus (the editor, the panel), not the VS Code
        # window: only the host knows the window.
        out = _panel(
            """
            initAmbientAnimations();
            out.windowTypes = registered.map((entry) => entry.type).sort();
            out.documentTypes = Object.keys(documentListeners).sort();
            """
        )
        assert out["windowTypes"] == ["keydown", "pointerdown"]
        assert out["documentTypes"] == ["visibilitychange"]


class TestPanelWiring:
    def test_the_host_message_is_handled_and_a_missing_flag_means_in_front(
        self,
    ) -> None:
        source = PANEL_JS.read_text(encoding="utf-8")
        assert re.search(
            r"case 'window-focus':\s*setAmbientWindowFocused\(message\.focused !== false\)\s*break",
            source,
        ), "a message without the flag must not freeze the panel"

    def test_the_logic_is_started_once_with_the_other_listeners(self) -> None:
        source = PANEL_JS.read_text(encoding="utf-8")
        assert source.count("initAmbientAnimations()") == 2, (
            "one definition and one call"
        )
        start = source.index("function setupEventListeners(")
        body = source[start : source.index("\n  function ", start + 10)]
        assert "initAmbientAnimations()" in body

    def test_a_sprout_that_finished_loading_is_synced_with_the_state(self) -> None:
        source = PANEL_JS.read_text(encoding="utf-8")
        handler = re.search(
            r"addEventListener\('DOMLoaded', \(\) => \{(.*?)\n        \}\)",
            source,
            re.S,
        )
        assert handler is not None
        assert "syncNoContentHourglassPlayback()" in handler.group(1), (
            "lottie starts playing before it reports DOMLoaded: this is where a frozen state has to be applied"
        )

    def test_the_class_name_is_the_one_the_stylesheet_uses(self) -> None:
        source = PANEL_JS.read_text(encoding="utf-8")
        match = re.search(r"AMBIENT_PAUSED_CLASS = '([\w-]+)'", source)
        assert match is not None and match.group(1) == CLASS_NAME


# ================================================================================================ the stylesheets
SHEETS = [
    pytest.param(WEB_RULES, "#no-content-container", id="web"),
    pytest.param(PANEL_RULES, "#noContentState", id="panel"),
]


class TestStylesheets:
    @pytest.mark.parametrize(("rules", "scope"), SHEETS)
    def test_everything_that_moves_in_the_no_task_state_can_be_frozen(
        self, rules: list[Any], scope: str
    ) -> None:
        for suffix in ("", " *", " *::before", " *::after"):
            selector = f".{CLASS_NAME} {scope}{suffix}"
            assert _merged(rules, selector) == PAUSE_ONLY, selector

    @pytest.mark.parametrize(("rules", "scope"), SHEETS)
    def test_the_rule_only_ever_freezes(self, rules: list[Any], scope: str) -> None:
        for context, selector, declarations in rules:
            state = declarations.get("animation-play-state")
            if state is None:
                continue
            assert selector.startswith(f".{CLASS_NAME} "), selector
            assert state == "paused" and context == "", (context, selector, state)

    @pytest.mark.parametrize(("rules", "scope"), SHEETS)
    def test_no_animation_is_declared_with_an_id_that_would_beat_the_freeze(
        self, rules: list[Any], scope: str
    ) -> None:
        freeze = _specificity(f".{CLASS_NAME} {scope} *")
        assert freeze[0] == 1
        for _context, selector, declarations in rules:
            if selector.startswith(f".{CLASS_NAME} "):
                continue
            if not any(name.startswith("animation") for name in declarations):
                continue
            assert _specificity(selector) < freeze, (
                f"{selector!r} animates with a specificity that beats the freeze rule"
            )

    def test_the_class_name_is_the_one_the_script_sets(self) -> None:
        rules, scope, script = PANEL_RULES, "#noContentState", PANEL_JS
        source = script.read_text(encoding="utf-8")
        match = re.search(r"AMBIENT_PAUSED_CLASS = [\"']([\w-]+)[\"']", source)
        assert match is not None and match.group(1) == CLASS_NAME
        assert any(
            selector.startswith(f".{match.group(1)} {scope}")
            for _context, selector, _declarations in rules
        )

    def test_the_stylesheet_the_page_loads_has_the_freeze_too(self) -> None:
        # The page loads the minified file, the tests above read the source.
        minified = WEB_MIN_CSS.read_text(encoding="utf-8")
        assert f".{CLASS_NAME} #no-content-container" in minified
        assert "animation-play-state:paused" in minified.replace(" ", "")


# ================================================================================================ the extension host
def _method(source: str, signature: str) -> str:
    start = source.index(signature)
    brace = source.index("{", source.index(")", start))
    depth = 0
    for index in range(brace, len(source)):
        if source[index] == "{":
            depth += 1
        elif source[index] == "}":
            depth -= 1
            if depth == 0:
                return source[brace : index + 1]
    raise AssertionError(f"could not extract {signature}")


class TestHost:
    source = PANEL_TS.read_text(encoding="utf-8")

    def test_the_message_carries_the_state_as_a_boolean(self) -> None:
        body = _method(self.source, "_sendWindowFocus(focused: boolean")
        assert 'type: "window-focus"' in body and "focused: focused" in body
        assert "this._sendMessage(" in body, (
            "through the queue, so a page that has not reported ready yet still hears it"
        )

    def test_without_an_argument_it_reads_the_state_of_the_window_now(self) -> None:
        assert (
            "_sendWindowFocus(focused: boolean = this._windowIsFocused())"
            in self.source
        )
        body = _method(self.source, "_windowIsFocused(): boolean")
        assert "vscode.window.state.focused !== false" in body
        assert re.search(r"catch\s*\{\s*return true;", body), (
            "an unknown state is 'in front': a frozen loop for good is worse than a running one"
        )

    def test_a_window_state_change_is_forwarded_before_the_early_return(self) -> None:
        body = _method(self.source, "async onWindowFocusChanged(")
        assert body.index("this._sendWindowFocus(focused)") < body.index(
            "if (!focused) return;"
        ), "losing the focus is the one that matters"

    def test_a_page_that_reports_ready_is_told_after_its_queue_is_flushed(self) -> None:
        start = self.source.index('case "ready"')
        block = self.source[start : self.source.index("webview.ready", start)]
        assert block.index("this._flushPendingMessages()") < block.index(
            "this._sendWindowFocus()"
        ), "the queued messages are older than the state now"

    def test_a_panel_that_is_shown_again_is_told(self) -> None:
        start = self.source.index("if (webviewView.visible) {")
        block = self.source[start : self.source.index("force-repaint", start)]
        assert "this._sendWindowFocus()" in block

    def test_the_stylesheet_and_script_names_agree_across_surfaces(self) -> None:
        assert "window-focus" in self.source
        assert "'window-focus'" in PANEL_JS.read_text(encoding="utf-8")
