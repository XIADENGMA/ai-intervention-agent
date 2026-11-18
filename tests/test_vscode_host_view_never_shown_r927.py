"""A panel that was never opened in the window must not keep the extension host quiet.

The extension host leaves new-task notifications to the panel while the panel is in view
(``ext.skip_dispatch_webview_visible``, added in 8da85e7a to stop the host and the panel from both
notifying). It learnt whether the panel is in view only from the panel itself, which reports when it
is resolved, when its visibility changes and when it is disposed, and ``isViewVisible`` started as
``true``. In a window where the AI Intervention Agent view was never opened (another view in the
side bar, the side bar closed, the chat in front), the panel never reported anything: the host took
it for visible and stayed quiet, and there was no panel to notify either, so the extension showed no
notification at all.

``isViewVisible`` now starts as ``false``; the panel switches it on when it is resolved in view and
off when it is hidden or disposed. Nothing else writes it.

The test window of the extension-host suite never opens the panel either, so the extension VS Code
activated there now notifies for real; ``.vscode-test.mjs`` points its ``serverUrl`` at a port that
refuses (it used to poll whatever Web UI runs on this machine at the default
``http://localhost:8080``), and the fake Web UI test suite switches notifications off.

The behaviour is tested in a real VS Code extension host by
``packages/vscode/test/host-first-question.test.js`` (a panel that was never opened does not keep
the host quiet; a panel shown keeps it quiet); this module pins the source those tests rely on.
"""

from __future__ import annotations

import re
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
VSCODE = REPO_ROOT / "packages" / "vscode"
EXTENSION_TS = VSCODE / "extension.ts"
WEBVIEW_TS = VSCODE / "webview.ts"
TEST_CONFIG = VSCODE / ".vscode-test.mjs"
HOST_TESTS = VSCODE / "test" / "host-first-question.test.js"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


class TestTheHostStartsWithoutAPanel:
    def test_the_panel_counts_as_not_shown_until_it_says_otherwise(self) -> None:
        source = _read(EXTENSION_TS)
        assert "let isViewVisible = false;" in source
        assert "let isViewVisible = true;" not in source

    def test_only_the_panels_report_changes_it(self) -> None:
        writes = re.findall(r"\bisViewVisible = ([^;]+);", _read(EXTENSION_TS))
        assert writes == ["false", "!!visible"]

    def test_a_panel_in_view_still_keeps_the_host_quiet(self) -> None:
        source = _read(EXTENSION_TS)
        gate = source.index("if (isViewVisible) {")
        assert gate < source.index('"ext.skip_dispatch_webview_visible"', gate)
        assert gate < source.index("dispatchNewTaskNotification(newTaskData)", gate)


class TestThePanelReportsItsVisibility:
    def test_it_reports_on_resolve_on_change_and_on_dispose(self) -> None:
        source = _read(WEBVIEW_TS)
        assert "this._onVisibilityChanged(!!webviewView.visible);" in source
        assert source.count("this._onVisibilityChanged(false);") >= 2


class TestTheTestWindowIsHermetic:
    def test_the_test_window_reaches_no_web_ui_of_this_machine(self) -> None:
        config = _read(TEST_CONFIG)
        assert (
            "const USER_DATA_DIR = `/tmp/aiia-vscode-user-data-${CHECKOUT_ID}`;"
            in config
        )
        assert (
            'settings["ai-intervention-agent.serverUrl"] = "http://127.0.0.1:9";'
            in config
        )
        assert "launchArgs: [`--user-data-dir=${USER_DATA_DIR}`]" in config
        assert config.index("writeFileSync(settingsFile") < config.index(
            "export default defineConfig("
        )

    def test_the_fake_web_ui_switches_notifications_off(self) -> None:
        tests = _read(HOST_TESTS)
        assert "url.pathname === '/api/get-notification-config'" in tests
        assert "config: { enabled: false }" in tests

    def test_the_extension_host_suite_covers_a_panel_never_opened(self) -> None:
        tests = _read(HOST_TESTS)
        assert (
            "a panel that was never opened in the window does not keep the host quiet"
            in tests
        )
        assert "host.showPanel()" in tests
