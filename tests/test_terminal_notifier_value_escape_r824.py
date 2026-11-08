"""R824: a request whose first words start with ``-``, ``[``, ``(`` ... no longer reaches the desktop 2.5 s late.

The VS Code extension raises its macOS banner with the ``terminal-notifier`` 2.0.0 binary
it bundles (``packages/vscode/vendor``), passing the text as ``-title`` and ``-message``
arguments. The banner for a new request carries a summary of the request: the first 120
characters of what the AI asked. The binary does not take those values as they are: it
hands them to ``NSUserDefaults``' command-line argument parser. Measured on the bundled
binary, with every printable ASCII character as the first character of the value (four
shapes each, 404 texts):

* a value that starts with ``[``, ``(``, ``{``, ``<``, ``"`` or ``-`` is read as "no
  value". For ``-message`` the binary then waits for one on its standard input, and
  ``execFile`` gives it a pipe that never closes: the process hangs until the provider's
  2.5 s timeout kills it, and the AppleScript fallback shows the banner 2.5 s late, by
  another notification path and with another sound. With the pipe closed or ``/dev/null``
  the same text arrives at once as a banner with an empty body, which is what a quick probe
  from a shell shows. ``- item one``, ``[x] done``, ``(1) first``, ``"quoted" ...`` are all
  ordinary ways for a question to start;
* a ``-title`` read as "no title" becomes the binary's default, ``Terminal``;
* a value that is nothing but a property list (``()``, ``{}``, ``(x)``, ``{a = b;}``)
  hangs the process whatever its stdin is;
* a value that starts with a backslash loses it (``\\path`` arrives as ``path``): the
  binary treats the first backslash as an escape character and removes it.

The other 380 texts arrive intact, and so does every one when a backslash is put in front
of the value: the parser sees a backslash first and stops treating the value as a property
list, and the binary removes exactly that backslash. ``escapeTerminalNotifierValue`` does
that for the title and the message; nothing else (``-sound``, ``-activate``,
``-execute``) is passed through it.

Two kinds of test below:

* the source of the provider is read and checked for the one rule that matters (every
  ``-title`` / ``-message`` value goes through the helper, the helper is exported, no raw
  value is left anywhere);
* the TypeScript of the provider is run in Node, its types stripped by Node itself
  (``module.stripTypeScriptTypes``, so no ``node_modules`` is needed), with a fake
  ``vscode``, a fake ``child_process.execFile`` and ``process.platform`` set to ``darwin``,
  so the arguments the provider really builds can be read on any machine. These skip when
  ``node`` is missing or older than 22.13 (no ``stripTypeScriptTypes``); they used to skip
  on every tree installed from the lock, which holds the native TypeScript 7 that has no
  ``lib/typescript.js`` to transpile with. The host tests in
  ``packages/vscode/test/notification-providers.test.js`` check the same on a real macOS
  host and, when asked to (``AIIA_REAL_TERMINAL_NOTIFIER=1``), against the real binary run
  the way the provider runs it.
"""

from __future__ import annotations

import functools
import json
import re
import shutil
import subprocess
from pathlib import Path
from typing import Any

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
HOST_DIR = REPO_ROOT / "packages" / "vscode"
PROVIDERS_TS = HOST_DIR / "notification-providers.ts"

# What the bundled binary misreads when the value is passed as it is (see the module
# docstring). One text for each way of misreading, then the shapes a real summary has.
MISREAD = [
    "[Plan] next steps",
    "[x] done",
    "(1) first",
    "(R823) fixed",
    "{x} y",
    "<think> abc",
    '"quoted" start',
    "- item one",
    "- [ ] todo",
    "-flag",
    "--",
    "\\path\\n",
    '\\"quote',
    "[",
    "(",
    "{",
    "<",
    '"',
    "-",
    "\\",
    "()",
    "{}",
    "(x)",
    "[]",
    "<abc>",
    "(a, b) tail",
    "{a = b;}",
]
READ_RIGHT = [
    "plain text",
    "Done: 3 files changed",
    "中文开头，继续",
    "\U0001f642 emoji first",
    "【计划】 full-width bracket",
    'say "hi"',
    "a = b;",
    "# heading",
    "> quote",
    "**bold** text",
    "$HOME `x`",
    "/path/to/file",
    "'single' quoted",
    "1. first item",
    "...and more",
    ")",
    "]",
    "}",
    ">",
]
# The first characters the binary was seen to misread.
MISREAD_FIRST_CHARACTERS = ["[", "(", "{", "<", '"', "-", "\\"]


@functools.cache
def _source() -> str:
    return PROVIDERS_TS.read_text(encoding="utf-8")


