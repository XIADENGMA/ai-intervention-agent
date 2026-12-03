"""SSE handlers must listen only for events the server can send; server-only events stay documented.

Pins:

* VS Code panel (``webview-ui.js``) and extension host (``extension.ts``) listen only for
  registered events, ``heartbeat``, ``gap_warning``, or (host) legacy unnamed ``message``;
* Events no client handles are exactly ``log_level_changed`` and ``oversize_drop``, matching
  the registry in ``crates/ai-intervention-agent/src/tasks/schemas.rs``; the page is the Rust page,
  whose event names ``aiia-ui-core`` tests;
* Event-name scanners are checked on synthetic input.

The Rust cutover removed the Python code that this file tested. The page and the Python registry are gone;
the panel and the host stay, and the registry is read from the Rust source. The record is
docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
SCHEMAS_RS = (
    REPO_ROOT / "crates" / "ai-intervention-agent" / "src" / "tasks" / "schemas.rs"
)
PANEL = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
HOST = REPO_ROOT / "packages" / "vscode" / "extension.ts"

# The registered events: the ``name`` of every ``EventSchema`` in the Rust registry.
EVENT_SCHEMAS = frozenset(
    re.findall(
        r'^\s*name: "([a-z_]+)",',
        SCHEMAS_RS.read_text(encoding="utf-8"),
        re.MULTILINE,
    )
)

# The bus sends these without going through ``emit()`` (so they are not registered), and the old protocol's
# unnamed events arrive as ``message``.
BUILT_IN = frozenset({"heartbeat", "gap_warning"})
UNNAMED = frozenset({"message"})
SERVER_ONLY = frozenset({"log_level_changed", "oversize_drop"})

LISTENER_RE = re.compile(
    r"""\bsource\.addEventListener\(\s*['"]([A-Za-z_][A-Za-z0-9_]*)['"]"""
)
HOST_RE = re.compile(r"""\bevType\s*[!=]==\s*['"]([A-Za-z_][A-Za-z0-9_]*)['"]""")


def listeners(text: str) -> set[str]:
    """The event names an ``EventSource`` named ``source`` is given a listener for."""
    return set(LISTENER_RE.findall(text))


def host_events(text: str) -> set[str]:
    """The event names the extension host compares ``evType`` with."""
    return set(HOST_RE.findall(text))


def handled_by(client: str) -> set[str]:
    path, scan = {
        "panel": (PANEL, listeners),
        "host": (HOST, host_events),
    }[client]
    return scan(path.read_text(encoding="utf-8"))


class TestEveryNameIsOneTheServerCanSend:
    @pytest.mark.parametrize(
        ("client", "allowed"),
        [
            ("panel", BUILT_IN),
            ("host", BUILT_IN | UNNAMED),
        ],
    )
    def test_no_typo_or_leftover_handler(
        self, client: str, allowed: frozenset[str]
    ) -> None:
        handled = handled_by(client)
        assert handled, (
            f"the scanner found no event name in the {client}: it is broken or the code moved"
        )
        unknown = handled - set(EVENT_SCHEMAS) - allowed
        assert unknown == set(), (
            f"the {client} listens for {sorted(unknown)}, which the server never sends: "
            "a typo, or a handler left behind by an event that was removed"
        )


class TestTheRegistryIsFound:
    def test_the_registry_holds_the_four_events(self) -> None:
        assert {
            "task_changed",
            "config_changed",
            "log_level_changed",
            "oversize_drop",
        } == EVENT_SCHEMAS


class TestTheEventsNobodyHandlesAreTheServerOnlyOnes:
    def test_the_registered_events_that_no_client_handles(self) -> None:
        handled = handled_by("panel") | handled_by("host")
        unhandled = set(EVENT_SCHEMAS) - handled
        assert unhandled == SERVER_ONLY, (
            f"the registered events that no client handles are {sorted(unhandled)}, "
            f"not {sorted(SERVER_ONLY)}: update their descriptions in tasks/schemas.rs (they say who "
            "handles the event and who does not) and this test"
        )


class TestTheScannersFindWhatIsThere:
    def test_listeners_reads_event_source_listeners_only(self) -> None:
        text = (
            "source.addEventListener('task_changed', function (e) {})\n"
            'source.addEventListener("config_changed", () => {})\n'
            "source.addEventListener(\n  'gap_warning', handler)\n"
            "button.addEventListener('click', handler)\n"
            "source.addEventListener(name, handler)\n"
            "otherSource.addEventListener('heartbeat', handler)\n"
        )
        assert listeners(text) == {"task_changed", "config_changed", "gap_warning"}
        assert listeners("") == set()

    def test_host_events_reads_both_comparisons(self) -> None:
        text = (
            'if (evType === "config_changed") {}\n'
            "if (evType !== 'task_changed' && evType !== \"message\") {}\n"
            'if (otherType === "heartbeat") {}\n'
            "if (evType == 'loose') {}\n"
        )
        assert host_events(text) == {"config_changed", "task_changed", "message"}
        assert host_events("") == set()
