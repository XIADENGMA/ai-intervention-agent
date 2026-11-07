"""R1028: a tab can be taken off the bar whatever characters its task id holds.

When a task leaves the list while other tabs stay, ``renderTaskTabs`` finds the tab
that has to go with ``tabsContainer.querySelector('[data-task-id="<id>"]')``. The id
went into the selector as it was. An id is whatever the caller of ``POST /api/tasks``
chose (R1006 refuses only what a URL cannot carry, and its own test accepts an id with a
backslash), so it can hold a double quote or a backslash:

* with a quote the selector is not a selector, ``querySelector`` throws a ``SyntaxError``,
  and the throw happened *before* the bar was updated and before the next task's details
  were asked for. The tab stayed, the list the page had just taken over said it was gone,
  so every later list threw at the same line: the page stopped following the queue until
  it was reloaded;
* with a backslash the selector is valid but names another id (``\\b`` is an escape for a
  vertical tab), so no tab was found, nothing was marked as leaving and the tab stayed as a
  ghost for good.

(The ids the MCP server makes are cleaned since R780, so for them nothing changes; ids made
by an older version, and every id a client sends to the route, are the ones at risk.)

The id is now escaped for a quoted attribute value (``CSS.escape``, and a hex-escape
fallback that does the same for the characters that matter inside a quoted value).

These tests run the real ``multi_task.js`` in Node. The browser surface is faked, but
the fake bar parses the selector the way a browser does (a quoted string ends at the
first quote that is not escaped, a raw line break is an error), so a selector a browser
would refuse is refused here too; a control proves the fake is not lenient.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path
from typing import Any

from tests.test_multi_task_active_task_reconcile_r452 import (
    MULTI_TASK_JS,
    REPO_ROOT,
    _multi_task_harness,
    _node_available,
    _run_node,
)
from tests.test_task_ids_the_pages_can_address_r1006 import ACCEPTED

# Ids a tab can carry: a plain one, then the characters that mean something inside a
# quoted attribute value (the quote and the backslash), one that starts with a digit,
# a bracket, an apostrophe, a line break (a raw one is an error in a CSS string), and
# an id shaped like the ones older versions made (a folder name with a quote in it, then
# the UUID).
ODD_IDS = [
    "plain-id",
    'say "hi"',
    "back\\slash",
    "7-digit-first",
    "a]b",
    "it's",
    "line\nbreak",
    'project"-0f3c2a7e-0000-4000-8000-000000000000',
]

_BROWSER = r"""
        // CSS.escape as the CSSOM specification writes it.
        function cssEscape(value) {
          const string = String(value);
          const length = string.length;
          const first = string.charCodeAt(0);
          let result = '';
          if (length === 1 && first === 0x2d) return '\\' + string;
          for (let index = 0; index < length; index += 1) {
            const unit = string.charCodeAt(index);
            if (unit === 0) { result += '\uFFFD'; continue; }
            if (
              (unit >= 0x01 && unit <= 0x1f) || unit === 0x7f ||
              (index === 0 && unit >= 0x30 && unit <= 0x39) ||
              (index === 1 && unit >= 0x30 && unit <= 0x39 && first === 0x2d)
            ) {
              result += '\\' + unit.toString(16) + ' ';
              continue;
            }
            if (
              unit >= 0x80 || unit === 0x2d || unit === 0x5f ||
              (unit >= 0x30 && unit <= 0x39) ||
              (unit >= 0x41 && unit <= 0x5a) ||
              (unit >= 0x61 && unit <= 0x7a)
            ) {
              result += string.charAt(index);
              continue;
            }
            result += '\\' + string.charAt(index);
          }
          return result;
        }

        // The string token of a selector: [value, index after the closing quote]. A raw
        // line break or a missing closing quote is an error, as in a browser.
        function readCssString(selector, open) {
          const quote = selector[open];
          let index = open + 1;
          let value = '';
          for (;;) {
            if (index >= selector.length) throw new SyntaxError('unterminated string');
            const ch = selector[index];
            if (ch === quote) return [value, index + 1];
            if (ch === '\n' || ch === '\r' || ch === '\f') {
              throw new SyntaxError('line break in a string');
            }
            if (ch !== '\\') { value += ch; index += 1; continue; }
            index += 1;
            if (index >= selector.length) throw new SyntaxError('dangling escape');
            const hex = /^[0-9a-fA-F]{1,6}/.exec(selector.slice(index));
            if (hex) {
              value += String.fromCodePoint(parseInt(hex[0], 16) || 0xfffd);
              index += hex[0].length;
              if (selector.startsWith('\r\n', index)) index += 2;
              else if (/[ \t\n\r\f]/.test(selector[index] || '')) index += 1;
              continue;
            }
            if (selector[index] === '\n') { index += 1; continue; }
            value += selector[index];
            index += 1;
          }
        }

        function makeTab(taskId) {
          const classes = new Set();
          return {
            dataset: { taskId },
            classes,
            parentNode: { nodeType: 1 },
            classList: {
              add(name) { classes.add(name); },
              remove(name) { classes.delete(name); },
              toggle(name, force) { if (force) classes.add(name); else classes.delete(name); },
              contains(name) { return classes.has(name); },
            },
            addEventListener() {},
            setAttribute() {},
            remove() { this.parentNode = null; },
          };
        }

        function makeBar(taskIds) {
          const tabs = taskIds.map(makeTab);
          const queries = [];
          return {
            tabs,
            queries,
            innerHTML: '',
            scrollLeft: 0,
            clientWidth: 100,
            scrollWidth: 100,
            addEventListener() {},
            appendChild(tab) { tabs.push(tab); },
            querySelectorAll(selector) {
              if (selector !== '.task-tab:not(.task-tab-exit)') {
                throw new Error('unexpected selector: ' + selector);
              }
              return tabs.filter((tab) => tab.parentNode && !tab.classes.has('task-tab-exit'));
            },
            querySelector(selector) {
              queries.push(selector);
              const open = '[data-task-id='.length;
              if (!selector.startsWith('[data-task-id=') || selector[open] !== '"') {
                throw new Error('unexpected selector: ' + selector);
              }
              const [value, end] = readCssString(selector, open);
              if (selector.slice(end) !== ']') {
                throw new SyntaxError("'" + selector + "' is not a valid selector");
              }
              return tabs.find((tab) => tab.parentNode && tab.dataset.taskId === value) || null;
            },
          };
        }

        const openTask = (id, status = 'pending') => ({
          task_id: id,
          status,
          prompt: 'prompt ' + id,
          auto_resubmit_timeout: 0,
        });

        function install(bar, withCssEscape) {
          if (withCssEscape) globalThis.CSS = { escape: cssEscape };
          else delete globalThis.CSS;
          const container = { classList: { add() {}, remove() {} }, dataset: {} };
          document.getElementById = (id) =>
            id === 'task-tabs' ? bar : id === 'task-tabs-container' ? container : null;
        }

        function attempt(fn) {
          try { fn(); return null; } catch (error) { return error.name + ': ' + error.message; }
        }