def _class_body(source: str, name: str) -> str:
    start = source.index(f"export class {name}")
    nxt = source.find("\nexport class ", start + 1)
    end = nxt if nxt != -1 else source.index("\nmodule.exports", start)
    return source[start:end]


class TestEveryValueGoesThroughTheHelper:
    """Source-level guard: the rule cannot be bypassed by adding another argument."""

    def test_helper_is_defined_and_exported(self) -> None:
        source = _source()
        assert "export function escapeTerminalNotifierValue(" in source
        exports = source[source.index("module.exports") :]
        assert "escapeTerminalNotifierValue" in exports

    def test_helper_puts_exactly_one_backslash_in_front(self) -> None:
        source = _source()
        body = source[source.index("export function escapeTerminalNotifierValue(") :]
        body = body[: body.index("\n}") + 2]
        assert re.search(r"return '\\\\' \+ value\b", body), body

    def test_title_and_message_values_are_escaped(self) -> None:
        macos = _class_body(_source(), "MacOSNativeNotificationProvider")
        assert re.search(
            r"'-title',\s*escapeTerminalNotifierValue\(title\),\s*"
            r"'-message',\s*escapeTerminalNotifierValue\(message\)",
            macos,
        ), "the -title / -message pair must be built from the escaped values"

    def test_no_raw_title_or_message_value_is_left_anywhere(self) -> None:
        source = _source()
        for flag in ("-title", "-message"):
            for match in re.finditer(rf"'{flag}'\s*,\s*([^,\n]+)", source):
                value = match.group(1).strip()
                assert value.startswith("escapeTerminalNotifierValue("), (
                    f"{flag} is passed {value!r} without the helper"
                )

    def test_the_other_arguments_are_left_alone(self) -> None:
        # -activate takes a bundle id and -execute a command line; both start with a letter
        # and must not get a backslash (the id would no longer name an application).
        macos = _class_body(_source(), "MacOSNativeNotificationProvider")
        assert "args.push('-activate', bundleId)" in macos
        assert "args.push('-execute', executeCmd)" in macos
        assert "'-sound'," in macos


def test_corpus_has_every_first_character_the_binary_misreads() -> None:
    firsts = {text[0] for text in MISREAD}
    assert set(MISREAD_FIRST_CHARACTERS) <= firsts
    assert not {text for text in MISREAD if text[0] not in MISREAD_FIRST_CHARACTERS}
    # nothing in the "reads right" list may start with one of the misread characters
    assert not {text for text in READ_RIGHT if text[0] in MISREAD_FIRST_CHARACTERS}


# --- running the real TypeScript --------------------------------------------------------

