"""R1066 — the VS Code panel can be driven from the keyboard and read by a screen reader.

Why this exists
---------------
The Web UI page has had ``[`` and ``]`` for the previous and the next task since R977, its task tabs
are a ``tablist`` of ``tab`` elements with ``aria-selected``, and the button that removes a picture
is named (``page.removeImage``).  The panel of the VS Code extension had none of the three:

* the only way to another task was the mouse: no key, and the tabs were ``div`` elements that
  could not take the focus;
* the tabs said nothing about being tabs or about which one is selected;
* the cross that removes a picture from the answer was a button whose only text is ``×``: a screen
  reader said "times, button", and there was no tooltip either.

Decision 56A (the person who owns the panel):

* ``[`` / ``]`` switch the task, as on the page: not in a text field (where they are typed), not
  while the settings or the large picture are open, once per press (every switch asks the server to
  activate the task, which that route allows 60 times a minute), and with Alt or Ctrl+Alt too (the
  layouts that type a bracket with Option or AltGr); not with Shift, Ctrl alone or Cmd;
* the strip of tabs is a ``tablist``, each tab a ``tab`` with ``aria-selected``, and the selected
  one is the one in the tab order (``tabindex`` 0, the others -1), as on the page; the list of tabs
  is rebuilt whenever it changes, so a tab that has the focus gets it back on its successor;
* the remove button has a name and a tooltip: ``ui.image.remove`` ("Remove image", the same words as
  the page), in the attributes the language switch re-translates (``data-i18n-title`` and
  ``data-i18n-aria-label``).

Pattern: C (runtime) — the real functions of ``webview-ui.js`` cut out of the file and run in Node
with a small DOM; the locale files and the generated key type are read as files, the real
``i18n.js`` is run for the language switch.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
import textwrap
from pathlib import Path
from typing import Any

import pytest

needs_node = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE = REPO_ROOT / "packages" / "vscode"
PANEL_JS = VSCODE / "webview-ui.js"
PANEL_TS = VSCODE / "webview.ts"
PANEL_I18N_JS = VSCODE / "i18n.js"
PANEL_LOCALES = VSCODE / "locales"
KEY_TYPE = VSCODE / "i18n-keys.d.ts"
WEB_LOCALES = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"


def _extract_function(source: str, name: str) -> str:
    """The text of ``function name(...) { ... }`` (the braces are counted)."""
    start = source.index(f"function {name}(")
    if source[max(0, start - 6) : start] == "async ":
        start -= 6
    depth = 0
    seen = False
    for index in range(source.index("{", start), len(source)):
        char = source[index]
        if char == "{":
            depth += 1
            seen = True
        elif char == "}":
            depth -= 1
            if seen and depth == 0:
                return source[start : index + 1]
    raise AssertionError(f"could not extract {name}()")


def _functions(*names: str, optional: tuple[str, ...] = ()) -> str:
    """The functions, cut out of the panel.  ``optional`` ones are skipped if the file has no such function
    (the code before R1066 has none of the new helpers: with them left out the harness still runs and it
    is the assertions about the tabs that fail, not the cutting out)."""
    source = PANEL_JS.read_text(encoding="utf-8")
    parts = [_extract_function(source, name) for name in names]
    for name in optional:
        if f"function {name}(" in source:
            parts.append(_extract_function(source, name))
    return "\n\n".join(parts)


def _run_node(script: str) -> Any:
    done = subprocess.run(
        ["node", "-e", script],
        capture_output=True,
        check=False,
        text=True,
        timeout=30,
    )
    if done.returncode != 0:
        raise AssertionError(
            f"node exited {done.returncode}\nstdout={done.stdout!r}\nstderr={done.stderr!r}"
        )
    return json.loads(done.stdout)


# ---------------------------------------------------------------------------
# A small DOM, shared by the harnesses
# ---------------------------------------------------------------------------
DOM = r"""
const focusLog = [];
const documentStub = { activeElement: null };