"""


def _run(case_js: str) -> Any:
    return json.loads(_run_node(_multi_task_harness(_BROWSER + case_js)))


def _source() -> str:
    return MULTI_TASK_JS.read_text(encoding="utf-8")


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheTabLeavesWhateverItsIdHolds(unittest.TestCase):
    def _leave_all(
        self, with_css_escape: bool, ids: list[str] | None = None
    ) -> list[dict[str, Any]]:
        result = _run(
            f"""
            const results = [];
            for (const taskId of {json.dumps(ODD_IDS if ids is None else ids)}) {{
              const bar = makeBar([taskId, 'keep']);
              install(bar, {json.dumps(with_css_escape)});
              currentTasks = [openTask('keep')];
              window.currentTasks = currentTasks;
              activeTaskId = 'keep';
              window.activeTaskId = 'keep';
              const error = attempt(() => renderTaskTabs());
              results.push({{
                taskId,
                error,
                leaving: [...bar.tabs[0].classes],
                staying: [...bar.tabs[1].classes].sort(),
                queries: bar.queries,
              }});
            }}
            process.stdout.write(JSON.stringify({{ results }}));
            """
        )
        return result["results"]

    def test_the_tab_goes_when_the_browser_has_css_escape(self) -> None:
        for entry in self._leave_all(with_css_escape=True):
            with self.subTest(task_id=entry["taskId"]):
                assert entry["error"] is None, entry
                assert entry["leaving"] == ["task-tab-exit"], entry
                assert entry["staying"] == ["active"], entry
                assert len(entry["queries"]) == 1, entry

    def test_the_tab_goes_when_the_browser_lacks_css_escape(self) -> None:
        # The fallback escapes what matters inside a quoted value; the selector it makes
        # has to read back, through the parser of the fake, as the very id.
        for entry in self._leave_all(with_css_escape=False):
            with self.subTest(task_id=entry["taskId"]):
                assert entry["error"] is None, entry
                assert entry["leaving"] == ["task-tab-exit"], entry
                assert entry["staying"] == ["active"], entry

    def test_every_id_the_create_route_accepts_can_leave_the_bar(self) -> None:
        # The contract of R1006: a task the route takes is one the page can address. It is
        # read from that test's own list, so an id added there is checked here at once.
        accepted = list(ACCEPTED.values())
        assert "a\\b" in accepted  # the backslash: the id that left a ghost tab
        for with_css_escape in (True, False):
            for entry in self._leave_all(with_css_escape, accepted):
                with self.subTest(task_id=entry["taskId"], css_escape=with_css_escape):
                    assert entry["error"] is None, entry
                    assert entry["leaving"] == ["task-tab-exit"], entry
                    assert entry["staying"] == ["active"], entry

    def test_a_plain_id_is_asked_for_by_its_own_name(self) -> None:
        for with_css_escape in (True, False):
            with self.subTest(with_css_escape=with_css_escape):
                entry = self._leave_all(with_css_escape)[0]
                assert entry["taskId"] == "plain-id"
                assert entry["queries"] == ['[data-task-id="plain-id"]'], entry

    def test_only_the_leaving_tab_is_touched(self) -> None:
        result = _run(
            """
            const bar = makeBar(['say "hi"', 'keep', 'other']);
            install(bar, true);
            currentTasks = [openTask('keep'), openTask('other')];
            window.currentTasks = currentTasks;
            activeTaskId = 'keep';
            window.activeTaskId = 'keep';
            const error = attempt(() => renderTaskTabs());
            process.stdout.write(JSON.stringify({
              error,
              classes: bar.tabs.map((tab) => [...tab.classes].sort()),
            }));
            """
        )
        assert result == {
            "error": None,
            "classes": [["task-tab-exit"], ["active"], []],
        }


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestThePageGoesOnWhenSuchATaskIsGone(unittest.TestCase):
    def test_the_next_task_is_loaded_and_the_bar_is_up_to_date(self) -> None:
        # Before: renderTaskTabs threw inside updateTasksList, so the details of the task
        # that became active were never asked for, and the stale tab stayed for good.
        for with_css_escape in (True, False):
            with self.subTest(with_css_escape=with_css_escape):
                result = _run(
                    f"""
                    const bar = makeBar(['say "hi"', 'keep']);
                    install(bar, {json.dumps(with_css_escape)});
                    currentTasks = [openTask('say "hi"', 'active'), openTask('keep')];
                    window.currentTasks = currentTasks;
                    setActiveTaskId('say "hi"');
                    const error = attempt(() =>
                      updateTasksList([openTask('keep', 'active')])
                    );
                    process.stdout.write(JSON.stringify({{
                      error,
                      activeTaskId,
                      loadRequests: window.__loadRequests,
                      leaving: [...bar.tabs[0].classes],
                    }}));
                    """
                )
                assert result == {
                    "error": None,
                    "activeTaskId": "keep",
                    "loadRequests": ["/api/tasks/keep"],
                    "leaving": ["task-tab-exit"],
                }, result

    def test_a_list_that_comes_again_does_not_throw_again(self) -> None:
        result = _run(
            """
            const bar = makeBar(['say "hi"', 'keep']);
            install(bar, true);
            currentTasks = [openTask('say "hi"', 'active'), openTask('keep')];
            window.currentTasks = currentTasks;
            setActiveTaskId('say "hi"');
            const errors = [];
            for (let round = 0; round < 3; round += 1) {
              errors.push(attempt(() => updateTasksList([openTask('keep', 'active')])));
            }
            process.stdout.write(JSON.stringify({ errors }));
            """
        )
        assert result == {"errors": [None, None, None]}


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheFakeBarIsNotLenient(unittest.TestCase):
    """The control: the selector parser of the fake refuses what a browser refuses."""

    def test_a_bare_quote_is_refused_and_an_escaped_one_is_found(self) -> None:
        result = _run(
            r"""
            const bar = makeBar(['say "hi"']);
            const bare = attempt(() => bar.querySelector('[data-task-id="say "hi""]'));
            const escaped = bar.querySelector('[data-task-id="say \\"hi\\""]');
            const hex = bar.querySelector('[data-task-id="say \\22 hi\\22 "]');
            const lineBreak = attempt(() => bar.querySelector('[data-task-id="a\nb"]'));
            const plainEscape = attempt(() => bar.querySelector('[data-task-id="a\\q"]'));
            process.stdout.write(JSON.stringify({
              bare,
              escapedFound: escaped === bar.tabs[0],
              hexFound: hex === bar.tabs[0],
              lineBreak,
              plainEscape,
            }));
            """
        )
        bare = result["bare"]
        assert isinstance(bare, str) and bare.startswith("SyntaxError"), result
        assert result["escapedFound"] is True, result
        assert result["hexFound"] is True, result
        line_break = result["lineBreak"]
        assert isinstance(line_break, str) and line_break.startswith("SyntaxError"), (
            result
        )
        assert result["plainEscape"] is None, (
            result
        )  # `\q` is a valid escape: a letter q

    def test_the_css_escape_of_the_fake_matches_the_specification(self) -> None:
        result = _run(
            r"""
            process.stdout.write(JSON.stringify({
              quote: cssEscape('say "hi"'),
              backslash: cssEscape('a\\b'),
              digit: cssEscape('7x'),
              dash: cssEscape('-'),
              plain: cssEscape('plain-id_1'),
              lineBreak: cssEscape('a\nb'),
            }));
            """
        )
        assert result == {
            "quote": 'say\\ \\"hi\\"',
            "backslash": "a\\\\b",
            "digit": "\\37 x",
            "dash": "\\-",
            "plain": "plain-id_1",
            "lineBreak": "a\\a b",
        }


@unittest.skipUnless(_node_available(), "node runtime unavailable")
class TestTheEscapeHelper(unittest.TestCase):
    def test_what_the_fallback_writes_reads_back_as_the_same_id(self) -> None:
        result = _run(
            f"""
            delete globalThis.CSS;
            const back = {json.dumps(ODD_IDS)}.map((id) => {{
              const selector = '[data-task-id="' + _cssEscape(id) + '"]';
              const [value, end] = readCssString(selector, '[data-task-id='.length);
              return [value === id, selector.slice(end) === ']'];
            }});
            process.stdout.write(JSON.stringify({{ back }}));
            """
        )
        assert result == {"back": [[True, True]] * len(ODD_IDS)}

    def test_the_fallback_writes_the_escapes_a_quoted_value_needs(self) -> None:
        result = _run(
            r"""
            delete globalThis.CSS;
            process.stdout.write(JSON.stringify({
              plain: _cssEscape('plain-id_1'),
              quote: _cssEscape('say "hi"'),
              backslash: _cssEscape('a\\b'),
              lineBreak: _cssEscape('a\nb'),
              carriageReturn: _cssEscape('a\rb'),
              formFeed: _cssEscape('a\fb'),
              apostrophe: _cssEscape("it's"),
              bracket: _cssEscape('a]b'),
            }));
            """
        )
        assert result == {
            "plain": "plain-id_1",
            "quote": 'say \\"hi\\"',
            "backslash": "a\\\\b",
            "lineBreak": "a\\a b",
            "carriageReturn": "a\\d b",
            "formFeed": "a\\c b",
            "apostrophe": "it's",
            "bracket": "a]b",
        }

    def test_css_escape_is_used_when_it_exists(self) -> None:
        result = _run(
            """
            const asked = [];
            globalThis.CSS = { escape(value) { asked.push(value); return 'ESC(' + value + ')'; } };
            process.stdout.write(JSON.stringify({
              escaped: _cssEscape('a"b'),
              notAString: _cssEscape(undefined),
              asked,
            }));
            """
        )
        assert result == {
            "escaped": 'ESC(a"b)',
            "notAString": "ESC(undefined)",
            "asked": ['a"b', "undefined"],
        }

    def test_a_css_object_without_escape_falls_back(self) -> None:
        result = _run(
            """
            globalThis.CSS = {};
            process.stdout.write(JSON.stringify({ escaped: _cssEscape('a"b') }));
            """
        )
        assert result == {"escaped": 'a\\"b'}

    def test_a_value_that_is_not_a_string_is_written_as_its_text(self) -> None:
        # A tab without a task id has `undefined` in the list of ids that leave.
        result = _run(
            """
            const written = {};
            delete globalThis.CSS;
            written.fallback = [_cssEscape(undefined), _cssEscape(7), _cssEscape(null)];
            globalThis.CSS = { escape: cssEscape };
            written.native = [_cssEscape(undefined), _cssEscape(7), _cssEscape(null)];
            process.stdout.write(JSON.stringify(written));
            """
        )
        assert result == {
            "fallback": ["undefined", "7", "null"],
            "native": ["undefined", "\\37 ", "null"],
        }


def _first_argument(text: str, start: int) -> str:
    """The raw text of the first argument of the call whose ``(`` ends at ``start``."""
    depth = 0
    index = start
    length = len(text)
    out: list[str] = []
    while index < length:
        char = text[index]
        if char in "'\"":
            end = index + 1
            while end < length and text[end] != char:
                end += 2 if text[end] == "\\" else 1
            out.append(text[index : end + 1])
            index = end + 1
            continue
        if char == "`":
            end = index + 1
            braces = 0
            while end < length:
                if text[end] == "\\":
                    end += 2
                    continue
                if text.startswith("${", end):
                    braces += 1
                    end += 2
                    continue
                if text[end] == "}" and braces:
                    braces -= 1
                elif text[end] == "`" and not braces:
                    break
                end += 1
            out.append(text[index : end + 1])
            index = end + 1
            continue
        if char in "([{":
            depth += 1
        elif char in ")]}":
            if depth == 0:
                break
            depth -= 1
        elif char == "," and depth == 0:
            break
        out.append(char)
        index += 1
    return "".join(out)


def _is_built_at_run_time(argument: str) -> bool:
    """A selector put together from pieces: a template with ``${}`` or a ``+``."""
    if "${" in argument:
        return True
    blanked = re.sub(r"""(['"`])(?:(?!\1)[^\\]|\\.)*\1""", "S", argument)
    return "+" in blanked


class TestNoSelectorIsBuiltFromAnUnescapedId(unittest.TestCase):
    """Every first-party script that puts a variable into a selector escapes it."""

    VENDOR = {"marked.js", "prism.js", "tex-mml-chtml.js", "lottie.min.js"}
    # The pieces of these are constants, not ids: the data attribute i18n binds.
    CONSTANT_PIECES = ("binding.dataAttr",)

    def _scripts(self) -> list[Path]:
        paths = [
            *sorted((REPO_ROOT / "src/ai_intervention_agent/static/js").glob("*.js")),
            *sorted((REPO_ROOT / "packages/vscode").glob("*.js")),
        ]
        return [
            path
            for path in paths
            if not path.name.endswith(".min.js") and path.name not in self.VENDOR
        ]

    def _built_selectors(self) -> list[tuple[str, int, str]]:
        found: list[tuple[str, int, str]] = []
        for path in self._scripts():
            text = path.read_text(encoding="utf-8")
            for match in re.finditer(r"\bquerySelector(?:All)?\(", text):
                argument = _first_argument(text, match.end()).strip()
                if _is_built_at_run_time(argument):
                    line = text.count("\n", 0, match.start()) + 1
                    found.append((str(path.relative_to(REPO_ROOT)), line, argument))
        return found

    def test_every_variable_in_a_selector_is_escaped_or_a_constant(self) -> None:
        offenders = [
            f"{path}:{line}: {argument}"
            for path, line, argument in self._built_selectors()
            if "CSS.escape(" not in argument
            and "_cssEscape(" not in argument
            and not any(piece in argument for piece in self.CONSTANT_PIECES)
        ]
        assert not offenders, "\n".join(offenders)

    def test_the_scan_sees_the_selectors_it_is_about(self) -> None:
        # The control: the scan finds the selectors built at run time that exist today
        # (the two of multi_task.js, the data-attribute binding of the two i18n scripts),
        # so a scan that stopped matching anything cannot pass for a clean tree.
        found = self._built_selectors()
        files = {path.rsplit("/", 1)[-1] for path, _, _ in found}
        assert {"multi_task.js", "i18n.js"} <= files, files
        assert len(found) >= 4, found

    def test_the_scan_calls_an_unescaped_template_a_built_selector(self) -> None:
        assert _is_built_at_run_time('`[data-task-id="${id}"]`')
        assert _is_built_at_run_time("'[' + name + ']'")
        assert not _is_built_at_run_time("'.task-tab:not(.task-tab-exit)'")
        assert not _is_built_at_run_time("`.static-selector`")
        assert not _is_built_at_run_time("ROOT_SELECTOR")


class TestTheRemovalLoopEscapesTheId(unittest.TestCase):
    def test_render_task_tabs_escapes_the_id_it_puts_in_the_selector(self) -> None:
        source = _source()
        start = source.index("function renderTaskTabs(")
        body = source[start : source.index("\nfunction _updateTabsOverflowHint", start)]
        assert re.search(
            r"tabsContainer\.querySelector\(\s*`\[data-task-id=\"\$\{_cssEscape\(id\)\}\"\]`",
            body,
        ), body[:600]