HARNESS = r"""
const fs = require('fs')
const path = require('path')
const { stripTypeScriptTypes } = require('node:module')
const [srcDir, scenarioJson] = process.argv.slice(1)
const scenarios = JSON.parse(scenarioJson)
const realPlatform = process.platform
const realChildProcess = require('child_process')
const vscodeStub = {
  l10n: { t: (m, ...a) => String(m).replace(/\{(\d+)\}/g, (_, i) => String(a[Number(i)])) },
  window: {}, env: {}, workspace: {}, commands: {}
}
let current = null
const fakeChildProcess = Object.assign({}, realChildProcess, {
  execFile(file, args, options, callback) {
    current.calls.push({ file, args: Array.from(args) })
    setImmediate(() => {
      if (current.fail) callback(Object.assign(new Error('terminal-notifier failed'), { code: 1 }), '', 'failed')
      else callback(null, '', '')
    })
    return { kill() {}, on() {} }
  }
})
// Node only takes the types out (what is left is the source with blanks where they were).
// These files are written as TypeScript modules that the host's own tests ``require``: an
// ``import`` for each dependency, ``export`` in front of a declaration, and at the end a
// ``module.exports = { ... }`` that lists what they hand out. That is turned into what a
// function body can run (``require`` for the imports, no ``export`` keyword), and anything
// else that is still module syntax is refused rather than guessed at.
function toCommonJs(js, file) {
  const out = js
    .replace(/^import\s+\*\s+as\s+(\w+)\s+from\s+'([^']+)'[ \t]*;?[ \t]*$/gm,
      (_, name, id) => `const ${name} = require('${id}')`)
    .replace(/^import\s+\{([\w\s,]*)\}\s+from\s+'([^']+)'[ \t]*;?[ \t]*$/gm,
      (_, names, id) => `const {${names.replace(/(\w+)\s+as\s+(\w+)/g, '$1: $2')}} = require('${id}')`)
    .replace(/^export\s+(?=(?:async\s+)?(?:function|class|const|let|var)\b)/gm, '')
  const left = /^[ \t]*(?:import|export)\b.*$/m.exec(out)
  if (left) throw new Error(`${file}: module syntax that the harness does not convert: ${left[0]}`)
  return out
}
const cache = {}
function load(name) {
  if (cache[name]) return cache[name].exports
  const file = path.join(srcDir, name + '.ts')
  const js = toCommonJs(stripTypeScriptTypes(fs.readFileSync(file, 'utf8')), file)
  const mod = { exports: {} }
  cache[name] = mod
  const req = id =>
    id === 'vscode' ? vscodeStub
    : id === 'child_process' ? fakeChildProcess
    : id.startsWith('./') ? load(id.slice(2))
    : require(id)
  new Function('module', 'exports', 'require', '__dirname', '__filename', '"use strict";\n' + js)(
    mod, mod.exports, req, srcDir, path.join(srcDir, name + '.js'))
  return mod.exports
}
;(async () => {
  const { MacOSNativeNotificationProvider, escapeTerminalNotifierValue } = load('notification-providers')
  const out = []
  for (const sc of scenarios) {
    current = { calls: [], appleScripts: [], fail: !!sc.fail }
    const provider = new MacOSNativeNotificationProvider({
      executor: { runAppleScript: async script => { current.appleScripts.push(String(script)); return '' } },
      vscodeApi: { env: {} }
    })
    Object.defineProperty(process, 'platform', { value: 'darwin', configurable: true })
    provider._terminalNotifierBin = '/fake/terminal-notifier'
    if (sc.bundleId) provider._appleScriptProvider._resolveHostBundleId = async () => sc.bundleId
    let ok
    try {
      ok = await provider.send(sc.event)
    } finally {
      Object.defineProperty(process, 'platform', { value: realPlatform, configurable: true })
    }
    out.push({
      ok,
      calls: current.calls,
      appleScripts: current.appleScripts,
      escaped: typeof escapeTerminalNotifierValue === 'function' ? escapeTerminalNotifierValue(String(sc.event.message || '')) : null
    })
  }
  process.stdout.write(JSON.stringify(out))
})().catch(e => { process.stderr.write(String((e && e.stack) || e)); process.exit(1) })
"""

# ``stripTypeScriptTypes`` prints an "experimental feature" notice on the error stream. The call
# works the same with or without the flag; without the notice a real error stays easy to see.
NODE_FLAGS = ["--disable-warning=ExperimentalWarning"]