function makeElement(tag, id) {
  const element = {
    tagName: String(tag || 'div').toUpperCase(),
    id: id || '',
    dataset: {},
    children: [],
    parent: null,
    attributes: {},
    listeners: {},
    textContent: '',
    innerHTML: '',
    title: '',
    isContentEditable: false,
    classList: {
      names: new Set(),
      add(...names) { names.forEach(n => this.names.add(n)); },
      remove(...names) { names.forEach(n => this.names.delete(n)); },
      toggle(name, force) {
        if (force === undefined ? !this.names.has(name) : force) this.names.add(name);
        else this.names.delete(name);
        return this.names.has(name);
      },
      contains(name) { return this.names.has(name); },
    },
    setAttribute(name, value) { this.attributes[name] = String(value); },
    getAttribute(name) {
      return Object.prototype.hasOwnProperty.call(this.attributes, name) ? this.attributes[name] : null;
    },
    removeAttribute(name) { delete this.attributes[name]; },
    appendChild(child) { child.parent = this; this.children.push(child); return child; },
    addEventListener(type, handler) { (this.listeners[type] = this.listeners[type] || []).push(handler); },
    focus(options) {
      focusLog.push({ task: this.dataset.taskId || this.id, options: options || null });
      documentStub.activeElement = this;
    },
    remove() { if (this.parent) this.parent.children = this.parent.children.filter(c => c !== this); },
    has(cls) { return this.classList.names.has(cls); },
    query(selector) {
      // '.name' and '#id .name' (what the panel asks for): the elements below this one with that class.
      const cls = selector.split('.').pop();
      const found = [];
      const walk = node => node.children.forEach(child => {
        if (child.has(cls)) found.push(child);
        walk(child);
      });
      walk(this);
      return found;
    },
    querySelectorAll(selector) { return this.query(selector); },
    querySelector(selector) { return this.query(selector)[0] || null; },
  };
  // As in a browser, ``className`` and ``classList`` are one thing: ``className = 'task-tab'`` is how
  // the panel makes a tab, and ``classList.contains`` has to see it.
  Object.defineProperty(element, 'className', {
    get() { return Array.from(this.classList.names).join(' '); },
    set(value) { this.classList.names = new Set(String(value).split(/\s+/).filter(Boolean)); },
  });
  return element;
}
"""


# ---------------------------------------------------------------------------
# The keys
# ---------------------------------------------------------------------------
_KEYS_HARNESS = (
    DOM
    + r"""
const tabsData = __TABS__;
const tabs = tabsData.map(([id, active]) => {
  const tab = makeElement('div');
  tab.className = 'task-tab';
  tab.dataset.taskId = id;
  if (active) tab.classList.add('active');
  return tab;
});
const bar = makeElement('div', 'tasksTabsContainer');
bar.querySelectorAll = (selector) => (selector === '.task-tab' ? tabs : []);
const overlay = makeElement('div', 'settingsOverlay');
overlay.classList.add('hidden');
const viewer = makeElement('div', 'imageViewer');
viewer.classList.add('hidden');
const elements = { tasksTabsContainer: bar, settingsOverlay: overlay, imageViewer: viewer };
const document = {
  getElementById(id) { return Object.prototype.hasOwnProperty.call(elements, id) ? elements[id] : null; },
  listeners: [],
  addEventListener(type, handler) { this.listeners.push({ type, handler }); },
};
let activeTaskId = __ACTIVE__;
const switched = [];
function switchToTask(id) { switched.push(id); activeTaskId = id; }

__FUNCTIONS__

function press(key, options) {
  const event = Object.assign(
    {
      key, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, repeat: false,
      isComposing: false, keyCode: 0, defaultPrevented: false, target: makeElement('button'),
      prevented: 0,
      preventDefault() { this.prevented += 1; this.defaultPrevented = true; },
    },
    options || {},
  );
  onTaskKeysKeydown(event);
  return event;
}

