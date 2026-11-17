"""Pending messages belong to one webview; closing or replacing a view must not leak them to the next.

``onDidDispose`` and ``resolveWebviewView`` clear ``_pendingMessages``. Extension host tests live in
``packages/vscode/test/webview-pending-messages.test.js``; this file pins the TypeScript source.
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEBVIEW_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"
MOCHA_TEST = (
    REPO_ROOT / "packages" / "vscode" / "test" / "webview-pending-messages.test.js"
)

CLEAR = "this._pendingMessages = [];"


def _source() -> str:
    return WEBVIEW_TS.read_text(encoding="utf-8")


def _block_after(text: str, opener: str) -> str:
    """The text between the brace that ends ``opener`` and its matching closing brace."""
    start = text.index(opener)
    start = text.index("{", start + len(opener) - 1) + 1
    depth = 1
    for index in range(start, len(text)):
        char = text[index]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return text[start:index]
    raise AssertionError(f"the block of {opener!r} is not balanced")


def _resolve_body() -> str:
    return _block_after(_source(), "async resolveWebviewView(")


def _dispose_callback() -> str:
    return _block_after(_resolve_body(), "webviewView.onDidDispose(() => {")


def _next_statement_is_the_clear(text: str, statement: str) -> bool:
    """Whether ``statement`` is followed by the queue reset and nothing else but comments."""
    return bool(
        re.search(
            re.escape(statement) + r"\s*(?://[^\n]*\s*)*" + re.escape(CLEAR),
            text,
        )
    )


class TestAViewStartsWithNothingFromAnEarlierOne:
    def test_the_queue_is_emptied_where_the_provider_takes_the_view(self) -> None:
        assert _next_statement_is_the_clear(
            _resolve_body(), "this._view = webviewView;"
        )

    def test_it_is_emptied_before_anything_can_be_queued_for_the_new_view(self) -> None:
        body = _resolve_body()
        clear = body.index(CLEAR)
        for later in (
            "webviewView.onDidChangeVisibility(",
            "this._onVisibilityChanged(",
            "this._webviewReady = false;",
            "webviewView.webview.onDidReceiveMessage(",
        ):
            assert clear < body.index(later), later

    def test_nothing_else_in_the_method_empties_it(self) -> None:
        # The close handler is inside the method; the take-over is the only other place. A reset at a later
        # point would swallow what the visibility callback queued for the new view.
        assert _resolve_body().count(CLEAR) == 1 + _dispose_callback().count(CLEAR)


class TestAClosedViewLeavesNothingQueued:
    def test_the_close_handler_empties_the_queue(self) -> None:
        assert _dispose_callback().count(CLEAR) == 1

    def test_it_does_so_right_after_the_readiness_it_resets(self) -> None:
        assert _next_statement_is_the_clear(
            _dispose_callback(), "this._webviewReady = false;"
        )

    def test_the_two_other_places_that_let_go_of_a_page_still_empty_it(self) -> None:
        source = _source()
        dispose = _block_after(source, "dispose(): void {")
        assert dispose.count(CLEAR) == 1
        update = _block_after(source, "updateServerUrl(serverUrl: string): void {")
        assert update.count(CLEAR) == 1
        assert update.index(CLEAR) < update.index("this._prefetchServerLanguage()")


class TestTheTestsThatPlayItInAnExtensionHost:
    TITLES = (
        "a message queued for a page that was closed before it reported ready is not sent to the next page",
        "a message queued for a page that is replaced without a close is not sent to the next page",
        "a closed page leaves nothing queued",
        "what is queued while the provider takes the next page is sent to that page and nothing of the earlier one",
        "a message queued for the page that is there is sent when it reports ready, once",
        "a message queued before the page is reloaded for another server is not sent to the reloaded page",
        "a message queued for the next page after the first one closed is sent to it, once",
    )

    def test_each_scenario_is_still_played(self) -> None:
        text = MOCHA_TEST.read_text(encoding="utf-8")
        for title in self.TITLES:
            assert f"test('{title}'" in text, title

    def test_the_page_can_be_closed_and_the_close_is_the_one_of_the_view(self) -> None:
        text = MOCHA_TEST.read_text(encoding="utf-8")
        assert re.search(
            r"onDidDispose\(callback\) \{\s+handlers\.dispose\.push\(callback\)", text
        )
        assert "handlers.dispose.forEach(callback => callback())" in text