@functools.cache
def _node_that_strips_types() -> str | None:
    """``node`` when it has ``module.stripTypeScriptTypes`` (22.13 and newer), else ``None``."""
    node = shutil.which("node")
    if node is None:
        return None
    probe = subprocess.run(
        [
            node,
            "-e",
            "process.exit(typeof require('node:module').stripTypeScriptTypes === 'function' ? 0 : 3)",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    return node if probe.returncode == 0 else None


needs_node_that_strips_types = pytest.mark.skipif(
    _node_that_strips_types() is None,
    reason="needs node 22.13 or newer (module.stripTypeScriptTypes)",
)


def run_provider(scenarios: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Send each scenario's event through the real MacOSNativeNotificationProvider."""
    node = _node_that_strips_types()
    assert node is not None
    proc = subprocess.run(
        [
            node,
            *NODE_FLAGS,
            "-e",
            HARNESS,
            str(HOST_DIR),
            json.dumps(scenarios),
        ],
        capture_output=True,
        text=True,
        timeout=120,
        # no HOME: the provider's start-up copy of the bundled app into the user's library
        # is skipped, nothing is written outside the process
        env={"PATH": "/usr/bin:/bin:/usr/local/bin", "HOME": ""},
        check=False,
    )
    assert proc.returncode == 0, proc.stderr
    return json.loads(proc.stdout)


def test_the_provider_runs_are_not_skipped_by_mistake() -> None:
    """Where CI's Node (24) is, the type stripping must be there: a skip would hide it.

    ``module.stripTypeScriptTypes`` is still marked experimental. The skip of the tests below
    is for a machine whose Node is too old, not for the day the function is renamed or taken
    out: with Node 24 or newer, finding none fails here, so the 80 tests cannot go back to
    skipping unseen, as they did for as long as the lock held a TypeScript with no JS API.
    """
    node = shutil.which("node")
    if node is None:
        pytest.skip("no node on this machine")
    major = int(
        subprocess.run(
            [node, "-p", "process.versions.node.split('.')[0]"],
            capture_output=True,
            text=True,
            check=True,
        ).stdout
    )
    if major < 24:
        pytest.skip(f"node {major} is older than the 24 that CI sets up")
    assert _node_that_strips_types() is not None, (
        f"node {major} has no module.stripTypeScriptTypes: the provider tests would skip"
    )


def _pair(text: str) -> dict[str, Any]:
    return {"event": {"title": "[Plan] " + text, "message": text, "metadata": {}}}


FALLBACK_TEXTS = ["[Plan] next steps", '"quoted" start', "- item"]


@pytest.fixture(scope="module")
def ran() -> dict[str, dict[str, Any]]:
    """Every scenario of this file, run through the provider in one Node process."""
    named: dict[str, dict[str, Any]] = {}
    for text in MISREAD + READ_RIGHT:
        named[f"pair:{text}"] = _pair(text)
    for text in MISREAD:
        named[f"bare:{text}"] = {"event": {"message": text, "metadata": {}}}
    named["default-title"] = {"event": {"message": "(1) first", "metadata": {}}}
    named["trimmed"] = {
        "event": {"title": "  T  ", "message": "  - item  ", "metadata": {}}
    }
    named["empty"] = {"event": {"message": "   ", "metadata": {}}}
    named["bundle"] = {
        "event": {"title": "T", "message": "- item", "metadata": {}},
        "bundleId": "com.example.host",
    }
    for text in FALLBACK_TEXTS:
        named[f"fallback:{text}"] = {
            "event": {"title": "(T) title", "message": text, "metadata": {}},
            "fail": True,
        }
    results = run_provider(list(named.values()))
    return dict(zip(named, results, strict=True))


@needs_node_that_strips_types
class TestTheArgumentsTheProviderReallyBuilds:
    @pytest.mark.parametrize("text", MISREAD + READ_RIGHT)
    def test_title_and_message_arrive_with_one_backslash_in_front(
        self, ran: dict[str, dict[str, Any]], text: str
    ) -> None:
        result = ran[f"pair:{text}"]
        assert result["ok"] is True
        assert len(result["calls"]) == 1
        call = result["calls"][0]
        assert call["file"] == "/fake/terminal-notifier"
        assert call["args"] == [
            "-title",
            "\\[Plan] " + text,
            "-message",
            "\\" + text,
            "-sound",
            "default",
        ]

    @pytest.mark.parametrize("text", MISREAD)
    def test_helper_agrees_with_what_the_provider_passes(
        self, ran: dict[str, dict[str, Any]], text: str
    ) -> None:
        result = ran[f"bare:{text}"]
        assert result["escaped"] == "\\" + text
        assert result["calls"][0]["args"][3] == result["escaped"]

    def test_default_title_is_escaped_too(self, ran: dict[str, dict[str, Any]]) -> None:
        assert ran["default-title"]["calls"][0]["args"][:4] == [
            "-title",
            "\\AI Intervention Agent",
            "-message",
            "\\(1) first",
        ]

    def test_title_and_message_are_trimmed_before_they_are_escaped(
        self, ran: dict[str, dict[str, Any]]
    ) -> None:
        # the backslash must be the first character of the value, never in front of blanks
        assert ran["trimmed"]["calls"][0]["args"][:4] == [
            "-title",
            "\\T",
            "-message",
            "\\- item",
        ]

    def test_sound_activate_and_execute_are_left_alone(
        self, ran: dict[str, dict[str, Any]]
    ) -> None:
        # the bundle id names an application and the command line starts with `osascript`:
        # a backslash in front of either would break the click-to-activate
        assert ran["bundle"]["calls"][0]["args"] == [
            "-title",
            "\\T",
            "-message",
            "\\- item",
            "-sound",
            "default",
            "-activate",
            "com.example.host",
            "-execute",
            'osascript -e "tell application id \\"com.example.host\\"" '
            '-e "reopen" -e "activate" -e "end tell"',
        ]

    def test_an_empty_message_sends_nothing(
        self, ran: dict[str, dict[str, Any]]
    ) -> None:
        assert ran["empty"]["ok"] is False
        assert ran["empty"]["calls"] == []
        assert ran["empty"]["appleScripts"] == []

    @pytest.mark.parametrize("text", FALLBACK_TEXTS)
    def test_the_applescript_fallback_gets_the_text_as_it_was(
        self, ran: dict[str, dict[str, Any]], text: str
    ) -> None:
        result = ran[f"fallback:{text}"]
        assert result["ok"] is True
        assert len(result["calls"]) == 1
        assert len(result["appleScripts"]) == 1
        # AppleScript string literals escape \ and " the way JSON does for these texts
        assert (
            f'display notification {json.dumps(text)} with title "(T) title"'
            in result["appleScripts"][0]
        )