(async () => {
__CASE__
})().catch(err => { console.error(err && err.stack ? err.stack : err); process.exit(1); });
"""
)


def _keys(case_js: str, *, tabs: list[tuple[str, bool]], active: str | None) -> Any:
    script = (
        _KEYS_HARNESS.replace("__TABS__", json.dumps(tabs))
        .replace("__ACTIVE__", json.dumps(active))
        .replace(
            "__FUNCTIONS__",
            _functions(
                "isTextEntryTarget",
                "isImageViewerOpen",
                "isPanelDialogOpen",
                "onTaskKeysKeydown",
                "initTaskKeys",
            ),
        )
        .replace("__CASE__", textwrap.indent(textwrap.dedent(case_js), "  "))
    )
    return _run_node(script)


THREE = [("a", False), ("b", True), ("c", False)]


@needs_node
class TestTheBracketsSwitchTheTask:
    def test_the_right_bracket_goes_to_the_next_task_and_the_left_to_the_previous(
        self,
    ) -> None:
        got = _keys(
            """
            press(']');
            press('[');
            press('[');
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="b",
        )
        # b -> c, then back to b, then to a (each switch moves the active task, as switchToTask does)
        assert got == ["c", "b", "a"]

    def test_it_goes_round_at_both_ends(self) -> None:
        got = _keys(
            """
            press(']');   // c -> a
            press('[');   // a -> c
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="c",
        )
        assert got == ["a", "c"]

    def test_two_quick_presses_go_two_steps(self) -> None:
        got = _keys(
            """
            press(']'); press(']');
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == ["b", "c"]

    def test_the_key_is_taken_so_the_browser_does_not_also_act_on_it(self) -> None:
        got = _keys(
            """
            const event = press(']');
            process.stdout.write(JSON.stringify({ prevented: event.prevented }));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == {"prevented": 1}

    def test_without_a_selected_task_the_right_bracket_starts_at_the_first_and_the_left_at_the_last(
        self,
    ) -> None:
        got = _keys(
            """
            press(']');
            activeTaskId = '';
            press('[');
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=[("a", False), ("b", False), ("c", False)],
            active="",
        )
        assert got == ["a", "c"]

    def test_the_selected_tab_is_found_by_its_class_when_no_task_is_recorded(
        self,
    ) -> None:
        got = _keys(
            """
            press(']');
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="",
        )
        assert got == ["c"]

    def test_a_recorded_task_that_has_no_tab_starts_over(self) -> None:
        got = _keys(
            """
            press(']');
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="gone",
        )
        assert got == ["a"]


@needs_node
class TestTheLayoutsThatTypeABracketWithAnExtraKey:
    @pytest.mark.parametrize(
        "modifiers",
        [{}, {"altKey": True}, {"ctrlKey": True, "altKey": True}],
        ids=["plain", "alt (Option)", "ctrl+alt (AltGr)"],
    )
    def test_these_work(self, modifiers: dict[str, bool]) -> None:
        got = _keys(
            f"""
            press(']', {json.dumps(modifiers)});
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == ["b"]

    @pytest.mark.parametrize(
        "modifiers",
        [
            {"ctrlKey": True},
            {"metaKey": True},
            {"shiftKey": True},
            {"ctrlKey": True, "metaKey": True},
            {"altKey": True, "shiftKey": True},
            {"ctrlKey": True, "altKey": True, "shiftKey": True},
            {"altKey": True, "metaKey": True},
        ],
        ids=[
            "ctrl",
            "cmd",
            "shift",
            "ctrl+cmd",
            "alt+shift",
            "ctrl+alt+shift",
            "alt+cmd",
        ],
    )
    def test_these_do_not(self, modifiers: dict[str, bool]) -> None:
        got = _keys(
            f"""
            const event = press(']', {json.dumps(modifiers)});
            process.stdout.write(JSON.stringify({{ switched, prevented: event.prevented }}));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == {"switched": [], "prevented": 0}


@needs_node
class TestWhereTheyAreTyped:
    @pytest.mark.parametrize(
        "target",
        [
            "const t = makeElement('textarea');",
            "const t = makeElement('input');",
            "const t = makeElement('select');",
            "const t = makeElement('div'); t.isContentEditable = true;",
        ],
        ids=["textarea", "input", "select", "contenteditable"],
    )
    def test_in_a_text_field_they_are_text(self, target: str) -> None:
        got = _keys(
            f"""
            {target}
            const event = press(']', {{ target: t }});
            process.stdout.write(JSON.stringify({{ switched, prevented: event.prevented }}));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == {"switched": [], "prevented": 0}

    @pytest.mark.parametrize("tag", ["button", "div", "body", "a"])
    def test_anywhere_else_they_work(self, tag: str) -> None:
        got = _keys(
            f"""
            press(']', {{ target: makeElement('{tag}') }});
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == ["b"]

    def test_an_event_without_a_target_still_works(self) -> None:
        got = _keys(
            """
            press(']', { target: null });
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == ["b"]


@needs_node
class TestNotOverADialog:
    def test_not_while_the_settings_are_open(self) -> None:
        got = _keys(
            """
            overlay.classList.remove('hidden');
            const event = press(']');
            process.stdout.write(JSON.stringify({ switched, prevented: event.prevented }));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == {"switched": [], "prevented": 0}

    def test_not_while_the_large_picture_is_open(self) -> None:
        got = _keys(
            """
            viewer.classList.remove('hidden');
            const event = press('[');
            process.stdout.write(JSON.stringify({ switched, prevented: event.prevented }));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == {"switched": [], "prevented": 0}

    def test_again_once_they_are_closed(self) -> None:
        got = _keys(
            """
            overlay.classList.remove('hidden');
            viewer.classList.remove('hidden');
            press(']');
            overlay.classList.add('hidden');
            press(']');            // the picture is still open
            viewer.classList.add('hidden');
            press(']');
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == ["b"]

    def test_a_page_without_the_overlay_elements_still_works(self) -> None:
        got = _keys(
            """
            delete elements.settingsOverlay;
            delete elements.imageViewer;
            press(']');
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == ["b"]


@needs_node
class TestOncePerPress:
    def test_a_held_key_switches_once(self) -> None:
        got = _keys(
            """
            press(']');
            for (let i = 0; i < 30; i += 1) press(']', { repeat: true });
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == ["b"]

    def test_a_key_being_composed_is_not_a_bracket(self) -> None:
        got = _keys(
            """
            press(']', { isComposing: true });
            press(']', { keyCode: 229 });
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == []

    def test_a_key_that_something_else_has_taken_is_left_alone(self) -> None:
        got = _keys(
            """
            press(']', { defaultPrevented: true });
            process.stdout.write(JSON.stringify(switched));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == []


@needs_node
class TestWhenThereIsNothingToSwitchTo:
    @pytest.mark.parametrize("tabs", [[], [("a", True)]], ids=["no tabs", "one tab"])
    def test_fewer_than_two_tabs_do_nothing_and_take_nothing(
        self, tabs: list[tuple[str, bool]]
    ) -> None:
        got = _keys(
            """
            const event = press(']');
            process.stdout.write(JSON.stringify({ switched, prevented: event.prevented }));
            """,
            tabs=tabs,
            active="a",
        )
        assert got == {"switched": [], "prevented": 0}

    def test_the_bar_is_not_there(self) -> None:
        got = _keys(
            """
            delete elements.tasksTabsContainer;
            const event = press(']');
            process.stdout.write(JSON.stringify({ switched, prevented: event.prevented }));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == {"switched": [], "prevented": 0}

    @pytest.mark.parametrize("key", ["a", "Enter", "{", "}", "Tab", "(", ")", "\\"])
    def test_other_keys_are_not_these(self, key: str) -> None:
        got = _keys(
            f"""
            const event = press({json.dumps(key)});
            process.stdout.write(JSON.stringify({{ switched, prevented: event.prevented }}));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == {"switched": [], "prevented": 0}


@needs_node
class TestTheListenerIsInstalledOnce:
    def test_init_puts_one_keydown_listener_on_the_document(self) -> None:
        got = _keys(
            """
            initTaskKeys();
            process.stdout.write(JSON.stringify({
              types: document.listeners.map(l => l.type),
              isTheHandler: document.listeners.every(l => l.handler === onTaskKeysKeydown),
            }));
            """,
            tabs=THREE,
            active="a",
        )
        assert got == {"types": ["keydown"], "isTheHandler": True}

    def test_setup_event_listeners_calls_it_exactly_once(self) -> None:
        source = PANEL_JS.read_text(encoding="utf-8")
        body = _extract_function(source, "setupEventListeners")
        assert body.count("initTaskKeys()") == 1
        # in the whole file: the definition and that one call
        assert len(re.findall(r"initTaskKeys\(\)", source)) == 2

    def test_nothing_else_listens_to_the_task_keys(self) -> None:
        source = PANEL_JS.read_text(encoding="utf-8")
        assert source.count("onTaskKeysKeydown") == 2  # the definition and its one use
        assert (
            source.count("document.addEventListener('keydown', onTaskKeysKeydown)") == 1
        )


# ---------------------------------------------------------------------------
# The tabs
# ---------------------------------------------------------------------------
_TABS_HARNESS = (
    DOM
    + r"""
const container = makeElement('div', 'tasksTabsContainer');
const indicator = makeElement('div', 'indicator');
const scroller = makeElement('div', 'tasksTabsScroll');
const gear = makeElement('button', 'settingsBtn');
container.children = [indicator, scroller, gear];
const document = documentStub;
document.createElement = (tag) => makeElement(tag);
document.getElementById = (id) => {
  if (id === 'tasksTabsContainer') return container;
  if (id === 'tasksTabsScroll') return scroller;
  throw new Error('unexpected id: ' + id);
};
document.querySelectorAll = (selector) => container.query(selector);
const logs = [];
let allTasks = [];
let activeTaskId = null;
let lastTasksHash = '';
let lastTaskIds = new Set();
let hasInitializedTaskIdTracking = false;
let serverUnreachableBeforeTracking = false;
let tabCountdownTimers = {};
let tabCountdownRemaining = {};
function clearInterval() {}
function log(message) { logs.push(String(message)); }
function schedulePersistUiState() {}
function notifyNewTasks() {}
function showTabs() {}
function hideTabs() {}
function pruneTaskLocalState() { return false; }
function updateTabCountdowns() {}
function stopTabCountdownOf() {}
const switchedTo = [];
function switchToTask(id) { switchedTo.push(id); }
function clampTabHeaderLabel(label) { return label; }

__FUNCTIONS__

const task = (id, status) => ({ task_id: id, status: status || 'pending' });
const tabsNow = () => scroller.children.filter(c => c.has('task-tab'));
const tabOf = (id) => tabsNow().find(tab => tab.dataset.taskId === id);
const snapshot = () => tabsNow().map(tab => ({
  task: tab.dataset.taskId,
  active: tab.classList.contains('active'),
  role: tab.getAttribute('role'),
  selected: tab.getAttribute('aria-selected'),
  tabindex: tab.getAttribute('tabindex'),
}));

(async () => {
__CASE__
})().catch(err => { console.error(err && err.stack ? err.stack : err); process.exit(1); });
"""
)

_TAB_FUNCTIONS = (
    "clearAllTabCountdowns",
    "getTaskIdString",
    "getOpenTaskId",
    "pickOpenTaskId",
    "reconcileActiveTaskId",
    "buildTaskTabsRenderState",
    "renderTaskTabs",
)
_NEW_TAB_HELPERS = ("paintTabActive", "focusedTaskTabId", "restoreTaskTabFocus")


def _tabs(case_js: str) -> Any:
    script = _TABS_HARNESS.replace(
        "__FUNCTIONS__", _functions(*_TAB_FUNCTIONS, optional=_NEW_TAB_HELPERS)
    ).replace("__CASE__", textwrap.indent(textwrap.dedent(case_js), "  "))
    return _run_node(script)


@needs_node
class TestTheTabsAreTabs:
    def test_every_tab_is_a_tab_and_exactly_one_is_selected_and_in_the_tab_order(
        self,
    ) -> None:
        got = _tabs(
            """
            allTasks = [task('task-1', 'active'), task('task-2'), task('task-3')];
            renderTaskTabs();
            process.stdout.write(JSON.stringify(snapshot()));
            """
        )
        assert got == [
            {
                "task": "task-1",
                "active": True,
                "role": "tab",
                "selected": "true",
                "tabindex": "0",
            },
            {
                "task": "task-2",
                "active": False,
                "role": "tab",
                "selected": "false",
                "tabindex": "-1",
            },
            {
                "task": "task-3",
                "active": False,
                "role": "tab",
                "selected": "false",
                "tabindex": "-1",
            },
        ]

    def test_the_look_and_the_attributes_never_disagree(self) -> None:
        got = _tabs(
            """
            allTasks = [task('task-1', 'active'), task('task-2'), task('task-3')];
            renderTaskTabs();
            const rows = [];
            for (const id of ['task-3', 'task-2', 'task-1', 'task-2']) {
              activeTaskId = id;
              renderTaskTabs();                      // the list is the same: the quick path
              rows.push(snapshot());
            }
            process.stdout.write(JSON.stringify(rows));
            """
        )
        for rows, expected in zip(
            got, ["task-3", "task-2", "task-1", "task-2"], strict=True
        ):
            for row in rows:
                is_it = row["task"] == expected
                assert row["active"] is is_it
                assert row["selected"] == ("true" if is_it else "false")
                assert row["tabindex"] == ("0" if is_it else "-1")
                assert row["role"] == "tab"

    def test_a_server_that_calls_another_task_active_does_not_select_a_second_tab(
        self,
    ) -> None:
        got = _tabs(
            """
            allTasks = [task('task-1', 'active'), task('task-2'), task('task-3')];
            renderTaskTabs();
            activeTaskId = 'task-3';     // the person went to task-3, the server has not caught up
            allTasks = [task('task-1', 'active'), task('task-2'), task('task-3'), task('task-4')];
            renderTaskTabs();            // the list changed: every tab is made again
            process.stdout.write(JSON.stringify(snapshot()));
            """
        )
        assert [row["task"] for row in got] == ["task-1", "task-2", "task-3", "task-4"]
        assert [row["active"] for row in got] == [False, False, True, False]
        assert [row["selected"] for row in got] == ["false", "false", "true", "false"]
        assert [row["tabindex"] for row in got] == ["-1", "-1", "0", "-1"]

    def test_a_rebuilt_list_keeps_the_marks(self) -> None:
        got = _tabs(
            """
            allTasks = [task('task-1', 'active'), task('task-2')];
            renderTaskTabs();
            activeTaskId = 'task-2';
            allTasks = [task('task-1', 'active'), task('task-2'), task('task-3')];
            renderTaskTabs();                         // the list changed: the tabs are made again
            process.stdout.write(JSON.stringify(snapshot()));
            """
        )
        assert [row["task"] for row in got] == ["task-1", "task-2", "task-3"]
        assert [row["selected"] for row in got] == ["false", "true", "false"]
        assert [row["tabindex"] for row in got] == ["-1", "0", "-1"]
        assert all(row["role"] == "tab" for row in got)


@needs_node
class TestAFocusedTabKeepsTheFocusWhenTheListIsRebuilt:
    def test_the_new_tab_of_the_same_task_gets_it(self) -> None:
        got = _tabs(
            """
            allTasks = [task('task-1', 'active'), task('task-2')];
            renderTaskTabs();
            tabOf('task-1').focus();
            focusLog.length = 0;
            allTasks = [task('task-1', 'active'), task('task-2'), task('task-3')];
            renderTaskTabs();
            process.stdout.write(JSON.stringify({
              focusLog,
              holder: document.activeElement && document.activeElement.dataset.taskId,
              isNewElement: document.activeElement === tabOf('task-1'),
            }));
            """
        )
        assert got["focusLog"] == [
            {"task": "task-1", "options": {"preventScroll": True}}
        ]
        assert got["holder"] == "task-1"
        assert got["isNewElement"] is True

    def test_nothing_is_focused_when_the_focus_was_somewhere_else(self) -> None:
        got = _tabs(
            """
            allTasks = [task('task-1', 'active'), task('task-2')];
            renderTaskTabs();
            gear.focus();
            focusLog.length = 0;
            allTasks = [task('task-1', 'active'), task('task-2'), task('task-3')];
            renderTaskTabs();
            process.stdout.write(JSON.stringify({ focusLog }));
            """
        )
        assert got["focusLog"] == []

    def test_nothing_is_focused_when_nothing_was(self) -> None:
        got = _tabs(
            """
            allTasks = [task('task-1', 'active'), task('task-2')];
            renderTaskTabs();
            allTasks = [task('task-1', 'active')];
            renderTaskTabs();
            process.stdout.write(JSON.stringify({ focusLog }));
            """
        )
        assert got["focusLog"] == []

    def test_a_task_that_left_takes_no_focus_with_it_to_another_tab(self) -> None:
        got = _tabs(
            """
            allTasks = [task('task-1', 'active'), task('task-2')];
            renderTaskTabs();
            tabOf('task-2').focus();
            focusLog.length = 0;
            allTasks = [task('task-1', 'active')];     // task-2 was answered
            renderTaskTabs();
            process.stdout.write(JSON.stringify({ focusLog }));
            """
        )
        assert got["focusLog"] == []


# ---------------------------------------------------------------------------
# Switching: the marks follow the task, also when the switch is undone
# ---------------------------------------------------------------------------
_SWITCH_HARNESS = (
    DOM
    + r"""
const container = makeElement('div', 'tasksTabsContainer');
const document = documentStub;
document.querySelectorAll = (selector) => container.query(selector);
const SERVER_URL = 'http://server';
let activeTaskId = 'task-1';
let currentConfig = { task_id: 'task-1' };
let panelSwitchSeq = 0;
let panelSwitchUnanswered = 0;
const toasts = [];
const infos = [];
const vscode = { postMessage(message) { infos.push(message); } };
function saveLocalStateForTask() {}
function restoreLocalStateForTask() {}
function showToast(message, options) { toasts.push({ message, kind: options && options.kind }); }
function t(key) { return key; }
function log() {}
function logError() {}
function requestImmediateRefresh() {}
const fetchLog = [];
let fetchPlan = { ok: true };
function fetch(url) {
  fetchLog.push(url);
  if (fetchPlan.throws) return Promise.reject(new Error(fetchPlan.throws));
  return Promise.resolve({ ok: fetchPlan.ok, status: fetchPlan.ok ? 200 : 500 });
}

['task-1', 'task-2', 'task-3'].forEach((id, index) => {
  const tab = makeElement('div');
  tab.className = 'task-tab';
  tab.dataset.taskId = id;
  tab.setAttribute('role', 'tab');
  const dot = makeElement('div');
  dot.className = 'task-tab-status';
  dot.classList.add(index === 0 ? 'active' : 'pending');
  tab.appendChild(dot);
  tab.classList.toggle('active', index === 0);
  tab.setAttribute('aria-selected', index === 0 ? 'true' : 'false');
  tab.setAttribute('tabindex', index === 0 ? '0' : '-1');
  container.appendChild(tab);
});

__FUNCTIONS__

const marks = () => container.children.map(tab => ({
  task: tab.dataset.taskId,
  active: tab.classList.contains('active'),
  selected: tab.getAttribute('aria-selected'),
  tabindex: tab.getAttribute('tabindex'),
}));

(async () => {
__CASE__
})().catch(err => { console.error(err && err.stack ? err.stack : err); process.exit(1); });
"""
)


def _switch(case_js: str) -> Any:
    script = _SWITCH_HARNESS.replace(
        "__FUNCTIONS__", _functions("switchToTask", optional=("paintTabActive",))
    ).replace("__CASE__", textwrap.indent(textwrap.dedent(case_js), "  "))
    return _run_node(script)


def _expect_selected(rows: list[dict[str, Any]], task: str) -> None:
    for row in rows:
        is_it = row["task"] == task
        assert row["active"] is is_it, rows
        assert row["selected"] == ("true" if is_it else "false"), rows
        assert row["tabindex"] == ("0" if is_it else "-1"), rows


@needs_node
class TestSwitchingMovesTheMarks:
    def test_a_switch_that_is_accepted(self) -> None:
        got = _switch(
            """
            await switchToTask('task-3');
            process.stdout.write(JSON.stringify({ marks: marks(), fetchLog }));
            """
        )
        _expect_selected(got["marks"], "task-3")
        assert got["fetchLog"] == ["http://server/api/tasks/task-3/activate"]

    def test_the_marks_move_at_once_before_the_server_has_answered(self) -> None:
        got = _switch(
            """
            const pending = switchToTask('task-2');
            const during = marks();
            await pending;
            process.stdout.write(JSON.stringify({ during, after: marks() }));
            """
        )
        _expect_selected(got["during"], "task-2")
        _expect_selected(got["after"], "task-2")

    def test_a_switch_the_server_refuses_puts_the_marks_back(self) -> None:
        got = _switch(
            """
            fetchPlan = { ok: false };
            await switchToTask('task-3');
            process.stdout.write(JSON.stringify({ marks: marks(), toasts, infos }));
            """
        )
        _expect_selected(got["marks"], "task-1")

    def test_a_switch_that_cannot_reach_the_server_puts_the_marks_back(self) -> None:
        got = _switch(
            """
            fetchPlan = { throws: 'connection refused' };
            await switchToTask('task-3');
            process.stdout.write(JSON.stringify({ marks: marks() }));
            """
        )
        _expect_selected(got["marks"], "task-1")

    def test_a_task_that_is_already_selected_changes_nothing(self) -> None:
        got = _switch(
            """
            await switchToTask('task-1');
            process.stdout.write(JSON.stringify({ marks: marks(), fetchLog }));
            """
        )
        _expect_selected(got["marks"], "task-1")
        assert got["fetchLog"] == []


# ---------------------------------------------------------------------------
# The markup
# ---------------------------------------------------------------------------
class TestTheStripIsATablist:
    def test_the_scroller_that_holds_only_the_tabs_is_the_tablist(self) -> None:
        template = PANEL_TS.read_text(encoding="utf-8")
        assert template.count('id="tasksTabsScroll" role="tablist"') == 1
        assert template.count('role="tablist"') == 1

    def test_the_tabs_go_into_that_scroller(self) -> None:
        source = PANEL_JS.read_text(encoding="utf-8")
        assert "document.getElementById('tasksTabsScroll')" in source
        body = _extract_function(source, "renderTaskTabs")
        assert "tabsScroll.appendChild(tab)" in body

    def test_the_tab_is_made_a_tab_where_it_is_made(self) -> None:
        body = _extract_function(PANEL_JS.read_text(encoding="utf-8"), "renderTaskTabs")
        assert body.count("tab.setAttribute('role', 'tab')") == 1
        assert body.count("paintTabActive(tab, ") == 2  # the new tab, the quick path


# ---------------------------------------------------------------------------
# The remove button
# ---------------------------------------------------------------------------
_REMOVE_HARNESS = (
    DOM
    + r"""
const locale = JSON.parse(require('fs').readFileSync(__LOCALE__, 'utf8'));
const asked = [];
function t(key) {
  asked.push(key);
  return key.split('.').reduce((node, part) => (node && typeof node === 'object' ? node[part] : undefined), locale) || key;
}
const strip = makeElement('div', 'uploadedImages');
const document = documentStub;
document.createElement = (tag) => makeElement(tag);
document.getElementById = (id) => (id === 'uploadedImages' ? strip : null);
let uploadedImages = [
  { name: 'a.png', data: 'data:image/png;base64,AAAA' },
  { name: '', data: 'data:image/png;base64,BBBB' },
  { data: 'data:image/png;base64,CCCC' },
];
const removed = [];
function closeImageViewerIfAttachmentGone() {}
function makeImageZoomable() {}
function removeImage(index) { removed.push(index); }

__FUNCTIONS__

(async () => {
__CASE__
})().catch(err => { console.error(err && err.stack ? err.stack : err); process.exit(1); });
"""
)


def _remove(case_js: str, language: str = "en") -> Any:
    script = (
        _REMOVE_HARNESS.replace(
            "__LOCALE__", json.dumps(str(PANEL_LOCALES / f"{language}.json"))
        )
        .replace("__FUNCTIONS__", _functions("renderUploadedImages"))
        .replace("__CASE__", textwrap.indent(textwrap.dedent(case_js), "  "))
    )
    return _run_node(script)


@needs_node
class TestTheRemoveButtonHasAName:
    @pytest.mark.parametrize(
        ("language", "words"),
        [("en", "Remove image"), ("zh-CN", "删除图片"), ("zh-TW", "刪除圖片")],
    )
    def test_every_button_is_named_and_has_a_tooltip(
        self, language: str, words: str
    ) -> None:
        got = _remove(
            """
            renderUploadedImages();
            const buttons = [];
            strip.children.forEach(preview => preview.children.forEach(child => {
              if (child.tagName === 'BUTTON') buttons.push({
                text: child.textContent,
                title: child.title,
                label: child.getAttribute('aria-label'),
                titleKey: child.getAttribute('data-i18n-title'),
                labelKey: child.getAttribute('data-i18n-aria-label'),
              });
            }));
            process.stdout.write(JSON.stringify(buttons));
            """,
            language,
        )
        assert len(got) == 3
        for button in got:
            assert button["text"] == "×"
            assert button["label"] == words
            assert button["title"] == words
            assert button["titleKey"] == "ui.image.remove"
            assert button["labelKey"] == "ui.image.remove"

    def test_the_button_still_removes_its_own_picture(self) -> None:
        got = _remove(
            """
            renderUploadedImages();
            const buttons = [];
            strip.children.forEach(preview => preview.children.forEach(child => {
              if (child.tagName === 'BUTTON') buttons.push(child);
            }));
            buttons[1].listeners.click[0]();
            buttons[2].listeners.click[0]();
            process.stdout.write(JSON.stringify({ removed }));
            """
        )
        assert got["removed"] == [1, 2]

    def test_the_words_are_asked_for_under_the_one_new_key(self) -> None:
        got = _remove(
            """
            renderUploadedImages();
            process.stdout.write(JSON.stringify({ asked }));
            """
        )
        assert got["asked"] == ["ui.image.remove"] * 3


@needs_node
class TestTheLanguageSwitchRetranslatesIt:
    """``translateDOM`` of the real ``i18n.js`` finds the button by the two ``data-i18n-*`` attributes."""

    def test_after_the_switch_the_tooltip_and_the_name_follow_the_language(
        self,
    ) -> None:
        script = (
            DOM
            + r"""
const fs = require('fs');
const vm = require('vm');
const sandbox = { console, Intl, Map, Set, String, Number, Object, Array, JSON, Math, Date, RegExp };
vm.createContext(sandbox);
vm.runInContext(fs.readFileSync(__I18N__, 'utf8'), sandbox, { filename: 'i18n.js' });
const api = sandbox.AIIA_I18N;
api.registerLocale('en', JSON.parse(fs.readFileSync(__EN__, 'utf8')));
api.registerLocale('zh-CN', JSON.parse(fs.readFileSync(__ZH__, 'utf8')));
api.setLang('en');
const t = (key) => api.t(key);

const strip = makeElement('div', 'uploadedImages');
const document = documentStub;
document.createElement = (tag) => makeElement(tag);
document.getElementById = (id) => (id === 'uploadedImages' ? strip : null);
// What the panel asks of the document when the language changes: the elements that carry a data-i18n-*
// attribute, found below the root.
const withAttribute = (root, attribute) => {
  const found = [];
  const walk = node => node.children.forEach(child => {
    if (child.getAttribute(attribute) !== null) found.push(child);
    walk(child);
  });
  walk(root);
  return found;
};
const root = {
  querySelectorAll(selector) {
    const match = /^\[(.+)\]$/.exec(selector);
    return match ? withAttribute(strip, match[1]) : [];
  },
};
let uploadedImages = [{ name: 'a.png', data: 'data:image/png;base64,AAAA' }];
function closeImageViewerIfAttachmentGone() {}
function makeImageZoomable() {}
function removeImage() {}

__FUNCTIONS__

renderUploadedImages();
const button = strip.children[0].children.find(child => child.tagName === 'BUTTON');
const before = { title: button.title, label: button.getAttribute('aria-label') };
api.setLang('zh-CN');
api.translateDOM(root);
const after = { title: button.title, label: button.getAttribute('aria-label') };
process.stdout.write(JSON.stringify({ before, after }));
"""
        )
        script = (
            script.replace("__I18N__", json.dumps(str(PANEL_I18N_JS)))
            .replace("__EN__", json.dumps(str(PANEL_LOCALES / "en.json")))
            .replace("__ZH__", json.dumps(str(PANEL_LOCALES / "zh-CN.json")))
            .replace("__FUNCTIONS__", _functions("renderUploadedImages"))
        )
        got = _run_node(script)
        assert got["before"] == {"title": "Remove image", "label": "Remove image"}
        assert got["after"] == {"title": "删除图片", "label": "删除图片"}


# ---------------------------------------------------------------------------
# The words
# ---------------------------------------------------------------------------
def _lookup(tree: dict[str, Any], dotted: str) -> Any:
    node: Any = tree
    for part in dotted.split("."):
        node = node[part]
    return node


class TestTheWords:
    @pytest.mark.parametrize("language", ["en", "zh-CN", "zh-TW"])
    def test_the_panel_says_what_the_page_says(self, language: str) -> None:
        panel = json.loads((PANEL_LOCALES / f"{language}.json").read_text("utf-8"))
        page = json.loads((WEB_LOCALES / f"{language}.json").read_text("utf-8"))
        text = _lookup(panel, "ui.image.remove")
        assert text
        assert text == _lookup(page, "page.removeImage")

    def test_the_generated_key_type_lists_it(self) -> None:
        source = KEY_TYPE.read_text(encoding="utf-8")
        assert source.count('"ui.image.remove"') == 2  # the union and the list

    def test_the_pseudo_locale_has_it(self) -> None:
        pseudo = json.loads(
            (PANEL_LOCALES / "_pseudo" / "pseudo.json").read_text(encoding="utf-8")
        )
        assert _lookup(pseudo, "ui.image.remove")

    def test_the_panel_asks_for_it_where_it_makes_the_button(self) -> None:
        body = _extract_function(
            PANEL_JS.read_text(encoding="utf-8"), "renderUploadedImages"
        )
        assert body.count("t('ui.image.remove')") == 1
        assert "removeBtn.setAttribute('aria-label', removeLabel)" in body
        assert "removeBtn.title = removeLabel" in body
