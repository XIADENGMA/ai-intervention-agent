"""R1084: the SSE event names the clients listen for are names the server can send, and the events nobody listens for are the ones the registry says are server-only.

Why this exists
---------------
``sse_event_schemas.EVENT_SCHEMAS`` described what the clients do with each event, and two of the descriptions
were not true: ``task_changed`` was said to update an "activity dashboard and PWA status bar" (neither exists: the
page and the VS Code panel re-read the task list, the extension host shows ``stats`` in its status bar and
polls), and ``log_level_changed`` was said to be rendered as "a top-of-dashboard banner" (no page, panel or
extension handles it).  Nothing could notice: ``test_feat_sse_cross_language_schema_r297.py`` reads the page's
``multi_task.js`` only, and keeps its own copy of the list of server-only events.

What this module pins
---------------------
* every named event the VS Code panel (``webview-ui.js``) and the extension host (``extension.ts``) listen for is
  an event the server can send (a registered one, ``heartbeat``, ``gap_warning``) or, for the host, the unnamed
  ``message`` of the old protocol: a typo or a leftover handler would otherwise listen for nothing, silently (the
  page is covered by R297);
* the registered events that none of the three clients handles are exactly ``log_level_changed`` and
  ``oversize_drop``, which is what their descriptions in the registry say; when a client starts to handle one of
  them, this fails and says what to update (the description, and ``_SERVER_ONLY_EVENTS`` of R297);
* the scanners are checked on synthetic input.

Pattern: A (source scan of three clients) + cross-file.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

from ai_intervention_agent.sse_event_schemas import EVENT_SCHEMAS

REPO_ROOT = Path(__file__).resolve().parent.parent
PAGE = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "multi_task.js"
PANEL = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
HOST = REPO_ROOT / "packages" / "vscode" / "extension.ts"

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
        "page": (PAGE, listeners),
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


class TestTheEventsNobodyHandlesAreTheServerOnlyOnes:
    def test_the_registered_events_that_no_client_handles(self) -> None:
        handled = handled_by("page") | handled_by("panel") | handled_by("host")
        unhandled = set(EVENT_SCHEMAS) - handled
        assert unhandled == SERVER_ONLY, (
            f"the registered events that no client handles are {sorted(unhandled)}, "
            f"not {sorted(SERVER_ONLY)}: update their descriptions in sse_event_schemas.py (they say who "
            "handles the event and who does not), _SERVER_ONLY_EVENTS in "
            "test_feat_sse_cross_language_schema_r297.py, and this test"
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
